#[cfg(unix)]
pub(crate) mod socket;
mod trace;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

use std::{io, path::Path};

use crate::service::cloud::Caller;
use orbist_engine::execution::{LocalPeer, PeerIssue, local_instance, local_peer};
use orbist_protocol::local::{LocalAccess, LocalOperation, RunView};
use orbist_protocol::{LocalReply, LocalRequest, LocalView};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::{mpsc, oneshot, watch},
};

const LIMIT: usize = 16 << 20;
const QUEUE: usize = 16;

pub(crate) type Call = (
    LocalRequest,
    oneshot::Sender<LocalReply>,
    Caller,
    Option<oneshot::Receiver<()>>,
);

pub(crate) async fn write<T: serde::Serialize>(
    stream: &mut (impl AsyncWrite + Unpin),
    message: &T,
) -> io::Result<()> {
    let frame = serde_json::to_vec(message)?;
    let length = u32::try_from(frame.len()).map_err(io::Error::other)?;
    stream.write_u32(length).await?;
    stream.write_all(&frame).await
}

async fn read<T: serde::de::DeserializeOwned>(
    stream: &mut (impl AsyncRead + Unpin),
) -> io::Result<T> {
    read_within(stream, LIMIT).await
}

pub(crate) async fn read_within<T: serde::de::DeserializeOwned>(
    stream: &mut (impl AsyncRead + Unpin),
    limit: usize,
) -> io::Result<T> {
    orbist_trace::skip!("Frame lengths include polling traffic and trace frames");
    let length = stream.read_u32().await?;
    read_body(stream, length, limit).await
}

