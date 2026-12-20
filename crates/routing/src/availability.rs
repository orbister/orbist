use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Candidate, HoldReason, Task, Worker};

#[must_use]
pub fn busy(running: u32, heavy_slots: u32, pending: u32) -> u32 {
    orbist_trace::skip!("Pure predicate over the availability state");
    running.max(heavy_slots).saturating_add(pending)
}

pub const WINDOW_MS: u64 = 72 * 60 * 60 * 1000;
pub const OFF_GAP_MS: u64 = 20 * 60 * 1000;
pub const HEARTBEAT_MS: u64 = 5 * 60 * 1000;

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostAvailability {
    AlwaysOn,
    Sleeps,
    Learning,
}

impl HostAvailability {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        orbist_trace::skip!(
            "HostAvailability::as_str is a pure read over its arguments and records nothing"
        );
        match self {
            Self::AlwaysOn => "always_on",
            Self::Sleeps => "sleeps",
            Self::Learning => "learning",
        }
    }

    const fn preference_rank(self) -> u8 {
        orbist_trace::skip!(
            "HostAvailability::preference_rank is a pure read over its arguments and records nothing"
        );
        match self {
            Self::AlwaysOn => 3,
            Self::Learning => 2,
            Self::Sleeps => 1,
        }
    }
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AwakeLog {
    pub since_ms: u64,
    pub last_ms: u64,
    pub last_off: Option<(u64, u64)>,
}

impl AwakeLog {
    #[must_use]
    pub const fn new(now_ms: u64) -> Self {
        orbist_trace::skip!(
            "AwakeLog::new only builds an in-memory value and no transition happens"
        );
        Self {
            since_ms: now_ms,
            last_ms: now_ms,
            last_off: None,
        }
    }

    pub fn observe(&mut self, now_ms: u64) -> bool {
        orbist_trace::skip!("Per-heartbeat observation append that runs frequently");
        let Some(step) = now_ms.checked_sub(self.last_ms) else {
            self.last_ms = now_ms;
            return false;
        };
        self.last_ms = now_ms;
        if step >= OFF_GAP_MS {
            self.last_off = Some((now_ms - step, now_ms));
            return true;
        }
        false
    }

    #[must_use]
    pub fn classify(&self, now_ms: u64) -> HostAvailability {
        orbist_trace::skip!(
            "AwakeLog::classify is a pure decision or conversion and the caller records the outcome"
        );
        if let Some((_, end)) = self.last_off
            && now_ms.checked_sub(end).is_none_or(|ago| ago < WINDOW_MS)
        {
            return HostAvailability::Sleeps;
        }
        if now_ms
            .checked_sub(self.since_ms)
            .is_some_and(|covered| covered >= WINDOW_MS)
        {
            HostAvailability::AlwaysOn
        } else {
            HostAvailability::Learning
        }
    }

    #[must_use]
    pub fn class_at(&self, now_ms: u64) -> HostAvailability {
        orbist_trace::skip!("Pure classification at a point in time");
        let mut snapshot = self.clone();
        snapshot.observe(now_ms);
        snapshot.classify(now_ms)
    }

    #[must_use]
    pub fn observation_at(&self, now_ms: u64) -> AvailabilityObservation {
        orbist_trace::skip!("Pure lookup of an observation at a point in time");
        AvailabilityObservation {
            availability: self.class_at(now_ms),
            observed_at_ms: self.last_ms,
        }
    }
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvailabilityObservation {
    pub availability: HostAvailability,
    pub observed_at_ms: u64,
}

impl AvailabilityObservation {
    #[must_use]
    pub const fn new(availability: HostAvailability, observed_at_ms: u64) -> Self {
        orbist_trace::skip!(
            "AvailabilityObservation::new only builds an in-memory value and no transition happens"
        );
        Self {
            availability,
            observed_at_ms,
        }
    }

