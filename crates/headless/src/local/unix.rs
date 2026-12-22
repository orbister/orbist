use std::{
    fs, io,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

use tokio::net::{UnixListener, UnixStream};

fn socket(directory: &Path) -> io::Result<PathBuf> {
    orbist_trace::skip!("Pure path resolution; callers record connection outcomes");
    super::socket::local_socket(directory)
}

pub(super) async fn connect(directory: &Path) -> io::Result<UnixStream> {
    orbist_trace::skip!("Callers record connection outcomes without exposing the socket path");
    let stream = UnixStream::connect(socket(directory)?).await?;
    if stream.peer_cred()?.uid() != UnixStream::pair()?.0.peer_cred()?.uid() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(stream)
}

impl super::LocalStream for UnixStream {
    fn pid(&self) -> Option<u32> {
        orbist_trace::skip!("Kernel peer credentials stay private to the approval check");
        #[cfg(target_os = "macos")]
        let pid =
            nix::sys::socket::getsockopt(self, nix::sys::socket::sockopt::LocalPeerPid).ok()?;
        #[cfg(not(target_os = "macos"))]
        let pid = self.peer_cred().ok()?.pid()?;
        u32::try_from(pid).ok()
    }

    #[cfg(target_os = "linux")]
    fn peer_handle(&self) -> io::Result<Option<std::os::fd::OwnedFd>> {
        use nix::sys::socket::{getsockopt, sockopt::PeerPidfd};
        orbist_trace::skip!("Pin the connecting process when supported by the running kernel");
        match getsockopt(self, PeerPidfd) {
            Ok(handle) => Ok(Some(handle)),
            Err(error) if unsupported(error) => {
                orbist_trace::event!("approval.protection_unavailable", "layer": "pidfd");
                Ok(None)
            }
            Err(error) => Err(error.into()),
        }
    }

    #[cfg(target_os = "linux")]
    async fn receive(&mut self, mut buf: &mut [u8], expected: Option<u32>) -> io::Result<bool> {
        use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
        use std::mem::MaybeUninit;
        orbist_trace::skip!("Credentials authenticate the frame without recording the sender");
        if !rustix::net::sockopt::socket_passcred(&*self).unwrap_or(false) {
            tokio::io::AsyncReadExt::read_exact(self, buf).await?;
            return Ok(expected.is_some() && self.pid() == expected);
        }
        let mut bound = true;
        while !buf.is_empty() {
            let (count, sender) = self
                .async_io(tokio::io::Interest::READABLE, || {
                    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmCredentials(1))];
                    let mut control = RecvAncillaryBuffer::new(&mut space);
                    let mut data = [io::IoSliceMut::new(buf)];
                    let message =
                        recvmsg(&*self, &mut data, &mut control, RecvFlags::CMSG_CLOEXEC)?;
                    let sender = control.drain().find_map(|item| match item {
                        RecvAncillaryMessage::ScmCredentials(cred) => {
                            u32::try_from(cred.pid.as_raw_pid()).ok()
                        }
                        _ => None,
                    });
                    Ok((message.bytes, sender))
                })
                .await?;
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            bound &= sender.is_some() && sender == expected;
            buf = &mut buf[count..];
        }
        Ok(bound)
    }
}

#[cfg(target_os = "linux")]
fn unsupported(error: nix::errno::Errno) -> bool {
    use nix::errno::Errno;
    orbist_trace::skip!("Pure classification of kernel errors that mean the option is absent");
    matches!(
        error,
        Errno::ENOPROTOOPT | Errno::EOPNOTSUPP | Errno::ENOSYS | Errno::EINVAL | Errno::EPERM
    )
}

pub(super) struct Listener {
    listener: UnixListener,
    owner: u32,
}

impl Listener {
    pub(super) fn bind(directory: &Path) -> io::Result<Self> {
        orbist_trace::skip!(
            "The service records its start; the socket path stays out of the trace"
        );
        let path = socket(directory)?;
        match fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let listener = UnixListener::bind(&path)?;
        #[cfg(target_os = "linux")]
        if rustix::net::sockopt::set_socket_passcred(&listener, true).is_err() {
            orbist_trace::event!("approval.protection_unavailable", "layer": "sender");
        }
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        let owner = fs::metadata(&path)?.uid();
        Ok(Self { listener, owner })
    }

