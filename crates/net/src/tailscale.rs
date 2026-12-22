use std::{future::Future, io, net::SocketAddr};

use orbist_protocol::PeerIdentity;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf},
    net::{TcpListener, TcpStream},
};

use crate::{Connection, LocalApi, MAX_FRAME_BYTES, NetError, Transport};

pub trait TailnetNode: Send + Sync {
    type Stream: AsyncRead + AsyncWrite + Unpin + Send;

    fn local_identity(&self) -> &PeerIdentity;

    fn local_address(&self) -> SocketAddr;

    fn dial(
        &self,
        address: SocketAddr,
    ) -> impl Future<Output = Result<Self::Stream, NetError>> + Send;

    fn accept(&self) -> impl Future<Output = Result<(Self::Stream, SocketAddr), NetError>> + Send;

    fn whois(
        &self,
        address: SocketAddr,
    ) -> impl Future<Output = Result<PeerIdentity, NetError>> + Send;
}

pub struct SystemNode {
    api: LocalApi,
    listener: TcpListener,
    identity: PeerIdentity,
    address: SocketAddr,
}

impl SystemNode {
    pub async fn bind(api: LocalApi, port: u16) -> Result<Self, NetError> {
        orbist_trace::skip!("The caller records node.bind_failed with the address and error kind");
        let status = api.status().await?;
        let address = SocketAddr::new(status.address, port);
        let listener = TcpListener::bind(address)
            .await
            .map_err(|source| NetError::Bind { address, source })?;
        let address = listener.local_addr()?;
        Ok(Self {
            api,
            listener,
            identity: status.identity,
            address,
        })
    }
}

impl TailnetNode for SystemNode {
    type Stream = TcpStream;

    fn local_identity(&self) -> &PeerIdentity {
        &self.identity
    }

    fn local_address(&self) -> SocketAddr {
        self.address
    }

    async fn dial(&self, address: SocketAddr) -> Result<TcpStream, NetError> {
        TcpStream::connect(address)
            .await
            .map_err(|_| NetError::Unreachable(address))
    }

    async fn accept(&self) -> Result<(TcpStream, SocketAddr), NetError> {
        Ok(self.listener.accept().await?)
    }

    async fn whois(&self, address: SocketAddr) -> Result<PeerIdentity, NetError> {
        Ok(self.api.whois(address).await?)
    }
}

pub struct TailscaleTransport<N> {
    node: N,
}

impl<N: TailnetNode> TailscaleTransport<N> {
    #[must_use]
    pub fn new(node: N) -> Self {
        Self { node }
    }

    pub fn node(&self) -> &N {
        &self.node
    }
}

impl<N: TailnetNode> Transport for TailscaleTransport<N> {
    type Connection = FramedConnection<N::Stream>;

    fn local_identity(&self) -> &PeerIdentity {
        self.node.local_identity()
    }

    fn local_address(&self) -> SocketAddr {
        self.node.local_address()
    }

    async fn dial_unverified(&self, address: SocketAddr) -> Result<Self::Connection, NetError> {
        let stream = self.node.dial(address).await?;
        let peer = self.node.whois(address).await?;
        Ok(FramedConnection { peer, stream })
    }

    async fn accept(&self) -> Result<Self::Connection, NetError> {
        let (stream, address) = self.node.accept().await?;
        let peer = self.node.whois(address).await?;
        Ok(FramedConnection { peer, stream })
    }
}

pub struct FramedConnection<S> {
    peer: PeerIdentity,
    stream: S,
}

impl<S> FramedConnection<S> {
    pub(crate) fn new(peer: PeerIdentity, stream: S) -> Self {
        Self { peer, stream }
    }

    pub fn into_split(
        self,
    ) -> (
        FramedConnection<ReadHalf<S>>,
        FramedConnection<WriteHalf<S>>,
    )
    where
        S: AsyncRead + AsyncWrite,
    {
        orbist_trace::skip!(
            "FramedConnection < S >::into_split is a deterministic or low-level step of the framed tailscale connection and its owning caller records the resulting state change"
        );
        let (reader, writer) = tokio::io::split(self.stream);
        (
            FramedConnection::new(self.peer.clone(), reader),
            FramedConnection::new(self.peer, writer),
        )
    }
}

