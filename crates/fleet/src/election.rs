use std::time::Duration;

use crate::{Follower, Link, ReplicaError, Request};

const SILENCE: Duration = Duration::from_secs(15);
const STAGGER: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    Leading,
    Following,
    Elected(u64),
    Blocked,
}

#[derive(Debug, Default)]
pub struct Watchdog {
    heard: u64,
    quiet: Duration,
}

impl Watchdog {
    fn ready(&mut self, rank: usize, elapsed: Duration, contested: bool) -> bool {
        orbist_trace::skip!("Checks the rank-based silence window before starting a campaign");
        self.quiet = self.quiet.saturating_add(elapsed);
        let patience = SILENCE + STAGGER * u32::try_from(rank).unwrap_or(u32::MAX);
        if self.quiet < patience || contested {
            return false;
        }
        self.quiet = Duration::ZERO;
        true
    }

    pub fn tick(
        &mut self,
        replica: &Link,
        peers: &mut [impl Follower],
        elapsed: Duration,
    ) -> Result<Tick, ReplicaError> {
        orbist_trace::skip!("The campaign records quorum loss and leadership changes");
        let link = replica;
        let mut replica = link.lock();
        if replica.authority().is_some() {
            self.quiet = Duration::ZERO;
            replica.replicate(peers)?;
            drop(replica);
            link.confirm(peers);
            return Ok(Tick::Leading);
        }
        if replica.heard() != self.heard {
            self.heard = replica.heard();
            self.quiet = Duration::ZERO;
            return Ok(Tick::Following);
        }
        let topology = replica.topology().clone();
        let Some(rank) = topology
            .data_voters
            .iter()
            .position(|voter| voter == replica.id())
        else {
            return Ok(Tick::Following);
        };
        if !self.ready(rank, elapsed, replica.contested()) {
            return Ok(Tick::Following);
        }
        let voters = topology.data_voters.len() + usize::from(topology.witness.is_some());
        let answered = peers
            .iter()
            .filter(|peer| {
                let ballots = topology.data_voters.iter().any(|voter| voter == peer.id())
                    || topology.witness.as_deref() == Some(peer.id());
                ballots && peer.call(Request::Status).is_some()
            })
            .count();
        if answered < voters / 2 {
            orbist_trace::event!("fleet.quorum_lost", "voters": voters, "available": answered + 1);
            return Ok(Tick::Blocked);
        }
        match replica.campaign(peers) {
            Ok(generation) => Ok(Tick::Elected(generation)),
            Err(ReplicaError::Blocked(_)) => Ok(Tick::Blocked),
            Err(error) => Err(error),
        }
    }
}

#[test]
fn contested_silence_cannot_wrap_or_trigger_a_campaign() {
    let mut watchdog = Watchdog::default();
    assert!(!watchdog.ready(0, Duration::MAX, true));
    assert!(!watchdog.ready(0, Duration::from_secs(1), true));
    assert!(watchdog.ready(0, Duration::ZERO, false));
    assert!(!watchdog.ready(0, Duration::ZERO, false));
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    fn watchdog_ready__rank_stagger_contention_and_saturating_silence() {
        let rank = kani::any();
        let seconds = kani::any();
        let elapsed = kani::any();
        let contested = kani::any();
        let mut watchdog = Watchdog {
            heard: kani::any(),
            quiet: Duration::from_secs(seconds),
        };
        let ready = watchdog.ready(rank, Duration::from_secs(elapsed), contested);
        let total = u128::from(seconds) + u128::from(elapsed);
        let wait = 15 + 5 * (rank as u128).min(u128::from(u32::MAX));
        assert_eq!(ready, !contested && total >= wait);
        kani::cover!(ready & (total == wait));
        kani::cover!(!ready & (total > u128::from(u64::MAX)));
        if ready {
            assert_eq!(watchdog.quiet, Duration::ZERO);
        } else {
            assert_eq!(watchdog.quiet.as_secs(), seconds.saturating_add(elapsed));
        }
    }
}