    pub(super) async fn accept(&self) -> io::Result<UnixStream> {
        loop {
            let (stream, _) = self.listener.accept().await?;
            if stream
                .peer_cred()
                .is_ok_and(|peer| peer.uid() == self.owner)
            {
                return Ok(stream);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn every_unsupported_peer_handle_error_falls_back() {
        for error in [
            nix::errno::Errno::ENOPROTOOPT,
            nix::errno::Errno::EOPNOTSUPP,
            nix::errno::Errno::ENOSYS,
            nix::errno::Errno::EINVAL,
            nix::errno::Errno::EPERM,
        ] {
            assert!(super::unsupported(error), "{error}");
        }
        for error in [
            nix::errno::Errno::EBADF,
            nix::errno::Errno::ENOTCONN,
            nix::errno::Errno::ENOMEM,
        ] {
            assert!(!super::unsupported(error), "{error}");
        }
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn connection_identity_remains_available_without_sender_credentials() -> io::Result<()> {
        use super::super::LocalStream;
        use tokio::io::AsyncWriteExt;
        let (mut server, mut client) = UnixStream::pair()?;
        rustix::net::sockopt::set_socket_passcred(&server, false)?;
        client.write_all(b"ab").await?;
        assert!(server.receive(&mut [0], Some(std::process::id())).await?);
        assert!(!server.receive(&mut [0], Some(0)).await?);
        Ok(())
    }

    #[tokio::test]
    async fn a_long_data_directory_binds_and_connects() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("a".repeat(60)).join("b".repeat(60));
        let socket = socket(&directory).unwrap();
        assert_ne!(socket, directory.join("local.sock"));
        let listener = Listener::bind(&directory).unwrap();
        let owner = listener.owner;
        let accepted = tokio::spawn(async move { listener.accept().await.map(drop) });
        let stream = connect(&directory).await.unwrap();
        let seen = stream.peer_cred().map(|peer| peer.uid());
        tokio::time::timeout(std::time::Duration::from_secs(10), accepted)
            .await
            .unwrap_or_else(|_| {
                panic!("accept never returned; socket owner {owner}, client sees {seen:?}")
            })
            .unwrap()
            .unwrap();
        fs::remove_file(socket).unwrap();
    }
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn socket_lifetime_pins_the_live_client() -> io::Result<()> {
        use super::super::LocalStream;
        use nix::sys::socket::{getsockopt, sockopt::PeerPidfd};
        let (stream, _peer) = UnixStream::pair()?;
        let handle = stream.peer_handle();
        if getsockopt(&stream, PeerPidfd).is_ok() {
            assert!(matches!(handle, Ok(Some(_))));
        }
        assert!(super::super::alive(&handle));
        assert!(!super::super::alive(&Err(
            io::ErrorKind::PermissionDenied.into()
        )));
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn local_owner_must_still_be_alive_after_writing() -> io::Result<()> {
        use super::super::{serve, write};
        if let Some(dir) = std::env::var_os("EXITING_CLIENT") {
            let mut stream = connect(Path::new(&dir)).await?;
            return write(&mut stream, &orbist_protocol::LocalRequest::Shutdown).await;
        }
        let dir = tempfile::tempdir()?;
        let listener = Listener::bind(dir.path())?;
        let status = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "local::unix::tests::local_owner_must_still_be_alive_after_writing",
            ])
            .env("EXITING_CLIENT", dir.path())
            .status()?;
        assert!(status.success());
        let stream =
            tokio::time::timeout(std::time::Duration::from_secs(10), listener.accept()).await??;
        if let Ok(Some(handle)) = super::super::LocalStream::peer_handle(&stream) {
            assert!(!super::super::alive(&Ok(Some(handle))));
        }
        let (send, mut calls) = tokio::sync::mpsc::channel(1);
        let serving = tokio::spawn(serve(stream, send, None));
        assert!(calls.recv().await.is_none());
        serving.await?;
        Ok(())
    }
}
