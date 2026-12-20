use crate::{journal, work::CommandLimits};
use orbist_fleet::{Durable, ReplicaError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    pub silence: u64,
    pub no_progress: u64,
    pub wall_clock: Option<u64>,
    pub context: Option<u64>,
    pub commands: CommandLimits,
    pub cache_ttl: BTreeMap<String, u64>,
    pub large_input: u64,
}

impl Default for Limits {
    fn default() -> Self {
        orbist_trace::skip!("Policy defaults for journals without limits");
        Self {
            silence: 600,
            no_progress: 1800,
            wall_clock: Some(7200),
            context: None,
            commands: CommandLimits::default(),
            cache_ttl: BTreeMap::new(),
            large_input: 200_000,
        }
    }
}

impl Limits {
    #[must_use]
    pub fn tightened(mut self, request: &Self) -> Self {
        orbist_trace::skip!("Pure comparison with the trusted grant");
        self.silence = self.silence.min(request.silence);
        self.no_progress = self.no_progress.min(request.no_progress);
        self.wall_clock = self.wall_clock.into_iter().chain(request.wall_clock).min();
        self.context = self.context.into_iter().chain(request.context).min();
        self.commands.timeout = self.commands.timeout.min(request.commands.timeout);
        self.commands.max_rss = self.commands.max_rss.min(request.commands.max_rss);
        self
    }

    pub(super) fn expiry(
        &self,
        elapsed: u64,
        silence: u64,
        idle: u64,
        warning: bool,
    ) -> Option<&'static str> {
        orbist_trace::skip!("Monotonic comparisons on every native driver poll");
        [
            (self.wall_clock, elapsed, "TimedOut: wall clock"),
            (Some(self.silence), silence, "TimedOut: silence"),
            (Some(self.no_progress), idle, "Stalled: no progress"),
        ]
        .into_iter()
        .find_map(|(limit, age, reason)| {
            let seconds = limit?;
            (age >= if warning {
                seconds - seconds.div_ceil(5)
            } else {
                seconds
            })
            .then_some(reason)
        })
    }
}

pub fn configure(
    journal: &mut impl Durable,
    task: Option<&str>,
    limits: &Limits,
) -> Result<(), ReplicaError> {
    orbist_trace::event!("limits.configured","task":task);
    journal.record(&[journal::put(
        task.map_or_else(
            || "limits/default".to_owned(),
            |id| format!("limits/task/{id}"),
        ),
        limits,
    )?])
}

pub fn tighten(
    journal: &mut impl Durable,
    task: &str,
    requested: &Limits,
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Only the effective task limits are persisted by configure");
    let limits = policy(journal, task)?.tightened(requested);
    configure(journal, Some(task), &limits)
}

