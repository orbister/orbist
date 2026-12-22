use crate::{journal, work::CommandLimits};
use orbist_fleet::{Durable, ReplicaError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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
    #[serde(default)]
    pub ask_above_micros: Option<u64>,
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
            ask_above_micros: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetStatus {
    Unset,
    Within,
    Warn,
    Hold,
    Unknown,
}

#[must_use]
fn check_budget(spent_micros: u64, limit_micros: Option<u64>) -> BudgetStatus {
    orbist_trace::skip!("Pure budget threshold comparison with overflow-safe arithmetic");
    let Some(limit) = limit_micros.filter(|limit| *limit > 0) else {
        return BudgetStatus::Unset;
    };
    if !orbist_policy::spending::admit(Some(spent_micros), limit) {
        return BudgetStatus::Hold;
    }
    let warn_at = (u128::from(limit) * 4).div_ceil(5);
    if u128::from(spent_micros) >= warn_at {
        BudgetStatus::Warn
    } else {
        BudgetStatus::Within
    }
}

impl BudgetStatus {
    #[must_use]
    pub fn hold_reason(self) -> Option<&'static str> {
        orbist_trace::skip!("Pure explanation for the local run and its attention card");
        match self {
            Self::Hold => Some(
                "Budget reached. Raise or clear the budget in Limits & safeguards to continue.",
            ),
            Self::Unknown => Some(
                "Budget usage unknown. Review unpriced or missing usage, or clear the budget in Limits & safeguards.",
            ),
            Self::Unset | Self::Within | Self::Warn => None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Budget {
    pub task: String,
    pub spent: Option<u64>,
    pub limit: u64,
    pub unknown: usize,
    pub receipt: Option<String>,
    known: u64,
    missing: BTreeSet<(String, String)>,
    pub(crate) family: BTreeSet<String>,
}

impl Budget {
    #[must_use]
    pub fn remaining(&self) -> u64 {
        orbist_trace::skip!("Missing usage grants no further spending");
        self.spent
            .map_or(0, |spent| self.limit.saturating_sub(spent))
    }

    #[must_use]
    pub fn status(&self) -> BudgetStatus {
        orbist_trace::skip!("Report the tightest task or ancestor threshold");
        self.spent.map_or(BudgetStatus::Unknown, |spent| {
            check_budget(spent, Some(self.limit))
        })
    }
}

#[derive(Deserialize)]
struct Parent {
    parent: String,
}

pub fn budget(journal: &impl Durable, task: &str) -> Result<Option<Budget>, ReplicaError> {
    orbist_trace::skip!("Resolve each ancestor's allowance against its entire subtree");
    let prefix = "desktop/origin/";
    let mut current = task.to_owned();
    let mut seen = BTreeSet::new();
    let mut result: Option<Budget> = None;
    loop {
        if !seen.insert(current.clone()) {
            return Err(ReplicaError::Contested);
        }
        let parent = journal::read::<Parent>(journal, &format!("{prefix}{current}"))?;
        let ceiling =
            if parent.is_some() {
                journal::read(journal, &format!("spending/limits/task/{current}"))?.or(
                    journal::read::<Limits>(journal, &format!("limits/task/{current}"))?
                        .and_then(|saved| saved.ask_above_micros),
                )
            } else {
                policy(journal, &current)?.ask_above_micros
            };
        if let Some(limit) = ceiling.filter(|v| *v > 0) {
            let links = journal::entries_in::<Parent>(journal, prefix)?;
            let mut family = BTreeSet::from([current.clone()]);
            loop {
                let before = family.len();
                for (key, link) in &links {
                    if family.contains(&link.parent) {
                        family.insert(key[prefix.len()..].to_owned());
                    }
                }
                if family.len() == before {
                    break;
                }
            }
            let (known, mut missing) = super::quota::family_receipts(journal, &family)?;
            let accepted: BTreeSet<(String, String)> =
                journal::read(journal, &format!("spending/accepted/{current}"))?
                    .unwrap_or_default();
            missing.retain(|id| !accepted.contains(id));
            let receipt = if missing.is_empty() {
                None
            } else {
                use sha2::{Digest, Sha256};
                let bytes = serde_json::to_vec(&(&current, known, &missing))?;
                Some(orbist_fleet::checkpoint::hex(&Sha256::digest(bytes)))
            };
            let spent = missing.is_empty().then_some(known);
            let candidate = Budget {
                known,
                unknown: missing.len(),
                receipt,
                missing,
                task: current.clone(),
                spent,
                limit,
                family: BTreeSet::new(),
            };
            if result
                .as_ref()
                .is_none_or(|b| candidate.remaining() < b.remaining())
            {
                result = Some(candidate);
            }
            if let Some(held) = &mut result {
                held.family = family;
            }
        }
        let Some(parent) = parent else {
            break;
        };
        current = parent.parent;
    }
    Ok(result)
}

pub fn allow_more(
    journal: &mut impl Durable,
    task: &str,
    expected: u64,
    spent: u64,
    receipt: Option<&str>,
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Revalidate the exact held receipt and reject duplicate card actions");
    let Some(held) = budget(journal, task)? else {
        return Ok(false);
    };
    if held.limit != expected || held.receipt.as_deref() != receipt {
        return Ok(false);
    }
    let mut changes = Vec::new();
    let raised = if receipt.is_some() {
        let Some(raised) = held.known.checked_add(expected) else {
            return Ok(false);
        };
        let key = format!("spending/accepted/{}", held.task);
        let mut accepted: BTreeSet<(String, String)> =
            journal::read(journal, &key)?.unwrap_or_default();
        accepted.extend(held.missing);
        changes.push(journal::put(key, &accepted)?);
        raised
    } else if let Some(raised) =
        orbist_policy::spending::release(held.limit, held.spent, expected, spent)
    {
        raised
    } else {
        return Ok(false);
    };
    changes.push(journal::put(
        format!("spending/limits/task/{}", held.task),
        &raised,
    )?);
    journal.record(&changes)?;
    Ok(true)
}

pub fn attempt_spend(journal: &impl Durable, attempt: &str) -> Result<Option<u64>, ReplicaError> {
    orbist_trace::skip!("Read only receipts for the signed worker attempt");
    super::quota::spent_micros(journal, &BTreeSet::from([attempt.to_owned()]))
}

pub fn budget_status(journal: &impl Durable, task: &str) -> Result<BudgetStatus, ReplicaError> {
    orbist_trace::skip!("Check the task and all ancestor spending caps");
    Ok(budget(journal, task)?.map_or(BudgetStatus::Unset, |b| b.status()))
}

pub fn parse_budget_usd(raw: &str) -> Result<Option<u64>, &'static str> {
    orbist_trace::skip!("Pure USD budget string parser producing microdollars");
    let trimmed = raw.trim().trim_start_matches('$').trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.starts_with('-') {
        return Err("Enter a positive amount.");
    }
    let (whole_str, frac_str) = match trimmed.split_once('.') {
        Some((w, f)) => {
            if f.contains('.') {
                return Err("Enter a valid dollar amount.");
            }
            (w, f)
        }
        None => (trimmed, ""),
    };
    if (whole_str.is_empty() && frac_str.is_empty())
        || !whole_str.bytes().all(|b| b.is_ascii_digit())
        || !frac_str.bytes().all(|b| b.is_ascii_digit())
        || frac_str.len() > 6
    {
        return Err("Enter a valid dollar amount (up to 6 decimal places).");
    }
    let whole = if whole_str.is_empty() {
        0_u64
    } else {
        whole_str
            .parse::<u64>()
            .map_err(|_| "Amount is too large.")?
    };
    let mut frac = 0_u64;
    let mut scale = 100_000_u64;
    for b in frac_str.bytes() {
        frac = frac.saturating_add(u64::from(b - b'0').saturating_mul(scale));
        scale /= 10;
    }
    let total = whole
        .checked_mul(1_000_000)
        .and_then(|base| base.checked_add(frac))
        .ok_or("Amount is too large.")?;
    if total == 0 {
        return Err("Enter an amount greater than 0, or clear the limit.");
    }
    Ok(Some(total))
}

#[must_use]
pub fn format_budget_usd(micros: u64) -> String {
    orbist_trace::skip!("Pure microdollar formatter without currency symbol");
    let whole = micros / 1_000_000;
    let frac = micros % 1_000_000;
    let sub = format!("{frac:06}");
    let trimmed = sub.trim_end_matches('0');
    if trimmed.len() <= 2 {
        format!("{whole}.{:02}", frac / 10_000)
    } else {
        format!("{whole}.{trimmed}")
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
        self.ask_above_micros = self
            .ask_above_micros
            .into_iter()
            .chain(request.ask_above_micros)
            .min();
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
    let key = task.map_or_else(
        || "limits/default".to_owned(),
        |id| format!("limits/task/{id}"),
    );
    let mut legacy = serde_json::to_value(limits)?;
    if let Some(fields) = legacy.as_object_mut() {
        fields.remove("ask_above_micros");
    }
    let budget_key = format!("spending/{key}");
    let budget = match limits.ask_above_micros {
        Some(value) => journal::put(budget_key, &value)?,
        None => journal::delete(budget_key),
    };
    journal.record(&[journal::put(key, &legacy)?, budget])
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
    let mut limits: Limits = journal::read(journal, "limits/default")?.unwrap_or_default();
    limits.ask_above_micros =
        journal::read(journal, "spending/limits/default")?.or(limits.ask_above_micros);
    let task_limit: Option<u64> = journal::read(journal, &format!("spending/limits/task/{task}"))?;
    if let Some(mut saved) = journal::read::<Limits>(journal, &format!("limits/task/{task}"))? {
        saved.ask_above_micros = task_limit
            .or(saved.ask_above_micros)
            .or(limits.ask_above_micros);
        return Ok(saved);
    }
    limits.ask_above_micros = task_limit.or(limits.ask_above_micros);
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
    Spend(u64, Option<u64>),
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
        Observation::Warning(_) | Observation::Spend(..) => return Ok(()),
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
            ask_above_micros: kani::any(),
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
            if warning {
                (u128::from(age) + 1) * 5 > u128::from(limit) * 4
            } else {
                age >= limit
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_parse_format_and_thresholds() {
        assert_eq!(parse_budget_usd(""), Ok(None));
        assert_eq!(parse_budget_usd("   "), Ok(None));
        assert_eq!(
            parse_budget_usd("0"),
            Err("Enter an amount greater than 0, or clear the limit.")
        );
        assert_eq!(parse_budget_usd("-5"), Err("Enter a positive amount."));
        assert_eq!(
            parse_budget_usd("abc"),
            Err("Enter a valid dollar amount (up to 6 decimal places).")
        );
        assert_eq!(parse_budget_usd("5.00"), Ok(Some(5_000_000)));
        assert_eq!(parse_budget_usd("$12.5"), Ok(Some(12_500_000)));
        assert_eq!(parse_budget_usd("1234567.89"), Ok(Some(1_234_567_890_000)));
        assert_eq!(format_budget_usd(5_000_000), "5.00");
        assert_eq!(format_budget_usd(12_500_000), "12.50");
        assert_eq!(format_budget_usd(1_234_567_890_000), "1234567.89");
        assert_eq!(format_budget_usd(1_234_567), "1.234567");

        assert_eq!(check_budget(100, None), BudgetStatus::Unset);
        assert_eq!(check_budget(100, Some(0)), BudgetStatus::Unset);
        assert_eq!(
            check_budget(3_999_999, Some(5_000_000)),
            BudgetStatus::Within
        );
        assert_eq!(check_budget(4_000_000, Some(5_000_000)), BudgetStatus::Warn);
        assert_eq!(check_budget(4_999_999, Some(5_000_000)), BudgetStatus::Warn);
        assert_eq!(check_budget(5_000_000, Some(5_000_000)), BudgetStatus::Hold);
        assert_eq!(check_budget(u64::MAX, Some(u64::MAX)), BudgetStatus::Hold);
        assert_eq!(
            check_budget(u64::MAX - 1, Some(u64::MAX)),
            BudgetStatus::Warn
        );
    }

    #[test]
    fn tighten_never_raises_budget_limit() {
        let base = Limits {
            ask_above_micros: Some(5_000_000),
            ..Limits::default()
        };
        let looser = Limits {
            ask_above_micros: Some(20_000_000),
            ..Limits::default()
        };
        let tighter = Limits {
            ask_above_micros: Some(2_000_000),
            ..Limits::default()
        };
        assert_eq!(
            base.clone().tightened(&looser).ask_above_micros,
            Some(5_000_000)
        );
        assert_eq!(base.tightened(&tighter).ask_above_micros, Some(2_000_000));
        let unset = Limits::default();
        assert_eq!(unset.tightened(&tighter).ask_above_micros, Some(2_000_000));
    }

    #[test]
    fn expiry_warns_at_eighty_percent_and_stops_at_limit() {
        let limits = Limits::default();
        assert_eq!(limits.expiry(0, 479, 0, true), None);
        assert_eq!(limits.expiry(0, 480, 0, true), Some("TimedOut: silence"));
        assert_eq!(limits.expiry(0, 600, 0, false), Some("TimedOut: silence"));
        assert_eq!(
            limits.expiry(0, 0, 1800, false),
            Some("Stalled: no progress")
        );
        assert_eq!(
            limits.expiry(7200, 0, 0, false),
            Some("TimedOut: wall clock")
        );
    }

    #[test]
    fn previous_reader_accepts_saved_limits() -> Result<(), Box<dyn std::error::Error>> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Previous {
            silence: u64,
            no_progress: u64,
            wall_clock: Option<u64>,
            context: Option<u64>,
            commands: CommandLimits,
            cache_ttl: BTreeMap<String, u64>,
            large_input: u64,
        }
        let dir = tempfile::tempdir()?;
        let mut store = orbist_store::Store::open(&dir.path().join("policy.redb"))?;
        let settings = Limits {
            ask_above_micros: Some(50),
            ..Default::default()
        };
        configure(&mut store, None, &settings)?;
        let old: Previous = journal::read(&store, "limits/default")?.ok_or("missing limits")?;
        assert_eq!(policy(&store, "t1")?, settings);
        assert_eq!(
            Limits {
                silence: old.silence,
                no_progress: old.no_progress,
                wall_clock: old.wall_clock,
                context: old.context,
                commands: old.commands,
                cache_ttl: old.cache_ttl,
                large_input: old.large_input,
                ask_above_micros: None
            },
            Limits::default()
        );
        Ok(())
    }
}