    #[must_use]
    pub const fn freshness(self, now_ms: u64, max_age_ms: u64) -> ObservationFreshness {
        orbist_trace::skip!(
            "AvailabilityObservation::freshness is a pure read over its arguments and records nothing"
        );
        match now_ms.checked_sub(self.observed_at_ms) {
            Some(age_ms) if age_ms <= max_age_ms => ObservationFreshness::Fresh { age_ms },
            Some(age_ms) => ObservationFreshness::Stale { age_ms },
            None => ObservationFreshness::Future,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObservationFreshness {
    Fresh { age_ms: u64 },
    Stale { age_ms: u64 },
    Future,
    Missing,
}

impl ObservationFreshness {
    #[must_use]
    pub const fn is_fresh(self) -> bool {
        orbist_trace::skip!(
            "ObservationFreshness::is_fresh is a pure read over its arguments and records nothing"
        );
        matches!(self, Self::Fresh { .. })
    }
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlacementMode {
    #[default]
    Auto,
    ExplicitOnly,
    Paused,
}

#[derive(Debug, Clone, Copy)]
pub struct ObservedWorker<'a> {
    pub worker: Worker<'a>,
    pub mode: PlacementMode,
    pub observation: Option<AvailabilityObservation>,
}

impl<'a> ObservedWorker<'a> {
    #[must_use]
    pub const fn new(worker: Worker<'a>) -> Self {
        orbist_trace::skip!(
            "ObservedWorker < 'a >::new only builds an in-memory value and no transition happens"
        );
        Self {
            worker,
            mode: PlacementMode::Auto,
            observation: None,
        }
    }

    #[must_use]
    pub const fn freshness(&self, now_ms: u64, max_age_ms: u64) -> ObservationFreshness {
        orbist_trace::skip!(
            "ObservedWorker < 'a >::freshness is a pure read over its arguments and records nothing"
        );
        match self.observation {
            Some(obs) => obs.freshness(now_ms, max_age_ms),
            None => ObservationFreshness::Missing,
        }
    }
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvailabilityPolicy {
    pub now_ms: u64,
    pub max_observation_age_ms: Option<u64>,
    pub require_always_on: bool,
    pub prefer_always_on: bool,
}

impl AvailabilityPolicy {
    #[must_use]
    pub const fn new(now_ms: u64) -> Self {
        orbist_trace::skip!(
            "AvailabilityPolicy::new only builds an in-memory value and no transition happens"
        );
        Self {
            now_ms,
            max_observation_age_ms: Some(OFF_GAP_MS),
            require_always_on: false,
            prefer_always_on: true,
        }
    }

    #[must_use]
    pub const fn unrestricted(now_ms: u64) -> Self {
        orbist_trace::skip!("Builds a policy value with no restrictions");
        Self {
            now_ms,
            max_observation_age_ms: None,
            require_always_on: false,
            prefer_always_on: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacementHold {
    Router(HoldReason),
    ExplicitOnly,
    MissingObservation,
    StaleObservation,
    NotAlwaysOn,
}

impl PlacementHold {
    #[must_use]
    pub const fn rank(self) -> u8 {
        orbist_trace::skip!(
            "PlacementHold::rank is a pure read over its arguments and records nothing"
        );
        match self {
            Self::Router(HoldReason::NoWorkers) => 0,
            Self::Router(HoldReason::UnknownPin) => 1,
            Self::Router(HoldReason::Untrusted) => 2,
            Self::Router(HoldReason::PermissionDenied) => 3,
            Self::Router(HoldReason::IncompatibleConfig) => 4,
            Self::Router(HoldReason::Offline) => 5,
            Self::Router(HoldReason::TailscaleDisconnected) => 6,
            Self::Router(HoldReason::Paused) => 7,
            Self::ExplicitOnly => 8,
            Self::MissingObservation => 9,
            Self::StaleObservation => 10,
            Self::NotAlwaysOn => 11,
            Self::Router(HoldReason::BackgroundNotOptedIn) => 12,
            Self::Router(HoldReason::Battery) => 13,
            Self::Router(HoldReason::Thermal) => 14,
            Self::Router(HoldReason::OutsideSchedule) => 15,
            Self::Router(HoldReason::CpuLimit) => 16,
            Self::Router(HoldReason::RamLimit) => 17,
            Self::Router(HoldReason::DiskLimit) => 18,
            Self::Router(HoldReason::NetworkLimit) => 19,
            Self::Router(HoldReason::GpuLimit) => 20,
            Self::Router(HoldReason::AtCapacity) => 21,
            Self::Router(HoldReason::InteractiveReserve) => 22,
        }
    }
}

pub fn select_machine_with_availability<'id>(
    task: &Task<'_>,
    workers: &BTreeMap<&'id str, ObservedWorker<'_>>,
    policy: AvailabilityPolicy,
) -> Result<&'id str, PlacementHold> {
    orbist_trace::skip!(
        "select_machine_with_availability is a pure decision or conversion and the caller records the outcome"
    );
    select_observed(
        task,
        workers.iter().map(|(&id, worker)| (id, worker)),
        policy,
    )
}

fn select_observed<'id, 'a>(
    task: &Task<'_>,
    workers: impl IntoIterator<Item = (&'id str, &'a ObservedWorker<'a>)>,
    policy: AvailabilityPolicy,
) -> Result<&'id str, PlacementHold> {
    orbist_trace::skip!("Pure ranking of observed workers, placement records the selected route");
    if let Some(pin) = task.pinned_machine {
        let (id, observed) = workers
            .into_iter()
            .find(|(id, _)| *id == pin)
            .ok_or(PlacementHold::Router(HoldReason::UnknownPin))?;
        check_observed_worker(task, observed, policy, true)?;
        return Ok(id);
    }
    let mut hold = PlacementHold::Router(HoldReason::NoWorkers);
    workers
        .into_iter()
        .filter_map(
            |(id, observed)| match check_observed_worker(task, observed, policy, false) {
                Ok(worker) => Some(Candidate {
                    id,
                    quality: worker.quality,
                    availability: if policy.prefer_always_on {
                        observed
                            .observation
                            .map_or(0, |obs| obs.availability.preference_rank())
                    } else {
                        0
                    },
                    slots: worker.slots(task.kind),
                }),
                Err(reason) => {
                    if reason.rank() >= hold.rank() {
                        hold = reason;
                    }
                    None
                }
            },
        )
        .min_by(Candidate::compare)
        .map(|candidate| candidate.id)
        .ok_or(hold)
}

pub fn check_observed_worker<'a>(
    task: &Task<'_>,
    observed: &ObservedWorker<'a>,
    policy: AvailabilityPolicy,
    pinned: bool,
) -> Result<Worker<'a>, PlacementHold> {
    orbist_trace::skip!(
        "check_observed_worker is a pure decision or conversion and the caller records the outcome"
    );
    let mut effective = observed.worker;
    if observed.mode == PlacementMode::Paused {
        effective.admission.paused = true;
    }

    let router_result = crate::check_eligibility(task, &effective);
    if let Err(reason) = router_result
        && reason <= HoldReason::Paused
    {
        return Err(PlacementHold::Router(reason));
    }

    if !pinned && observed.mode == PlacementMode::ExplicitOnly {
        return Err(PlacementHold::ExplicitOnly);
    }

    if let Some(max_age_ms) = policy.max_observation_age_ms {
        match observed.freshness(policy.now_ms, max_age_ms) {
            ObservationFreshness::Fresh { .. } => {}
            ObservationFreshness::Missing => return Err(PlacementHold::MissingObservation),
            ObservationFreshness::Stale { .. } | ObservationFreshness::Future => {
                return Err(PlacementHold::StaleObservation);
            }
        }
    }

    if policy.require_always_on
        && !matches!(
            observed.observation,
            Some(AvailabilityObservation {
                availability: HostAvailability::AlwaysOn,
                ..
            })
        )
    {
        return Err(PlacementHold::NotAlwaysOn);
    }

    router_result
        .map(|_| effective)
        .map_err(PlacementHold::Router)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Admission, Connection, Priority, Resources, Slots, WorkKind};

    const MIN: u64 = 60 * 1000;
    const HOUR: u64 = 60 * MIN;
    const T0: u64 = 1_800_000_000_000;

    const TASK: Task<'_> = Task {
        required_permissions: &["repo:read", "task:run"],
        config: "build-v2",
        pinned_machine: None,
        kind: WorkKind::Agent,
        priority: Priority::Interactive,
        demand: Resources {
            cpu_millicores: 0,
            ram_mib: 0,
            disk_mib: 0,
            network_kbps: 0,
            gpu_milli_devices: 0,
        },
    };

    const READY: Worker<'_> = Worker {
        permissions: &["task:run", "repo:read", "cache:write"],
        config: Some("build-v2"),
        trusted: true,
        connection: Connection::Remote {
            online: true,
            tailscale_connected: true,
        },
        agent_slots: Slots {
            active: 1,
            capacity: 2,
            interactive_reserve: 0,
        },
        build_slots: Slots {
            active: 0,
            capacity: 1,
            interactive_reserve: 0,
        },
        admission: Admission::UNRESTRICTED,
        quality: 0,
    };