async fn read_body<T: serde::de::DeserializeOwned>(
    stream: &mut (impl AsyncRead + Unpin),
    length: u32,
    limit: usize,
) -> io::Result<T> {
    orbist_trace::skip!("Only decoded requests may reach the trace policy");
    let length = usize::try_from(length).map_err(io::Error::other)?;
    if length > limit {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let mut frame = vec![0; length];
    stream.read_exact(&mut frame).await?;
    Ok(serde_json::from_slice(&frame)?)
}

pub(crate) async fn call(directory: &Path, request: &LocalRequest) -> io::Result<LocalReply> {
    let mut stream = platform::connect(directory).await?;
    write(&mut stream, request).await?;
    read(&mut stream).await
}

pub(crate) fn listen(
    directory: &Path,
    views: impl Into<Option<watch::Receiver<LocalView>>>,
) -> io::Result<(mpsc::Sender<Call>, mpsc::Receiver<Call>)> {
    orbist_trace::skip!("Connection handling records each accepted request");
    let views = views.into();
    let listener = platform::Listener::bind(directory)?;
    let (calls, received) = mpsc::channel(QUEUE);
    let sender = calls.clone();
    tokio::spawn(async move {
        loop {
            let accepted = tokio::select! {
                accepted = listener.accept() => accepted,
                () = calls.closed() => return,
            };
            match accepted {
                Ok(stream) => {
                    tokio::spawn(serve(stream, calls.clone(), views.clone()));
                }
                Err(error) => {
                    orbist_trace::err!("local api: {error}");
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                }
            }
        }
    });
    Ok((sender, received))
}

pub(crate) async fn confirm_output(
    calls: &mpsc::Sender<Call>,
    term: Option<u64>,
    caller: Caller,
) -> io::Result<()> {
    orbist_trace::skip!("Revalidate queued views and cached replies through the live coordinator");
    if term.is_none() {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    if term == Some(0) {
        return Ok(());
    }
    let (reply, answered) = oneshot::channel();
    let call = (LocalRequest::Watch, reply, caller, None);
    match dispatch(calls, call, answered).await {
        Some(LocalReply::View(view)) if view.fleet.authority == term => Ok(()),
        _ => Err(io::Error::from(io::ErrorKind::PermissionDenied)),
    }
}

pub(crate) async fn dispatch(
    calls: &mpsc::Sender<Call>,
    call: Call,
    replied: oneshot::Receiver<LocalReply>,
) -> Option<LocalReply> {
    orbist_trace::skip!("service::trace::begin and finish correlate the request and reply");
    let (request, _, caller, _) = &call;
    let op = crate::service::trace::begin(caller, request);
    let result = if calls.send(call).await.is_ok() {
        replied.await.ok()
    } else {
        None
    };
    crate::service::trace::finish(op, result.as_ref());
    result
}

trait LocalStream: AsyncRead + AsyncWrite + Unpin {
    fn pid(&self) -> Option<u32>;

    #[cfg(target_os = "linux")]
    fn peer_handle(&self) -> io::Result<Option<std::os::fd::OwnedFd>> {
        orbist_trace::skip!("In-memory test streams are local to the service");
        Ok(None)
    }

    async fn receive(&mut self, buf: &mut [u8], _peer: Option<u32>) -> io::Result<bool> {
        orbist_trace::skip!("Only Linux can attach writer credentials to each received chunk");
        self.read_exact(buf).await?;
        Ok(true)
    }
}

pub(crate) const MANAGED_REFUSAL: &str =
    "Agents that Orbist runs cannot do this. The owner can do it in the Orbist app or a terminal.";

fn refusal(peer: &LocalPeer) -> &'static str {
    orbist_trace::skip!("Pure recovery guidance without process details");
    match peer {
        LocalPeer::Unknown(PeerIssue::Parent) => {
            "Orbist cannot read every process that started this terminal. Run the command from a terminal opened on this computer or over SSH, or use the Orbist app."
        }
        LocalPeer::Unknown(PeerIssue::Sandbox) => {
            "A Flatpak, Snap or packaged app hides this terminal from Orbist. Run the command from a system terminal outside the sandbox, or use the Orbist app."
        }
        LocalPeer::Unknown(PeerIssue::Session) => {
            "Orbist cannot confirm this Windows session. Run the command from a terminal opened from the Start menu, or use the Orbist app."
        }
        LocalPeer::Unknown(PeerIssue::Identity) => {
            "Orbist cannot confirm the caller. Reconnect and retry, or use the Orbist app."
        }
        _ => MANAGED_REFUSAL,
    }
}

fn permits(peer: &LocalPeer, request: &LocalRequest) -> bool {
    orbist_trace::skip!("The local boundary traces a refusal before dispatch");
    if peer == &LocalPeer::Owner {
        return true;
    }
    match LocalOperation::from(request).access() {
        LocalAccess::Read | LocalAccess::Granted => true,
        LocalAccess::OwnerOnly => false,
        LocalAccess::OwnRun => {
            let LocalPeer::Managed(Some(run)) = peer else {
                return false;
            };
            match request {
                LocalRequest::Tool { agent, .. } | LocalRequest::Tools { agent } => agent == run,
                LocalRequest::Stop { task }
                | LocalRequest::Retry { task }
                | LocalRequest::Steer { task, .. }
                | LocalRequest::SteerRun { task, .. }
                | LocalRequest::RecordEvidence {
                    task,
                    finish: false,
                    ..
                }
                | LocalRequest::RunCommand { task, .. }
                | LocalRequest::CommandRecord { task } => task == run,
                _ => false,
            }
        }
    }
}

fn own_run(peer: &LocalPeer) -> Option<&str> {
    orbist_trace::skip!("Pure lookup of the run a managed caller belongs to");
    match peer {
        LocalPeer::Managed(Some(task)) => Some(task),
        _ => None,
    }
}

fn restricted_run(run: &RunView, own: Option<&str>) -> RunView {
    orbist_trace::skip!("Allowlisted run progress; a new field stays hidden until listed here");
    let RunView {
        task,
        status,
        started,
        ended,
        tools,
        tool_limit,
        tools_held,
        ..
    } = run;
    RunView {
        steer_target: None,
        steer_delivered: false,
        task: if own == Some(task.as_str()) {
            task.clone()
        } else {
            String::new()
        },
        status: *status,
        detail: String::new(),
        account: String::new(),
        provider: String::new(),
        started: *started,
        ended: *ended,
        tools: *tools,
        tool_limit: *tool_limit,
        tools_held: *tools_held,
        recovery: None,
        directory: None,
    }
}

fn restrict_view(view: &mut LocalView, peer: &LocalPeer) {
    orbist_trace::skip!("Pure projection of local run progress for inspection");
    let own = own_run(peer);
    *view = progress(
        view.runs
            .iter()
            .map(|run| restricted_run(run, own))
            .collect(),
    );
}

fn progress(runs: Vec<RunView>) -> LocalView {
    orbist_trace::skip!("Pure view holding only run progress");
    LocalView {
        runs,
        selected: orbist_domain::projects::NavigationTarget::Global,
        fleet: orbist_protocol::fleet::View::default(),
        cloud: None,
        mates: vec![],
        cards: vec![],
        notices: vec![],
        approvals: vec![],
        turns: vec![],
        decisions: vec![],
        logins: vec![],
        machines: vec![],
        sign_ins: vec![],
        forge_sign_ins: vec![],
        forge: None,
        workspace: String::new(),
        workspaces: vec![],
        knowledge: vec![],
        collections: vec![],
        artifacts: vec![],
        suggestions: vec![],
        preferences: vec![],
        pinned_notes: vec![],
    }
}

fn counters(lines: &serde_json::Value) -> serde_json::Value {
    orbist_trace::skip!("Keep only daily context counters, rebuilt from their numbers");
    let parsed = lines.as_array().into_iter().flatten().filter_map(|line| {
        let (day, rest) = line.as_str()?.split_once(": cold ")?;
        let (cold, rest) = rest.split_once(", large ")?;
        let (large, compactions) = rest.split_once(", compactions ")?;
        let number = |text: &str| text.parse::<u64>().ok();
        let day = day.strip_prefix("context-day/").unwrap_or(day);
        day.bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
            .then_some(())?;
        Some(format!(
            "{day}: cold {}, large {}, compactions {}",
            number(cold)?,
            number(large)?,
            number(compactions)?
        ))
    });
    serde_json::Value::from(parsed.collect::<Vec<_>>())
}

fn restrict_read(operation: LocalOperation, peer: &LocalPeer, reply: &mut LocalReply) {
    use serde_json::json;
    orbist_trace::skip!("Pure projection of read replies before socket delivery");
    match reply {
        LocalReply::View(view) => restrict_view(view, peer),
        LocalReply::Status(status) => {
            *status = orbist_protocol::local::StatusView {
                now_ms: status.now_ms,
                members: status
                    .members
                    .iter()
                    .map(|member| orbist_protocol::local::MemberHealthView {
                        name: String::new(),
                        role: member.role,
                        health: member.health,
                        last_contact_ms: member.last_contact_ms,
                        last_failure: None,
                        last_failure_ms: None,
                    })
                    .collect(),
            };
        }
        LocalReply::History(page) => {
            *page = orbist_protocol::cloud::HistoryPage {
                device: page.device,
                entries: vec![],
                sessions: vec![],
                next: None,
            };
        }
        LocalReply::Health(health) => {
            *health = orbist_protocol::cloud::HealthView {
                drained: health.drained,
                device: health.device,
                last_contact: health.last_contact,
                stale: health.stale,
                power: String::new(),
                free_memory: health.free_memory,
                agent_slots: health.agent_slots,
                build_slots: health.build_slots,
                recommendation: String::new(),
                policy: orbist_protocol::cloud::PowerChange::default(),
            };
        }
        LocalReply::Output(data) => {
            *data = match operation {
                LocalOperation::ContextUsage => counters(data),
                LocalOperation::HeavyStatus => json!({
                    "busy": data["busy"], "cpu_percent": data["cpu_percent"],
                    "max_cpu_percent": data["max_cpu_percent"],
                    "running": data["running"].as_object().map(|r| json!({"seconds":r.get("seconds")})),
                    "last": data["last"].as_object().map(|r| json!({"succeeded":r.get("succeeded"), "stopped":r.get("stopped")})),
                }),
                LocalOperation::ServiceReport => json!({
                    "service": {"platform":data["service"]["platform"], "authorized":data["service"]["authorized"]},
                    "load": {"cpu_percent":data["load"]["cpu_percent"], "ram_mib":data["load"]["ram_mib"]},
                }),
                LocalOperation::ListKnowledge => json!({"entries":[], "collections":[]}),
                LocalOperation::RecallLessons => json!({"applicable":[], "episodes":[]}),
                _ => serde_json::Value::Null,
            };
        }
        _ => {
            *reply = LocalReply::Refused {
                reason: "Open the Orbist app to inspect these details.".into(),
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn alive(handle: &io::Result<Option<std::os::fd::OwnedFd>>) -> bool {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    orbist_trace::skip!("Check peer lifetime without reading process information");
    match handle {
        Ok(Some(fd)) => matches!(
            poll(
                &mut [PollFd::new(fd, PollFlags::IN)],
                Some(&Timespec::default())
            ),
            Ok(0)
        ),
        Ok(None) => true,
        Err(_) => false,
    }
}

struct CachedPeer {
    instance: (u32, u64),
    at: std::time::Instant,
    peer: LocalPeer,
}

impl CachedPeer {
    fn valid(&self, instance: (u32, u64), access: LocalAccess, now: std::time::Instant) -> bool {
        orbist_trace::skip!("Only consecutive inspection requests can share a process lookup");
        access == LocalAccess::Read
            && self.instance == instance
            && now.duration_since(self.at) < std::time::Duration::from_millis(200)
    }
}

async fn identify(
    stream: &impl LocalStream,
    original: Option<(u32, u64)>,
    bound: bool,
    access: LocalAccess,
    cache: &mut Option<CachedPeer>,
) -> LocalPeer {
    orbist_trace::skip!("Read caller metadata on a blocking worker without tracing it");
    let Some(peer) = original.filter(|(id, _)| bound && stream.pid() == Some(*id)) else {
        *cache = None;
        #[cfg(windows)]
        if bound && original.is_none() {
            return LocalPeer::Unknown(PeerIssue::Session);
        }
        return LocalPeer::Unknown(PeerIssue::Identity);
    };
    let prior = cache.take();
    let (result, checked) = tokio::task::spawn_blocking(move || {
        let now = std::time::Instant::now();
        if let Some(entry) = prior
            && entry.valid(peer, access, now)
            && local_instance(peer.0) == Some(peer)
        {
            return (entry.peer, entry.at);
        }
        (local_peer(peer), now)
    })
    .await
    .unwrap_or_else(|_| {
        (
            LocalPeer::Unknown(PeerIssue::Identity),
            std::time::Instant::now(),
        )
    });
    if access == LocalAccess::Read {
        *cache = Some(CachedPeer {
            instance: peer,
            at: checked,
            peer: result.clone(),
        });
    }
    result
}

async fn watch_views(
    mut stream: impl LocalStream,
    calls: &mpsc::Sender<Call>,
    views: &mut watch::Receiver<LocalView>,
    peer: LocalPeer,
) {
    orbist_trace::skip!("Refresh inspection projection after each confirmed view change");
    let _present = crate::peers::local();
    loop {
        let mut view = views.borrow_and_update().clone();
        if confirm_output(calls, view.fleet.authority, Caller::owner())
            .await
            .is_err()
        {
            return;
        }
        if peer != LocalPeer::Owner {
            restrict_view(&mut view, &peer);
        }
        let sent = write(&mut stream, &LocalReply::View(Box::new(view))).await;
        if sent.is_err() || views.changed().await.is_err() {
            return;
        }
    }
}

async fn serve(
    mut stream: impl LocalStream,
    calls: mpsc::Sender<Call>,
    mut views: Option<watch::Receiver<LocalView>>,
) {
    orbist_trace::skip!("Dispatch traces approved requests and this boundary traces refusals");
    #[cfg(target_os = "linux")]
    let handle = stream.peer_handle();
    let mut cache = None;
    let pid = stream.pid();
    let original = tokio::task::spawn_blocking(move || pid.and_then(local_instance))
        .await
        .ok()
        .flatten();
    loop {
        let mut length = [0; 4];
        let Ok(mut bound) = stream.receive(&mut length, pid).await else {
            return;
        };
        #[cfg(target_os = "linux")]
        {
            bound &= alive(&handle);
        }
        let size = u32::from_be_bytes(length);
        if size == trace::HANDSHAKE_SENTINEL {
            if identify(&stream, original, bound, LocalAccess::OwnerOnly, &mut cache).await
                == LocalPeer::Owner
            {
                trace::serve(stream, calls).await;
            } else {
                orbist_trace::event!("approval.local_refused", "operation": "trace");
            }
            return;
        }
        let Ok(size) = usize::try_from(size) else {
            return;
        };
        if size > LIMIT {
            return;
        }
        let mut body = vec![0; size];
        let Ok(written) = stream.receive(&mut body, pid).await else {
            return;
        };
        bound &= written;
        let Ok(request) = serde_json::from_slice::<LocalRequest>(&body) else {
            return;
        };
        #[cfg(target_os = "linux")]
        {
            bound &= alive(&handle);
        }
        let operation = LocalOperation::from(&request);
        let peer = identify(&stream, original, bound, operation.access(), &mut cache).await;
        if !permits(&peer, &request) {
            let operation: &'static str = (&request).into();
            orbist_trace::event!("approval.local_refused", "operation": operation, "unknown": matches!(peer, LocalPeer::Unknown(_)));
            let reply = LocalReply::Refused {
                reason: refusal(&peer).into(),
            };
            if write(&mut stream, &reply).await.is_err() {
                return;
            }
            continue;
        }
        if request == LocalRequest::Watch
            && let Some(views) = &mut views
        {
            watch_views(stream, &calls, views, peer).await;
            return;
        }
        let (reply, replied) = oneshot::channel();
        let (written, completion) = matches!(
            request,
            LocalRequest::Shutdown | LocalRequest::ShutdownIfIdle { .. }
        )
        .then(oneshot::channel)
        .unzip();
        let mut caller = Caller::owner();
        caller.managed = peer != LocalPeer::Owner;
        let call = (request, reply, caller, completion);
        let Some(mut reply) = dispatch(&calls, call, replied).await else {
            return;
        };
        if peer != LocalPeer::Owner && operation.access() == LocalAccess::Read {
            restrict_read(operation, &peer, &mut reply);
        }
        if write(&mut stream, &reply).await.is_err() {
            return;
        }
        if let Some(written) = written {
            written.send(()).ok();
            return;
        }
    }
}

pub(crate) async fn acknowledge_shutdown(
    reply: oneshot::Sender<LocalReply>,
    completion: Option<oneshot::Receiver<()>>,
) {
    orbist_trace::skip!("dispatch traces the shutdown request and reply");
    if reply.send(LocalReply::Done).is_ok()
        && let Some(written) = completion
    {
        let _result = tokio::time::timeout(std::time::Duration::from_secs(5), written).await;
    }
}

pub(crate) async fn stop(directory: &Path) -> io::Result<()> {
    use std::time::Duration;
    orbist_trace::skip!("Local removal runs before tracing and must not recreate traces");
    let mut sent = false;
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match platform::connect(directory).await {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    ) =>
                {
                    return Ok(());
                }
                Err(e) => return Err(e),
                Ok(mut stream) if !sent => {
                    write(&mut stream, &LocalRequest::Shutdown).await?;
                    sent = true;
                }
                Ok(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    })
    .await?
}

#[tokio::test]
async fn shutdown_waits_for_the_socket_write() -> io::Result<()> {
    orbist_trace::skip!("Local shutdown ordering test");
    let (mut client, server) = tokio::io::duplex(1);
    let (calls, mut received) = mpsc::channel(1);
    tokio::spawn(serve(server, calls, None));
    write(&mut client, &LocalRequest::Shutdown).await?;
    let (_, reply, _, completion) = received
        .recv()
        .await
        .ok_or_else(|| io::Error::other("missing shutdown"))?;
    let shutdown = acknowledge_shutdown(reply, completion);
    tokio::pin!(shutdown);
    let mut length = [0; 4];
    tokio::select! {
        biased;
        () = &mut shutdown => return Err(io::Error::other("shutdown before reply")),
        result = client.read_exact(&mut length) => { result?; }
    }
    let reply: LocalReply = read_body(&mut client, u32::from_be_bytes(length), LIMIT).await?;
    assert_eq!(reply, LocalReply::Done);
    shutdown.await;
    Ok(())
}

#[cfg(test)]
impl LocalStream for tokio::io::DuplexStream {
    fn pid(&self) -> Option<u32> {
        Some(std::process::id())
    }
}

#[test]
fn only_people_change_policy_and_runs_cannot_claim_other_tasks() {
    let managed = LocalPeer::Managed(Some("own".into()));
    let own = LocalRequest::Tools {
        agent: "own".into(),
    };
    assert!(permits(&managed, &own));
    assert!(!permits(&LocalPeer::Unknown(PeerIssue::Identity), &own));
    assert!(!permits(
        &managed,
        &LocalRequest::Tools {
            agent: "other".into()
        }
    ));
    for operation in [
        LocalRequest::RecordEvidence {
            task: "own".into(),
            criterion: None,
            check: None,
            finish: true,
        },
        LocalRequest::InvitePhone,
        LocalRequest::Keyed {
            key: "q".into(),
            request: Box::new(LocalRequest::InvitePhone),
        },
        LocalRequest::Shutdown,
        LocalRequest::RemoveRule { rule: 1 },
    ] {
        assert!(!permits(&managed, &operation));
        assert!(!permits(
            &LocalPeer::Unknown(PeerIssue::Identity),
            &operation
        ));
        assert!(permits(&LocalPeer::Owner, &operation));
    }
}

#[test]
fn only_people_clean_sessions_or_delete_history() {
    let clean = |delete_history| LocalRequest::CleanSession {
        task: "own".into(),
        options: orbist_protocol::SessionCleanupOptions {
            delete_history,
            delete_history_confirmed: delete_history,
            ..Default::default()
        },
        request_id: Some("r".into()),
    };
    for operation in [
        LocalRequest::PreviewCleanSession { task: "own".into() },
        clean(false),
        clean(true),
        LocalRequest::Keyed {
            key: "cleanup".into(),
            request: Box::new(clean(true)),
        },
        LocalRequest::Approve {
            approval: "a".into(),
            lifetime: orbist_protocol::local::ApprovalLifetime::Once,
            allow: true,
        },
    ] {
        for peer in [
            LocalPeer::Managed(Some("own".into())),
            LocalPeer::Managed(None),
            LocalPeer::Unknown(PeerIssue::Identity),
        ] {
            assert!(!permits(&peer, &operation), "{operation:?}");
        }
        assert!(permits(&LocalPeer::Owner, &operation));
    }
}

#[test]
fn inspection_omits_private_payloads() {
    use serde_json::json;
    let secret = "private-example";
    for (operation, value) in [
        (
            LocalOperation::ListKnowledge,
            json!({"entries":[{"text":secret}],"collections":[secret]}),
        ),
        (
            LocalOperation::RecallLessons,
            json!({"applicable":[secret],"episodes":[secret]}),
        ),
        (
            LocalOperation::HeavyStatus,
            json!({"running":{"command":secret},"last":{"output":secret,"hook_failure":secret}}),
        ),
        (
            LocalOperation::ServiceReport,
            json!({"service":{"last_action":secret},"config":{"pre":secret},"last":secret}),
        ),
        (
            LocalOperation::ServiceReport,
            json!({"load":{"cpu_percent":3,"ram_mib":4,"top":secret}}),
        ),
        (
            LocalOperation::ContextUsage,
            json!([
                secret,
                format!("{secret}: cold 1, large 2, compactions 3"),
                "2026-12-22: cold 1, large 2, compactions 3"
            ]),
        ),
    ] {
        let mut reply = LocalReply::Output(value);
        restrict_read(operation, &LocalPeer::Managed(None), &mut reply);
        assert!(!serde_json::to_string(&reply).unwrap().contains(secret));
    }
    let mut usage = LocalReply::Output(json!(["2026-12-22: cold 1, large 2, compactions 3"]));
    restrict_read(
        LocalOperation::ContextUsage,
        &LocalPeer::Managed(None),
        &mut usage,
    );
    assert_eq!(
        usage,
        LocalReply::Output(json!(["2026-12-22: cold 1, large 2, compactions 3"]))
    );
}

#[test]
fn inspection_rebuilds_replies_from_allowed_fields() {
    use orbist_protocol::{
        CrewStatus, Role,
        cloud::{HealthView, HistoryPage, Id, PowerChange},
        local::{MemberHealth, MemberHealthView, StatusView},
    };
    let secret = "private-example";
    let run = |task: &str| RunView {
        steer_target: Some(secret.into()),
        steer_delivered: true,
        task: task.into(),
        status: CrewStatus::Working,
        detail: secret.into(),
        account: secret.into(),
        provider: secret.into(),
        started: 6,
        ended: 0,
        tools: 2,
        tool_limit: 9,
        tools_held: false,
        recovery: None,
        directory: Some(secret.into()),
    };
    let mut view = progress(vec![run("own"), run("sibling")]);
    view.workspace = secret.into();
    let own = LocalPeer::Managed(Some("own".into()));
    let mut reply = LocalReply::View(Box::new(view.clone()));
    restrict_read(LocalOperation::View, &own, &mut reply);
    let LocalReply::View(seen) = &reply else {
        panic!("{reply:?}");
    };
    let tasks: Vec<_> = seen.runs.iter().map(|run| run.task.as_str()).collect();
    assert_eq!(tasks, ["own", ""]);
    assert_eq!(
        (
            seen.runs[0].tools,
            seen.runs[0].tool_limit,
            seen.runs[0].status
        ),
        (2, 9, CrewStatus::Working)
    );
    let mut anonymous = LocalReply::View(Box::new(view));
    restrict_read(
        LocalOperation::View,
        &LocalPeer::Unknown(PeerIssue::Parent),
        &mut anonymous,
    );
    let device = Id::new(7).unwrap();
    for mut reply in [
        reply,
        anonymous,
        LocalReply::Status(StatusView {
            now_ms: 1,
            members: vec![MemberHealthView {
                name: secret.into(),
                role: Role::Worker,
                health: MemberHealth::Connected,
                last_contact_ms: Some(1),
                last_failure: Some(secret.into()),
                last_failure_ms: Some(1),
            }],
        }),
        LocalReply::History(HistoryPage {
            device,
            entries: vec![secret.into()],
            sessions: vec![],
            next: Some(1),
        }),
        LocalReply::Health(HealthView {
            drained: false,
            device,
            last_contact: Some(1),
            stale: false,
            power: secret.into(),
            free_memory: Some(1),
            agent_slots: 2,
            build_slots: 1,
            recommendation: secret.into(),
            policy: PowerChange {
                start_hour: 3,
                ..PowerChange::default()
            },
        }),
    ] {
        restrict_read(LocalOperation::View, &own, &mut reply);
        let text = serde_json::to_string(&reply).unwrap();
        assert!(
            !text.contains(secret) && !text.contains("sibling"),
            "{text}"
        );
        assert!(!text.contains("\"start_hour\":3"), "{text}");
    }
}

#[test]
fn unknown_peers_receive_a_specific_recovery_action() {
    for (issue, detail) in [
        (PeerIssue::Parent, "over SSH"),
        (PeerIssue::Sandbox, "outside the sandbox"),
        (PeerIssue::Session, "Start menu"),
    ] {
        let reason = refusal(&LocalPeer::Unknown(issue));
        assert!(reason.contains(detail) && reason.contains("Orbist app"));
    }
}

#[test]
fn only_fresh_reads_reuse_the_same_process_instance() {
    let at = std::time::Instant::now();
    let cached = CachedPeer {
        instance: (7, 9),
        at,
        peer: LocalPeer::Owner,
    };
    let hit = |instance, access, elapsed| cached.valid(instance, access, at + elapsed);
    let (zero, second) = (std::time::Duration::ZERO, std::time::Duration::from_secs(1));
    assert!(hit((7, 9), LocalAccess::Read, zero));
    assert!(!hit((7, 10), LocalAccess::Read, zero));
    assert!(!hit((6, 9), LocalAccess::Read, zero));
    assert!(!hit((7, 9), LocalAccess::Read, second));
    for access in [
        LocalAccess::OwnerOnly,
        LocalAccess::Granted,
        LocalAccess::OwnRun,
    ] {
        assert!(!hit((7, 9), access, zero));
    }
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn legacy_remove_secret_only_revokes_unused_unprotected_credentials() -> io::Result<()> {
    use orbist_engine::execution::{TaskVault, Vault};
    use secrecy::ExposeSecret;
    let folder = tempfile::tempdir()?;
    let (mut home, mut service) = crate::service::tests::open(folder.path());
    let vault = TaskVault::new(folder.path(), "Settings");
    vault.store("TOKEN", &"legacy-canary".into()).unwrap();
    let (mut client, server) = tokio::io::duplex(1024);
    let (calls, mut received) = mpsc::channel(1);
    tokio::spawn(serve(server, calls, None));
    let legacy = serde_json::json!({"type":"remove_secret","body":{"name":"TOKEN"}});
    for (protected, usage, refusal) in [
        (false, "deploy task", Some("in use")),
        (true, "not in use", Some("protected")),
        (false, "not in use", None),
    ] {
        crate::credentials::metadata(&mut home, "TOKEN".into(), usage.into(), protected).unwrap();
        write(&mut client, &legacy).await?;
        let (request, reply, _, _) = received.recv().await.expect("legacy frame was dropped");
        service.handle(&mut home, request, reply);
        let response: LocalReply = read(&mut client).await?;
        if let Some(status) = refusal {
            assert!(matches!(response, LocalReply::Refused { reason }
                if reason.contains(status) && reason.contains(usage) && reason.contains("updated client")));
            assert!(
                vault
                    .load("TOKEN")
                    .unwrap()
                    .is_some_and(|v| v.expose_secret() == "legacy-canary")
            );
        } else {
            assert_eq!(response, LocalReply::Done);
            assert!(!vault.contains("TOKEN").unwrap());
        }
        assert_eq!(
            orbist_engine::desktop::secrets(&home).unwrap().is_empty(),
            refusal.is_none()
        );
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn adding_a_reference_updates_use_note_and_blocks_legacy_removal() -> io::Result<()> {
    use orbist_engine::execution::{TaskVault, Vault};
    use secrecy::ExposeSecret;
    let folder = tempfile::tempdir()?;
    let (mut home, mut service) = crate::service::tests::open(folder.path());
    let (mut client, server) = tokio::io::duplex(2048);
    let (calls, mut received) = mpsc::channel(1);
    tokio::spawn(serve(server, calls, None));
    let store = LocalRequest::StoreCredential {
        name: "TOKEN".into(),
        value: orbist_protocol::Credential("ref-canary".into()),
    };
    write(&mut client, &store).await?;
    let (request, reply, _, _) = received.recv().await.unwrap();
    service.handle(&mut home, request, reply);
    assert_eq!(read::<LocalReply>(&mut client).await?, LocalReply::Done);
    let before = orbist_engine::desktop::secrets(&home).unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].use_note, "not in use");
    assert_eq!(
        before[0].usage,
        Some(orbist_engine::desktop::SecretUse::Unused)
    );
    assert!(!before[0].protected);
    let save_ref = LocalRequest::SaveSecret {
        name: "TOKEN".into(),
        use_note: "deploy task".into(),
    };
    write(&mut client, &save_ref).await?;
    let (request, reply, _, _) = received.recv().await.unwrap();
    service.handle(&mut home, request, reply);
    assert_eq!(read::<LocalReply>(&mut client).await?, LocalReply::Done);
    let after = orbist_engine::desktop::secrets(&home).unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].use_note, "deploy task");
    assert_eq!(after[0].usage, None);
    assert!(after[0].protected);
    let legacy = serde_json::json!({"type":"remove_secret","body":{"name":"TOKEN"}});
    write(&mut client, &legacy).await?;
    let (request, reply, _, _) = received.recv().await.unwrap();
    service.handle(&mut home, request, reply);
    let response: LocalReply = read(&mut client).await?;
    assert!(matches!(response, LocalReply::Refused { reason }
        if reason.contains("protected") && reason.contains("deploy task") && reason.contains("updated client")));
    let vault = TaskVault::new(folder.path(), "Settings");
    assert!(
        vault
            .load("TOKEN")
            .unwrap()
            .is_some_and(|v| v.expose_secret() == "ref-canary")
    );
    let pi = LocalRequest::PiKey {
        provider: "OpenRouter".into(),
        key: orbist_protocol::Credential("pi-canary".into()),
    };
    write(&mut client, &pi).await?;
    let (request, reply, _, _) = received.recv().await.unwrap();
    service.handle(&mut home, request, reply);
    assert_eq!(read::<LocalReply>(&mut client).await?, LocalReply::Done);
    let pi_name = orbist_engine::execution::pi_reference("OpenRouter");
    let pi_entry = orbist_engine::desktop::secrets(&home)
        .unwrap()
        .into_iter()
        .find(|entry| entry.name == pi_name)
        .expect("PiKey secret metadata missing");
    assert_eq!(pi_entry.use_note, "OpenRouter");
    assert!(pi_entry.protected);
    let legacy_pi = serde_json::json!({"type":"remove_secret","body":{"name": pi_name}});
    write(&mut client, &legacy_pi).await?;
    let (request, reply, _, _) = received.recv().await.unwrap();
    service.handle(&mut home, request, reply);
    let response: LocalReply = read(&mut client).await?;
    assert!(matches!(response, LocalReply::Refused { reason }
        if reason.contains("protected") && reason.contains("OpenRouter") && reason.contains("updated client")));
    assert!(
        vault
            .load(&pi_name)
            .unwrap()
            .is_some_and(|v| v.expose_secret() == "pi-canary")
    );
    Ok(())
}
