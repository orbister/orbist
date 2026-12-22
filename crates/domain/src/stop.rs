/// Duration after which a pending Stop request escalates to "Still running" with Retry.
pub const STOP_PENDING_TIMEOUT_MS: u64 = 10_000;

/// Guard window after a stop lands so a double-click cannot accidentally hit Continue.
pub const STOP_LANDED_GUARD_MS: u64 = 500;

/// Short fixed grace period between a polite stop (`SIGTERM`) and forced termination (`SIGKILL`).
pub const STOP_GRACE_PERIOD_MS: u64 = 2_000;

/// Pure UI lifecycle phase for a single task's Stop control.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StopPhase {
    #[default]
    Idle,
    Stopping,
    StoppedLanded,
    StillRunning,
}

/// Canonical task state for Stop eligibility and terminal truthfulness.
///
/// One list of stoppable states drives the Stop button, Stop all count, search entry,
/// and coordinator service: `Queued`, `Blocked` (held), `Asking`, and `Working`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStopState {
    Queued,
    Blocked,
    Asking,
    Working,
    StoppedFinal,
    Landed,
    FailedOther,
}

impl TaskStopState {
    /// Returns true if a task in this state may be stopped by the user.
    ///
    /// Covers queued, blocked/held, waiting, asking, between-turns, and working tasks.
    #[must_use]
    pub const fn is_stoppable(self) -> bool {
        orbist_trace::skip!("Pure canonical stoppable-state check");
        matches!(
            self,
            Self::Queued | Self::Blocked | Self::Asking | Self::Working
        )
    }

    /// Returns true only for a confirmed final stopped state.
    #[must_use]
    pub const fn is_final_stopped(self) -> bool {
        orbist_trace::skip!("Pure confirmed final-stopped predicate");
        matches!(self, Self::StoppedFinal)
    }
}

/// Canonical report outcome code matching `StopOutcomeKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopOutcomeCode {
    Stopped = 0,
    StopRequested = 1,
    Failed = 2,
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
    /// Queued assignment was never offered to the worker AND was finalized in the same transaction.
    StoppedBeforeStart,
    /// Stop order is recorded and waiting for confirmation; work is NOT confirmed stopped.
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
///
/// `StoppedBeforeStart` is returned ONLY when the assignment was never offered, the stop
/// was accepted, AND the coordinator confirmed the assignment is now in a final state.
/// If it was not finalized (or cannot be known), report `StopRequested` instead of `Stopped`.
#[must_use]
pub const fn classify_fleet_stop(
    worker: FleetWorkerState,
    offered: bool,
    stop_accepted: bool,
    finalized: bool,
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
    if !offered && finalized {
        return FleetStopDisposition::StoppedBeforeStart;
    }
    if !offered {
        return FleetStopDisposition::StopRequested;
    }
    match worker {
        FleetWorkerState::Offline => FleetStopDisposition::DeviceUnreachable,
        FleetWorkerState::Online => FleetStopDisposition::StopRequested,
        FleetWorkerState::Unknown | FleetWorkerState::Revoked => unreachable!(),
    }
}

/// Classify a stop report outcome strictly from the task's actual state.
///
/// Returns `StopOutcomeCode::Stopped` ONLY when `state == TaskStopState::StoppedFinal`.
/// Landed, failed, queued, blocked, asking, and working tasks never report `Stopped`.
#[must_use]
pub const fn report_outcome_for_state(
    state: TaskStopState,
    stop_requested: bool,
) -> StopOutcomeCode {
    orbist_trace::skip!("Pure truthful stop-outcome classification");
    match state {
        TaskStopState::StoppedFinal => StopOutcomeCode::Stopped,
        TaskStopState::Queued
        | TaskStopState::Blocked
        | TaskStopState::Asking
        | TaskStopState::Working => {
            if stop_requested {
                StopOutcomeCode::StopRequested
            } else {
                StopOutcomeCode::Failed
            }
        }
        TaskStopState::Landed | TaskStopState::FailedOther => StopOutcomeCode::Failed,
    }
}