pub fn policy(journal: &impl Durable, task: &str) -> Result<Limits, ReplicaError> {
    orbist_trace::skip!("Read policy at dispatch and grant boundaries");
    if let Some(saved) = journal::read(journal, &format!("limits/task/{task}"))? {
        return Ok(saved);
    }
    let mut limits: Limits = journal::read(journal, "limits/default")?.unwrap_or_default();
    if journal::read::<super::Demand>(journal, &format!("demand/{task}"))?
        .is_some_and(|d| d.priority == super::Priority::Interactive)
    {
        limits.wall_clock = None;
    }
    Ok(limits)
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Cache {
    pub account: String,
    pub provider: String,
    pub last_turn_at: u64,
    pub input: u64,
}

impl Cache {
    #[must_use]
    pub fn warm(&self, limits: &Limits, now: u64) -> bool {
        orbist_trace::skip!("Age comparison for route ranking");
        now.checked_sub(self.last_turn_at)
            .is_some_and(|age| age < limits.cache_ttl.get(&self.provider).copied().unwrap_or(300))
    }
}

pub fn cache(journal: &impl Durable, task: &str) -> Result<Option<Cache>, ReplicaError> {
    orbist_trace::skip!("Read last conversation usage for routing");
    journal::read(journal, &format!("cache/{task}"))
}

#[derive(Default, Serialize, Deserialize)]
pub struct Daily {
    #[serde(default)]
    entries: u64,
    pub cold: u64,
    pub large: u64,
    pub compactions: u64,
}

#[derive(Clone, Debug)]
pub enum Observation {
    Warning(Option<&'static str>),
    Input(u64),
    Compaction,
    Cold(u64),
}

pub fn observe(
    journal: &mut impl Durable,
    task: &str,
    account: &str,
    provider: &str,
    now: u64,
    event: &Observation,
) -> Result<(), ReplicaError> {
    orbist_trace::event!("context.observed","task":task,"at":now);
    let day = now / 86400;
    let key = format!("context-day/{day}");
    let mut totals: Daily = journal::read(journal, &key)?.unwrap_or_default();
    let mut changes = Vec::new();
    let line = match event {
        Observation::Input(input) => {
            let large = *input >= policy(journal, task)?.large_input;
            totals.large += u64::from(large);
            changes.push(journal::put(
                format!("cache/{task}"),
                &Cache {
                    account: account.into(),
                    provider: provider.into(),
                    last_turn_at: now,
                    input: *input,
                },
            )?);
            format!("input {input}, large={large}")
        }
        Observation::Cold(input) => {
            totals.cold += 1;
            format!("resumed cold, estimated extra {input} tokens")
        }
        Observation::Compaction => {
            totals.compactions += 1;
            "compaction".into()
        }
        Observation::Warning(_) => return Ok(()),
    };
    totals.entries += 1;
    let index = totals.entries;
    changes.push(journal::put(key, &totals)?);
    changes.push(journal::put(
        format!("context-entry/{day}/{task}/{now}/{index}"),
        &format!("{day} {task}: {line}"),
    )?);
    journal.record(&changes)
}

pub fn usage(journal: &impl Durable) -> Result<Vec<String>, ReplicaError> {
    orbist_trace::skip!("Read daily context counters and ledger lines");
    let mut lines: Vec<String> = journal::scan(journal, "context-entry/")?;
    for (key, t) in journal::entries_in::<Daily>(journal, "context-day/")? {
        lines.push(format!(
            "{key}: cold {}, large {}, compactions {}",
            t.cold, t.large, t.compactions
        ));
    }
    Ok(lines)
}

pub fn daily(journal: &impl Durable, since: u64) -> Result<Vec<(u64, Daily)>, ReplicaError> {
    orbist_trace::skip!("Read context totals for the selected usage period");
    Ok(journal::entries_in(journal, "context-day/")?
        .into_iter()
        .filter_map(|(key, value)| {
            let day = key.strip_prefix("context-day/")?.parse::<u64>().ok()?;
            (day >= since).then_some((day, value))
        })
        .collect())
}

pub(crate) fn cache_summary(
    journal: &impl Durable,
    task: &str,
    now: u64,
) -> Result<Option<String>, ReplicaError> {
    orbist_trace::skip!("Describe cache age without disclosing session contents");
    let Some(previous) = cache(journal, task)? else {
        return Ok(None);
    };
    Ok(Some(if previous.warm(&policy(journal, task)?, now) {
        "warm".into()
    } else {
        format!("cold, estimated extra {} tokens", previous.input)
    }))
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    fn limits() -> Limits {
        Limits {
            silence: kani::any(),
            no_progress: kani::any(),
            wall_clock: kani::any(),
            context: kani::any(),
            commands: CommandLimits {
                timeout: kani::any(),
                max_rss: kani::any(),
            },
            large_input: kani::any(),
            cache_ttl: BTreeMap::new(),
        }
    }

    fn tighter(a: Option<u64>, b: Option<u64>) -> Option<u64> {
        match (a, b) {
            (Some(x), Some(y)) => Some(x.min(y)),
            _ => a.or(b),
        }
    }

    #[kani::proof]
    fn limits_default__established_wall_stall_and_silence_windows() {
        let l = Limits::default();
        assert_eq!(l.wall_clock, Some(7200));
        assert_eq!(l.no_progress, 1800);
        assert_eq!(l.silence, 600);
        assert_eq!(l.large_input, 200000);
        assert_eq!(l.context, None);
        std::mem::forget(l);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn limits_tightened__requests_cannot_relax_trusted_limits() {
        let trusted = limits();
        let requested = limits();
        let wall = tighter(trusted.wall_clock, requested.wall_clock);
        let context = tighter(trusted.context, requested.context);
        let silence = trusted.silence.min(requested.silence);
        let progress = trusted.no_progress.min(requested.no_progress);
        let timeout = trusted.commands.timeout.min(requested.commands.timeout);
        let memory = trusted.commands.max_rss.min(requested.commands.max_rss);
        let input = trusted.large_input;
        let result = trusted.tightened(&requested);
        assert_eq!(result.wall_clock, wall);
        assert_eq!(result.context, context);
        assert_eq!(result.commands.timeout, timeout);
        assert_eq!(result.commands.max_rss, memory);
        assert_eq!(result.silence, silence);
        assert_eq!(result.no_progress, progress);
        assert_eq!(result.large_input, input);
        kani::cover!(requested.wall_clock == None && result.wall_clock == Some(0));
        kani::cover!(result.context == Some(u64::MAX));
        std::mem::forget((requested, result));
    }

    #[kani::proof]
    #[kani::unwind(22)]
    fn limits_expiry__wall_then_silence_then_stall_with_early_warning() {
        let limits = limits();
        let elapsed = kani::any();
        let silent = kani::any();
        let idle = kani::any();
        let warning = kani::any();
        let hit = |age: u64, limit: u64| {
            let threshold = if warning {
                u128::from(limit) * 4 / 5
            } else {
                u128::from(limit)
            };
            u128::from(age) >= threshold
        };
        let expected = if limits.wall_clock.is_some_and(|wall| hit(elapsed, wall)) {
            Some("TimedOut: wall clock")
        } else if hit(silent, limits.silence) {
            Some("TimedOut: silence")
        } else if hit(idle, limits.no_progress) {
            Some("Stalled: no progress")
        } else {
            None
        };
        let reason = limits.expiry(elapsed, silent, idle, warning);
        assert_eq!(reason, expected);
        kani::cover!(reason.is_none());
        kani::cover!(warning && limits.wall_clock == Some(u64::MAX) && elapsed == u64::MAX);
        std::mem::forget(limits);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn cache_warm__default_ttl_expires_at_five_minutes_and_clock_rollback_is_cold() {
        let limits = Limits::default();
        let last = kani::any();
        let now = kani::any::<u64>();
        let cache = Cache {
            account: "a".into(),
            provider: "p".into(),
            last_turn_at: last,
            input: kani::any(),
        };
        assert_eq!(cache.warm(&limits, now), now >= last && now - last < 300);
        kani::cover!(now.checked_sub(last) == Some(300));
        kani::cover!(now < last);
        std::mem::forget(limits);
    }
}
