use std::{collections::BTreeMap, net::SocketAddr, time::Duration};

use orbist_protocol::{NodeKey, PeerIdentity, nonce};

use crate::{Connection, NetError, Transport};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum PathKind {
    Lan,
    Ssh,
    Tailscale,
    Relay,
}

#[derive(Debug)]
pub struct AddressBook {
    timeout: Duration,
    verified: BTreeMap<(NodeKey, PathKind), SocketAddr>,
}

impl AddressBook {
    #[must_use]
    pub fn new(timeout: Duration) -> Self {
        Self {
            timeout,
            verified: BTreeMap::new(),
        }
    }

    pub async fn verify<T: Transport>(
        &mut self,
        transport: &T,
        kind: PathKind,
        address: SocketAddr,
        pinned: &PeerIdentity,
        allowed: &[PathKind],
    ) -> Result<(), NetError> {
        let key = (pinned.node_key.clone(), kind);
        self.verified.remove(&key);
        if !allowed.contains(&kind) {
            return Err(NetError::PathNotAllowed(kind));
        }
        let challenge = nonce()?.to_vec();
        let exchange = async {
            let mut connection = transport.connect(address, pinned).await?;
            connection.send(challenge.clone()).await?;
            connection.receive().await
        };
        let answer = tokio::time::timeout(self.timeout, exchange)
            .await
            .map_err(|_| NetError::TimedOut)??;
        if answer != challenge {
            return Err(NetError::TimedOut);
        }
        self.verified.insert(key, address);
        Ok(())
    }

    #[must_use]
    pub fn reachable(&self, node: &NodeKey, allowed: &[PathKind]) -> Vec<(PathKind, SocketAddr)> {
        self.verified
            .iter()
            .filter(|((key, kind), _)| key == node && allowed.contains(kind))
            .map(|((_, kind), address)| (*kind, *address))
            .collect()
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    fn address_book_new__no_implicit_trust() {
        let timeout = Duration::from_millis(kani::any());
        let book = AddressBook::new(timeout);
        assert_eq!(book.timeout, timeout);
        assert!(book.verified.is_empty());
        std::mem::forget(book);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn address_book_reachable__only_verified_node_and_allowed_path() {
        let mut book = AddressBook::new(Duration::from_secs(1));
        let addr = SocketAddr::from(([10, 0, 0, 1], kani::any()));
        let kind = kani::any();
        let allowed = kani::any();
        let matching = kani::any();
        let target = NodeKey(if matching { "a" } else { "b" }.into());
        book.verified.insert((NodeKey("a".into()), kind), addr);
        let choices = book.reachable(&target, &[allowed]);
        assert_eq!(choices.len(), usize::from(matching && allowed == kind));
        if !choices.is_empty() {
            assert_eq!(choices[0].0, kind);
            assert_eq!(choices[0].1, addr);
        }
        kani::cover!(matching && allowed == kind);
        kani::cover!(!matching && allowed == kind);
        std::mem::forget(book);
    }
}