    fn beat(log: &mut AwakeLog, from: u64, to: u64) {
        let mut t = from;
        while t <= to {
            assert!(
                !log.observe(t),
                "an awake heartbeat at {t} read as an off period"
            );
            t += HEARTBEAT_MS;
        }
    }

    fn observed(
        worker: Worker<'_>,
        mode: PlacementMode,
        availability: Option<(HostAvailability, u64)>,
    ) -> ObservedWorker<'_> {
        ObservedWorker {
            worker,
            mode,
            observation: availability.map(|(a, ts)| AvailabilityObservation::new(a, ts)),
        }
    }

    #[test]
    fn a_new_machine_learns_for_72_hours_then_reads_always_on() {
        let mut log = AwakeLog::new(T0);
        assert_eq!(log.classify(T0), HostAvailability::Learning);
        beat(&mut log, T0, T0 + 72 * HOUR - MIN);
        assert_eq!(
            log.classify(T0 + 72 * HOUR - MIN),
            HostAvailability::Learning
        );
        beat(
            &mut log,
            T0 + 72 * HOUR - MIN + HEARTBEAT_MS,
            T0 + 72 * HOUR + HEARTBEAT_MS,
        );
        assert_eq!(log.classify(T0 + 72 * HOUR), HostAvailability::AlwaysOn);
    }

    #[test]
    fn a_laptop_night_reads_sleeps_for_72_hours_after_it_woke() {
        let mut log = AwakeLog::new(T0);
        beat(&mut log, T0, T0 + 100 * HOUR);
        assert_eq!(log.classify(T0 + 100 * HOUR), HostAvailability::AlwaysOn);
        let woke = T0 + 109 * HOUR;
        assert!(log.observe(woke));
        assert_eq!(log.last_off, Some((T0 + 100 * HOUR, woke)));
        assert_eq!(log.classify(woke), HostAvailability::Sleeps);
        beat(&mut log, woke + HEARTBEAT_MS, woke + 72 * HOUR);
        assert_eq!(
            log.classify(woke + 72 * HOUR - MIN),
            HostAvailability::Sleeps
        );
        assert_eq!(log.classify(woke + 72 * HOUR), HostAvailability::AlwaysOn);
    }

    #[test]
    fn a_short_nap_or_a_quick_restart_is_not_an_off_period() {
        let mut log = AwakeLog::new(T0);
        beat(&mut log, T0, T0 + 72 * HOUR);
        assert!(!log.observe(T0 + 72 * HOUR + 19 * MIN));
        assert_eq!(
            log.classify(T0 + 72 * HOUR + 19 * MIN),
            HostAvailability::AlwaysOn
        );
        assert!(log.observe(T0 + 72 * HOUR + 39 * MIN));
        assert_eq!(
            log.classify(T0 + 72 * HOUR + 39 * MIN),
            HostAvailability::Sleeps
        );
    }

