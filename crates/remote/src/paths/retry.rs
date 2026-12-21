use std::{
    collections::VecDeque,
    hash::{BuildHasher, Hasher, RandomState},
    time::Duration,
};

use super::{established_reconnect_delay, retry_delay};

pub const BURST_PAUSE_MAX: Duration = Duration::from_secs(30);
pub const STABLE_RUN: Duration = Duration::from_secs(60);

pub const REOPEN_FIRST: Duration = Duration::from_millis(250);
pub const REOPEN_MAX: Duration = Duration::from_secs(4);
pub const REOPEN_QUIET: Duration = Duration::from_secs(30);
pub const REOPEN_WINDOW: Duration = Duration::from_secs(60);
pub const REOPEN_BURST: usize = 8;

pub const CONNECTION_PROBE_TIMEOUT: Duration = Duration::from_secs(15);
pub const QUICK_CONNECTION_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
pub const LONG_RESUME_PROBE_TIMEOUT: Duration = Duration::from_millis(1_500);
pub const LONG_RESUME_REMOTE_PROBE_TIMEOUT: Duration = Duration::from_secs(5);
pub const CLOCK_JUMP_THRESHOLD: Duration = Duration::from_secs(5);

#[must_use]
pub fn jitter_sample() -> f64 {
    orbist_trace::skip!(
        "jitter_sample is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    let bits = RandomState::new().build_hasher().finish() >> 11;
    #[allow(clippy::cast_precision_loss)]
    let fraction = (bits as f64) / ((1_u64 << 53) as f64);
    fraction.clamp(0.0, 1.0)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reopens {
    wait: Duration,
    last_reopen_mono_ms: Option<u64>,
    recent_reopens_mono_ms: VecDeque<u64>,
}

impl Reopens {
    fn prune(&mut self, now_ms: u64) {
        orbist_trace::skip!(
            "Reopens::prune is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
        );
        let window_ms = u64::try_from(REOPEN_WINDOW.as_millis()).unwrap_or(u64::MAX);
        while self
            .recent_reopens_mono_ms
            .front()
            .is_some_and(|&t| now_ms.saturating_sub(t) > window_ms)
        {
            self.recent_reopens_mono_ms.pop_front();
        }
    }

    pub fn has_budget(&mut self, now_ms: u64) -> bool {
        orbist_trace::skip!(
            "Reopens::has_budget is a read-only or arithmetic helper for the path scheduling; its caller records any transition"
        );
        self.prune(now_ms);
        self.recent_reopens_mono_ms.len() < REOPEN_BURST
    }

    pub fn next(&mut self, now_ms: u64) -> Option<Duration> {
        orbist_trace::skip!(
            "Reopens::next is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
        );
        let quiet_ms = u64::try_from(REOPEN_QUIET.as_millis()).unwrap_or(u64::MAX);
        if !self.has_budget(now_ms) {
            return None;
        }
        self.recent_reopens_mono_ms.push_back(now_ms);
        self.wait = match self.last_reopen_mono_ms {
            Some(last) if now_ms.saturating_sub(last) < quiet_ms => {
                self.wait.saturating_mul(2).clamp(REOPEN_FIRST, REOPEN_MAX)
            }
            _ => REOPEN_FIRST,
        };
        self.last_reopen_mono_ms = Some(now_ms);
        Some(self.wait)
    }

    pub fn reset(&mut self) {
        orbist_trace::skip!(
            "Reopens::reset is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
        );
        self.wait = Duration::ZERO;
        self.last_reopen_mono_ms = None;
        self.recent_reopens_mono_ms.clear();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum WakeReason {
    ApplicationActive,
    SleepResume,
    LongResume,
    ClockJump,
    NetworkChanged,
    ApplicationFocused,
    CredentialsChanged,
}

#[must_use]
pub const fn resets_retry_backoff(reason: WakeReason) -> bool {
    orbist_trace::skip!(
        "resets_retry_backoff is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    matches!(
        reason,
        WakeReason::ApplicationActive
            | WakeReason::SleepResume
            | WakeReason::LongResume
            | WakeReason::ClockJump
            | WakeReason::NetworkChanged
    )
}

#[must_use]
pub const fn reaches_retry_owner(reason: WakeReason) -> bool {
    orbist_trace::skip!(
        "reaches_retry_owner is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    !matches!(reason, WakeReason::ApplicationFocused)
}

#[must_use]
pub const fn probe_timeout(reason: WakeReason, fast_route: bool) -> Option<Duration> {
    orbist_trace::skip!(
        "probe_timeout is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    match reason {
        WakeReason::ApplicationActive => Some(CONNECTION_PROBE_TIMEOUT),
        WakeReason::LongResume => {
            if fast_route {
                Some(LONG_RESUME_PROBE_TIMEOUT)
            } else {
                Some(LONG_RESUME_REMOTE_PROBE_TIMEOUT)
            }
        }
        WakeReason::SleepResume | WakeReason::ClockJump | WakeReason::NetworkChanged => {
            if fast_route {
                Some(QUICK_CONNECTION_PROBE_TIMEOUT)
            } else {
                Some(CONNECTION_PROBE_TIMEOUT)
            }
        }
        WakeReason::ApplicationFocused | WakeReason::CredentialsChanged => None,
    }
}

#[must_use]
pub fn detect_clock_jump(
    previous_wall_ms: u64,
    current_wall_ms: u64,
    elapsed_monotonic: Duration,
    threshold: Duration,
) -> Option<WakeReason> {
    orbist_trace::skip!(
        "detect_clock_jump is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    let threshold_ms = u64::try_from(threshold.as_millis()).unwrap_or(u64::MAX);
    let mono_ms = u64::try_from(elapsed_monotonic.as_millis()).unwrap_or(u64::MAX);
    classify_jump(previous_wall_ms, current_wall_ms, mono_ms, threshold_ms)
}

fn classify_jump(
    previous_wall_ms: u64,
    current_wall_ms: u64,
    mono_ms: u64,
    threshold_ms: u64,
) -> Option<WakeReason> {
    orbist_trace::skip!("Classifies bounded millisecond drift for the retry owner");
    let wall_delta_ms = i128::from(current_wall_ms) - i128::from(previous_wall_ms);
    let drift_ms = wall_delta_ms - i128::from(mono_ms);
    if drift_ms.abs() < i128::from(threshold_ms) {
        return None;
    }
    if drift_ms < 0 {
        return Some(WakeReason::ClockJump);
    }
    let long_resume_ms = i128::from(u64::try_from(STABLE_RUN.as_millis()).unwrap_or(u64::MAX));
    if drift_ms >= long_resume_ms {
        Some(WakeReason::LongResume)
    } else {
        Some(WakeReason::SleepResume)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryDecision {
    pub delay: Duration,
    pub burst_capped: bool,
    pub was_stable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeAction {
    Ignore,
    ProbePath { timeout: Duration },
    RetryNow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum ProbeOutcome {
    Alive,
    Dead,
    Inconclusive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeAction {
    KeepPath,
    ReplacePath(RetryDecision),
}

fn jitter_between(min: Duration, max: Duration, random: f64) -> Duration {
    orbist_trace::skip!(
        "jitter_between is a deterministic or low-level step of the path scheduling and its owning caller records the resulting state change"
    );
    let r = if random.is_nan() {
        0.0
    } else {
        random.clamp(0.0, 1.0)
    };
    let min_ms = min.as_secs_f64() * 1_000.0;
    let span_ms = max.saturating_sub(min).as_secs_f64() * 1_000.0;
    Duration::from_secs_f64((min_ms + span_ms * r).round() / 1_000.0)
}

#[derive(Debug, Clone)]
pub struct PeerRetryOwner {
    failures: u32,
    reopens: Reopens,
    connected_at_mono_ms: Option<u64>,
    probe_pending: bool,
    stable_run: Duration,
}

impl Default for PeerRetryOwner {
    fn default() -> Self {
        orbist_trace::skip!(
            "<PeerRetryOwner as Default>::default only constructs a path scheduling value with no transition to record"
        );
        Self::new()
    }
}

impl PeerRetryOwner {
    #[must_use]
    pub fn new() -> Self {
        orbist_trace::skip!(
            "PeerRetryOwner::new only constructs a path scheduling value with no transition to record"
        );
        Self::with_stable_run(STABLE_RUN)
    }

    #[must_use]
    pub fn with_stable_run(stable_run: Duration) -> Self {
        orbist_trace::skip!(
            "PeerRetryOwner::with_stable_run only constructs a path scheduling value with no transition to record"
        );
        Self {
            failures: 0,
            reopens: Reopens::default(),
            connected_at_mono_ms: None,
            probe_pending: false,
            stable_run,
        }
    }

    #[must_use]
    pub const fn failures(&self) -> u32 {
        orbist_trace::skip!(
            "PeerRetryOwner::failures is a read-only or arithmetic helper for the path scheduling; its caller records any transition"
        );
        self.failures
    }

    #[must_use]
    pub const fn is_connected(&self) -> bool {
        orbist_trace::skip!(
            "PeerRetryOwner::is_connected is a read-only or arithmetic helper for the path scheduling; its caller records any transition"
        );
        self.connected_at_mono_ms.is_some()
    }

    #[must_use]
    pub const fn is_probing(&self) -> bool {
        orbist_trace::skip!(
            "PeerRetryOwner::is_probing is a read-only or arithmetic helper for the path scheduling; its caller records any transition"
        );
        self.probe_pending
    }

    pub fn on_connected(&mut self, now_ms: u64) {
        orbist_trace::event!("remote.retry.connected");
        self.connected_at_mono_ms = Some(now_ms);
        self.probe_pending = false;
    }

    pub fn on_dial_failure(&mut self, random: f64) -> RetryDecision {
        orbist_trace::event!("remote.retry.dial_failed", "failures": self.failures);
        self.connected_at_mono_ms = None;
        self.probe_pending = false;
        let step = f64::from(self.failures);
        self.failures = self.failures.saturating_add(1);
        RetryDecision {
            delay: retry_delay(step, random, false),
            burst_capped: false,
            was_stable: false,
        }
    }

    pub fn on_disconnected(&mut self, now_ms: u64, random: f64) -> RetryDecision {
        orbist_trace::event!("remote.retry.disconnected", "failures": self.failures, "connected": self.connected_at_mono_ms.is_some());
        self.probe_pending = false;
        let ran = self
            .connected_at_mono_ms
            .take()
            .map_or(Duration::ZERO, |since| {
                Duration::from_millis(now_ms.saturating_sub(since))
            });
        if ran >= self.stable_run {
            self.failures = 0;
            self.reopens.reset();
            let _ = self.reopens.next(now_ms);
            return RetryDecision {
                delay: established_reconnect_delay(random),
                burst_capped: false,
                was_stable: true,
            };
        }
        let step = f64::from(self.failures);
        self.failures = self.failures.saturating_add(1);
        self.reopen(now_ms, retry_delay(step, random, false), random)
    }

    fn reopen(&mut self, now_ms: u64, backoff: Duration, random: f64) -> RetryDecision {
        orbist_trace::event!("remote.retry.reopen_scheduled", "backoff_s": backoff.as_secs_f64());
        if let Some(reopen_wait) = self.reopens.next(now_ms) {
            RetryDecision {
                delay: backoff.max(reopen_wait),
                burst_capped: false,
                was_stable: false,
            }
        } else {
            let burst_floor = jitter_between(BURST_PAUSE_MAX / 2, BURST_PAUSE_MAX, random);
            RetryDecision {
                delay: backoff.max(burst_floor),
                burst_capped: true,
                was_stable: false,
            }
        }
    }

    pub fn on_wake(&mut self, reason: WakeReason, fast_route: bool, now_ms: u64) -> WakeAction {
        orbist_trace::event!("remote.retry.wake", "connected": self.connected_at_mono_ms.is_some(), "fast_route": fast_route);
        if !reaches_retry_owner(reason) {
            return WakeAction::Ignore;
        }
        if self.connected_at_mono_ms.is_some() {
            if let Some(timeout) = probe_timeout(reason, fast_route) {
                self.probe_pending = true;
                return WakeAction::ProbePath { timeout };
            }
            return WakeAction::Ignore;
        }
        if resets_retry_backoff(reason) && self.reopens.has_budget(now_ms) {
            self.failures = 0;
            return WakeAction::RetryNow;
        }
        WakeAction::Ignore
    }

    pub fn on_probe_result(
        &mut self,
        now_ms: u64,
        outcome: ProbeOutcome,
        random: f64,
    ) -> ProbeAction {
        orbist_trace::event!("remote.retry.probe_result", "dead": outcome == ProbeOutcome::Dead);
        self.probe_pending = false;
        if outcome != ProbeOutcome::Dead {
            return ProbeAction::KeepPath;
        }
        ProbeAction::ReplacePath(self.on_disconnected(now_ms, random))
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    #[kani::unwind(3)]
    fn reopens_prune__rolling_window_keeps_the_exact_boundary() {
        let then = kani::any::<u64>();
        let now = kani::any::<u64>();
        let mut reopens = Reopens::default();
        reopens.recent_reopens_mono_ms.push_back(then);
        reopens.prune(now);
        assert_eq!(
            reopens.recent_reopens_mono_ms.is_empty(),
            now > then.saturating_add(60_000)
        );
        kani::cover!(now.checked_sub(then) == Some(60_000));
        kani::cover!(now < then);
    }

    #[kani::proof]
    #[kani::unwind(9)]
    fn reopens_has_budget__ninth_attempt_requires_an_expired_entry() {
        let then = kani::any::<u64>();
        let now = kani::any::<u64>();
        let mut reopens = Reopens {
            recent_reopens_mono_ms: [then; 8].into(),
            ..Reopens::default()
        };
        assert_eq!(reopens.has_budget(now), now.saturating_sub(then) > 60_000);
        kani::cover!(now.checked_sub(then) == Some(60_001));
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn reopens_next__back_off_and_restart_after_quiet() {
        let first = kani::any::<u64>();
        let now = kani::any::<u64>();
        let mut reopens = Reopens::default();
        assert_eq!(reopens.next(first), Some(Duration::from_millis(250)));
        let second = reopens.next(now).unwrap();
        let gap = now.saturating_sub(first);
        assert_eq!(second.as_millis(), if gap < 30_000 { 500 } else { 250 });
        kani::cover!(gap == 30_000);
        kani::cover!(now == u64::MAX && first == now);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn reopens_next__delay_never_exceeds_four_seconds() {
        let mut reopens = Reopens {
            last_reopen_mono_ms: Some(0),
            wait: Duration::from_millis(kani::any()),
            ..Reopens::default()
        };
        let delay = reopens.next(0).unwrap().as_millis();
        assert!((250..=4000).contains(&delay));
        kani::cover!(delay == 4000);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn reopens_reset__forget_delay_and_attempts() {
        let mut reopens = Reopens::default();
        let now = kani::any();
        let _ = reopens.next(now);
        reopens.reset();
        assert_eq!(reopens.wait, Duration::ZERO);
        assert_eq!(reopens.last_reopen_mono_ms, None);
        assert!(reopens.recent_reopens_mono_ms.is_empty());
        assert_eq!(reopens.next(now), Some(Duration::from_millis(250)));
    }

    #[kani::proof]
    fn resets_retry_backoff__focus_and_credentials_do_not_restart_backoff() {
        let reason = kani::any();
        assert_eq!(
            super::resets_retry_backoff(reason),
            !matches!(
                reason,
                WakeReason::ApplicationFocused | WakeReason::CredentialsChanged
            )
        );
    }

    #[kani::proof]
    fn reaches_retry_owner__focus_does_not_wake_the_owner() {
        let reason = kani::any();
        assert_eq!(
            super::reaches_retry_owner(reason),
            reason != WakeReason::ApplicationFocused
        );
    }

    #[kani::proof]
    fn probe_timeout__fast_local_and_remote_windows() {
        let reason = kani::any();
        let fast = kani::any();
        let timeout = super::probe_timeout(reason, fast).map(|d| d.as_millis());
        match reason {
            WakeReason::ApplicationFocused | WakeReason::CredentialsChanged => {
                assert!(timeout.is_none());
            }
            WakeReason::ApplicationActive => assert_eq!(timeout, Some(15_000)),
            WakeReason::LongResume => assert_eq!(timeout, Some(if fast { 1500 } else { 5000 })),
            _ => assert_eq!(timeout, Some(if fast { 3000 } else { 15_000 })),
        }
    }

    #[kani::proof]
    fn detect_clock_jump__fractional_and_saturated_durations() {
        let now = kani::any();
        let past = kani::any();
        let observed = super::detect_clock_jump(
            past,
            now,
            Duration::from_micros(1_999),
            CLOCK_JUMP_THRESHOLD,
        );
        assert_eq!(observed, super::classify_jump(past, now, 1, 5000));
        assert_eq!(
            super::detect_clock_jump(past, now, Duration::MAX, CLOCK_JUMP_THRESHOLD),
            super::classify_jump(past, now, u64::MAX, 5000)
        );
    }

    #[kani::proof]
    fn classify_jump__clock_direction_and_inclusive_thresholds() {
        let past = kani::any();
        let now = kani::any();
        let elapsed = kani::any::<u64>();
        let reason = super::classify_jump(past, now, elapsed, 5_000);
        let expected = u128::from(past) + u128::from(elapsed);
        let actual = u128::from(now);
        if actual + 5000 <= expected {
            assert_eq!(reason, Some(WakeReason::ClockJump));
        } else if actual >= expected + 60000 {
            assert_eq!(reason, Some(WakeReason::LongResume));
        } else if actual >= expected + 5000 {
            assert_eq!(reason, Some(WakeReason::SleepResume));
        } else {
            assert!(reason.is_none());
        }
        kani::cover!(expected > u128::from(u64::MAX));
        kani::cover!(actual == expected + 60_000);
    }

    #[kani::proof]
    fn peer_retry_owner_new__cold_start() {
        let owner = PeerRetryOwner::new();
        assert!(!owner.is_connected());
        assert!(!owner.is_probing());
        assert_eq!(owner.failures(), 0);
        assert_eq!(owner.stable_run, Duration::from_secs(60));
    }

    #[kani::proof]
    fn peer_retry_owner_on_connected__stability_requires_time() {
        let mut owner = PeerRetryOwner::new();
        let failures = kani::any();
        let now = kani::any();
        owner.failures = failures;
        owner.probe_pending = kani::any();
        owner.on_connected(now);
        assert_eq!(owner.connected_at_mono_ms, Some(now));
        assert!(!owner.is_probing());
        assert_eq!(owner.failures(), failures);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn peer_retry_owner_on_wake__probe_live_path_or_retry_disconnected_owner() {
        let mut owner = PeerRetryOwner::new();
        let connected = kani::any();
        let reason = kani::any();
        let fast = kani::any();
        let failures = kani::any();
        owner.failures = failures;
        if connected {
            owner.on_connected(kani::any());
        }
        let action = owner.on_wake(reason, fast, kani::any());
        let expected = match super::probe_timeout(reason, fast) {
            None => WakeAction::Ignore,
            Some(timeout) if connected => WakeAction::ProbePath { timeout },
            _ => WakeAction::RetryNow,
        };
        assert_eq!(action, expected);
        assert_eq!(
            owner.is_probing(),
            matches!(expected, WakeAction::ProbePath { .. })
        );
        assert_eq!(
            owner.failures(),
            if expected == WakeAction::RetryNow {
                0
            } else {
                failures
            }
        );
        assert_eq!(owner.is_connected(), connected);
    }

    #[kani::proof]
    #[kani::unwind(9)]
    fn peer_retry_owner_on_wake__burst_limit_survives_wake() {
        let mut owner = PeerRetryOwner::new();
        let now = kani::any();
        owner.reopens.recent_reopens_mono_ms = [now; 8].into();
        owner.failures = u32::MAX;
        assert_eq!(
            owner.on_wake(kani::any(), kani::any(), now),
            WakeAction::Ignore
        );
        assert_eq!(owner.failures(), u32::MAX);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn peer_retry_owner_on_probe_result__only_dead_paths_are_replaced() {
        let mut owner = PeerRetryOwner::new();
        let start = kani::any::<u64>();
        let outcome = kani::any();
        owner.on_connected(start);
        owner.probe_pending = true;
        let action = owner.on_probe_result(start, outcome, 0.0);
        assert_eq!(
            matches!(action, ProbeAction::ReplacePath(_)),
            outcome == ProbeOutcome::Dead
        );
        assert_eq!(owner.is_connected(), outcome != ProbeOutcome::Dead);
        assert!(!owner.is_probing());
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn peer_retry_owner_on_disconnected__a_stable_run_resets_the_failure_burst() {
        let mut owner = PeerRetryOwner::new();
        owner.failures = u32::MAX;
        let start = kani::any::<u64>();
        let now = kani::any::<u64>();
        owner.on_connected(start);
        let decision = owner.on_disconnected(now, 0.0);
        let stable = now.saturating_sub(start) >= 60_000;
        assert_eq!(decision.was_stable, stable);
        assert_eq!(owner.failures(), if stable { 0 } else { u32::MAX });
        assert!(!owner.is_connected() && !owner.is_probing());
        kani::cover!(now.checked_sub(start) == Some(60_000));
        kani::cover!(now < start);
    }
}
