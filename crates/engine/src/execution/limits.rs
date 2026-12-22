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
    if spent_micros >= limit {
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
        if let Some(limit) = policy(journal, &current)?
            .ask_above_micros
            .filter(|v| *v > 0)
        {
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
            let spent = super::quota::spent_micros(journal, &family)?;
            let candidate = Budget {
                task: current.clone(),
                spent,
                limit,
            };
            if result
                .as_ref()
                .is_none_or(|b| candidate.remaining() < b.remaining())
            {
                result = Some(candidate);
            }
        }
        let Some(parent) = journal::read::<Parent>(journal, &format!("{prefix}{current}"))? else {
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
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Revalidate the exact held receipt and reject duplicate card actions");
    let Some(held) = budget(journal, task)? else {
        return Ok(false);
    };
    if held.limit != expected || held.spent != Some(spent) || spent < expected {
        return Ok(false);
    }
    let Some(raised) = spent.checked_add(expected) else {
        return Ok(false);
    };
    let mut settings = policy(journal, &held.task)?;
    settings.ask_above_micros = Some(raised);
    configure(journal, Some(&held.task), &settings)?;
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
    let mut limits: Limits = journal::read(journal, "limits/default")?.unwrap_or_default();
    if let Some(mut saved) = journal::read::<Limits>(journal, &format!("limits/task/{task}"))? {
        saved.ask_above_micros = saved.ask_above_micros.or(limits.ask_above_micros);
        return Ok(saved);
    }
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

    fn has_non_test_call(source: &str, name: &str) -> bool {
        let body = source.split("#[cfg(test)]").next().unwrap_or(source);
        let pattern = format!("{name}(");
        let def_pattern = format!("fn {name}");
        body.lines().any(|line| {
            let trimmed = line.trim();
            if trimmed.starts_with(&def_pattern)
                || trimmed.starts_with(&format!("pub fn {name}"))
                || trimmed.starts_with(&format!("pub(crate) fn {name}"))
                || trimmed.starts_with(&format!("pub(super) fn {name}"))
            {
                return false;
            }
            let Some(at) = trimmed.find(&pattern) else {
                return false;
            };
            at == 0
                || !trimmed.as_bytes()[at - 1].is_ascii_alphanumeric()
                    && trimmed.as_bytes()[at - 1] != b'_'
        })
    }

    #[test]
    fn policy_functions_have_production_callers() {
        let limits_rs = include_str!("limits.rs");
        let host_rs = include_str!("../desktop/host.rs");
        let machine_rs = include_str!("../desktop/machine.rs");
        let routes_rs = include_str!("../desktop/routes.rs");
        let cards_rs = include_str!("../desktop/cards.rs");
        let pools_rs = include_str!("pools.rs");
        let explain_rs = include_str!("explain.rs");
        assert!(has_non_test_call(limits_rs, "check_budget"));
        assert!(
            has_non_test_call(host_rs, "budget_status")
                && has_non_test_call(machine_rs, "budget_status")
        );
        assert!(
            has_non_test_call(host_rs, "hold_reason")
                && has_non_test_call(machine_rs, "hold_reason")
        );
        assert!(has_non_test_call(cards_rs, "switch_offer"));
        assert!(has_non_test_call(pools_rs, "can_switch_held"));
        assert!(has_non_test_call(host_rs, "switch_held_account"));
        assert!(
            has_non_test_call(explain_rs, "choose_route")
                && has_non_test_call(routes_rs, "choose_route")
        );
        assert!(!has_non_test_call(
            "fn uncalled() {}\n#[cfg(test)]\nmod tests { fn t() { uncalled(); } }",
            "uncalled"
        ));
    }
}