    #[test]
    fn a_clock_step_back_is_never_an_off_period_and_a_forward_one_is_counted() {
        let mut log = AwakeLog::new(T0);
        beat(&mut log, T0, T0 + 80 * HOUR);
        assert!(!log.observe(T0 + 79 * HOUR));
        assert_eq!(log.last_ms, T0 + 79 * HOUR);
        assert!(!log.observe(T0 + 79 * HOUR + HEARTBEAT_MS));
        assert_eq!(
            log.classify(T0 + 79 * HOUR + HEARTBEAT_MS),
            HostAvailability::AlwaysOn
        );
        assert!(log.observe(T0 + 79 * HOUR + HEARTBEAT_MS + 25 * MIN));
        assert_eq!(
            log.classify(T0 + 79 * HOUR + HEARTBEAT_MS + 25 * MIN),
            HostAvailability::Sleeps
        );
    }

    #[test]
    fn times_in_the_future_never_read_always_on() {
        let log = AwakeLog {
            since_ms: T0,
            last_ms: T0 + 100 * HOUR,
            last_off: Some((T0 + 90 * HOUR, T0 + 100 * HOUR)),
        };
        assert_eq!(log.classify(T0 + 80 * HOUR), HostAvailability::Sleeps);
        assert_eq!(
            AwakeLog::new(T0 + HOUR).classify(T0),
            HostAvailability::Learning
        );
    }

    #[test]
    fn a_machine_that_just_woke_reads_sleeps_before_its_next_heartbeat() {
        let mut log = AwakeLog::new(T0);
        beat(&mut log, T0, T0 + WINDOW_MS);
        let last = log.last_ms;
        assert_eq!(log.class_at(last + MIN), HostAvailability::AlwaysOn);
        assert_eq!(log.class_at(last + 9 * HOUR), HostAvailability::Sleeps);
        assert_eq!(log.last_ms, last);
        let obs = log.observation_at(last + 9 * HOUR);
        assert_eq!(obs.availability, HostAvailability::Sleeps);
        assert_eq!(obs.observed_at_ms, last);
    }

    #[test]
    fn explicit_only_skips_auto_placement_but_allows_valid_pin() {
        let now = T0 + HOUR;
        let policy = AvailabilityPolicy::new(now);
        let laptop = observed(
            Worker {
                quality: 5,
                ..READY
            },
            PlacementMode::ExplicitOnly,
            Some((HostAvailability::AlwaysOn, now)),
        );
        let desktop = observed(
            READY,
            PlacementMode::Auto,
            Some((HostAvailability::AlwaysOn, now)),
        );
        let workers = BTreeMap::from([("laptop", laptop), ("desktop", desktop)]);

        assert_eq!(
            select_machine_with_availability(&TASK, &workers, policy),
            Ok("desktop")
        );

        let pinned = Task {
            pinned_machine: Some("laptop"),
            ..TASK
        };
        assert_eq!(
            select_machine_with_availability(&pinned, &workers, policy),
            Ok("laptop")
        );

        let only_explicit = BTreeMap::from([("laptop", laptop)]);
        assert_eq!(
            select_machine_with_availability(&TASK, &only_explicit, policy),
            Err(PlacementHold::ExplicitOnly)
        );
    }

    #[test]
    fn paused_mode_blocks_both_auto_and_pinned_placement() {
        let now = T0 + HOUR;
        let policy = AvailabilityPolicy::new(now);
        let paused = observed(
            READY,
            PlacementMode::Paused,
            Some((HostAvailability::AlwaysOn, now)),
        );
        let workers = BTreeMap::from([("paused", paused)]);
        assert_eq!(
            select_machine_with_availability(&TASK, &workers, policy),
            Err(PlacementHold::Router(HoldReason::Paused))
        );
        let pinned = Task {
            pinned_machine: Some("paused"),
            ..TASK
        };
        assert_eq!(
            select_machine_with_availability(&pinned, &workers, policy),
            Err(PlacementHold::Router(HoldReason::Paused))
        );
    }

    #[test]
    fn observation_freshness_rejects_stale_missing_and_future_readings() {
        let now = T0 + HOUR;
        let policy = AvailabilityPolicy::new(now);
        let fresh = observed(
            READY,
            PlacementMode::Auto,
            Some((HostAvailability::AlwaysOn, now - OFF_GAP_MS)),
        );
        let stale = observed(
            Worker {
                quality: 10,
                ..READY
            },
            PlacementMode::Auto,
            Some((HostAvailability::AlwaysOn, now - OFF_GAP_MS - 1)),
        );
        let future = observed(
            READY,
            PlacementMode::Auto,
            Some((HostAvailability::AlwaysOn, now + 1)),
        );
        let missing = ObservedWorker::new(READY);

        assert!(fresh.freshness(now, OFF_GAP_MS).is_fresh());
        assert_eq!(
            stale.freshness(now, OFF_GAP_MS),
            ObservationFreshness::Stale {
                age_ms: OFF_GAP_MS + 1
            }
        );
        assert_eq!(
            future.freshness(now, OFF_GAP_MS),
            ObservationFreshness::Future
        );
        assert_eq!(
            missing.freshness(now, OFF_GAP_MS),
            ObservationFreshness::Missing
        );

        let workers = BTreeMap::from([("stale", stale), ("fresh", fresh)]);
        assert_eq!(
            select_machine_with_availability(&TASK, &workers, policy),
            Ok("fresh")
        );
        assert_eq!(
            select_machine_with_availability(
                &Task {
                    pinned_machine: Some("stale"),
                    ..TASK
                },
                &workers,
                policy,
            ),
            Err(PlacementHold::StaleObservation)
        );
        assert_eq!(
            select_machine_with_availability(&TASK, &BTreeMap::from([("future", future)]), policy,),
            Err(PlacementHold::StaleObservation)
        );
        assert_eq!(
            select_machine_with_availability(
                &TASK,
                &BTreeMap::from([("missing", missing)]),
                policy,
            ),
            Err(PlacementHold::MissingObservation)
        );
    }

