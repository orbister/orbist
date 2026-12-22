use std::{future::Future, io, net::SocketAddr};

use orbist_protocol::PeerIdentity;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf},
    net::{TcpListener, TcpStream},
};

use crate::{Connection, LocalApi, MAX_FRAME_BYTES, NetError, Transport, frame_length};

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
        let length = frame_length(frame.len())?;
        if frame.len() > max_bytes {
            return Err(NetError::FrameTooLarge(frame.len()));
        }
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

fn body_length(header: [u8; 4]) -> Result<usize, NetError> {
    orbist_trace::skip!(
        "Decodes a network-order frame header and refuses it above the frame limit"
    );
    let length = usize::try_from(u32::from_be_bytes(header)).unwrap_or(usize::MAX);
    frame_length(length)?;
    Ok(length)
}

impl<S: AsyncRead + Unpin> FramedConnection<S> {
    pub async fn receive_frame_bounded(&mut self, max_bytes: usize) -> Result<Vec<u8>, NetError> {
        orbist_trace::skip!(
            "FramedConnection < S >::receive_frame_bounded is a deterministic or low-level step of the framed tailscale connection and its owning caller records the resulting state change"
        );
        let length = self.receive_length().await?;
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

    async fn receive_length(&mut self) -> Result<usize, NetError> {
        orbist_trace::skip!("Rejects an invalid network-order header before allocating the body");
        let mut header = [0; 4];
        self.stream.read_exact(&mut header).await.map_err(closed)?;
        body_length(header)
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
    use orbist_protocol::{NodeKey, TailnetId};

    fn peer() -> PeerIdentity {
        PeerIdentity {
            node_key: NodeKey("n".into()),
            tailnet_id: TailnetId("t".into()),
            device_name: "d".into(),
        }
    }

    async fn receive(wire: &[u8]) -> (Result<Vec<u8>, NetError>, &[u8]) {
        let mut rx = FramedConnection::new(peer(), wire);
        let frame = rx.receive_frame().await;
        (frame, rx.stream)
    }

    #[tokio::test]
    async fn exact_and_empty_bodies_leave_the_next_frame_untouched() {
        for (first, next) in [(0, 0), (7, 9), (u8::MAX, 1)] {
            let wire = [0, 0, 0, 1, first, next];
            let (frame, rest) = receive(&wire).await;
            assert_eq!(frame.ok(), Some(vec![first]));
            assert_eq!(rest, [next]);
        }
        let wire = [0, 0, 0, 0, 5];
        let (frame, rest) = receive(&wire).await;
        assert_eq!(frame.ok(), Some(Vec::new()));
        assert_eq!(rest, [5]);
    }

    #[tokio::test]
    async fn truncated_header_or_body_is_closed() {
        for wire in [&[][..], &[0, 0], &[0, 0, 0, 2, 1], &[0, 0, 0, 3]] {
            let (frame, _) = receive(wire).await;
            assert!(matches!(frame, Err(NetError::Closed)));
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

    #[tokio::test]
    async fn oversized_header_is_refused_before_reading_the_body() {
        let limit = u32::try_from(crate::MAX_FRAME_BYTES).unwrap_or(u32::MAX);
        let mut wire = (limit + 1).to_be_bytes().to_vec();
        wire.extend([1, 2]);
        let (frame, rest) = receive(&wire).await;
        assert!(
            matches!(frame, Err(NetError::FrameTooLarge(n)) if n == crate::MAX_FRAME_BYTES + 1)
        );
        assert_eq!(rest, [1, 2]);
        let mut wire = limit.to_be_bytes().to_vec();
        wire.resize(4 + crate::MAX_FRAME_BYTES, 3);
        let (frame, rest) = receive(&wire).await;
        assert_eq!(
            frame.map(|body| body.len()).ok(),
            Some(crate::MAX_FRAME_BYTES)
        );
        assert_eq!(rest, &[] as &[u8]);
    }

    #[tokio::test]
    async fn split_reads_reassemble_header_and_body() {
        let (mut tx, rx) = tokio::io::duplex(2);
        let writer = tokio::spawn(async move {
            for chunk in [&[0][..], &[0, 0], &[3, 1], &[2], &[3, 0], &[0, 0, 1, 4]] {
                tx.write_all(chunk).await?;
                tokio::task::yield_now().await;
            }
            Ok::<_, io::Error>(())
        });
        let mut rx = FramedConnection::new(peer(), rx);
        assert_eq!(rx.receive_frame().await.ok(), Some(vec![1, 2, 3]));
        assert_eq!(rx.receive_frame().await.ok(), Some(vec![4]));
        assert!(matches!(writer.await, Ok(Ok(()))));
        assert!(matches!(rx.receive_frame().await, Err(NetError::Closed)));
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    fn peer() -> PeerIdentity {
        crate::embedded_identity("a", "b", Some("c")).unwrap()
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn framed_connection_send_frame__network_order_and_payload() {
        let data: [u8; 2] = kani::any();
        let mut tx = FramedConnection::new(peer(), Vec::<u8>::new());
        let result = kani::block_on(tx.send_frame(&data));
        assert!(result.is_ok());
        assert_eq!(tx.stream.len(), 6);
        assert_eq!(tx.stream[..4], [0, 0, 0, 2]);
        assert_eq!(tx.stream[4..], data);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn framed_connection_receive_length__reject_oversize_without_reading_body() {
        let bytes: u32 = kani::any();
        let [a, b, c, d] = bytes.to_be_bytes();
        let wire = [a, b, c, d, kani::any::<u8>()];
        let mut rx = FramedConnection::new(peer(), wire.as_slice());
        let result = kani::block_on(rx.receive_length());
        match result {
            Ok(n) => {
                assert_eq!(n, bytes as usize);
                assert!(bytes <= 1_048_576);
            }
            Err(NetError::FrameTooLarge(n)) => {
                assert_eq!(n, bytes as usize);
                assert!(bytes > 1_048_576);
            }
            _ => unreachable!(),
        }
        assert_eq!(rx.stream, &wire[4..]);
        kani::cover!(bytes == u32::MAX);
        kani::cover!(bytes == 1_048_576);
    }

    #[kani::proof]
    fn body_length__network_order_within_the_frame_limit() {
        let header: [u8; 4] = kani::any();
        let wire = u32::from(header[0]) << 24
            | u32::from(header[1]) << 16
            | u32::from(header[2]) << 8
            | u32::from(header[3]);
        match super::body_length(header) {
            Ok(length) => {
                assert_eq!(length, wire as usize);
                assert!(wire <= 1_048_576);
            }
            Err(NetError::FrameTooLarge(length)) => {
                assert_eq!(length, wire as usize);
                assert!(wire > 1_048_576);
            }
            _ => unreachable!(),
        }
        kani::cover!(wire == 0);
        kani::cover!(wire == 1_048_576);
        kani::cover!(wire == 1_048_577);
        kani::cover!(wire == u32::MAX);
    }

    #[kani::proof]
    fn closed__only_unexpected_eof_is_closed() {
        let eof = kani::any();
        let kind = if eof {
            io::ErrorKind::UnexpectedEof
        } else {
            io::ErrorKind::TimedOut
        };
        let cause = super::closed(kind.into());
        assert_eq!(matches!(cause, NetError::Closed), eof);
        if !eof {
            assert!(matches!(&cause, NetError::Io(err) if err.kind() == kind));
        }
    }
}
