mod address;
mod embedded;
mod keyed;
mod local_api;
mod memory;
mod race;
mod relay;
mod tailscale;
mod tunnel;

use std::{future::Future, io, net::SocketAddr};

pub use address::{AddressBook, PathKind};
pub use embedded::{EmbeddedConfig, EmbeddedNode};
pub use keyed::{DeviceKey, Direct, KeyedTransport, Roster, Route, Stream};
pub use local_api::{LocalApi, LocalApiError, LocalStatus, system_socket};
pub use memory::{MemoryConnection, MemoryNetwork, MemoryTransport};
use orbist_protocol::{NodeKey, PeerIdentity, TailnetId};
pub use race::{
    ActiveRoute, DialGate, DialSlot, LiveConnection, RaceConfig, RouteRacer, RouteTarget,
};
pub use relay::{RelayEndpoint, RelayListener, RelayRoute, RelayServer, RelayTap};
pub use tailscale::{FramedConnection, SystemNode, TailnetNode, TailscaleTransport};
pub use tunnel::SshTunnel;

pub const MAX_FRAME_BYTES: usize = 1 << 20;

#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("{0} is unreachable")]
    Unreachable(SocketAddr),
    #[error("expected node {expected:?}, found {found:?}")]
    IdentityMismatch {
        expected: Box<PeerIdentity>,
        found: Box<PeerIdentity>,
    },
    #[error("expected tailnet {expected:?}, found {found:?}")]
    ForeignTailnet {
        expected: TailnetId,
        found: TailnetId,
    },
    #[error("connection closed")]
    Closed,
    #[error("SSH tunnel failed: {0}")]
    Ssh(String),
    #[error("device key is unusable: {0}")]
    DeviceKey(String),
    #[error("peer did not answer in time")]
    TimedOut,
    #[error("frame of {0} bytes exceeds the limit")]
    FrameTooLarge(usize),
    #[error("cannot listen on {address}: {source}")]
    Bind {
        address: SocketAddr,
        source: io::Error,
    },
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    LocalApi(#[from] LocalApiError),
    #[error("authorize this device at {0}")]
    Unauthorized(String),
    #[error("{0} is not a known node in this tailnet")]
    UnknownPeer(SocketAddr),
    #[error(
        "{}at {address} presented a key that is not pinned{}; pin it with --pin NAME=FINGERPRINT (the device prints it with `orbist --headless remote-key --state DIR`)",
        name.as_deref().map_or_default(|name| format!("{name} ")),
        key.as_deref().map_or_default(|key| format!(" (starts {key})"))
    )]
    Unpinned {
        address: SocketAddr,
        key: Option<String>,
        name: Option<String>,
    },
    #[error("built-in Tailscale failed: {0}")]
    Embedded(String),
    #[error("the {0:?} path is not allowed")]
    PathNotAllowed(PathKind),
    #[error("relay failed: {0}")]
    Relay(String),
    #[error("relay is disabled and no direct path is reachable")]
    RelayDisabled,
    #[error(transparent)]
    Entropy(#[from] orbist_protocol::ProtocolError),
}

fn frame_length(bytes: usize) -> Result<u32, NetError> {
    orbist_trace::skip!("Validates an untrusted length before reading or sending a frame");
    u32::try_from(bytes)
        .ok()
        .filter(|_| bytes <= MAX_FRAME_BYTES)
        .ok_or(NetError::FrameTooLarge(bytes))
}

#[must_use]
pub fn embedded_identity(
    stable_id: &str,
    hostname: &str,
    tailnet: Option<&str>,
) -> Option<PeerIdentity> {
    let tailnet = tailnet.filter(|tailnet| !tailnet.is_empty())?;
    Some(PeerIdentity {
        node_key: NodeKey(stable_id.to_owned()),
        tailnet_id: TailnetId(tailnet.to_owned()),
        device_name: hostname.to_owned(),
    })
}

pub fn verify_pinned(found: &PeerIdentity, pinned: &PeerIdentity) -> Result<(), NetError> {
    if found.tailnet_id != pinned.tailnet_id {
        Err(NetError::ForeignTailnet {
            expected: pinned.tailnet_id.clone(),
            found: found.tailnet_id.clone(),
        })
    } else if found.node_key != pinned.node_key {
        Err(NetError::IdentityMismatch {
            expected: Box::new(pinned.clone()),
            found: Box::new(found.clone()),
        })
    } else {
        Ok(())
    }
}

pub trait Connection: Send {
    fn peer(&self) -> &PeerIdentity;

    fn send(&mut self, frame: Vec<u8>) -> impl Future<Output = Result<(), NetError>> + Send;

    fn receive(&mut self) -> impl Future<Output = Result<Vec<u8>, NetError>> + Send;
}

