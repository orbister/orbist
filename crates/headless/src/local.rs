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
use orbist_protocol::local::{LocalAccess, LocalOperation};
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

fn refusal(peer: &LocalPeer) -> &'static str {
    orbist_trace::skip!("Pure recovery guidance without process details");
    match peer {
        LocalPeer::Unknown(PeerIssue::Parent) => {
            "Orbist cannot read a parent process. Open the Orbist app from your desktop and retry in person."
        }
        LocalPeer::Unknown(PeerIssue::Sandbox) => {
            "A sandbox may hide the caller. Retry in person in the installed Orbist app outside the sandbox."
        }
        LocalPeer::Unknown(PeerIssue::Session) => {
            "Orbist cannot confirm this Windows session. For elevated or SSH sessions, retry in person in the Orbist app on your regular desktop."
        }
        LocalPeer::Unknown(PeerIssue::Identity) => {
            "Orbist cannot confirm the caller. Reconnect or retry in person in the Orbist app."
        }
        _ => "A person must do this in the Orbist app.",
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

fn restrict_view(view: &mut LocalView) {
    orbist_trace::skip!("Pure projection of local run progress for inspection");
    let mut runs = std::mem::take(&mut view.runs);
    for run in &mut runs {
        run.steer_target = None;
        run.account.clear();
        run.provider.clear();
        run.detail.clear();
        run.directory = None;
    }
    *view = LocalView {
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
    };
}

fn restrict_read(operation: LocalOperation, reply: &mut LocalReply) {
    use serde_json::json;
    orbist_trace::skip!("Pure projection of read replies before socket delivery");
    match reply {
        LocalReply::View(view) => restrict_view(view),
        LocalReply::Status(status) => {
            for member in &mut status.members {
                member.name.clear();
                member.last_failure = None;
            }
        }
        LocalReply::History(page) => {
            page.entries.clear();
            page.sessions.clear();
        }
        LocalReply::Health(_) => {}
        LocalReply::Output(data) => {
            *data = match operation {
                LocalOperation::ContextUsage => return,
                LocalOperation::HeavyStatus => json!({
                    "busy": data["busy"], "cpu_percent": data["cpu_percent"],
                    "max_cpu_percent": data["max_cpu_percent"],
                    "running": data["running"].as_object().map(|r| json!({"seconds":r.get("seconds")})),
                    "last": data["last"].as_object().map(|r| json!({"succeeded":r.get("succeeded"), "stopped":r.get("stopped")})),
                }),
                LocalOperation::ServiceReport => json!({
                    "service": {"platform":data["service"]["platform"], "authorized":data["service"]["authorized"]},
                    "load":data["load"],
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
            restrict_view(&mut view);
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
        caller.managed = operation == LocalOperation::RecordEvidence && peer != LocalPeer::Owner;
        let call = (request, reply, caller, completion);
        let Some(mut reply) = dispatch(&calls, call, replied).await else {
            return;
        };
        if peer != LocalPeer::Owner && operation.access() == LocalAccess::Read {
            restrict_read(operation, &mut reply);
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
    ] {
        let mut reply = LocalReply::Output(value);
        restrict_read(operation, &mut reply);
        assert!(!serde_json::to_string(&reply).unwrap().contains(secret));
    }
}

#[test]
fn unknown_peers_receive_a_specific_recovery_action() {
    for (issue, detail) in [
        (PeerIssue::Parent, "parent"),
        (PeerIssue::Sandbox, "sandbox"),
        (PeerIssue::Session, "SSH"),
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
    use std::time::Duration;
    assert!(hit((7, 9), LocalAccess::Read, Duration::ZERO));
    assert!(!hit((7, 10), LocalAccess::Read, Duration::ZERO));
    assert!(!hit((6, 9), LocalAccess::Read, Duration::ZERO));
    assert!(!hit((7, 9), LocalAccess::Read, Duration::from_secs(1)));
    for access in [
        LocalAccess::OwnerOnly,
        LocalAccess::Granted,
        LocalAccess::OwnRun,
    ] {
        assert!(!hit((7, 9), access, Duration::ZERO));
    }
}