    #[test]
    fn prefers_always_on_after_project_quality_and_before_slot_load() {
        let now = T0 + HOUR;
        let policy = AvailabilityPolicy::new(now);
        let idle_sleeper = observed(
            Worker {
                agent_slots: Slots {
                    active: 0,
                    capacity: 4,
                    interactive_reserve: 0,
                },
                ..READY
            },
            PlacementMode::Auto,
            Some((HostAvailability::Sleeps, now)),
        );
        let busy_always_on = observed(
            Worker {
                agent_slots: Slots {
                    active: 3,
                    capacity: 4,
                    interactive_reserve: 0,
                },
                ..READY
            },
            PlacementMode::Auto,
            Some((HostAvailability::AlwaysOn, now)),
        );
        let workers = BTreeMap::from([("sleeper", idle_sleeper), ("server", busy_always_on)]);
        assert_eq!(
            select_machine_with_availability(&TASK, &workers, policy),
            Ok("server")
        );

        let high_quality_sleeper = ObservedWorker {
            worker: Worker {
                quality: 2,
                ..idle_sleeper.worker
            },
            ..idle_sleeper
        };
        let workers = BTreeMap::from([
            ("sleeper", high_quality_sleeper),
            ("server", busy_always_on),
        ]);
        assert_eq!(
            select_machine_with_availability(&TASK, &workers, policy),
            Ok("sleeper")
        );

        let strict = AvailabilityPolicy {
            require_always_on: true,
            ..policy
        };
        assert_eq!(
            select_machine_with_availability(&TASK, &workers, strict),
            Ok("server")
        );
        assert_eq!(
            select_machine_with_availability(
                &Task {
                    pinned_machine: Some("sleeper"),
                    ..TASK
                },
                &workers,
                strict,
            ),
            Err(PlacementHold::NotAlwaysOn)
        );
    }

    #[test]
    fn preserves_router_policy_precedence_and_furthest_hold_reason() {
        let now = T0 + HOUR;
        let policy = AvailabilityPolicy::new(now);

        let untrusted_explicit = ObservedWorker {
            worker: Worker {
                trusted: false,
                ..READY
            },
            mode: PlacementMode::ExplicitOnly,
            observation: None,
        };
        assert_eq!(
            select_machine_with_availability(
                &Task {
                    pinned_machine: Some("untrusted"),
                    ..TASK
                },
                &BTreeMap::from([("untrusted", untrusted_explicit)]),
                policy,
            ),
            Err(PlacementHold::Router(HoldReason::Untrusted))
        );

        let full = observed(
            Worker {
                agent_slots: Slots {
                    active: 2,
                    capacity: 2,
                    interactive_reserve: 0,
                },
                ..READY
            },
            PlacementMode::Auto,
            Some((HostAvailability::AlwaysOn, now)),
        );
        let explicit = observed(
            READY,
            PlacementMode::ExplicitOnly,
            Some((HostAvailability::AlwaysOn, now)),
        );
        let workers = BTreeMap::from([("explicit", explicit), ("full", full)]);
        assert_eq!(
            select_machine_with_availability(&TASK, &workers, policy),
            Err(PlacementHold::Router(HoldReason::AtCapacity))
        );
    }

    #[test]
    fn unrestricted_policy_matches_core_select_machine() {
        let workers = BTreeMap::from([
            ("alpha", ObservedWorker::new(READY)),
            (
                "bravo",
                ObservedWorker::new(Worker {
                    agent_slots: Slots {
                        active: 0,
                        capacity: 2,
                        interactive_reserve: 0,
                    },
                    ..READY
                }),
            ),
        ]);
        let core_workers: BTreeMap<_, _> = workers.iter().map(|(&k, v)| (k, v.worker)).collect();
        assert_eq!(
            select_machine_with_availability(&TASK, &workers, AvailabilityPolicy::unrestricted(T0)),
            crate::select_machine(&TASK, &core_workers).map_err(PlacementHold::Router)
        );
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;
    use crate::{Admission, Resources};

    fn task() -> Task<'static> {
        Task {
            required_permissions: &[],
            config: "c",
            pinned_machine: None,
            kind: kani::any(),
            priority: kani::any(),
            demand: Resources::default(),
        }
    }

