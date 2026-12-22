/// Duration after which a pending Stop request escalates to "Still running" with Retry.
pub const STOP_PENDING_TIMEOUT_MS: u64 = 10_000;

/// Guard window after a stop lands so a double-click cannot accidentally hit Continue.
pub const STOP_LANDED_GUARD_MS: u64 = 500;

/// Pure UI lifecycle phase for a single task's Stop control.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StopPhase {
    #[default]
    Idle,
    Stopping,
    StoppedLanded,
    StillRunning,
}

/// Known membership and reachability state of a paired worker device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FleetWorkerState {
    Unknown,
    Revoked,
    Offline,
    Online,
}

/// Truthful outcome classification when stopping a task assigned to a paired worker device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FleetStopDisposition {
    /// Queued assignment was never offered to the worker; withdrawal prevents it from starting.
    StoppedBeforeStart,
    /// Worker is online and the stop order is recorded; waiting for worker confirmation.
    StopRequested,
    /// Worker is offline/stale/unreachable; stop order is queued for reconnect, not confirmed.
    DeviceUnreachable,
    /// Worker is revoked; cannot deliver a stop order to it.
    DeviceRevoked,
    /// Worker record is missing from coordinator membership.
    DeviceUnknown,
    /// Coordinator refused to record the stop order.
    Refused,
}

/// Exact attempt identity guard: a stop aimed at a finished attempt never affects a newer one.
#[must_use]
pub fn attempt_matches(requested: &str, live: &str) -> bool {
    orbist_trace::skip!("Pure exact-match attempt guard");
    !requested.is_empty() && !live.is_empty() && requested == live
}

/// Classify the truthful result of requesting a stop on a fleet-assigned task.
#[must_use]
pub const fn classify_fleet_stop(
    worker: FleetWorkerState,
    offered: bool,
    stop_accepted: bool,
) -> FleetStopDisposition {
    orbist_trace::skip!("Pure classification for fleet stop outcome");
    match worker {
        FleetWorkerState::Unknown => return FleetStopDisposition::DeviceUnknown,
        FleetWorkerState::Revoked => return FleetStopDisposition::DeviceRevoked,
        FleetWorkerState::Offline | FleetWorkerState::Online => {}
    }
    if !stop_accepted {
        return FleetStopDisposition::Refused;
    }
    if !offered {
        return FleetStopDisposition::StoppedBeforeStart;
    }
    match worker {
        FleetWorkerState::Offline => FleetStopDisposition::DeviceUnreachable,
        FleetWorkerState::Online => FleetStopDisposition::StopRequested,
        FleetWorkerState::Unknown | FleetWorkerState::Revoked => unreachable!(),
    }
}

/// Advance a task's Stop control phase based on current workspace state and elapsed wait.
#[must_use]
pub const fn stop_phase_transition(
    current: StopPhase,
    is_active: bool,
    stop_requested: bool,
    elapsed_ms: u64,
    attempt_changed: bool,
) -> StopPhase {
    orbist_trace::skip!("Pure Stop button phase state machine");
    if attempt_changed {
        return if is_active && stop_requested {
            StopPhase::Stopping
        } else {
            StopPhase::Idle
        };
    }
    match current {
        StopPhase::Idle => {
            if is_active && stop_requested {
                StopPhase::Stopping
            } else {
                StopPhase::Idle
            }
        }
        StopPhase::Stopping => {
            if !is_active {
                StopPhase::StoppedLanded
            } else if elapsed_ms >= STOP_PENDING_TIMEOUT_MS {
                StopPhase::StillRunning
            } else {
                StopPhase::Stopping
            }
        }
        StopPhase::StillRunning => {
            if is_active {
                StopPhase::StillRunning
            } else {
                StopPhase::StoppedLanded
            }
        }
        StopPhase::StoppedLanded => {
            if is_active {
                StopPhase::Idle
            } else {
                StopPhase::StoppedLanded
            }
        }
    }
}

/// Returns true only after the post-stop click guard elapses so repeated Stop clicks
/// cannot immediately trigger Continue.
#[must_use]
pub const fn continue_click_allowed(elapsed_since_landed_ms: u64) -> bool {
    orbist_trace::skip!("Pure click-guard timing check");
    elapsed_since_landed_ms >= STOP_LANDED_GUARD_MS
}

