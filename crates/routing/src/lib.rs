pub mod accounts;
pub mod availability;
pub mod budget;
pub mod forecast;
pub mod judgment;
pub mod placement;
pub mod presets;
pub mod reuse;
pub mod routes;
pub use presets::Pressure;

use std::{cmp::Ordering, collections::BTreeMap};

#[derive(Debug, Clone, Copy)]
pub struct Task<'a> {
    pub required_permissions: &'a [&'a str],
    pub config: &'a str,
    pub pinned_machine: Option<&'a str>,
    pub kind: WorkKind,
    pub priority: Priority,
    pub demand: Resources,
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum WorkKind {
    #[default]
    Agent,
    Build,
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Priority {
    #[default]
    Interactive,
    Background {
        opted_in: bool,
    },
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct Resources {
    pub cpu_millicores: u64,
    pub ram_mib: u64,
    pub disk_mib: u64,
    pub network_kbps: u64,
    pub gpu_milli_devices: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct Worker<'a> {
    pub permissions: &'a [&'a str],
    pub config: Option<&'a str>,
    pub trusted: bool,
    pub connection: Connection,
    pub agent_slots: Slots,
    pub build_slots: Slots,
    pub admission: Admission,
    pub quality: u32,
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy)]
pub struct Slots {
    pub active: u32,
    pub capacity: u32,
    pub interactive_reserve: u32,
}

impl Slots {
    fn compare_utilization(self, other: Self) -> Ordering {
        orbist_trace::skip!("Pure slot utilization comparison during placement");
        if self.capacity == other.capacity && self.capacity != 0 {
            return self.active.cmp(&other.active);
        }
        (u64::from(self.active) * u64::from(other.capacity))
            .cmp(&(u64::from(other.active) * u64::from(self.capacity)))
    }
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Machine conditions are independent"
)]
#[derive(Debug, Clone, Copy)]
pub struct Admission {
    pub paused: bool,
    pub battery_blocked: bool,
    pub thermal_blocked: bool,
    pub outside_schedule: bool,
    pub cpu: ResourceBudget,
    pub ram: ResourceBudget,
    pub disk: ResourceBudget,
    pub network: ResourceBudget,
    pub gpu: ResourceBudget,
}

impl Admission {
    pub fn check(self, demand: Resources, priority: Priority) -> Result<(), HoldReason> {
        orbist_trace::skip!("Pure admission checks shared by placement and final dispatch");
        let admission = self;
        if admission.paused {
            Err(HoldReason::Paused)
        } else if matches!(priority, Priority::Background { opted_in: false }) {
            Err(HoldReason::BackgroundNotOptedIn)
        } else if admission.battery_blocked {
            Err(HoldReason::Battery)
        } else if admission.thermal_blocked {
            Err(HoldReason::Thermal)
        } else if admission.outside_schedule {
            Err(HoldReason::OutsideSchedule)
        } else if !admission.cpu.fits(demand.cpu_millicores) {
            Err(HoldReason::CpuLimit)
        } else if !admission.ram.fits(demand.ram_mib) {
            Err(HoldReason::RamLimit)
        } else if !admission.disk.fits(demand.disk_mib) {
            Err(HoldReason::DiskLimit)
        } else if !admission.network.fits(demand.network_kbps) {
            Err(HoldReason::NetworkLimit)
        } else if !admission.gpu.fits(demand.gpu_milli_devices) {
            Err(HoldReason::GpuLimit)
        } else {
            Ok(())
        }
    }

    pub const UNRESTRICTED: Self = Self {
        paused: false,
        battery_blocked: false,
        thermal_blocked: false,
        outside_schedule: false,
        cpu: ResourceBudget::UNRESTRICTED,
        ram: ResourceBudget::UNRESTRICTED,
        disk: ResourceBudget::UNRESTRICTED,
        network: ResourceBudget::UNRESTRICTED,
        gpu: ResourceBudget::UNRESTRICTED,
    };
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy)]
pub struct ResourceBudget {
    pub used: u64,
    pub limit: u64,
    pub headroom: u64,
}

impl ResourceBudget {
    pub const UNRESTRICTED: Self = Self {
        used: 0,
        limit: u64::MAX,
        headroom: u64::MAX,
    };

    fn fits(self, demand: u64) -> bool {
        demand <= self.headroom
            && self
                .used
                .checked_add(demand)
                .is_some_and(|projected| projected <= self.limit)
    }
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Local,
    Remote {
        online: bool,
        tailscale_connected: bool,
    },
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HoldReason {
    NoWorkers,
    UnknownPin,
    Untrusted,
    PermissionDenied,
    IncompatibleConfig,
    Offline,
    TailscaleDisconnected,
    Paused,
    BackgroundNotOptedIn,
    Battery,
    Thermal,
    OutsideSchedule,
    CpuLimit,
    RamLimit,
    DiskLimit,
    NetworkLimit,
    GpuLimit,
    AtCapacity,
    InteractiveReserve,
}

struct Candidate<'a> {
    id: &'a str,
    quality: u32,
    availability: u8,
    slots: Slots,
}