impl<S: AsyncWrite + Unpin> FramedConnection<S> {
    pub async fn send_frame_bounded(
        &mut self,
        frame: &[u8],
        max_bytes: usize,
    ) -> Result<(), NetError> {
        orbist_trace::skip!(
            "FramedConnection < S >::send_frame_bounded is a deterministic or low-level step of the framed tailscale connection and its owning caller records the resulting state change"
        );
        let length = u32::try_from(frame.len())
            .ok()
            .filter(|_| frame.len() <= max_bytes)
            .ok_or(NetError::FrameTooLarge(frame.len()))?;
        self.stream.write_u32(length).await?;
        self.stream.write_all(frame).await?;
        Ok(self.stream.flush().await?)
    }

    pub async fn send_frame(&mut self, frame: &[u8]) -> Result<(), NetError> {
        orbist_trace::skip!(
            "FramedConnection < S >::send_frame is a deterministic or low-level step of the framed tailscale connection and its owning caller records the resulting state change"
        );
        self.send_frame_bounded(frame, MAX_FRAME_BYTES).await
    }
}

impl<S: AsyncRead + Unpin> FramedConnection<S> {
    pub async fn receive_frame_bounded(&mut self, max_bytes: usize) -> Result<Vec<u8>, NetError> {
        orbist_trace::skip!(
            "FramedConnection < S >::receive_frame_bounded is a deterministic or low-level step of the framed tailscale connection and its owning caller records the resulting state change"
        );
        let length = self.stream.read_u32().await.map_err(closed)?;
        let length = usize::try_from(length).unwrap_or(usize::MAX);
        if length > max_bytes {
            return Err(NetError::FrameTooLarge(length));
        }
        let mut frame = vec![0; length];
        self.stream.read_exact(&mut frame).await.map_err(closed)?;
        Ok(frame)
    }

    pub async fn receive_frame(&mut self) -> Result<Vec<u8>, NetError> {
        orbist_trace::skip!(
            "FramedConnection < S >::receive_frame is a deterministic or low-level step of the framed tailscale connection and its owning caller records the resulting state change"
        );
        self.receive_frame_bounded(MAX_FRAME_BYTES).await
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin + Send> Connection for FramedConnection<S> {
    fn peer(&self) -> &PeerIdentity {
        &self.peer
    }

    async fn send(&mut self, frame: Vec<u8>) -> Result<(), NetError> {
        orbist_trace::skip!(
            "<FramedConnection < S > as Connection>::send is a deterministic or low-level step of the framed tailscale connection and its owning caller records the resulting state change"
        );
        self.send_frame(&frame).await
    }

    async fn receive(&mut self) -> Result<Vec<u8>, NetError> {
        orbist_trace::skip!(
            "<FramedConnection < S > as Connection>::receive is a deterministic or low-level step of the framed tailscale connection and its owning caller records the resulting state change"
        );
        self.receive_frame().await
    }
}

fn closed(error: io::Error) -> NetError {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        NetError::Closed
    } else {
        NetError::Io(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer() -> PeerIdentity {
        PeerIdentity {
            node_key: orbist_protocol::NodeKey("A".repeat(43)),
            tailnet_id: orbist_protocol::TailnetId("local".to_owned()),
            device_name: "peer".to_owned(),
        }
    }

    #[tokio::test]
    async fn bounded_frame_rejects_large_and_partial_frames() {
        let (mut client, server) = tokio::io::duplex(256);
        let mut reader = FramedConnection::new(peer(), server);
        client.write_u32(16 * 1024 + 1).await.ok();
        let err = reader.receive_frame_bounded(16 * 1024).await;
        assert!(matches!(err, Err(NetError::FrameTooLarge(n)) if n == 16 * 1024 + 1));

        let (mut client, server) = tokio::io::duplex(256);
        let mut reader = FramedConnection::new(peer(), server);
        client.write_u32(32).await.ok();
        client.write_all(&[1, 2, 3, 4, 5]).await.ok();
        client.shutdown().await.ok();
        drop(client);
        let err = reader.receive_frame_bounded(16 * 1024).await;
        assert!(matches!(err, Err(NetError::Closed)));
    }
}