/// Summarize per-task outcomes into `(stopped, stop_requested, failed)` without dropping or
/// double-counting any entry.
#[must_use]
pub fn summarize_outcomes(outcomes: &[u8]) -> (usize, usize, usize) {
    orbist_trace::skip!("Pure outcome aggregation over bounded codes");
    let mut stopped = 0usize;
    let mut requested = 0usize;
    let mut failed = 0usize;
    for &code in outcomes {
        match code {
            0 => stopped += 1,
            1 => requested += 1,
            _ => failed += 1,
        }
    }
    (stopped, requested, failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attempt_guard_requires_nonempty_exact_match() {
        assert!(attempt_matches("task:100:2", "task:100:2"));
        assert!(!attempt_matches("task:100:1", "task:100:2"));
        assert!(!attempt_matches("task:100:1", "task:100:10"));
        assert!(!attempt_matches("", ""));
        assert!(!attempt_matches("", "1"));
        assert!(!attempt_matches("1", ""));
    }

    #[test]
    fn fleet_stop_reports_unreachable_and_revoked_truthfully() {
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Unknown, true, false),
            FleetStopDisposition::DeviceUnknown
        );
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Revoked, true, true),
            FleetStopDisposition::DeviceRevoked
        );
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Online, true, false),
            FleetStopDisposition::Refused
        );
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Offline, false, true),
            FleetStopDisposition::StoppedBeforeStart
        );
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Offline, true, true),
            FleetStopDisposition::DeviceUnreachable
        );
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Online, true, true),
            FleetStopDisposition::StopRequested
        );
    }

    #[test]
    fn stop_phase_resets_on_new_attempt_and_times_out_at_ten_seconds() {
        assert_eq!(
            stop_phase_transition(StopPhase::Stopping, true, false, 0, true),
            StopPhase::Idle
        );
        assert_eq!(
            stop_phase_transition(StopPhase::Stopping, true, true, 9_999, false),
            StopPhase::Stopping
        );
        assert_eq!(
            stop_phase_transition(StopPhase::Stopping, true, true, 10_000, false),
            StopPhase::StillRunning
        );
        assert_eq!(
            stop_phase_transition(StopPhase::Stopping, false, true, 500, false),
            StopPhase::StoppedLanded
        );
        assert_eq!(
            stop_phase_transition(StopPhase::StillRunning, false, true, 12_000, false),
            StopPhase::StoppedLanded
        );
        assert_eq!(
            stop_phase_transition(StopPhase::StoppedLanded, true, false, 0, false),
            StopPhase::Idle
        );
    }

    #[test]
    fn continue_guard_blocks_early_repeat_clicks() {
        assert!(!continue_click_allowed(0));
        assert!(!continue_click_allowed(499));
        assert!(continue_click_allowed(500));
        assert!(continue_click_allowed(2_000));
    }

    #[test]
    fn summary_counts_partition_all_outcomes() {
        let outcomes = [0, 1, 2, 0, 2, 2];
        let (stopped, requested, failed) = summarize_outcomes(&outcomes);
        assert_eq!((stopped, requested, failed), (2, 1, 3));
        assert_eq!(stopped + requested + failed, outcomes.len());
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    fn attempt_matches_is_exact_and_nonempty() {
        orbist_trace::skip!("Bounded Kani proof harness");
        let a: u8 = kani::any();
        let b: u8 = kani::any();
        kani::assume(a <= 3 && b <= 3);
        let values = ["", "1", "10", "2"];
        let left = values[a as usize];
        let right = values[b as usize];
        let matched = attempt_matches(left, right);
        kani::cover!(matched, "exact nonempty match allowed");
        kani::cover!(
            !matched && !left.is_empty() && !right.is_empty(),
            "mismatched attempt refused"
        );
        kani::cover!(left.is_empty() || right.is_empty(), "empty attempt refused");
        kani::assert(
            matched == (!left.is_empty() && left == right),
            "only identical non-empty attempts match",
        );
    }

    #[kani::proof]
    fn fleet_stop_never_reports_unreachable_or_revoked_as_stopped() {
        orbist_trace::skip!("Bounded Kani proof harness");
        let state_idx: u8 = kani::any();
        kani::assume(state_idx < 4);
        let worker = [
            FleetWorkerState::Unknown,
            FleetWorkerState::Revoked,
            FleetWorkerState::Offline,
            FleetWorkerState::Online,
        ][state_idx as usize];
        let offered: bool = kani::any();
        let stop_accepted: bool = kani::any();
        let disposition = classify_fleet_stop(worker, offered, stop_accepted);
        kani::cover!(
            disposition == FleetStopDisposition::DeviceUnknown,
            "unknown device refused"
        );
        kani::cover!(
            disposition == FleetStopDisposition::DeviceRevoked,
            "revoked device refused"
        );
        kani::cover!(
            disposition == FleetStopDisposition::DeviceUnreachable,
            "unreachable device reported"
        );
        kani::cover!(
            disposition == FleetStopDisposition::StoppedBeforeStart,
            "unoffered order stopped"
        );
        kani::cover!(
            disposition == FleetStopDisposition::StopRequested,
            "online worker requested"
        );
        kani::cover!(
            disposition == FleetStopDisposition::Refused,
            "refused stop reported"
        );
        if offered && (worker != FleetWorkerState::Online || !stop_accepted) {
            kani::assert(
                disposition != FleetStopDisposition::StoppedBeforeStart,
                "an offered attempt on an unreachable, revoked, unknown or refused worker is never reported stopped",
            );
        }
        if worker == FleetWorkerState::Offline && offered && stop_accepted {
            kani::assert(
                disposition == FleetStopDisposition::DeviceUnreachable,
                "offline worker with offered task reports DeviceUnreachable",
            );
        }
    }

    #[kani::proof]
    fn stop_phase_never_bleeds_across_attempts_and_escalates_at_deadline() {
        orbist_trace::skip!("Bounded Kani proof harness");
        let phase_idx: u8 = kani::any();
        kani::assume(phase_idx < 4);
        let current = [
            StopPhase::Idle,
            StopPhase::Stopping,
            StopPhase::StoppedLanded,
            StopPhase::StillRunning,
        ][phase_idx as usize];
        let is_active: bool = kani::any();
        let stop_requested: bool = kani::any();
        let elapsed_ms: u64 = kani::any();
        kani::assume(elapsed_ms <= 20_000);
        let attempt_changed: bool = kani::any();
        let next = stop_phase_transition(
            current,
            is_active,
            stop_requested,
            elapsed_ms,
            attempt_changed,
        );
        kani::cover!(
            attempt_changed && next == StopPhase::Idle,
            "new attempt resets stale phase"
        );
        kani::cover!(
            next == StopPhase::StillRunning,
            "timeout escalates to StillRunning"
        );
        kani::cover!(
            next == StopPhase::StoppedLanded,
            "inactive settles to StoppedLanded"
        );
        if attempt_changed && !stop_requested {
            kani::assert(next == StopPhase::Idle, "changed attempt resets to Idle");
        }
        if current == StopPhase::Stopping
            && !attempt_changed
            && is_active
            && elapsed_ms >= STOP_PENDING_TIMEOUT_MS
        {
            kani::assert(
                next == StopPhase::StillRunning,
                "stopping past deadline escalates to StillRunning",
            );
        }
        if !is_active
            && (current == StopPhase::Stopping || current == StopPhase::StillRunning)
            && !attempt_changed
        {
            kani::assert(
                next == StopPhase::StoppedLanded,
                "stopped task settles to StoppedLanded",
            );
        }
    }

    #[kani::proof]
    fn continue_guard_enforces_minimum_delay() {
        orbist_trace::skip!("Bounded Kani proof harness");
        let elapsed: u64 = kani::any();
        let allowed = continue_click_allowed(elapsed);
        kani::cover!(!allowed, "early click blocked");
        kani::cover!(allowed, "late click allowed");
        kani::assert(
            allowed == (elapsed >= STOP_LANDED_GUARD_MS),
            "continue click allowed only at or after guard window",
        );
    }

    #[kani::proof]
    fn summarize_outcomes_preserves_total() {
        orbist_trace::skip!("Bounded Kani proof harness");
        let a: u8 = kani::any();
        let b: u8 = kani::any();
        let c: u8 = kani::any();
        kani::assume(a <= 3 && b <= 3 && c <= 3);
        let outcomes = [a, b, c];
        let (stopped, requested, failed) = summarize_outcomes(&outcomes);
        kani::cover!(failed > 0, "failure counted");
        kani::cover!(requested > 0, "pending stop counted");
        kani::cover!(stopped > 0, "confirmed stop counted");
        kani::assert(
            stopped + requested + failed == outcomes.len(),
            "every task outcome is counted exactly once",
        );
    }
}
