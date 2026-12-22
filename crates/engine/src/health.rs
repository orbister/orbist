use crate::{execution::TELEMETRY_FRESH_SECS, journal};
use orbist_fleet::{Durable, ReplicaError};
use orbist_protocol::NodeKey;
use orbist_routing::{Pressure, Worker};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod host;

pub const HISTORY_LIMIT: usize = 64;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct Sample {
    pub boot: u64,
    pub sequence: u64,
    pub observed: u64,
    pub revision: u64,
    pub session: Option<u64>,
    pub pressure: Pressure,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Reading {
    pub sample: Sample,
    pub received: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Action {
    Update,
    Drain,
    Resume,
    Reclaim,
    LimitConcurrency(u32),
    Wake,
    Sleep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct Attempt {
    pub id: u64,
    pub action: Action,
    pub session: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Reason {
    Stale,
    Busy,
    Unknown,
    Pressure,
    Conflict,
    Unsupported,
    Disabled,
    OutsideHours,
    NoWork,
    Checkpoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Outcome {
    Pending,
    Updated(bool),
    Applied,
    Reclaimed { bytes: u64, failed: usize },
    Deferred(Reason),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Record {
    pub attempt: Attempt,
    pub at: u64,
    pub outcome: Outcome,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct History {
    pub samples: Vec<Reading>,
    pub outcomes: Vec<Record>,
    pub disconnected: bool,
    pub drained: bool,
    pub ceiling: Option<u32>,
    #[serde(skip_deserializing)]
    pub power: Power,
    pub power_revision: u64,
    #[serde(skip_deserializing)]
    pub stale: bool,
}

impl History {
    fn refresh(&mut self, now: u64) {
        orbist_trace::skip!(
            "Restores freshness and retires legacy power commands on both history reads"
        );
        for record in &mut self.outcomes {
            if matches!(record.attempt.action, Action::Sleep | Action::Wake)
                && record.outcome == Outcome::Pending
            {
                record.outcome = Outcome::Deferred(Reason::Unsupported);
            }
        }
        self.stale = self.disconnected
            || self
                .last_contact()
                .is_none_or(|t| now < t || now - t > TELEMETRY_FRESH_SECS);
    }

    fn receive(&mut self, sample: Sample, now: u64) -> bool {
        orbist_trace::skip!("Updates the bounded sample history before the device saves it");
        if self.samples.last().is_some_and(|last| {
            now < last.received
                || (sample.boot, sample.sequence) <= (last.sample.boot, last.sample.sequence)
        }) {
            return false;
        }
        bounded(
            &mut self.samples,
            Reading {
                sample,
                received: now,
            },
        );
        self.disconnected = false;
        true
    }

    fn previous(&self, attempt: Attempt) -> Option<Outcome> {
        orbist_trace::skip!(
            "Looks up a maintenance receipt before checking or applying the action"
        );
        if let Some(previous) = self.outcomes.iter().find(|o| o.attempt.id == attempt.id) {
            return Some(if previous.attempt == attempt {
                previous.outcome
            } else {
                Outcome::Deferred(Reason::Conflict)
            });
        }
        if self
            .outcomes
            .last()
            .is_some_and(|r| r.attempt.id >= attempt.id)
        {
            return Some(Outcome::Deferred(Reason::Conflict));
        }
        None
    }

    fn deferral(&self, action: Action, check: impl FnOnce() -> Activity) -> Option<Reason> {
        orbist_trace::skip!("Checks maintenance eligibility before the attempt is recorded");
        match action {
            Action::Wake | Action::Sleep => Some(Reason::Unsupported),
            _ if self.stale => Some(Reason::Stale),
            Action::Drain | Action::LimitConcurrency(_) => None,
            _ => self.recommendation(),
        }
        .or_else(|| match check() {
            Activity::Idle => None,
            Activity::Busy if action == Action::Drain => None,
            Activity::Busy => Some(Reason::Busy),
            Activity::Unknown => Some(Reason::Unknown),
        })
    }

    #[must_use]
    pub fn last_contact(&self) -> Option<u64> {
        self.samples.last().map(|r| r.received)
    }
    #[must_use]
    pub fn recommendation(&self) -> Option<Reason> {
        if self.stale {
            return Some(Reason::Stale);
        }
        let p = self.samples.last()?.sample.pressure;
        if p.celsius > p.max_celsius
            || p.battery_percent
                .is_some_and(|b| b < p.min_battery || b > 100)
            || p.free_mib == 0
        {
            return Some(Reason::Pressure);
        }
        (p.agents > 0 || p.builds > 0).then_some(Reason::Busy)
    }
    pub fn constrain(&self, worker: &mut Worker<'_>) {
        worker.admission.paused |= self.drained;
        if let Some(limit) = self.ceiling {
            worker.agent_slots.capacity = worker.agent_slots.capacity.min(limit);
            worker.build_slots.capacity = worker.build_slots.capacity.min(limit);
        }
        if let Some(reading) = self.samples.last() {
            worker.admission.paused |= self.stale;
            reading.sample.pressure.constrain(worker);
        }
    }
}

fn bounded<T>(items: &mut Vec<T>, item: T) {
    items.push(item);
    items.drain(..items.len().saturating_sub(HISTORY_LIMIT));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Activity {
    Idle,
    Busy,
    Unknown,
}

pub struct Device<'a>(&'a NodeKey);
impl<'a> Device<'a> {
    #[must_use]
    pub fn authorized(node: &'a NodeKey, grants: &[NodeKey]) -> Option<Self> {
        grants.contains(node).then_some(Self(node))
    }
    fn key(&self) -> String {
        format!("health/{}", self.0.0)
    }
    pub fn history(&self, db: &impl Durable, now: u64) -> Result<History, ReplicaError> {
        orbist_trace::skip!("Read-only history load; maintain records the outcome");
        let mut state: History = journal::read(db, &self.key())?.unwrap_or_default();
        state.refresh(now);
        Ok(state)
    }
    fn save(&self, db: &mut impl Durable, state: &History) -> Result<(), ReplicaError> {
        db.record(&[journal::put(self.key(), state)?])
    }
    pub fn receive(
        &self,
        db: &mut impl Durable,
        sample: Sample,
        now: u64,
    ) -> Result<bool, ReplicaError> {
        let mut state = self.history(db, now)?;
        orbist_trace::skip!("Rejects stale health readings before the journal write");
        if !state.receive(sample, now) {
            return Ok(false);
        }
        self.save(db, &state)?;
        Ok(true)
    }
    pub fn disconnect(&self, db: &mut impl Durable) -> Result<(), ReplicaError> {
        let mut state = self.history(db, 0)?;
        state.disconnected = true;
        self.save(db, &state)
    }
    pub fn maintain(
        &self,
        db: &mut impl Durable,
        attempt: Attempt,
        now: u64,
        check: impl FnOnce() -> Activity,
        apply: impl FnOnce() -> Outcome,
    ) -> Result<Outcome, ReplicaError> {
        orbist_trace::event!("health.maintained", "now": now);
        let mut state = self.history(db, now)?;
        if let Some(outcome) = state.previous(attempt) {
            return Ok(outcome);
        }
        let reason = state.deferral(attempt.action, check);
        let outcome = if let Some(reason) = reason {
            Outcome::Deferred(reason)
        } else {
            match attempt.action {
                Action::Drain => {
                    state.drained = true;
                    Outcome::Applied
                }
                Action::Resume => {
                    state.drained = false;
                    if state.ceiling == Some(0) {
                        state.ceiling = None;
                    }
                    Outcome::Applied
                }
                Action::LimitConcurrency(limit) => {
                    state.ceiling = Some(limit);
                    state.drained = limit == 0;
                    Outcome::Applied
                }
                _ => {
                    bounded(
                        &mut state.outcomes,
                        Record {
                            attempt,
                            at: now,
                            outcome: Outcome::Pending,
                        },
                    );
                    self.save(db, &state)?;
                    state.outcomes.pop();
                    apply()
                }
            }
        };
        bounded(
            &mut state.outcomes,
            Record {
                attempt,
                at: now,
                outcome,
            },
        );
        self.save(db, &state)?;
        Ok(outcome)
    }

    pub fn settle_pending(
        &self,
        db: &mut impl Durable,
        reclaim: bool,
        outcome: Outcome,
        at: u64,
    ) -> Result<bool, ReplicaError> {
        orbist_trace::event!("health.settled", "reclaim": reclaim, "at": at);
        let mut state = self.history(db, at)?;
        let Some(record) = state.outcomes.iter_mut().rev().find(|record| {
            record.outcome == Outcome::Pending
                && matches!(record.attempt.action, Action::Reclaim) == reclaim
        }) else {
            return Ok(false);
        };
        record.outcome = outcome;
        record.at = at;
        if let (Action::LimitConcurrency(limit), Outcome::Applied) =
            (record.attempt.action, outcome)
        {
            state.ceiling = Some(limit);
            state.drained = limit == 0;
        }
        self.save(db, &state)?;
        Ok(true)
    }
}

pub(crate) fn placement(
    db: &impl Durable,
    node: &NodeKey,
    now: u64,
    worker: &mut Worker<'_>,
) -> Result<(), ReplicaError> {
    Device(node).history(db, now)?.constrain(worker);
    Ok(())
}

pub fn read_history(
    home: &orbist_fleet::Coordinator,
    node: &NodeKey,
    now: u64,
) -> Result<History, ReplicaError> {
    orbist_trace::skip!("Read-only history load from coordinator journal");
    let mut state: History = journal::get(home, &format!("health/{}", node.0))?.unwrap_or_default();
    state.refresh(now);
    Ok(state)
}

#[derive(Debug, Clone, Copy)]
#[allow(clippy::struct_excessive_bools)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct CacheEntry {
    pub owned: bool,
    pub contained: bool,
    pub link: bool,
    pub building: bool,
    pub rebuildable: bool,
    pub bytes: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    Missing,
    Leased,
    Unsafe,
    Failed,
}
pub trait CacheStore {
    fn with_exclusive(&mut self, id: u64, allow: fn(&CacheEntry) -> bool) -> Result<u64, Skip>;
}
#[derive(Default)]
pub struct Reclaimed {
    pub bytes: u64,
    pub skipped: BTreeMap<u64, Skip>,
}
pub fn reclaim(cache: &mut impl CacheStore, ids: impl IntoIterator<Item = u64>) -> Reclaimed {
    let mut result = Reclaimed::default();
    for id in ids {
        match cache.with_exclusive(id, |e| {
            e.owned && e.contained && !e.link && !e.building && e.rebuildable
        }) {
            Ok(bytes) => result.bytes = result.bytes.saturating_add(bytes),
            Err(reason) => {
                result.skipped.insert(id, reason);
            }
        }
    }
    result
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
pub struct Power {
    pub wake: bool,
    pub sleep: bool,
    pub hours: Option<(u8, u8)>,
}

pub struct Usage {
    pub service: Vec<orbist_cloud::Usage>,
    pub provider: crate::execution::Standing,
}

pub fn usage(
    db: &impl Durable,
    ledger: &orbist_cloud::Ledger,
    account: &str,
    now_ms: u64,
) -> Result<Usage, orbist_cloud::Reason> {
    let service = orbist_cloud::Resource::ALL
        .into_iter()
        .map(|r| ledger.usage(r))
        .collect::<Result<_, _>>()?;
    let provider = crate::execution::standing(db, account, now_ms)
        .map_err(|_| orbist_cloud::Reason::Unavailable)?;
    Ok(Usage { service, provider })
}

pub(crate) fn remote_sample(
    telemetry: &crate::execution::Telemetry,
    capacity: &crate::execution::Capacity,
    observed: u64,
) -> Option<Sample> {
    let ram = *capacity.caps.get(&crate::execution::Gauge::Ram)?;
    Some(Sample {
        boot: 0,
        sequence: observed,
        observed,
        revision: 0,
        session: None,
        pressure: Pressure {
            free_mib: ram.saturating_sub(telemetry.used.ram_mib),
            agent_limit: capacity.agents,
            build_limit: capacity.builds,
            agents: 0,
            builds: 0,
            battery_percent: telemetry.battery_percent,
            min_battery: capacity.min_battery_percent,
            celsius: telemetry.celsius,
            max_celsius: capacity.max_celsius,
        },
    })
}

#[must_use]
pub fn project(
    device: orbist_protocol::cloud::Id,
    history: &History,
) -> orbist_protocol::cloud::HealthView {
    orbist_trace::skip!("Pure projection of history into a health view");
    let mut host = orbist_protocol::cloud::HealthView {
        drained: history.drained,
        device,
        last_contact: history.last_contact(),
        stale: history.stale,
        power: "Unknown".into(),
        recommendation: match history.recommendation() {
            Some(Reason::Pressure) => history.samples.last().map_or_else(
                || "Pressure".to_owned(),
                |last| {
                    let p = last.sample.pressure;
                    if p.celsius > p.max_celsius {
                        "Thermal pressure · concurrency reduced".to_owned()
                    } else if p
                        .battery_percent
                        .is_some_and(|b| b < p.min_battery || b > 100)
                    {
                        "Low battery · concurrency reduced".to_owned()
                    } else {
                        "Low memory · concurrency reduced".to_owned()
                    }
                },
            ),
            Some(reason) => format!("{reason:?}"),
            None if history.drained => "Drained · new dispatch paused".to_owned(),
            None => "No adjustment recommended".to_owned(),
        },
        policy: orbist_protocol::cloud::PowerChange {
            device,
            ..orbist_protocol::cloud::PowerChange::default()
        },
        ..orbist_protocol::cloud::HealthView::default()
    };
    if let Some(last) = history.samples.last() {
        let p = last.sample.pressure;
        host.free_memory = Some(p.free_mib);
        host.power = p.battery_percent.map_or_else(
            || "External power".to_owned(),
            |pct| format!("{pct}% battery"),
        );
        let limit = if history.drained {
            0
        } else {
            history.ceiling.unwrap_or(u32::MAX)
        };
        let pressured = history.recommendation() == Some(Reason::Pressure);
        if pressured {
            host.agent_slots = 0;
            host.build_slots = 0;
        } else {
            host.agent_slots = p.agent_limit.min(limit).saturating_sub(p.agents);
            host.build_slots = p.build_limit.min(limit).saturating_sub(p.builds);
        }
    }
    host
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    fn one(reading: Reading) -> History {
        History {
            samples: vec![reading],
            ..History::default()
        }
    }

    fn recent() -> History {
        one(Reading {
            sample: kani::any(),
            received: kani::any(),
        })
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn device_authorized__grant_is_specific_to_a_node() {
        let ch = kani::any::<u8>() & 127;
        let node = NodeKey(char::from(ch).into());
        assert!(Device::authorized(&node, &[]).is_none());
        let grants = [NodeKey("w".into())];
        let access = Device::authorized(&node, &grants);
        assert_eq!(access.is_some(), ch == b'w');
        kani::cover!(access.is_some());
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn history_last_contact__use_receipt_time_instead_of_the_remote_clock() {
        let h = recent();
        assert_eq!(h.last_contact(), Some(h.samples[0].received));
        assert_eq!(History::default().last_contact(), None);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn history_refresh__clock_rollback_disconnect_and_age() {
        let mut h = recent();
        h.disconnected = kani::any();
        let now = kani::any::<u64>();
        let elapsed = now.checked_sub(h.samples[0].received);
        h.refresh(now);
        assert_eq!(!h.stale, !h.disconnected && matches!(elapsed, Some(0..=60)));
        kani::cover!(elapsed == Some(60) && !h.stale);
        kani::cover!(elapsed == Some(61) && h.stale);
        kani::cover!(elapsed.is_none());
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn history_refresh__discard_only_legacy_pending_power_actions() {
        let attempt: Attempt = kani::any();
        let outcome: Outcome = kani::any();
        let mut h = History {
            outcomes: vec![Record {
                attempt,
                outcome,
                at: 0,
            }],
            ..History::default()
        };
        h.refresh(kani::any());
        let retired =
            matches!(attempt.action, Action::Sleep | Action::Wake) && outcome == Outcome::Pending;
        assert_eq!(
            h.outcomes[0].outcome,
            if retired {
                Outcome::Deferred(Reason::Unsupported)
            } else {
                outcome
            }
        );
        assert!(h.stale);
        kani::cover!(retired);
        kani::cover!(attempt.action == Action::Reclaim && outcome == Outcome::Pending);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn history_receive__reject_stale_boot_sequence_and_receipt_time() {
        let mut h = recent();
        h.disconnected = true;
        let prior = h.samples[0];
        let next: Sample = kani::any();
        let now = kani::any();
        let ok = h.receive(next, now);
        let newer = next.boot > prior.sample.boot
            || (next.boot == prior.sample.boot && next.sequence > prior.sample.sequence);
        assert_eq!(ok, now >= prior.received && newer);
        assert_eq!(h.samples.len(), 1 + usize::from(ok));
        assert_eq!(h.disconnected, !ok);
        assert_eq!(
            h.last_contact(),
            Some(if ok { now } else { prior.received })
        );
        kani::cover!(ok && next.sequence == 0 && next.boot > prior.sample.boot);
        kani::cover!(
            !ok && next.boot == prior.sample.boot && next.sequence == prior.sample.sequence
        );
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn bounded__discard_only_the_oldest_entry_at_sixty_four() {
        let mut ids = Vec::with_capacity(65);
        ids.extend_from_slice(&[0u8; 64]);
        let old = kani::any();
        ids[1] = old;
        let latest = kani::any();
        super::bounded(&mut ids, latest);
        assert_eq!(ids.len(), 64);
        assert_eq!(ids[0], old);
        assert_eq!(ids[63], latest);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn history_previous__same_attempt_replays_and_stale_or_changed_attempt_conflicts() {
        let previous: Attempt = kani::any();
        let next: Attempt = kani::any();
        let outcome = kani::any();
        let h = History {
            outcomes: vec![Record {
                attempt: previous,
                outcome,
                at: 0,
            }],
            ..History::default()
        };
        let result = h.previous(next);
        if next.id > previous.id {
            assert!(result.is_none());
        } else if next.id == previous.id
            && previous.session == next.session
            && previous.action == next.action
        {
            assert_eq!(result, Some(outcome));
        } else {
            assert_eq!(result, Some(Outcome::Deferred(Reason::Conflict)));
        }
        kani::cover!(next.id == previous.id && next.session != previous.session);
        kani::cover!(next == previous && outcome == Outcome::Applied);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn history_recommendation__stale_then_unsafe_pressure_then_busy() {
        let mut h = recent();
        h.stale = kani::any();
        let p = h.samples[0].sample.pressure;
        let safe = p
            .battery_percent
            .is_none_or(|v| (p.min_battery..=100).contains(&v))
            && p.free_mib > 0
            && p.celsius <= p.max_celsius;
        let expected = if h.stale {
            Some(Reason::Stale)
        } else if !safe {
            Some(Reason::Pressure)
        } else if (p.agents | p.builds) != 0 {
            Some(Reason::Busy)
        } else {
            None
        };
        assert_eq!(h.recommendation(), expected);
        kani::cover!(expected == None);
        kani::cover!(p.battery_percent == Some(101) && expected == Some(Reason::Pressure));
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn history_deferral__no_power_action_no_stale_start_or_unknown_activity() {
        let mut h = recent();
        h.stale = kani::any();
        let action = kani::any();
        let activity = kani::any();
        let reason = h.deferral(action, || activity);
        if matches!(action, Action::Wake | Action::Sleep) {
            assert_eq!(reason, Some(Reason::Unsupported));
        } else if h.stale {
            assert_eq!(reason, Some(Reason::Stale));
        } else if action == Action::Drain && activity == Activity::Busy {
            assert!(reason.is_none());
        } else if activity != Activity::Idle {
            assert!(reason.is_some());
        } else if matches!(action, Action::Drain | Action::LimitConcurrency(_)) {
            assert!(reason.is_none());
        } else {
            assert_eq!(reason, h.recommendation());
        }
        kani::cover!(activity == Activity::Busy && reason.is_none());
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn history_constrain__staleness_and_ceilings_never_open_admission() {
        let mut h = recent();
        h.stale = kani::any();
        h.drained = kani::any();
        h.ceiling = kani::any();
        let mut worker = Worker {
            permissions: &[],
            config: None,
            trusted: kani::any(),
            connection: kani::any(),
            agent_slots: kani::any(),
            build_slots: kani::any(),
            admission: kani::any(),
            quality: kani::any(),
        };
        let paused = worker.admission.paused;
        let agents = worker.agent_slots.capacity;
        let builds = worker.build_slots.capacity;
        let limit = h.ceiling.unwrap_or(u32::MAX);
        h.constrain(&mut worker);
        let pressure = h.samples[0].sample.pressure;
        assert_eq!(worker.admission.paused, paused || h.stale || h.drained);
        assert_eq!(
            worker.agent_slots.capacity,
            agents.min(limit).min(pressure.agent_limit)
        );
        assert_eq!(
            worker.build_slots.capacity,
            builds.min(limit).min(pressure.build_limit)
        );
        assert!(worker.admission.ram.headroom <= pressure.free_mib);
        kani::cover!(limit == 0 && !paused);
        kani::cover!(!worker.admission.paused && limit > 0);
    }

    struct Cache(CacheEntry);
    impl CacheStore for Cache {
        fn with_exclusive(&mut self, id: u64, allow: fn(&CacheEntry) -> bool) -> Result<u64, Skip> {
            assert_eq!(id, 7);
            if allow(&self.0) {
                Ok(self.0.bytes)
            } else {
                Err(Skip::Unsafe)
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn reclaim__only_owned_contained_rebuildable_idle_nonlinks() {
        let entry: CacheEntry = kani::any();
        let result = super::reclaim(&mut Cache(entry), [7]);
        if entry.link || entry.building || !entry.contained || !entry.owned || !entry.rebuildable {
            assert_eq!(result.bytes, 0);
            assert_eq!(result.skipped.get(&7), Some(&Skip::Unsafe));
        } else {
            assert_eq!(result.bytes, entry.bytes);
            assert!(result.skipped.is_empty());
        }
        kani::cover!(result.bytes == u64::MAX);
        std::mem::forget(result);
    }
}