pub trait Transport: Send + Sync {
    type Connection: Connection;

    fn local_identity(&self) -> &PeerIdentity;

    fn local_address(&self) -> SocketAddr;

    fn dial_unverified(
        &self,
        address: SocketAddr,
    ) -> impl Future<Output = Result<Self::Connection, NetError>> + Send;

    fn accept(&self) -> impl Future<Output = Result<Self::Connection, NetError>> + Send;

    fn connect(
        &self,
        address: SocketAddr,
        pinned: &PeerIdentity,
    ) -> impl Future<Output = Result<Self::Connection, NetError>> + Send {
        async move {
            let connection = self.dial_unverified(address).await?;
            verify_pinned(connection.peer(), pinned)?;
            Ok(connection)
        }
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    #[kani::proof]
    fn frame_length__one_mib_limit_before_allocation_or_cast() {
        let bytes = kani::any();
        match super::frame_length(bytes) {
            Ok(length) => {
                assert!(bytes <= 1_048_576);
                assert_eq!(length as usize, bytes);
            }
            Err(NetError::FrameTooLarge(size)) => {
                assert!(bytes > 1_048_576);
                assert_eq!(size, bytes);
            }
            _ => unreachable!(),
        }
        kani::cover!(bytes == 1_048_576);
        kani::cover!(bytes == usize::MAX);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn embedded_identity__requires_tailnet_and_preserves_stable_key() {
        let tailnet = match kani::any::<u8>() % 3 {
            0 => None,
            1 => Some(""),
            _ => Some("t"),
        };
        let identity = super::embedded_identity("k", "n", tailnet);
        assert_eq!(identity.is_some(), tailnet == Some("t"));
        if let Some(peer) = identity {
            assert_eq!(peer.node_key.0, "k");
            assert_eq!(peer.tailnet_id.0, "t");
            assert_eq!(peer.device_name, "n");
        }
    }

    fn peer(key: u8, net: u8, name: u8) -> PeerIdentity {
        PeerIdentity {
            node_key: NodeKey(char::from(key & 127).to_string()),
            tailnet_id: TailnetId(char::from(net & 127).to_string()),
            device_name: char::from(name & 127).to_string(),
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn verify_pinned__both_identifiers_must_match_regardless_of_display_name() {
        let key = kani::any::<u8>() & 127;
        let net = kani::any::<u8>() & 127;
        let found = peer(key, net, kani::any());
        let pinned = peer(b'k', b't', b'n');
        let checked = super::verify_pinned(&found, &pinned);
        if net != b't' {
            assert!(
                matches!(&checked, Err(NetError::ForeignTailnet { expected, found: actual })
                if *expected == pinned.tailnet_id && *actual == found.tailnet_id)
            );
        } else if key != b'k' {
            assert!(
                matches!(&checked, Err(NetError::IdentityMismatch { expected, found: actual })
                if **expected == pinned && **actual == found)
            );
        } else {
            assert!(checked.is_ok());
        }
        kani::cover!(checked.is_ok() && found.device_name != pinned.device_name);
        kani::cover!(key != b'k' && net == b't' && found.device_name == pinned.device_name);
        kani::cover!(key == b'k' && net != b't');
    }

    struct Wire(PeerIdentity);

    impl Connection for Wire {
        fn peer(&self) -> &PeerIdentity {
            &self.0
        }
        async fn send(&mut self, _: Vec<u8>) -> Result<(), NetError> {
            unreachable!()
        }
        async fn receive(&mut self) -> Result<Vec<u8>, NetError> {
            unreachable!()
        }
    }

    impl Transport for Wire {
        type Connection = Self;
        fn local_identity(&self) -> &PeerIdentity {
            &self.0
        }
        fn local_address(&self) -> SocketAddr {
            SocketAddr::from(([127, 0, 0, 1], 80))
        }
        async fn dial_unverified(&self, _: SocketAddr) -> Result<Self, NetError> {
            Ok(Wire(self.0.clone()))
        }
        async fn accept(&self) -> Result<Self, NetError> {
            unreachable!()
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn transport_connect__verify_the_dialed_peer_before_exposing_the_channel() {
        let key = kani::any::<u8>() & 127;
        let net = kani::any::<u8>() & 127;
        let wire = Wire(peer(key, net, b'x'));
        let pinned = peer(b'k', b't', b'p');
        let connection = kani::block_on(wire.connect(wire.local_address(), &pinned));
        assert_eq!(connection.is_ok(), key == b'k' && net == b't');
        if let Ok(connected) = &connection {
            assert_eq!(connected.peer(), &wire.0);
        }
        kani::cover!(connection.is_ok());
        kani::cover!(net == b't' && connection.is_err());
    }
}
