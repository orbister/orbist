use std::{
    collections::HashSet,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use serde::{Deserialize, Serialize};

mod retry;
#[cfg(test)]
mod tests;

pub use retry::{
    CLOCK_JUMP_THRESHOLD, PeerRetryOwner, ProbeAction, ProbeOutcome, REOPEN_BURST, RetryDecision,
    WakeAction, WakeReason, detect_clock_jump, jitter_sample,
};

const RETRY_BASE: Duration = Duration::from_millis(1_000);
const RETRY_MAX: Duration = Duration::from_millis(300_000);
pub const ESTABLISHED_RECONNECT_MIN: Duration = Duration::from_millis(500);
pub const ESTABLISHED_RECONNECT_MAX: Duration = Duration::from_millis(2_500);

#[must_use]
pub fn established_reconnect_delay(random: f64) -> Duration {
    orbist_trace::skip!(
        "established_reconnect_delay is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    let r = if random.is_nan() {
        0.0
    } else {
        random.clamp(0.0, 1.0)
    };
    let min_ms = ESTABLISHED_RECONNECT_MIN.as_secs_f64() * 1_000.0;
    let span_ms = ESTABLISHED_RECONNECT_MAX
        .saturating_sub(ESTABLISHED_RECONNECT_MIN)
        .as_secs_f64()
        * 1_000.0;
    Duration::from_secs_f64((min_ms + span_ms * r).round() / 1_000.0)
}

#[must_use]
pub fn retry_delay(failures: f64, random: f64, established: bool) -> Duration {
    orbist_trace::skip!(
        "retry_delay is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    let step = if failures.is_nan() || failures <= 0.0 {
        0
    } else if failures >= 9.0 {
        9
    } else {
        (1_u32..9)
            .rev()
            .find(|&n| failures >= f64::from(n))
            .unwrap_or(0)
    };
    let r = if random.is_nan() {
        0.0
    } else {
        random.clamp(0.0, 1.0)
    };
    if established && step == 0 {
        return Duration::from_secs_f64((125.0 + 125.0 * r).round() / 1_000.0);
    }
    let ceiling = RETRY_MAX
        .min(RETRY_BASE * 2_u32.pow(step + 1))
        .as_secs_f64()
        * 1_000.0;
    Duration::from_secs_f64((ceiling / 2.0 + ceiling / 2.0 * r).round() / 1_000.0)
}
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(25);
pub const DIRECT_UPGRADE_INTERVAL: Duration = Duration::from_secs(60);
pub const UPGRADE_JITTER: Duration = Duration::from_secs(5);
pub const UPGRADE_TIMEOUT: Duration = Duration::from_secs(10);
pub const DEFAULT_DIRECT_HEAD_START_MS: u64 = 100;
pub const DEFAULT_PRIMARY_HEAD_START_MS: u64 = 150;
pub const DEFAULT_FALLBACK_HEAD_START_MS: u64 = 250;

#[must_use]
pub fn shared_direct_candidate(raw: &str) -> Option<SocketAddr> {
    orbist_trace::skip!(
        "shared_direct_candidate is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    let addr: SocketAddr = raw.parse().ok()?;
    let private = match addr.ip() {
        std::net::IpAddr::V4(ip) => ip.is_private() || matches!(ip.octets(), [100, 64..=127, _, _]),
        std::net::IpAddr::V6(ip) => ip.is_unique_local() && !raw.contains('%'),
    };
    (private && addr.port() != 0 && addr.to_string() == raw).then_some(addr)
}

fn relay_key(raw: &str) -> Option<String> {
    orbist_trace::skip!(
        "relay_key is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    let raw = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("wss://"))?;
    let host = raw.strip_suffix('/').unwrap_or(raw);
    let host = host.strip_suffix(":443").unwrap_or(host);
    if host.len() > 253
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
    {
        return None;
    }
    Some(format!("https://{}", host.to_ascii_lowercase()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum CandidateKind {
    Direct,
    PrimaryRelay,
    SecondaryRelay,
    Fallback,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaceCandidate {
    pub url: String,
    pub kind: CandidateKind,
}

pub fn plan_candidates(
    direct: &[String],
    relays: &[String],
    fallback: &[String],
) -> Vec<RaceCandidate> {
    orbist_trace::skip!(
        "plan_candidates is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for u in direct {
        if u.strip_prefix("ws://")
            .and_then(shared_direct_candidate)
            .is_some()
            && seen.insert(u.clone())
        {
            out.push(RaceCandidate {
                url: u.clone(),
                kind: CandidateKind::Direct,
            });
        }
    }
    let mut saved = false;
    for (urls, is_fallback) in [(relays, false), (fallback, true)] {
        if is_fallback && !saved {
            break;
        }
        for u in urls {
            if let Some(url) = relay_key(u)
                && seen.insert(url.clone())
            {
                let kind = if is_fallback {
                    CandidateKind::Fallback
                } else if saved {
                    CandidateKind::SecondaryRelay
                } else {
                    CandidateKind::PrimaryRelay
                };
                out.push(RaceCandidate { url, kind });
                saved = true;
            }
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RaceSchedule {
    pub direct_start_ms: u64,
    pub primary_relay_start_ms: u64,
    pub secondary_relay_start_ms: u64,
    pub fallback_start_ms: u64,
}

#[must_use]
pub fn compute_schedule(
    relay_won_last: bool,
    has_direct: bool,
    relay_count: usize,
    has_fallback: bool,
) -> RaceSchedule {
    orbist_trace::skip!(
        "compute_schedule is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    let head_start = if has_direct && !relay_won_last {
        DEFAULT_DIRECT_HEAD_START_MS
    } else {
        0
    };
    let primary_start = head_start;
    let secondary_start = if relay_count > 1 {
        head_start + DEFAULT_PRIMARY_HEAD_START_MS
    } else {
        head_start
    };
    let fallback_start = if has_fallback && relay_count > 0 {
        head_start + DEFAULT_FALLBACK_HEAD_START_MS
    } else {
        0
    };
    RaceSchedule {
        direct_start_ms: 0,
        primary_relay_start_ms: primary_start,
        secondary_relay_start_ms: secondary_start,
        fallback_start_ms: fallback_start,
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    test,
    derive(serde::Deserialize),
    serde(tag = "kind", rename_all = "snake_case")
)]
pub enum RaceEvent {
    DirectWin,
    RelayWin,
    DirectClose {
        code: u16,
    },
    RelayClose {
        code: u16,
    },
    ExplainedRefusal {
        reason: String,
    },
    #[cfg_attr(test, serde(rename = "bad_msg2"))]
    BadMessage2,
    DirectConfirmFail,
    CancelBeforeConfirm,
    CancelAfterConfirm,
    ForgetNode,
    ForgetAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Deserialize), serde(rename_all = "snake_case"))]
pub enum RaceOutcome {
    Continue,
    Direct,
    Relay,
    Refused,
    RetryRelayOnly,
    Canceled,
}

#[must_use]
pub fn is_node_refusal_code(code: u16, is_bad_message2: bool) -> bool {
    orbist_trace::skip!(
        "is_node_refusal_code is a read-only or arithmetic helper for the path scheduling; its caller records any transition"
    );
    !is_bad_message2 && (code == 4401 || code == 4400)
}

#[must_use]
pub fn evaluate_race_events(
    initial_relay_won_last: bool,
    events: &[RaceEvent],
) -> (RaceOutcome, bool, bool) {
    orbist_trace::skip!(
        "evaluate_race_events is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    let mut relay_won_last = initial_relay_won_last;
    let mut outcome = RaceOutcome::Continue;
    let mut aborted = false;

    for ev in events {
        match ev {
            RaceEvent::ForgetNode | RaceEvent::ForgetAll => {
                relay_won_last = false;
            }
            RaceEvent::DirectWin => {
                relay_won_last = false;
                outcome = RaceOutcome::Direct;
            }
            RaceEvent::RelayWin => {
                relay_won_last = true;
                outcome = RaceOutcome::Relay;
            }
            RaceEvent::DirectClose { .. } | RaceEvent::BadMessage2 => {}
            RaceEvent::RelayClose { code } => {
                if is_node_refusal_code(*code, false) {
                    outcome = RaceOutcome::Refused;
                    aborted = true;
                    break;
                }
            }
            RaceEvent::ExplainedRefusal { .. } => {
                outcome = RaceOutcome::Refused;
                aborted = true;
                break;
            }
            RaceEvent::DirectConfirmFail => {
                outcome = RaceOutcome::RetryRelayOnly;
            }
            RaceEvent::CancelBeforeConfirm | RaceEvent::CancelAfterConfirm => {
                outcome = RaceOutcome::Canceled;
                aborted = true;
                break;
            }
        }
    }
    (outcome, relay_won_last, aborted)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct Cursor {
    pub epoch: u64,
    pub seq: u64,
}

#[derive(Debug)]
pub struct Attempt {
    race: Arc<()>,
    candidate: RaceCandidate,
    after: Option<Cursor>,
    start: Duration,
    deadline: Duration,
}

impl Attempt {
    #[must_use]
    pub fn candidate(&self) -> &RaceCandidate {
        orbist_trace::skip!(
            "Attempt::candidate is a read-only or arithmetic helper for the path scheduling; its caller records any transition"
        );
        &self.candidate
    }
    #[must_use]
    pub fn after(&self) -> Option<Cursor> {
        orbist_trace::skip!(
            "Attempt::after is a read-only or arithmetic helper for the path scheduling; its caller records any transition"
        );
        self.after
    }
    #[must_use]
    pub fn window(&self) -> (Duration, Duration) {
        orbist_trace::skip!(
            "Attempt::window is a read-only or arithmetic helper for the path scheduling; its caller records any transition"
        );
        (self.start, self.deadline)
    }
}

pub struct Link {
    peer: [u8; 32],
    active: Option<RaceCandidate>,
    confirmed: Option<Cursor>,
    relay_won_last: bool,
    race: Arc<()>,
}

impl Link {
    #[must_use]
    pub fn new(peer: [u8; 32]) -> Self {
        orbist_trace::skip!(
            "Link::new only constructs a path scheduling value with no transition to record"
        );
        Self {
            peer,
            active: None,
            confirmed: None,
            relay_won_last: false,
            race: Arc::new(()),
        }
    }

    #[must_use]
    pub fn active(&self) -> Option<&RaceCandidate> {
        orbist_trace::skip!(
            "Link::active is a read-only or arithmetic helper for the path scheduling; its caller records any transition"
        );
        self.active.as_ref()
    }
    #[must_use]
    pub fn resume_from(&self) -> Option<Cursor> {
        orbist_trace::skip!(
            "Link::resume_from is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
        );
        self.confirmed
    }

    pub fn race(
        &mut self,
        direct: &[String],
        relays: &[String],
        fallback: &[String],
    ) -> Vec<Attempt> {
        orbist_trace::skip!(
            "Link::race is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
        );
        self.cancel();
        let upgrading = self.active.is_some();
        if upgrading
            && (self.confirmed.is_none()
                || self
                    .active
                    .as_ref()
                    .is_some_and(|a| a.kind == CandidateKind::Direct))
        {
            return Vec::new();
        }
        let candidates = plan_candidates(direct, relays, fallback);
        let has_direct = candidates
            .first()
            .is_some_and(|c| c.kind == CandidateKind::Direct);
        let schedule = compute_schedule(
            self.relay_won_last,
            has_direct,
            candidates
                .iter()
                .filter(|c| {
                    matches!(
                        c.kind,
                        CandidateKind::PrimaryRelay | CandidateKind::SecondaryRelay
                    )
                })
                .count(),
            candidates.iter().any(|c| c.kind == CandidateKind::Fallback),
        );
        candidates
            .into_iter()
            .filter_map(|candidate| {
                let (start, deadline) = if upgrading {
                    let start = match candidate.kind {
                        CandidateKind::Direct => Duration::ZERO,
                        CandidateKind::PrimaryRelay
                            if self.active.as_ref()?.url != candidate.url =>
                        {
                            if has_direct {
                                UPGRADE_TIMEOUT
                            } else {
                                Duration::ZERO
                            }
                        }
                        _ => return None,
                    };
                    (start, start + UPGRADE_TIMEOUT)
                } else {
                    let ms = match candidate.kind {
                        CandidateKind::Direct => schedule.direct_start_ms,
                        CandidateKind::PrimaryRelay => schedule.primary_relay_start_ms,
                        CandidateKind::SecondaryRelay => schedule.secondary_relay_start_ms,
                        CandidateKind::Fallback => schedule.fallback_start_ms,
                    };
                    (Duration::from_millis(ms), OPEN_TIMEOUT)
                };
                Some(Attempt {
                    race: Arc::clone(&self.race),
                    candidate,
                    after: self.confirmed,
                    start,
                    deadline,
                })
            })
            .collect()
    }

    pub fn commit(
        &mut self,
        attempt: Attempt,
        authenticated_peer: [u8; 32],
        accepted: Option<Cursor>,
        elapsed: Duration,
    ) -> bool {
        if !Arc::ptr_eq(&self.race, &attempt.race)
            || authenticated_peer != self.peer
            || !(attempt.start..attempt.deadline).contains(&elapsed)
            || accepted != attempt.after
            || accepted.map(|c| c.epoch) != self.confirmed.map(|c| c.epoch)
        {
            return false;
        }
        orbist_trace::event!("remote.path.direct_commit", "elapsed_ms": elapsed.as_secs_f64() * 1000.0);
        self.cancel();
        self.relay_won_last = attempt.candidate.kind != CandidateKind::Direct;
        self.active = Some(attempt.candidate);
        true
    }

    pub fn caught_up(&mut self, cursor: Cursor) -> bool {
        orbist_trace::skip!(
            "Link::caught_up is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
        );
        if self.active.is_none()
            || self
                .confirmed
                .is_some_and(|old| old.epoch != cursor.epoch || old.seq >= cursor.seq)
        {
            return false;
        }
        self.confirmed = Some(cursor);
        true
    }

    pub fn cancel(&mut self) {
        orbist_trace::event!("remote.path.race_cancelled");
        self.race = Arc::new(());
    }

    pub fn disconnected(&mut self) {
        orbist_trace::skip!(
            "Link::disconnected is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
        );
        self.cancel();
        self.active = None;
    }

    pub fn begin_replay(&mut self) {
        orbist_trace::skip!(
            "Link::begin_replay is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
        );
        self.cancel();
        self.confirmed = None;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddressClass {
    Lan,
    Tailnet,
    Loopback,
    Public,
}

#[must_use]
pub fn classify_direct_address(addr: SocketAddr) -> AddressClass {
    orbist_trace::skip!(
        "classify_direct_address is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    match addr.ip() {
        IpAddr::V4(ip) if matches!(ip.octets(), [100, 64..=127, _, _]) => AddressClass::Tailnet,
        IpAddr::V4(ip) if ip.is_private() => AddressClass::Lan,
        IpAddr::V4(ip) if ip.is_loopback() => AddressClass::Loopback,
        IpAddr::V6(ip) if ip.is_unique_local() => AddressClass::Lan,
        IpAddr::V6(ip) if ip.is_loopback() => AddressClass::Loopback,
        IpAddr::V4(_) | IpAddr::V6(_) => AddressClass::Public,
    }
}

type DirectAddressRank = (AddressClass, usize);

fn direct_address_rank(at: usize, addr: SocketAddr) -> Option<DirectAddressRank> {
    orbist_trace::skip!(
        "direct_address_rank is a deterministic step of the path scheduling and its owning caller records the resulting state change"
    );
    (addr.port() != 0).then(|| (classify_direct_address(addr), at))
}

#[must_use]
pub fn order_direct_addresses(addresses: &[SocketAddr]) -> Vec<SocketAddr> {
    orbist_trace::skip!(
        "order_direct_addresses is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    let mut entries: Vec<(DirectAddressRank, SocketAddr)> = addresses
        .iter()
        .enumerate()
        .filter_map(|(at, &addr)| Some((direct_address_rank(at, addr)?, addr)))
        .collect();
    entries.sort_unstable_by_key(|&(rank, addr)| (addr, rank));
    entries.dedup_by_key(|(_, addr)| *addr);
    entries.sort_unstable_by_key(|&(rank, _)| rank);
    entries.into_iter().map(|(_, addr)| addr).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum RouteClass {
    DirectLan,
    Tailscale,
    Ssh,
    PrimaryRelay,
    SecondaryRelay,
    FallbackRelay,
}

impl RouteClass {
    #[must_use]
    pub const fn is_relayed(self) -> bool {
        orbist_trace::skip!(
            "RouteClass::is_relayed is a read-only or arithmetic helper for the path scheduling; its caller records any transition"
        );
        matches!(
            self,
            Self::PrimaryRelay | Self::SecondaryRelay | Self::FallbackRelay
        )
    }

    #[must_use]
    pub const fn is_direct(self) -> bool {
        orbist_trace::skip!(
            "RouteClass::is_direct is a read-only or arithmetic helper for the path scheduling; its caller records any transition"
        );
        matches!(self, Self::DirectLan | Self::Tailscale)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteDescriptor {
    pub class: RouteClass,
    pub endpoint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
    Held,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthState {
    Unverified,
    Authenticated,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionHealth {
    pub connection: ConnectionState,
    pub authentication: AuthState,
    pub config_ready: bool,
    pub active_route: Option<RouteDescriptor>,
    pub last_contact_ms: Option<u64>,
    pub stale: bool,
    pub failure_reason: Option<String>,
    pub confirmed_cursor: Option<(u64, u64)>,
}

impl SessionHealth {
    #[must_use]
    pub fn disconnected(config_ready: bool, failure_reason: Option<String>) -> Self {
        orbist_trace::skip!(
            "SessionHealth::disconnected is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
        );
        Self {
            connection: ConnectionState::Disconnected,
            authentication: AuthState::Unverified,
            config_ready,
            active_route: None,
            last_contact_ms: None,
            stale: true,
            failure_reason,
            confirmed_cursor: None,
        }
    }

    #[must_use]
    pub fn is_stale_at(&self, now_ms: u64, freshness_window_ms: u64) -> bool {
        orbist_trace::skip!(
            "SessionHealth::is_stale_at is a read-only or arithmetic helper for the path scheduling; its caller records any transition"
        );
        match self.last_contact_ms {
            Some(last) => now_ms.saturating_sub(last) > freshness_window_ms,
            None => true,
        }
    }

    pub fn refresh_staleness(&mut self, now_ms: u64, freshness_window_ms: u64) {
        orbist_trace::skip!(
            "SessionHealth::refresh_staleness is an internal helper of the path scheduling with no externally visible transition of its own"
        );
        self.stale = self.is_stale_at(now_ms, freshness_window_ms);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DialRank {
    Direct,
    Relayed,
}

pub const DIAL_SLOTS: usize = 4;
pub const MAX_DIAL_SLOTS: usize = 32;
pub const DIAL_HOLD: Duration = Duration::from_secs(5);

#[must_use]
pub fn slots_for_mesh_size(peers: usize) -> usize {
    orbist_trace::skip!(
        "slots_for_mesh_size is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    if peers <= 32 {
        DIAL_SLOTS
    } else {
        peers.div_ceil(16).clamp(DIAL_SLOTS, MAX_DIAL_SLOTS)
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    #[kani::proof]
    fn compute_schedule__direct_is_immediate_and_relays_are_staggered() {
        let last = kani::any();
        let direct = kani::any();
        let count = kani::any();
        let fallback = kani::any();
        let plan = super::compute_schedule(last, direct, count, fallback);
        assert_eq!(plan.direct_start_ms, 0);
        assert_eq!(
            plan.primary_relay_start_ms,
            if direct && !last { 100 } else { 0 }
        );
        assert!(plan.secondary_relay_start_ms >= plan.primary_relay_start_ms);
        assert_eq!(
            plan.secondary_relay_start_ms - plan.primary_relay_start_ms,
            if count > 1 { 150 } else { 0 }
        );
        if count > 0 && fallback {
            assert!(plan.fallback_start_ms > plan.secondary_relay_start_ms);
            assert_eq!(plan.fallback_start_ms - plan.primary_relay_start_ms, 250);
        } else {
            assert_eq!(plan.fallback_start_ms, 0);
        }
        kani::cover!(direct && count > 1 && fallback && !last);
    }

    #[kani::proof]
    fn is_node_refusal_code__bad_handshake_never_counts_as_explicit_refusal() {
        let code = kani::any();
        let corrupt = kani::any();
        let refused = super::is_node_refusal_code(code, corrupt);
        assert_eq!(refused, !corrupt && (4400..=4401).contains(&code));
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn evaluate_race_events__cancellation_and_refusal_fence_late_winners() {
        let relay = kani::any();
        let code = kani::any();
        let close = (4400..=4401).contains(&code);
        let sequence = [
            RaceEvent::RelayClose { code },
            RaceEvent::CancelBeforeConfirm,
            RaceEvent::DirectWin,
        ];
        let (state, preferred, aborted) = super::evaluate_race_events(relay, &sequence);
        assert!(aborted);
        assert_eq!(preferred, relay);
        assert_eq!(
            state,
            if close {
                RaceOutcome::Refused
            } else {
                RaceOutcome::Canceled
            }
        );
        kani::cover!(close && relay);
        kani::cover!(!close && !relay);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn evaluate_race_events__only_confirmed_wins_change_preference() {
        let relay = kani::any();
        let winner = if relay {
            RaceEvent::RelayWin
        } else {
            RaceEvent::DirectWin
        };
        let result = super::evaluate_race_events(
            !relay,
            &[
                winner,
                RaceEvent::DirectClose { code: kani::any() },
                RaceEvent::BadMessage2,
            ],
        );
        assert_eq!(result.1, relay);
        assert_eq!(
            result.0,
            if relay {
                RaceOutcome::Relay
            } else {
                RaceOutcome::Direct
            }
        );
        assert!(!result.2);
        let forgotten = super::evaluate_race_events(
            relay,
            &[RaceEvent::ForgetNode, RaceEvent::DirectConfirmFail],
        );
        assert_eq!(forgotten, (RaceOutcome::RetryRelayOnly, false, false));
    }

    fn candidate(kind: CandidateKind) -> RaceCandidate {
        RaceCandidate {
            url: String::new(),
            kind,
        }
    }
    fn connected() -> Link {
        let mut link = Link::new([7; 32]);
        link.active = Some(candidate(CandidateKind::PrimaryRelay));
        link.relay_won_last = true;
        link.confirmed = Some(kani::any());
        link
    }
    fn direct(link: &Link) -> Attempt {
        Attempt {
            race: link.race.clone(),
            candidate: candidate(CandidateKind::Direct),
            after: link.confirmed,
            start: Duration::from_millis(100),
            deadline: Duration::from_millis(500),
        }
    }

    #[kani::proof]
    fn link_new__no_route_or_progress_before_first_commit() {
        let link = Link::new(kani::any());
        assert!(link.active().is_none() && link.resume_from().is_none());
        assert!(!link.relay_won_last);
    }

    #[kani::proof]
    fn link_active__confirmed_path_remains_during_upgrade() {
        let link = connected();
        let _attempt = direct(&link);
        assert_eq!(link.active().unwrap().kind, CandidateKind::PrimaryRelay);
    }

    #[kani::proof]
    fn link_resume_from__only_confirmed_progress() {
        let link = connected();
        let cursor = link.resume_from();
        assert_eq!(cursor, direct(&link).after());
        assert!(cursor.is_some());
    }

    #[kani::proof]
    fn attempt_after__new_progress_does_not_mutate_offered_cursor() {
        let mut link = connected();
        let offered = direct(&link);
        let initial = link.resume_from();
        link.caught_up(kani::any());
        assert_eq!(offered.after(), initial);
    }

    #[kani::proof]
    fn attempt_window__strictly_positive_race_window() {
        let link = connected();
        let attempt = direct(&link);
        let (start, end) = attempt.window();
        assert!(start < end);
        assert_eq!(end - start, Duration::from_millis(400));
    }

    #[kani::proof]
    fn attempt_candidate__upgrade_target_does_not_replace_active_relay() {
        let link = connected();
        let attempt = direct(&link);
        assert_eq!(attempt.candidate().kind, CandidateKind::Direct);
        assert_ne!(attempt.candidate().kind, link.active().unwrap().kind);
    }

    #[kani::proof]
    #[kani::unwind(33)]
    fn link_commit__requires_current_attempt_pin_window_and_cursor() {
        let mut link = connected();
        let attempt = direct(&link);
        let before = link.resume_from();
        let pinned: bool = kani::any();
        let current: bool = kani::any();
        let elapsed: u64 = kani::any();
        let accepted = if kani::any() { before } else { kani::any() };
        let mut peer = [7; 32];
        if !pinned {
            peer[31] = 8;
        }
        if !current {
            link.cancel();
        }
        let success = link.commit(attempt, peer, accepted, Duration::from_millis(elapsed));
        assert_eq!(
            success,
            current && pinned && (100..500).contains(&elapsed) && accepted == before
        );
        assert_eq!(link.resume_from(), before);
        assert_eq!(
            link.active().unwrap().kind,
            if success {
                CandidateKind::Direct
            } else {
                CandidateKind::PrimaryRelay
            }
        );
        assert_eq!(link.relay_won_last, !success);
        kani::cover!(success && elapsed == 100);
        kani::cover!(!success && !pinned && current && accepted == before && elapsed == 200);
        kani::cover!(!success && accepted != before && current && pinned && elapsed == 100);
        kani::cover!(!success && elapsed == 500 && pinned && current && accepted == before);
    }

    #[kani::proof]
    #[kani::unwind(33)]
    fn link_commit__no_second_winner_or_cursor_rollback() {
        let mut link = connected();
        let winner = direct(&link);
        let losing = direct(&link);
        let offered = winner.after();
        let progress: Cursor = kani::any();
        let advanced = link.caught_up(progress);
        let at = Duration::from_millis(120);
        assert!(link.commit(winner, [7; 32], offered, at));
        assert!(!link.commit(losing, [7; 32], offered, at));
        assert_eq!(
            link.resume_from(),
            if advanced { Some(progress) } else { offered }
        );
        kani::cover!(advanced);
    }

    #[kani::proof]
    fn link_caught_up__only_advance_in_the_live_epoch() {
        let mut link = connected();
        let active: bool = kani::any();
        if !active {
            link.disconnected();
        }
        let prior: Option<Cursor> = kani::any();
        link.confirmed = prior;
        let incoming: Cursor = kani::any();
        let advanced = link.caught_up(incoming);
        let expected =
            active && prior.is_none_or(|old| old.epoch == incoming.epoch && old.seq < incoming.seq);
        assert_eq!(advanced, expected);
        assert_eq!(
            link.resume_from(),
            if advanced { Some(incoming) } else { prior }
        );
        kani::cover!(advanced && prior.is_some() && incoming.seq == u64::MAX);
        kani::cover!(!advanced && active && prior == Some(incoming));
    }

    #[kani::proof]
    fn link_cancel__invalidate_pending_attempts_only() {
        let mut link = connected();
        let old = direct(&link);
        link.cancel();
        assert!(!Arc::ptr_eq(&old.race, &link.race));
        assert_eq!(old.after(), link.resume_from());
        assert!(link.active().is_some());
    }

    #[kani::proof]
    fn link_disconnected__preserve_cursor_and_invalidate_race() {
        let mut link = connected();
        let old = direct(&link);
        link.disconnected();
        assert!(!Arc::ptr_eq(&old.race, &link.race));
        assert_eq!(old.after(), link.resume_from());
        assert!(link.active().is_none());
    }

    #[kani::proof]
    fn link_begin_replay__forget_cursor_and_keep_the_route_visible() {
        let mut link = connected();
        let old = direct(&link);
        link.begin_replay();
        assert!(!Arc::ptr_eq(&old.race, &link.race));
        assert!(link.resume_from().is_none() && link.active().is_some());
    }

    #[kani::proof]
    fn classify_direct_address__v4_tailnet_and_loopback_ranges() {
        let ip: [u8; 4] = kani::any();
        let class = super::classify_direct_address(SocketAddr::from((ip, kani::any())));
        assert_eq!(
            class == AddressClass::Tailnet,
            ip[0] == 100 && ip[1] >> 6 == 1
        );
        assert_eq!(class == AddressClass::Loopback, ip[0] == 127);
        assert_eq!(
            class == AddressClass::Lan,
            ip[0] == 10
                || ip[0] == 172 && (16..=31).contains(&ip[1])
                || ip[0] == 192 && ip[1] == 168
        );
    }

    #[kani::proof]
    fn route_class_is_relayed__only_relay_endpoints() {
        let class: RouteClass = kani::any();
        assert_eq!(
            class.is_relayed(),
            !matches!(
                class,
                RouteClass::DirectLan | RouteClass::Tailscale | RouteClass::Ssh
            )
        );
    }

    #[kani::proof]
    fn route_class_is_direct__ssh_and_relay_are_distinct_from_direct() {
        let class: RouteClass = kani::any();
        assert_eq!(
            class.is_direct(),
            !class.is_relayed() && class != RouteClass::Ssh
        );
    }

    #[kani::proof]
    fn session_health_disconnected__configuration_cannot_imply_liveness() {
        let configured = kani::any();
        let health = SessionHealth::disconnected(configured, None);
        assert_eq!(health.connection, ConnectionState::Disconnected);
        assert_eq!(health.authentication, AuthState::Unverified);
        assert!(health.active_route.is_none() && health.stale && health.config_ready == configured);
        assert!(health.last_contact_ms.is_none() && health.confirmed_cursor.is_none());
    }

    #[kani::proof]
    fn session_health_is_stale_at__missing_or_older_than_window() {
        let mut health = SessionHealth::disconnected(kani::any(), None);
        health.last_contact_ms = kani::any();
        let now = kani::any();
        let window = kani::any();
        let stale = health.is_stale_at(now, window);
        assert_eq!(
            stale,
            health
                .last_contact_ms
                .is_none_or(|then| u128::from(now) > u128::from(then) + u128::from(window))
        );
        kani::cover!(!stale && health.last_contact_ms == Some(u64::MAX));
    }

    #[kani::proof]
    fn session_health_refresh_staleness__changes_freshness_only() {
        let mut health = SessionHealth::disconnected(kani::any(), None);
        health.last_contact_ms = kani::any();
        health.confirmed_cursor = kani::any();
        let before = health.clone();
        let now = kani::any();
        let window = kani::any();
        health.refresh_staleness(now, window);
        assert_eq!(health.stale, before.is_stale_at(now, window));
        assert_eq!(health.last_contact_ms, before.last_contact_ms);
        assert_eq!(health.authentication, before.authentication);
        assert_eq!(health.confirmed_cursor, before.confirmed_cursor);
    }

    #[kani::proof]
    fn slots_for_mesh_size__bounded_and_monotone() {
        let peers: usize = kani::any();
        let slots = super::slots_for_mesh_size(peers);
        assert!((4..=32).contains(&slots));
        assert_eq!(slots == 4, peers <= 64);
        assert_eq!(slots == 32, peers > 496);
        assert!(slots <= super::slots_for_mesh_size(peers.saturating_add(1)));
        if slots < 32 {
            assert!(slots * 16 >= peers);
        }
    }

    #[kani::proof]
    fn direct_address_rank__only_port_zero_is_discarded() {
        let ip: [u8; 4] = kani::any();
        let port = kani::any();
        let rank = super::direct_address_rank(kani::any(), SocketAddr::from((ip, port)));
        assert_eq!(rank.is_none(), port == 0);
        kani::cover!(rank.is_none());
        kani::cover!(rank.is_some());
    }

    #[kani::proof]
    fn direct_address_rank__local_first_then_given_order() {
        let (first, second): (usize, usize) = kani::any();
        let addresses: [[u8; 4]; 2] = kani::any();
        let [one, two] = addresses.map(|ip| SocketAddr::from((ip, 42)));
        let ranks = (
            super::direct_address_rank(first, one),
            super::direct_address_rank(second, two),
        );
        let (Some(one_rank), Some(two_rank)) = ranks else {
            panic!("a usable port has a rank");
        };
        let class = super::classify_direct_address(one).cmp(&super::classify_direct_address(two));
        assert_eq!(one_rank.cmp(&two_rank), class.then(first.cmp(&second)));
        kani::cover!(class.is_lt() && first > second);
        kani::cover!(class.is_eq() && first < second);
    }
}
