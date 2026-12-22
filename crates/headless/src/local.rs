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

async fn serve(
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
    calls: mpsc::Sender<Call>,
    mut views: Option<watch::Receiver<LocalView>>,
) {
    orbist_trace::skip!("dispatch owns request tracing and watch traffic is read-only");
    let Ok(first_length) = stream.read_u32().await else {
        return;
    };
    if first_length == trace::HANDSHAKE_SENTINEL {
        trace::serve(stream, calls).await;
        return;
    }
    let Ok(mut request) = read_body::<LocalRequest>(&mut stream, first_length, LIMIT).await else {
        return;
    };
    loop {
        if request == LocalRequest::Watch
            && let Some(views) = &mut views
        {
            let _present = crate::peers::local();
            loop {
                let view = views.borrow_and_update().clone();
                if confirm_output(&calls, view.fleet.authority, Caller::owner())
                    .await
                    .is_err()
                {
                    return;
                }
                let sent = write(&mut stream, &LocalReply::View(Box::new(view))).await;
                if sent.is_err() || views.changed().await.is_err() {
                    return;
                }
            }
        }
        let (reply, replied) = oneshot::channel();
        let (written, completion) = matches!(
            request,
            LocalRequest::Shutdown | LocalRequest::ShutdownIfIdle { .. }
        )
        .then(oneshot::channel)
        .unzip();
        let call = (request, reply, Caller::owner(), completion);
        let Some(reply) = dispatch(&calls, call, replied).await else {
            return;
        };
        if write(&mut stream, &reply).await.is_err() {
            return;
        }
        if let Some(written) = written {
            written.send(()).ok();
            return;
        }
        let Ok(next) = read::<LocalRequest>(&mut stream).await else {
            return;
        };
        request = next;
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