/// Advance a task's Stop control phase based on current workspace state and elapsed wait.
///
/// Only a confirmed `TaskStopState::StoppedFinal` enters or stays in `StopPhase::StoppedLanded`.
/// Landed, failed, re-queued, blocked, asking, and working tasks keep their own state.
#[must_use]
pub const fn stop_phase_transition(
    current: StopPhase,
    state: TaskStopState,
    stop_requested: bool,
    elapsed_ms: u64,
    attempt_changed: bool,
) -> StopPhase {
    orbist_trace::skip!("Pure Stop button phase state machine");
    let is_stoppable = state.is_stoppable();
    let is_stopped = state.is_final_stopped();
    if attempt_changed {
        return if is_stoppable && stop_requested {
            StopPhase::Stopping
        } else {
            StopPhase::Idle
        };
    }
    match current {
        StopPhase::Idle => {
            if is_stoppable && stop_requested {
                StopPhase::Stopping
            } else {
                StopPhase::Idle
            }
        }
        StopPhase::Stopping => {
            if is_stopped {
                StopPhase::StoppedLanded
            } else if !is_stoppable {
                StopPhase::Idle
            } else if elapsed_ms >= STOP_PENDING_TIMEOUT_MS {
                StopPhase::StillRunning
            } else {
                StopPhase::Stopping
            }
        }
        StopPhase::StillRunning => {
            if is_stopped {
                StopPhase::StoppedLanded
            } else if is_stoppable {
                StopPhase::StillRunning
            } else {
                StopPhase::Idle
            }
        }
        StopPhase::StoppedLanded => {
            if is_stopped {
                StopPhase::StoppedLanded
            } else {
                StopPhase::Idle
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
pub fn summarize_outcomes(outcomes: &[StopOutcomeCode]) -> (usize, usize, usize) {
    orbist_trace::skip!("Pure outcome aggregation over typed codes");
    let mut stopped = 0usize;
    let mut requested = 0usize;
    let mut failed = 0usize;
    for &code in outcomes {
        match code {
            StopOutcomeCode::Stopped => stopped += 1,
            StopOutcomeCode::StopRequested => requested += 1,
            StopOutcomeCode::Failed => failed += 1,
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
    fn stoppable_states_include_queued_blocked_asking_and_working_only() {
        assert!(TaskStopState::Queued.is_stoppable());
        assert!(TaskStopState::Blocked.is_stoppable());
        assert!(TaskStopState::Asking.is_stoppable());
        assert!(TaskStopState::Working.is_stoppable());
        assert!(!TaskStopState::StoppedFinal.is_stoppable());
        assert!(!TaskStopState::Landed.is_stoppable());
        assert!(!TaskStopState::FailedOther.is_stoppable());
    }

    #[test]
    fn fleet_stop_reports_stopped_only_when_unoffered_and_finalized() {
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Unknown, true, false, false),
            FleetStopDisposition::DeviceUnknown
        );
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Revoked, true, true, true),
            FleetStopDisposition::DeviceRevoked
        );
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Online, true, false, false),
            FleetStopDisposition::Refused
        );
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Offline, false, true, true),
            FleetStopDisposition::StoppedBeforeStart
        );
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Online, false, true, false),
            FleetStopDisposition::StopRequested
        );
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Offline, false, true, false),
            FleetStopDisposition::StopRequested
        );
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Offline, true, true, false),
            FleetStopDisposition::DeviceUnreachable
        );
        assert_eq!(
            classify_fleet_stop(FleetWorkerState::Online, true, true, false),
            FleetStopDisposition::StopRequested
        );
    }

    #[test]
    fn stop_phase_only_reports_stopped_for_confirmed_final_stopped_state() {
        assert_eq!(
            stop_phase_transition(StopPhase::Stopping, TaskStopState::Working, false, 0, true),
            StopPhase::Idle
        );
        assert_eq!(
            stop_phase_transition(
                StopPhase::Stopping,
                TaskStopState::Working,
                true,
                9_999,
                false
            ),
            StopPhase::Stopping
        );
        assert_eq!(
            stop_phase_transition(
                StopPhase::Stopping,
                TaskStopState::Working,
                true,
                10_000,
                false
            ),
            StopPhase::StillRunning
        );
        assert_eq!(
            stop_phase_transition(
                StopPhase::Stopping,
                TaskStopState::StoppedFinal,
                true,
                500,
                false
            ),
            StopPhase::StoppedLanded
        );
        assert_eq!(
            stop_phase_transition(
                StopPhase::StillRunning,
                TaskStopState::StoppedFinal,
                true,
                12_000,
                false
            ),
            StopPhase::StoppedLanded
        );
        // Landed, failed-other, and re-queued tasks must NEVER turn into StoppedLanded.
        assert_eq!(
            stop_phase_transition(StopPhase::Stopping, TaskStopState::Landed, true, 500, false),
            StopPhase::Idle
        );
        assert_eq!(
            stop_phase_transition(
                StopPhase::Stopping,
                TaskStopState::FailedOther,
                true,
                500,
                false
            ),
            StopPhase::Idle
        );
        assert_eq!(
            stop_phase_transition(
                StopPhase::StoppedLanded,
                TaskStopState::Queued,
                false,
                0,
                false
            ),
            StopPhase::Idle
        );
        assert_eq!(
            stop_phase_transition(
                StopPhase::StoppedLanded,
                TaskStopState::Landed,
                false,
                0,
                false
            ),
            StopPhase::Idle
        );
        assert_eq!(
            stop_phase_transition(
                StopPhase::StoppedLanded,
                TaskStopState::FailedOther,
                false,
                0,
                false
            ),
            StopPhase::Idle
        );
        assert_eq!(
            stop_phase_transition(
                StopPhase::StoppedLanded,
                TaskStopState::Working,
                false,
                0,
                false
            ),
            StopPhase::Idle
        );
    }

    #[test]
    fn report_outcome_is_stopped_only_for_final_stopped_state() {
        assert_eq!(
            report_outcome_for_state(TaskStopState::StoppedFinal, false),
            StopOutcomeCode::Stopped
        );
        assert_eq!(
            report_outcome_for_state(TaskStopState::StoppedFinal, true),
            StopOutcomeCode::Stopped
        );
        for state in [
            TaskStopState::Queued,
            TaskStopState::Blocked,
            TaskStopState::Asking,
            TaskStopState::Working,
            TaskStopState::Landed,
            TaskStopState::FailedOther,
        ] {
            assert_ne!(
                report_outcome_for_state(state, false),
                StopOutcomeCode::Stopped
            );
            assert_ne!(
                report_outcome_for_state(state, true),
                StopOutcomeCode::Stopped
            );
        }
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
        let outcomes = [
            StopOutcomeCode::Stopped,
            StopOutcomeCode::StopRequested,
            StopOutcomeCode::Failed,
            StopOutcomeCode::Stopped,
            StopOutcomeCode::Failed,
            StopOutcomeCode::Failed,
        ];
        let (stopped, requested, failed) = summarize_outcomes(&outcomes);
        assert_eq!((stopped, requested, failed), (2, 1, 3));
        assert_eq!(stopped + requested + failed, outcomes.len());
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    fn any_task_state() -> TaskStopState {
        let idx: u8 = kani::any();
        kani::assume(idx < 7);
        [
            TaskStopState::Queued,
            TaskStopState::Blocked,
            TaskStopState::Asking,
            TaskStopState::Working,
            TaskStopState::StoppedFinal,
            TaskStopState::Landed,
            TaskStopState::FailedOther,
        ][idx as usize]
    }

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
    fn stopped_is_only_reported_for_final_stopped_state() {
        orbist_trace::skip!("Bounded Kani proof harness");
        let state = any_task_state();
        let stop_requested: bool = kani::any();
        let outcome = report_outcome_for_state(state, stop_requested);
        kani::cover!(
            outcome == StopOutcomeCode::Stopped,
            "final stopped reports Stopped"
        );
        kani::cover!(
            outcome == StopOutcomeCode::StopRequested,
            "stoppable requested reports StopRequested"
        );
        kani::cover!(outcome == StopOutcomeCode::Failed, "other reports Failed");
        kani::assert(
            (outcome == StopOutcomeCode::Stopped) == state.is_final_stopped(),
            "Stopped is reported if and only if the task is in a confirmed final stopped state",
        );

        let worker_idx: u8 = kani::any();
        kani::assume(worker_idx < 4);
        let worker = [
            FleetWorkerState::Unknown,
            FleetWorkerState::Revoked,
            FleetWorkerState::Offline,
            FleetWorkerState::Online,
        ][worker_idx as usize];
        let offered: bool = kani::any();
        let stop_accepted: bool = kani::any();
        let finalized: bool = kani::any();
        let disposition = classify_fleet_stop(worker, offered, stop_accepted, finalized);
        if disposition == FleetStopDisposition::StoppedBeforeStart {
            kani::assert(
                !offered && finalized && stop_accepted,
                "StoppedBeforeStart requires unoffered, accepted, and finalized assignment",
            );
            kani::assert(
                matches!(worker, FleetWorkerState::Online | FleetWorkerState::Offline),
                "unknown or revoked worker never reports StoppedBeforeStart",
            );
        }
    }

    #[kani::proof]
    fn stop_phase_never_bleeds_across_attempts_and_never_fakes_stopped() {
        orbist_trace::skip!("Bounded Kani proof harness");
        let phase_idx: u8 = kani::any();
        kani::assume(phase_idx < 4);
        let current = [
            StopPhase::Idle,
            StopPhase::Stopping,
            StopPhase::StoppedLanded,
            StopPhase::StillRunning,
        ][phase_idx as usize];
        let state = any_task_state();
        let stop_requested: bool = kani::any();
        let elapsed_ms: u64 = kani::any();
        kani::assume(elapsed_ms <= 20_000);
        let attempt_changed: bool = kani::any();
        let next =
            stop_phase_transition(current, state, stop_requested, elapsed_ms, attempt_changed);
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
            "final stopped settles to StoppedLanded"
        );
        if next == StopPhase::StoppedLanded {
            kani::assert(
                !attempt_changed && state.is_final_stopped(),
                "StoppedLanded is only reachable for a confirmed final stopped state",
            );
        }
        if attempt_changed && !stop_requested {
            kani::assert(next == StopPhase::Idle, "changed attempt resets to Idle");
        }
        if current == StopPhase::Stopping
            && !attempt_changed
            && state.is_stoppable()
            && elapsed_ms >= STOP_PENDING_TIMEOUT_MS
        {
            kani::assert(
                next == StopPhase::StillRunning,
                "stopping past deadline escalates to StillRunning",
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
        let any_code = || {
            let idx: u8 = kani::any();
            kani::assume(idx < 3);
            [
                StopOutcomeCode::Stopped,
                StopOutcomeCode::StopRequested,
                StopOutcomeCode::Failed,
            ][idx as usize]
        };
        let outcomes = [any_code(), any_code(), any_code()];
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