impl Candidate<'_> {
    fn compare(&self, other: &Self) -> Ordering {
        orbist_trace::skip!("Pure comparison within a placement decision");
        other
            .quality
            .cmp(&self.quality)
            .then_with(|| other.availability.cmp(&self.availability))
            .then_with(|| self.slots.compare_utilization(other.slots))
            .then_with(|| self.id.cmp(other.id))
    }
}

impl Worker<'_> {
    fn slots(&self, kind: WorkKind) -> Slots {
        orbist_trace::skip!("Read the slot pool for a placement decision");
        match kind {
            WorkKind::Agent => self.agent_slots,
            WorkKind::Build => self.build_slots,
        }
    }
}

#[allow(clippy::missing_errors_doc)]
pub fn rank<'id>(
    task: &Task<'_>,
    workers: &BTreeMap<&'id str, Worker<'_>>,
) -> Result<Vec<&'id str>, HoldReason> {
    orbist_trace::skip!("Pure ranking, placement records the selected route");
    rank_workers(task, workers.iter().map(|(&id, worker)| (id, worker)))
}

fn ranked_by<T, U>(
    pool: impl IntoIterator<Item = T>,
    eligible: impl FnMut(T) -> Option<U>,
    compare: impl Fn(&U, &U) -> Ordering,
) -> Vec<U> {
    orbist_trace::skip!("Pure filtering and ordering shared by placements and login selection");
    let mut ordered = Vec::new();
    for candidate in pool.into_iter().filter_map(eligible) {
        let at = ordered.partition_point(|earlier| compare(earlier, &candidate).is_le());
        ordered.insert(at, candidate);
    }
    ordered
}

fn rank_workers<'id, 'a>(
    task: &Task<'_>,
    workers: impl IntoIterator<Item = (&'id str, &'a Worker<'a>)>,
) -> Result<Vec<&'id str>, HoldReason> {
    orbist_trace::skip!("Pure ranking, placement records the selected route");
    if let Some(pin) = task.pinned_machine {
        let (id, worker) = workers
            .into_iter()
            .find(|(id, _)| *id == pin)
            .ok_or(HoldReason::UnknownPin)?;
        check_eligibility(task, worker)?;
        return Ok(vec![id]);
    }

    let mut furthest_hold = HoldReason::NoWorkers;
    let eligible = ranked_by(
        workers,
        |(id, worker)| match check_eligibility(task, worker) {
            Ok(slots) => Some(Candidate {
                id,
                quality: worker.quality,
                availability: 0,
                slots,
            }),
            Err(reason) => {
                furthest_hold = furthest_hold.max(reason);
                None
            }
        },
        Candidate::compare,
    );
    if eligible.is_empty() {
        return Err(furthest_hold);
    }
    let mut ids = Vec::with_capacity(eligible.len());
    for candidate in eligible {
        ids.push(candidate.id);
    }
    Ok(ids)
}

#[allow(clippy::missing_errors_doc)]
pub fn select_machine<'id>(
    task: &Task<'_>,
    workers: &BTreeMap<&'id str, Worker<'_>>,
) -> Result<&'id str, HoldReason> {
    orbist_trace::skip!("Pure selection, placement records the selected route");
    select_worker(task, workers.iter().map(|(&id, worker)| (id, worker)))
}

fn select_worker<'id, 'a>(
    task: &Task<'_>,
    workers: impl IntoIterator<Item = (&'id str, &'a Worker<'a>)>,
) -> Result<&'id str, HoldReason> {
    orbist_trace::skip!("Pure selection from the placement ranking");
    rank_workers(task, workers)?
        .into_iter()
        .next()
        .ok_or(HoldReason::NoWorkers)
}