    fn worker() -> Worker<'static> {
        Worker {
            permissions: &[],
            config: if kani::any() { Some("c") } else { None },
            trusted: kani::any(),
            connection: kani::any(),
            agent_slots: kani::any(),
            build_slots: kani::any(),
            admission: Admission {
                paused: kani::any(),
                battery_blocked: kani::any(),
                thermal_blocked: kani::any(),
                outside_schedule: kani::any(),
                ..Admission::UNRESTRICTED
            },
            quality: kani::any(),
        }
    }

    fn observed() -> ObservedWorker<'static> {
        ObservedWorker {
            worker: worker(),
            mode: kani::any(),
            observation: kani::any::<Option<AvailabilityObservation>>(),
        }
    }

    fn policy() -> AvailabilityPolicy {
        kani::any()
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn busy__counts_the_larger_of_running_and_reserved_plus_pending_without_overflow() {
        let running: u32 = kani::any();
        let heavy: u32 = kani::any();
        let pending: u32 = kani::any();
        let got = super::busy(running, heavy, pending);
        let exact = u64::from(running.max(heavy)) + u64::from(pending);
        assert_eq!(u64::from(got), exact.min(u64::from(u32::MAX)));
        assert!(got >= running.min(u32::MAX - pending));
        assert!(got >= pending);
    }

    #[kani::proof]
    #[kani::unwind(12)]
    fn host_availability_as_str__names_are_distinct_and_nonempty() {
        let a: HostAvailability = kani::any();
        let b: HostAvailability = kani::any();
        assert!(!a.as_str().is_empty());
        assert_eq!(a.as_str().len() == b.as_str().len(), a == b);
        match a {
            HostAvailability::AlwaysOn => {
                assert_eq!(a.as_str(), "always_on");
            }
            HostAvailability::Sleeps => {
                assert_eq!(a.as_str(), "sleeps");
            }
            HostAvailability::Learning => {
                assert_eq!(a.as_str(), "learning");
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn host_availability_preference_rank__always_on_then_learning_then_sleeps() {
        let a: HostAvailability = kani::any();
        let b: HostAvailability = kani::any();
        assert_eq!(a.preference_rank() == b.preference_rank(), a == b);
        assert!(
            HostAvailability::AlwaysOn.preference_rank()
                > HostAvailability::Learning.preference_rank()
        );
        assert!(
            HostAvailability::Learning.preference_rank()
                > HostAvailability::Sleeps.preference_rank()
        );
        assert!(HostAvailability::Sleeps.preference_rank() > 0);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn awake_log_new__starts_learning_with_no_off_period() {
        let now: u64 = kani::any();
        let log = AwakeLog::new(now);
        assert_eq!(log.since_ms, now);
        assert_eq!(log.last_ms, now);
        assert_eq!(log.last_off, None);
        assert_eq!(log.classify(now), HostAvailability::Learning);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn awake_log_observe__records_an_off_period_only_for_a_long_forward_gap() {
        let before: AwakeLog = kani::any();
        let mut log = before.clone();
        let now: u64 = kani::any();
        let went_off = log.observe(now);
        assert_eq!(log.last_ms, now);
        assert_eq!(log.since_ms, before.since_ms);
        let forward_gap = now.checked_sub(before.last_ms);
        assert_eq!(went_off, forward_gap.is_some_and(|gap| gap >= OFF_GAP_MS));
        if went_off {
            assert_eq!(log.last_off, Some((before.last_ms, now)));
        } else {
            assert_eq!(log.last_off, before.last_off);
        }
        kani::cover!(went_off);
        kani::cover!(!went_off && forward_gap.is_none());
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn awake_log_classify__recent_off_period_always_reads_sleeps() {
        let log: AwakeLog = kani::any();
        let now: u64 = kani::any();
        let got = log.classify(now);
        if let Some((_, end)) = log.last_off {
            if now.checked_sub(end).is_none_or(|ago| ago < WINDOW_MS) {
                assert_eq!(got, HostAvailability::Sleeps);
                kani::cover!(true);
            }
        }
        if got == HostAvailability::Sleeps {
            assert!(log.last_off.is_some());
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn awake_log_classify__always_on_needs_a_full_quiet_window() {
        let log: AwakeLog = kani::any();
        let now: u64 = kani::any();
        let got = log.classify(now);
        if got == HostAvailability::AlwaysOn {
            assert!(now >= log.since_ms);
            assert!(now - log.since_ms >= WINDOW_MS);
            if let Some((_, end)) = log.last_off {
                assert!(now >= end && now - end >= WINDOW_MS);
            }
            kani::cover!(true);
        }
        if got == HostAvailability::Learning {
            assert!(
                now.checked_sub(log.since_ms)
                    .is_none_or(|covered| covered < WINDOW_MS)
            );
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn awake_log_class_at__a_machine_that_woke_after_a_gap_reads_sleeps() {
        let log: AwakeLog = kani::any();
        let now: u64 = kani::any();
        kani::assume(now >= log.last_ms && now - log.last_ms >= OFF_GAP_MS);
        kani::cover!(true);
        assert_eq!(log.class_at(now), HostAvailability::Sleeps);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn awake_log_class_at__is_observe_then_classify_on_a_copy() {
        let log: AwakeLog = kani::any();
        let now: u64 = kani::any();
        let mut copy = log.clone();
        copy.observe(now);
        assert_eq!(log.class_at(now), copy.classify(now));
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn awake_log_observation_at__reports_the_class_and_the_last_heartbeat() {
        let log: AwakeLog = kani::any();
        let now: u64 = kani::any();
        let obs = log.observation_at(now);
        assert_eq!(obs.availability, log.class_at(now));
        assert_eq!(obs.observed_at_ms, log.last_ms);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn availability_observation_new__keeps_both_fields() {
        let availability: HostAvailability = kani::any();
        let at: u64 = kani::any();
        let obs = AvailabilityObservation::new(availability, at);
        assert_eq!(obs.availability, availability);
        assert_eq!(obs.observed_at_ms, at);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn availability_observation_freshness__splits_future_fresh_and_stale_exactly() {
        let obs: AvailabilityObservation = kani::any();
        let now: u64 = kani::any();
        let max_age: u64 = kani::any();
        match obs.freshness(now, max_age) {
            ObservationFreshness::Future => {
                assert!(now < obs.observed_at_ms);
            }
            ObservationFreshness::Fresh { age_ms } => {
                assert_eq!(age_ms, now - obs.observed_at_ms);
                assert!(age_ms <= max_age);
            }
            ObservationFreshness::Stale { age_ms } => {
                assert_eq!(age_ms, now - obs.observed_at_ms);
                assert!(age_ms > max_age);
            }
            ObservationFreshness::Missing => {
                assert!(false);
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn observation_freshness_is_fresh__only_the_fresh_variant() {
        let age: u64 = kani::any();
        assert!(ObservationFreshness::Fresh { age_ms: age }.is_fresh());
        assert!(!ObservationFreshness::Stale { age_ms: age }.is_fresh());
        assert!(!ObservationFreshness::Future.is_fresh());
        assert!(!ObservationFreshness::Missing.is_fresh());
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn observed_worker_new__starts_automatic_and_unobserved() {
        let w = worker();
        let observed = ObservedWorker::new(w);
        assert_eq!(observed.mode, PlacementMode::Auto);
        assert!(observed.observation.is_none());
        assert_eq!(observed.worker.quality, w.quality);
        assert_eq!(observed.worker.trusted, w.trusted);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn observed_worker_freshness__missing_without_an_observation() {
        let mut o = observed();
        let now: u64 = kani::any();
        let max_age: u64 = kani::any();
        o.observation = None;
        assert_eq!(o.freshness(now, max_age), ObservationFreshness::Missing);
        let obs: AvailabilityObservation = kani::any();
        o.observation = Some(obs);
        assert_eq!(o.freshness(now, max_age), obs.freshness(now, max_age));
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn availability_policy_new__is_strict_by_default() {
        let now: u64 = kani::any();
        let p = AvailabilityPolicy::new(now);
        assert_eq!(p.now_ms, now);
        assert_eq!(p.max_observation_age_ms, Some(OFF_GAP_MS));
        assert!(!p.require_always_on);
        assert!(p.prefer_always_on);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn availability_policy_unrestricted__adds_no_restriction() {
        let now: u64 = kani::any();
        let p = AvailabilityPolicy::unrestricted(now);
        assert_eq!(p.now_ms, now);
        assert_eq!(p.max_observation_age_ms, None);
        assert!(!p.require_always_on);
        assert!(!p.prefer_always_on);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn placement_hold_rank__is_unique_and_bounded() {
        let a: PlacementHold = match kani::any::<u8>() % 5 {
            0 => PlacementHold::Router(kani::any()),
            1 => PlacementHold::ExplicitOnly,
            2 => PlacementHold::MissingObservation,
            3 => PlacementHold::StaleObservation,
            _ => PlacementHold::NotAlwaysOn,
        };
        let b: PlacementHold = match kani::any::<u8>() % 5 {
            0 => PlacementHold::Router(kani::any()),
            1 => PlacementHold::ExplicitOnly,
            2 => PlacementHold::MissingObservation,
            3 => PlacementHold::StaleObservation,
            _ => PlacementHold::NotAlwaysOn,
        };
        assert!(a.rank() <= 22);
        assert_eq!(a.rank() == b.rank(), a == b);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn placement_hold_rank__router_failures_before_availability_come_first() {
        let early: HoldReason = kani::any();
        let late: HoldReason = kani::any();
        kani::assume(early <= HoldReason::Paused);
        kani::assume(late >= HoldReason::BackgroundNotOptedIn);
        kani::cover!(true);
        for avail in [
            PlacementHold::ExplicitOnly,
            PlacementHold::MissingObservation,
            PlacementHold::StaleObservation,
            PlacementHold::NotAlwaysOn,
        ] {
            assert!(PlacementHold::Router(early).rank() < avail.rank());
            assert!(avail.rank() < PlacementHold::Router(late).rank());
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn check_observed_worker__a_paused_mode_machine_is_never_chosen() {
        let t = task();
        let mut o = observed();
        o.mode = PlacementMode::Paused;
        let pinned: bool = kani::any();
        assert!(super::check_observed_worker(&t, &o, policy(), pinned).is_err());
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn check_observed_worker__explicit_only_is_chosen_only_by_pin() {
        let t = task();
        let mut o = observed();
        o.mode = PlacementMode::ExplicitOnly;
        let p = policy();
        assert!(super::check_observed_worker(&t, &o, p, false).is_err());
        let by_pin = super::check_observed_worker(&t, &o, p, true);
        kani::cover!(by_pin.is_ok());
        if by_pin.is_ok() {
            assert!(crate::check_eligibility(&t, &o.worker).is_ok());
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn check_observed_worker__ok_means_eligible_observed_and_allowed_by_policy() {
        let t = task();
        let o = observed();
        let p = policy();
        let pinned: bool = kani::any();
        if let Ok(effective) = super::check_observed_worker(&t, &o, p, pinned) {
            assert!(crate::check_eligibility(&t, &o.worker).is_ok());
            assert_eq!(o.mode == PlacementMode::Paused, false);
            assert!(pinned || o.mode != PlacementMode::ExplicitOnly);
            if let Some(max_age) = p.max_observation_age_ms {
                assert!(o.freshness(p.now_ms, max_age).is_fresh());
            }
            if p.require_always_on {
                assert!(matches!(
                    o.observation,
                    Some(AvailabilityObservation {
                        availability: HostAvailability::AlwaysOn,
                        ..
                    })
                ));
            }
            assert_eq!(effective.quality, o.worker.quality);
            assert_eq!(effective.admission.paused, o.worker.admission.paused);
            kani::cover!(true);
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn check_observed_worker__router_refusals_up_to_paused_are_reported_as_they_are() {
        let t = task();
        let o = observed();
        let p = policy();
        let mut effective = o.worker;
        if o.mode == PlacementMode::Paused {
            effective.admission.paused = true;
        }
        if let Err(reason) = crate::check_eligibility(&t, &effective) {
            if reason <= HoldReason::Paused {
                assert!(matches!(
                    super::check_observed_worker(&t, &o, p, kani::any()),
                    Err(PlacementHold::Router(r)) if r == reason
                ));
                kani::cover!(true);
            }
        }
    }

    fn competitor() -> ObservedWorker<'static> {
        let slots = crate::Slots {
            active: u32::from(kani::any::<u8>() % 4),
            capacity: 4 + u32::from(kani::any::<u8>() % 4),
            interactive_reserve: 0,
        };
        ObservedWorker {
            worker: Worker {
                trusted: true,
                config: Some("c"),
                connection: crate::Connection::Local,
                admission: Admission::UNRESTRICTED,
                agent_slots: slots,
                build_slots: slots,
                ..worker()
            },
            mode: PlacementMode::Auto,
            observation: kani::any(),
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn select_observed__orders_competing_workers() {
        let t = Task {
            priority: crate::Priority::Interactive,
            ..task()
        };
        let p = AvailabilityPolicy {
            prefer_always_on: kani::any(),
            ..AvailabilityPolicy::unrestricted(0)
        };
        let a = competitor();
        let b = competitor();
        let got = super::select_observed(&t, [("b", &b), ("a", &a)], p);
        let rank = |o: ObservedWorker<'_>| {
            o.observation
                .map_or(0, |obs| obs.availability.preference_rank())
        };
        let x = a.worker.agent_slots;
        let y = b.worker.agent_slots;
        let left = x.active * y.capacity;
        let right = y.active * x.capacity;
        let a_first = if a.worker.quality != b.worker.quality {
            kani::cover!(
                a.worker.quality > b.worker.quality
                    && p.prefer_always_on
                    && rank(a) < rank(b)
                    && left > right
            );
            a.worker.quality > b.worker.quality
        } else if p.prefer_always_on && rank(a) != rank(b) {
            kani::cover!(rank(a) < rank(b) && left < right);
            rank(a) > rank(b)
        } else {
            kani::cover!(!p.prefer_always_on && rank(a) > rank(b) && left > right);
            kani::cover!(left == right && x.capacity != y.capacity && x.active != 0);
            left <= right
        };
        assert_eq!(got, Ok(if a_first { "a" } else { "b" }));
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn select_observed__admits_only_eligible_workers_or_reports_furthest_hold() {
        let t = task();
        let p = policy();
        let a = observed();
        let b = observed();
        let got = super::select_observed(&t, [("a", &a), ("b", &b)], p);
        let left = check_observed_worker(&t, &a, p, false);
        let right = check_observed_worker(&t, &b, p, false);
        match (left, right) {
            (Err(x), Err(y)) => {
                assert_eq!(got, Err(if x.rank() > y.rank() { x } else { y }));
                kani::cover!(x.rank() > y.rank());
            }
            (Ok(_), Err(_)) => {
                assert_eq!(got, Ok("a"));
                kani::cover!(true);
            }
            (Err(_), Ok(_)) => {
                assert_eq!(got, Ok("b"));
                kani::cover!(true);
            }
            (Ok(_), Ok(_)) => {
                assert!(got.is_ok());
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn select_machine_with_availability__empty_and_unknown_pin_holds() {
        let workers: BTreeMap<&str, ObservedWorker<'_>> = BTreeMap::new();
        let t = task();
        let p = policy();
        assert_eq!(
            super::select_machine_with_availability(&t, &workers, p),
            Err(PlacementHold::Router(HoldReason::NoWorkers))
        );
        let pinned = Task {
            pinned_machine: Some("a"),
            ..t
        };
        assert_eq!(
            super::select_machine_with_availability(&pinned, &workers, p),
            Err(PlacementHold::Router(HoldReason::UnknownPin))
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn select_observed__only_an_admitted_machine_is_chosen() {
        let t = task();
        let o = observed();
        let p = policy();
        let workers = [("a", &o)];
        let got = super::select_observed(&t, workers, p);
        let gate = super::check_observed_worker(&t, &o, p, false);
        assert_eq!(got, gate.map(|_| "a"));
        kani::cover!(got.is_err());
        if let Ok(id) = got {
            assert_eq!(id, "a");
            kani::cover!(true);
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn select_observed__a_pin_goes_through_the_same_gate() {
        let t = Task {
            pinned_machine: Some("a"),
            ..task()
        };
        let o = observed();
        let p = policy();
        let other = competitor();
        let workers = [("b", &other), ("a", &o)];
        let got = super::select_observed(&t, workers, p);
        let gate = super::check_observed_worker(&t, &o, p, true);
        assert_eq!(got, gate.map(|_| "a"));
        kani::cover!(got.is_err());
        kani::cover!(got.is_ok());
        if o.mode == PlacementMode::Paused {
            assert!(got.is_err());
        }
    }
}