fn check_eligibility(task: &Task<'_>, worker: &Worker<'_>) -> Result<Slots, HoldReason> {
    orbist_trace::skip!("Pure eligibility calculation, placement records the selected route");
    if !worker.trusted {
        return Err(HoldReason::Untrusted);
    }
    if !task
        .required_permissions
        .iter()
        .all(|permission| worker.permissions.contains(permission))
    {
        return Err(HoldReason::PermissionDenied);
    }
    if worker.config != Some(task.config) {
        return Err(HoldReason::IncompatibleConfig);
    }
    match worker.connection {
        Connection::Remote { online: false, .. } => return Err(HoldReason::Offline),
        Connection::Remote {
            tailscale_connected: false,
            ..
        } => return Err(HoldReason::TailscaleDisconnected),
        _ => {}
    }

    let admission = worker.admission;
    let demand = task.demand;
    let slots = worker.slots(task.kind);
    admission.check(demand, task.priority)?;
    if slots.active >= slots.capacity {
        Err(HoldReason::AtCapacity)
    } else if matches!(task.priority, Priority::Background { .. })
        && slots.active >= slots.capacity.saturating_sub(slots.interactive_reserve)
    {
        Err(HoldReason::InteractiveReserve)
    } else {
        Ok(slots)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranked_by_keeps_ties_in_pool_order_like_a_stable_sort() {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        for size in 0..40 {
            let pool: Vec<(u8, usize)> = (0..size)
                .map(|at| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    (u8::try_from(seed % 3).unwrap_or_default(), at)
                })
                .collect();
            let ranked = super::ranked_by(
                pool.iter().copied(),
                |entry| (entry.1 % 5 != 4).then_some(entry),
                |a, b| a.0.cmp(&b.0),
            );
            let mut expected: Vec<_> = pool
                .iter()
                .copied()
                .filter(|entry| entry.1 % 5 != 4)
                .collect();
            expected.sort_by_key(|entry| entry.0);
            assert_eq!(ranked, expected);
            assert!(
                ranked
                    .windows(2)
                    .all(|pair| pair[0].0 < pair[1].0 || pair[0].1 < pair[1].1)
            );
        }
        let tied = super::ranked_by(
            [(1, 'a'), (0, 'b'), (1, 'c'), (0, 'd'), (1, 'e')],
            Some,
            |a, b| a.0.cmp(&b.0),
        );
        assert_eq!(tied, [(0, 'b'), (0, 'd'), (1, 'a'), (1, 'c'), (1, 'e')]);
    }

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
    const AGENT_SLOTS: Slots = Slots {
        active: 1,
        capacity: 2,
        interactive_reserve: 0,
    };
    const READY: Worker<'_> = Worker {
        permissions: &["task:run", "repo:read", "cache:write"],
        config: Some("build-v2"),
        trusted: true,
        connection: Connection::Remote {
            online: true,
            tailscale_connected: true,
        },
        agent_slots: AGENT_SLOTS,
        build_slots: Slots {
            active: 0,
            capacity: 1,
            interactive_reserve: 0,
        },
        admission: Admission::UNRESTRICTED,
        quality: 0,
    };
    const FULL: Worker<'_> = Worker {
        agent_slots: Slots {
            active: 2,
            ..AGENT_SLOTS
        },
        ..READY
    };
    const OFFLINE: Connection = Connection::Remote {
        online: false,
        tailscale_connected: false,
    };
    const DISCONNECTED: Connection = Connection::Remote {
        online: true,
        tailscale_connected: false,
    };

    #[test]
    fn chooses_least_occupied_fraction_and_breaks_ties_by_machine_id() {
        let mut quarter_full = FULL;
        quarter_full.agent_slots.capacity = 8;
        let mut equally_occupied = READY;
        equally_occupied.agent_slots.capacity = 4;
        let workers = BTreeMap::from([
            ("delta", equally_occupied),
            ("alpha", FULL),
            ("charlie", quarter_full),
            ("bravo", READY),
        ]);
        assert_eq!(rank(&TASK, &workers), Ok(vec!["charlie", "delta", "bravo"]));
        assert_eq!(select_machine(&TASK, &workers), Ok("charlie"));
    }

    #[test]
    fn compares_large_occupied_fractions_exactly() {
        let alpha = Worker {
            agent_slots: Slots {
                active: u32::MAX - 1,
                capacity: u32::MAX,
                ..AGENT_SLOTS
            },
            ..READY
        };
        let bravo = Worker {
            agent_slots: Slots {
                active: u32::MAX - 2,
                capacity: u32::MAX - 1,
                ..AGENT_SLOTS
            },
            ..READY
        };
        let workers = BTreeMap::from([("alpha", alpha), ("bravo", bravo)]);
        assert_eq!(select_machine(&TASK, &workers), Ok("bravo"));
    }

    #[test]
    fn local_worker_can_run_when_remote_workers_are_unreachable() {
        let remote = Worker {
            connection: DISCONNECTED,
            ..READY
        };
        let local = Worker {
            connection: Connection::Local,
            ..READY
        };
        let workers = BTreeMap::from([("alpha", remote), ("local", local)]);
        assert_eq!(select_machine(&TASK, &workers), Ok("local"));
        let mut full_local = local;
        full_local.agent_slots.capacity = local.agent_slots.active;
        let workers = BTreeMap::from([("local", full_local)]);
        assert_eq!(select_machine(&TASK, &workers), Err(HoldReason::AtCapacity));
    }

    #[test]
    fn pin_selects_only_the_named_worker() {
        let workers = BTreeMap::from([("alpha", READY), ("bravo", READY), ("charlie", FULL)]);
        let select = |pin| {
            select_machine(
                &Task {
                    pinned_machine: Some(pin),
                    ..TASK
                },
                &workers,
            )
        };
        assert_eq!(select("bravo"), Ok("bravo"));
        assert_eq!(select("charlie"), Err(HoldReason::AtCapacity));
        assert_eq!(select("absent"), Err(HoldReason::UnknownPin));
    }

    #[test]
    fn reports_each_eligibility_failure() {
        let cases = [
            (
                Worker {
                    trusted: false,
                    ..READY
                },
                HoldReason::Untrusted,
            ),
            (
                Worker {
                    permissions: &["task:run"],
                    ..READY
                },
                HoldReason::PermissionDenied,
            ),
            (
                Worker {
                    config: Some("build-v1"),
                    ..READY
                },
                HoldReason::IncompatibleConfig,
            ),
            (
                Worker {
                    config: None,
                    ..READY
                },
                HoldReason::IncompatibleConfig,
            ),
            (
                Worker {
                    connection: OFFLINE,
                    ..READY
                },
                HoldReason::Offline,
            ),
            (
                Worker {
                    connection: DISCONNECTED,
                    ..READY
                },
                HoldReason::TailscaleDisconnected,
            ),
            (FULL, HoldReason::AtCapacity),
            (
                Worker {
                    agent_slots: Slots {
                        capacity: 0,
                        active: 0,
                        ..AGENT_SLOTS
                    },
                    ..READY
                },
                HoldReason::AtCapacity,
            ),
        ];
        for (worker, reason) in cases {
            let workers = BTreeMap::from([("alpha", worker)]);
            assert_eq!(rank(&TASK, &workers), Err(reason));
            assert_eq!(select_machine(&TASK, &workers), Err(reason));
        }
    }

    #[test]
    fn reports_the_furthest_failed_check_without_a_pin() {
        let offline_and_full = Worker {
            connection: OFFLINE,
            ..FULL
        };
        let workers = BTreeMap::from([("alpha", FULL), ("bravo", offline_and_full)]);
        assert_eq!(select_machine(&TASK, &workers), Err(HoldReason::AtCapacity));
        let pinned = Task {
            pinned_machine: Some("bravo"),
            ..TASK
        };
        assert_eq!(select_machine(&pinned, &workers), Err(HoldReason::Offline));
    }

    #[test]
    fn holds_without_workers() {
        assert_eq!(
            select_machine(&TASK, &BTreeMap::new()),
            Err(HoldReason::NoWorkers)
        );
    }

    #[test]
    fn places_large_work_on_the_32_gib_machine_even_when_the_4_gib_machine_ranks_first() {
        let machine = |ram_mib, quality| Worker {
            admission: Admission {
                ram: ResourceBudget {
                    used: 2048,
                    limit: ram_mib,
                    headroom: ram_mib - 2048,
                },
                ..Admission::UNRESTRICTED
            },
            quality,
            ..READY
        };
        let workers = BTreeMap::from([
            ("small", machine(4096, 2)),
            ("large", machine(32 * 1024, 1)),
        ]);
        let task = |ram_mib, pinned_machine| Task {
            demand: Resources {
                ram_mib,
                ..Resources::default()
            },
            pinned_machine,
            ..TASK
        };
        assert_eq!(select_machine(&task(2048, None), &workers), Ok("small"));
        assert_eq!(select_machine(&task(2049, None), &workers), Ok("large"));
        assert_eq!(
            select_machine(&task(2049, Some("small")), &workers),
            Err(HoldReason::RamLimit)
        );
    }

    #[test]
    fn rejects_work_exceeding_effective_caps_or_physical_headroom_without_overflow() {
        let task = Task {
            demand: Resources {
                cpu_millicores: 500,
                ram_mib: 1024,
                disk_mib: 100,
                network_kbps: 1000,
                gpu_milli_devices: 250,
            },
            ..TASK
        };
        let admission = Admission {
            cpu: ResourceBudget {
                used: 1000,
                limit: 1500,
                headroom: 3000,
            },
            ram: ResourceBudget {
                used: 2048,
                limit: 4096,
                headroom: 1024,
            },
            disk: ResourceBudget {
                used: 900,
                limit: 1000,
                headroom: 100,
            },
            network: ResourceBudget {
                used: 500,
                limit: 1500,
                headroom: 10000,
            },
            gpu: ResourceBudget {
                used: 250,
                limit: 1000,
                headroom: 250,
            },
            ..Admission::UNRESTRICTED
        };
        let select = |admission| {
            select_machine(
                &task,
                &BTreeMap::from([("laptop", Worker { admission, ..READY })]),
            )
        };
        assert_eq!(select(admission), Ok("laptop"));

        let mut constrained = admission;
        constrained.cpu.limit -= 1;
        assert_eq!(select(constrained), Err(HoldReason::CpuLimit));
        constrained = admission;
        constrained.ram.headroom -= 1;
        assert_eq!(select(constrained), Err(HoldReason::RamLimit));
        constrained = admission;
        constrained.disk.used += 1;
        assert_eq!(select(constrained), Err(HoldReason::DiskLimit));
        constrained = admission;
        constrained.network.limit -= 1;
        assert_eq!(select(constrained), Err(HoldReason::NetworkLimit));
        constrained = admission;
        constrained.gpu.headroom -= 1;
        assert_eq!(select(constrained), Err(HoldReason::GpuLimit));
        constrained = admission;
        constrained.cpu.used = u64::MAX;
        constrained.cpu.limit = u64::MAX;
        assert_eq!(select(constrained), Err(HoldReason::CpuLimit));
    }

    #[test]
    fn laptop_conditions_hold_pinned_work_and_send_unpinned_work_to_the_desktop() {
        let power = Admission::UNRESTRICTED;
        let cases = [
            (
                Admission {
                    paused: true,
                    ..power
                },
                HoldReason::Paused,
            ),
            (
                Admission {
                    battery_blocked: true,
                    ..power
                },
                HoldReason::Battery,
            ),
            (
                Admission {
                    thermal_blocked: true,
                    ..power
                },
                HoldReason::Thermal,
            ),
            (
                Admission {
                    outside_schedule: true,
                    ..power
                },
                HoldReason::OutsideSchedule,
            ),
        ];
        let pinned = Task {
            pinned_machine: Some("laptop"),
            ..TASK
        };
        for (admission, reason) in cases {
            let laptop = Worker {
                connection: Connection::Local,
                admission,
                quality: 1,
                ..READY
            };
            let workers = BTreeMap::from([("laptop", laptop), ("desktop", READY)]);
            assert_eq!(select_machine(&TASK, &workers), Ok("desktop"));
            assert_eq!(select_machine(&pinned, &workers), Err(reason));
        }
    }

    #[test]
    fn background_requires_opt_in_and_leaves_a_slot_for_each_kind_of_interactive_work() {
        let agent_slots = Slots {
            active: 1,
            capacity: 2,
            interactive_reserve: 1,
        };
        let worker = Worker {
            agent_slots,
            build_slots: Slots {
                active: 0,
                ..agent_slots
            },
            ..READY
        };
        let mut workers = BTreeMap::from([("desktop", worker)]);
        let task = |kind, priority| Task {
            kind,
            priority,
            ..TASK
        };
        let waiting = Priority::Background { opted_in: false };
        let enabled = Priority::Background { opted_in: true };
        assert_eq!(
            select_machine(&task(WorkKind::Build, waiting), &workers),
            Err(HoldReason::BackgroundNotOptedIn)
        );
        assert_eq!(
            select_machine(&task(WorkKind::Agent, enabled), &workers),
            Err(HoldReason::InteractiveReserve)
        );
        let mut agent_full = worker;
        agent_full.agent_slots.active = agent_full.agent_slots.capacity;
        workers.insert("desktop", agent_full);
        assert_eq!(
            select_machine(&task(WorkKind::Build, enabled), &workers),
            Ok("desktop")
        );

        workers.insert(
            "desktop",
            Worker {
                build_slots: agent_slots,
                ..worker
            },
        );
        assert_eq!(
            select_machine(&task(WorkKind::Build, enabled), &workers),
            Err(HoldReason::InteractiveReserve)
        );
        for kind in [WorkKind::Agent, WorkKind::Build] {
            assert_eq!(
                select_machine(&task(kind, Priority::Interactive), &workers),
                Ok("desktop")
            );
        }
    }

    #[test]
    fn project_quality_precedes_load_and_an_eligible_pin_takes_precedence() {
        let idle = Worker {
            agent_slots: Slots {
                active: 0,
                ..AGENT_SLOTS
            },
            ..READY
        };
        let preferred = Worker {
            quality: 1,
            ..READY
        };
        let workers = BTreeMap::from([("alpha", idle), ("bravo", preferred)]);
        assert_eq!(rank(&TASK, &workers), Ok(vec!["bravo", "alpha"]));
        assert_eq!(select_machine(&TASK, &workers), Ok("bravo"));
        let pinned = Task {
            pinned_machine: Some("alpha"),
            ..TASK
        };
        assert_eq!(rank(&pinned, &workers), Ok(vec!["alpha"]));
        assert_eq!(select_machine(&pinned, &workers), Ok("alpha"));
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    fn task(perm: bool) -> Task<'static> {
        Task {
            required_permissions: if perm { &["p"] } else { &[] },
            config: "c",
            pinned_machine: None,
            kind: kani::any(),
            priority: kani::any(),
            demand: Resources::default(),
        }
    }

    fn worker(has_perm: bool, config: u8) -> Worker<'static> {
        Worker {
            permissions: if has_perm { &["p"] } else { &[] },
            config: match config % 3 {
                0 => None,
                1 => Some("c"),
                _ => Some("other"),
            },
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

    #[kani::proof]
    fn worker_slots__uses_requested_pool() {
        let w = worker(kani::any(), kani::any());
        let kind = kani::any();
        let got = w.slots(kind);
        let expected = if kind == WorkKind::Build {
            w.build_slots
        } else {
            w.agent_slots
        };
        assert_eq!(got.active, expected.active);
        assert_eq!(got.capacity, expected.capacity);
        assert_eq!(got.interactive_reserve, expected.interactive_reserve);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    #[kani::solver(kissat)]
    fn candidate_compare__quality_availability_utilization_then_id() {
        let candidate = |id| Candidate {
            id,
            quality: kani::any(),
            availability: kani::any(),
            slots: kani::any(),
        };
        let a = candidate("a");
        let b = candidate("b");
        let load = a.slots.compare_utilization(b.slots);
        let a_first = if a.quality != b.quality {
            a.quality > b.quality
        } else if a.availability != b.availability {
            a.availability > b.availability
        } else {
            load != Ordering::Greater
        };
        let expected = if a_first {
            Ordering::Less
        } else {
            Ordering::Greater
        };
        assert_eq!(a.compare(&b), expected);
        assert_eq!(b.compare(&a), expected.reverse());
        assert_eq!(a.compare(&a), Ordering::Equal);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    #[kani::solver(kissat)]
    fn slots_compare_utilization__is_exact_and_antisymmetric() {
        let a: Slots = kani::any();
        let b: Slots = kani::any();
        let left = u128::from(a.active) * u128::from(b.capacity);
        let right = u128::from(b.active) * u128::from(a.capacity);
        let expected = if a.capacity > 0 && b.capacity == a.capacity {
            u128::from(a.active).cmp(&u128::from(b.active))
        } else {
            left.cmp(&right)
        };
        assert_eq!(a.compare_utilization(b), expected);
        assert_eq!(a.compare_utilization(b), b.compare_utilization(a).reverse());
        assert_eq!(a.compare_utilization(a), Ordering::Equal);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    #[kani::solver(kissat)]
    fn slots_compare_utilization__emptier_machine_of_equal_size_sorts_first() {
        let a: Slots = kani::any();
        let b = Slots {
            capacity: a.capacity,
            ..kani::any()
        };
        kani::assume(a.capacity > 0);
        kani::assume(a.active < b.active);
        kani::cover!(true);
        assert_eq!(a.compare_utilization(b), Ordering::Less);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn admission_check__unrestricted_admits_any_foreground_or_opted_in_demand() {
        let demand: Resources = kani::any();
        let priority: Priority = kani::any();
        kani::assume(!matches!(
            priority,
            Priority::Background { opted_in: false }
        ));
        kani::cover!(matches!(priority, Priority::Background { opted_in: true }));
        assert_eq!(Admission::UNRESTRICTED.check(demand, priority), Ok(()));
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn admission_check__a_paused_machine_admits_nothing() {
        let mut admission: Admission = kani::any();
        admission.paused = true;
        assert_eq!(
            admission.check(kani::any(), kani::any()),
            Err(HoldReason::Paused)
        );
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn admission_check__background_work_needs_opt_in_before_anything_but_pause() {
        let mut admission: Admission = kani::any();
        admission.paused = false;
        let result = admission.check(kani::any(), Priority::Background { opted_in: false });
        assert_eq!(result, Err(HoldReason::BackgroundNotOptedIn));
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn admission_check__ok_implies_every_gate_is_open_and_demand_fits() {
        let admission: Admission = kani::any();
        let demand: Resources = kani::any();
        let priority: Priority = kani::any();
        if admission.check(demand, priority).is_ok() {
            assert!(!admission.paused);
            assert!(!admission.battery_blocked);
            assert!(!admission.thermal_blocked);
            assert!(!admission.outside_schedule);
            assert!(!matches!(
                priority,
                Priority::Background { opted_in: false }
            ));
            let within = |b: ResourceBudget, d: u64| {
                d <= b.headroom && u128::from(b.used) + u128::from(d) <= u128::from(b.limit)
            };
            assert!(within(admission.cpu, demand.cpu_millicores));
            assert!(within(admission.ram, demand.ram_mib));
            assert!(within(admission.disk, demand.disk_mib));
            assert!(within(admission.network, demand.network_kbps));
            assert!(within(admission.gpu, demand.gpu_milli_devices));
            kani::cover!(true);
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn admission_check__blocked_conditions_are_reported_in_priority_order() {
        let mut admission = Admission::UNRESTRICTED;
        admission.battery_blocked = kani::any();
        admission.thermal_blocked = kani::any();
        admission.outside_schedule = kani::any();
        let result = admission.check(Resources::default(), Priority::Interactive);
        if admission.battery_blocked {
            assert_eq!(result, Err(HoldReason::Battery));
        } else if admission.thermal_blocked {
            assert_eq!(result, Err(HoldReason::Thermal));
        } else if admission.outside_schedule {
            assert_eq!(result, Err(HoldReason::OutsideSchedule));
        } else {
            assert_eq!(result, Ok(()));
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn resource_budget_fits__within_headroom_and_limit_without_overflow() {
        let b: ResourceBudget = kani::any();
        let demand: u64 = kani::any();
        let expected =
            demand <= b.headroom && u128::from(b.used) + u128::from(demand) <= u128::from(b.limit);
        assert_eq!(b.fits(demand), expected);
        kani::cover!(expected);
        kani::cover!(!expected && demand <= b.headroom);
        assert!(ResourceBudget::UNRESTRICTED.fits(demand));
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn check_eligibility__an_untrusted_machine_is_never_eligible() {
        let mut w = worker(kani::any(), kani::any());
        w.trusted = false;
        let t = task(kani::any());
        assert_eq!(
            super::check_eligibility(&t, &w).err(),
            Some(HoldReason::Untrusted)
        );
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn check_eligibility__a_missing_permission_is_never_eligible() {
        let t = task(true);
        let mut w = worker(false, 1);
        w.trusted = true;
        assert!(matches!(
            super::check_eligibility(&t, &w),
            Err(HoldReason::PermissionDenied)
        ));
        w.permissions = &["p"];
        assert!(!matches!(
            super::check_eligibility(&t, &w),
            Err(HoldReason::PermissionDenied)
        ));
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn check_eligibility__only_the_matching_config_is_eligible() {
        let t = task(false);
        let mut w = worker(false, kani::any());
        w.trusted = true;
        let got = super::check_eligibility(&t, &w);
        if w.config != Some("c") {
            assert!(matches!(got, Err(HoldReason::IncompatibleConfig)));
        }
        if got.is_ok() {
            assert_eq!(w.config, Some("c"));
        }
        kani::cover!(got.is_ok());
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn check_eligibility__an_unreachable_remote_is_never_eligible() {
        let t = task(false);
        let mut w = worker(false, 1);
        w.trusted = true;
        let online: bool = kani::any();
        let tailscale: bool = kani::any();
        w.connection = Connection::Remote {
            online,
            tailscale_connected: tailscale,
        };
        let got = super::check_eligibility(&t, &w);
        if !online {
            assert!(matches!(got, Err(HoldReason::Offline)));
        } else if !tailscale {
            assert!(matches!(got, Err(HoldReason::TailscaleDisconnected)));
        }
        w.connection = Connection::Local;
        let local = super::check_eligibility(&t, &w);
        assert!(!matches!(
            local,
            Err(HoldReason::Offline | HoldReason::TailscaleDisconnected)
        ));
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn check_eligibility__ok_returns_the_slots_of_the_work_kind_with_room() {
        let t = task(false);
        let mut w = worker(false, 1);
        w.trusted = true;
        w.connection = Connection::Local;
        if let Ok(slots) = super::check_eligibility(&t, &w) {
            let own = match t.kind {
                WorkKind::Agent => w.agent_slots,
                WorkKind::Build => w.build_slots,
            };
            assert_eq!(slots.active, own.active);
            assert_eq!(slots.capacity, own.capacity);
            assert!(slots.active < slots.capacity);
            if matches!(t.priority, Priority::Background { .. }) {
                assert!(
                    u64::from(slots.active) + u64::from(slots.interactive_reserve)
                        < u64::from(slots.capacity)
                );
            }
            assert!(w.admission.check(t.demand, t.priority).is_ok());
            kani::cover!(matches!(t.priority, Priority::Background { .. }));
            kani::cover!(matches!(t.priority, Priority::Interactive));
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn check_eligibility__full_slots_hold_and_the_reserve_only_binds_background() {
        let mut t = task(false);
        let mut w = worker(false, 1);
        w.trusted = true;
        w.connection = Connection::Local;
        w.admission = Admission::UNRESTRICTED;
        t.demand = Resources::default();
        t.kind = WorkKind::Agent;
        let slots = w.agent_slots;
        t.priority = Priority::Interactive;
        let interactive = super::check_eligibility(&t, &w);
        assert_eq!(interactive.is_ok(), slots.active < slots.capacity);
        if slots.active >= slots.capacity {
            assert!(matches!(interactive, Err(HoldReason::AtCapacity)));
        }
        t.priority = Priority::Background { opted_in: true };
        let background = super::check_eligibility(&t, &w);
        if background.is_ok() {
            assert!(interactive.is_ok());
        }
        if slots.active < slots.capacity && background.is_err() {
            assert!(matches!(background, Err(HoldReason::InteractiveReserve)));
            kani::cover!(true);
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn rank__no_workers_means_no_workers_hold() {
        let workers: BTreeMap<&str, Worker<'_>> = BTreeMap::new();
        let t = task(kani::any());
        assert_eq!(super::rank(&t, &workers), Err(HoldReason::NoWorkers));
        let pinned = Task {
            pinned_machine: Some("a"),
            ..t
        };
        assert_eq!(super::rank(&pinned, &workers), Err(HoldReason::UnknownPin));
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn rank_workers__a_machine_is_listed_exactly_when_eligible() {
        let t = task(kani::any());
        let w = worker(kani::any(), kani::any());
        let workers = [("a", &w)];
        let eligible = super::check_eligibility(&t, &w);
        let got = super::rank_workers(&t, workers);
        kani::cover!(got.is_ok());
        kani::cover!(got.is_err());
        match (&eligible, &got) {
            (Ok(_), Ok(ids)) => {
                assert_eq!(ids.len(), 1);
                assert_eq!(ids[0], "a");
            }
            (Err(reason), Err(held)) => {
                assert_eq!(reason, held);
            }
            _ => {
                assert!(false);
            }
        }
        std::mem::forget(got);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn rank_workers__a_pin_names_only_that_machine() {
        let t = Task {
            pinned_machine: Some("a"),
            ..task(kani::any())
        };
        let w = worker(kani::any(), kani::any());
        let workers = [("a", &w)];
        let by_pin = super::rank_workers(&t, workers);
        assert_eq!(
            by_pin.as_deref(),
            super::check_eligibility(&t, &w)
                .map(|_| &["a"][..])
                .as_deref()
        );
        kani::cover!(by_pin.is_ok());
        kani::cover!(by_pin.is_err());
        let wrong = Task {
            pinned_machine: Some("b"),
            ..t
        };
        assert_eq!(
            super::rank_workers(&wrong, workers),
            Err(HoldReason::UnknownPin)
        );
        std::mem::forget(by_pin);
    }

    fn competitor() -> Worker<'static> {
        let slots = Slots {
            active: u32::from(kani::any::<u8>() % 4),
            capacity: 4 + u32::from(kani::any::<u8>() % 4),
            interactive_reserve: 0,
        };
        Worker {
            trusted: true,
            connection: Connection::Local,
            agent_slots: slots,
            build_slots: slots,
            admission: Admission::UNRESTRICTED,
            ..worker(false, 1)
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn ranked_by__preserves_every_eligible_item_in_preference_order() {
        let [x, y] = kani::any::<[Option<u32>; 2]>();
        let result = super::ranked_by([x, y], |v| v, u32::cmp);
        match (x, y) {
            (None, None) => {
                assert!(result.is_empty());
            }
            (Some(a), None) | (None, Some(a)) => {
                assert_eq!(result.len(), 1);
                assert_eq!(result[0], a);
            }
            (Some(a), Some(b)) => {
                assert_eq!(result.len(), 2);
                assert_eq!(result[0], a.min(b));
                assert_eq!(result[1], a.max(b));
            }
        }
        kani::cover!(x.is_some() && x == y);
        kani::cover!(x.is_none() && y.is_some());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn rank_workers__pin_overrides_a_competitor() {
        let t = Task {
            priority: Priority::Interactive,
            pinned_machine: Some("b"),
            ..task(false)
        };
        let a = competitor();
        let b = competitor();
        let result = super::rank_workers(&t, [("a", &a), ("b", &b)]);
        let ids = result.as_ref().unwrap();
        assert_eq!(ids.len(), 1);
        assert_eq!(ids[0], "b");
        kani::cover!(a.quality > b.quality);
        std::mem::forget(result);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn rank_workers__competing_workers_order() {
        let t = Task {
            priority: Priority::Interactive,
            ..task(false)
        };
        let a = competitor();
        let b = competitor();
        let result = super::rank_workers(&t, [("a", &a), ("b", &b)]);
        let ids = result.as_ref().unwrap();
        let x = a.agent_slots;
        let y = b.agent_slots;
        assert_eq!(ids.len(), 2);
        if a.quality > b.quality
            || (a.quality == b.quality && x.active * y.capacity <= y.active * x.capacity)
        {
            assert_eq!(ids[0], "a");
            assert_eq!(ids[1], "b");
            kani::cover!(a.quality == b.quality && x.active * y.capacity == y.active * x.capacity);
        } else {
            assert_eq!(ids[0], "b");
            assert_eq!(ids[1], "a");
            kani::cover!(a.quality == b.quality);
        }
        std::mem::forget(result);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn select_worker__picks_the_only_eligible_machine_and_reports_why_not() {
        let t = task(kani::any());
        let w = worker(kani::any(), kani::any());
        let workers = [("a", &w)];
        let picked = super::select_worker(&t, workers);
        kani::cover!(picked.is_ok());
        kani::cover!(picked.is_err());
        match super::check_eligibility(&t, &w) {
            Ok(_) => {
                assert_eq!(picked, Ok("a"));
            }
            Err(reason) => {
                assert_eq!(picked, Err(reason));
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn select_machine__no_machines_means_no_workers() {
        let t = task(kani::any());
        let empty: BTreeMap<&str, Worker<'_>> = BTreeMap::new();
        let pinned = Task {
            pinned_machine: Some("a"),
            ..t
        };
        assert_eq!(
            super::select_machine(&pinned, &empty),
            Err(HoldReason::UnknownPin)
        );
        assert_eq!(
            super::select_machine(&t, &empty),
            Err(HoldReason::NoWorkers)
        );
    }
}
