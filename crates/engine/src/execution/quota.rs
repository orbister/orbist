use std::{
    collections::{BTreeMap, BTreeSet},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use orbist_fleet::{Coordinator, Durable, ReplicaError};
use orbist_protocol::{PeerIdentity, QUOTA_READER, Refusal};
use orbist_remote::usage::{TokenCounts, UsageEvent};
use serde::{Deserialize, Serialize};

use super::effects::effect;
use crate::journal;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sample {
    pub window: u64,
    pub remaining: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allowance {
    Unknown,
    Stale(u64),
    Fresh(u64),
}

pub trait QuotaReader {
    fn read(&self, account: &str) -> Option<Sample>;
}

#[must_use]
pub fn quota_ttl_ms() -> u64 {
    orbist_trace::skip!("Read configured admission and poll interval");
    std::env::var("ORBIST_QUOTA_TTL_SECONDS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(120)
        .saturating_mul(1000)
}
const HOUR: u64 = 3_600_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    pub window: u64,
    pub remaining: u64,
    pub limit: Option<u64>,
    pub resets_at: Option<u64>,
    #[serde(default)]
    pub window_ms: Option<u64>,
    #[serde(default)]
    pub percentage: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandReader {
    pub program: String,
    pub arguments: Vec<String>,
}

impl CommandReader {
    fn read_account(&self, account: &str) -> Option<Reading> {
        let output = Command::new(&self.program)
            .args(&self.arguments)
            .arg(account)
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| serde_json::from_slice(&output.stdout).ok())
            .flatten()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaWindow {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub window_id: u64,
    pub remaining: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    #[serde(default)]
    pub percentage: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_ms: Option<u64>,
    #[serde(default)]
    pub observed_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_remaining: Option<u64>,
}

impl QuotaWindow {
    #[must_use]
    pub fn as_reading(&self) -> Reading {
        orbist_trace::skip!("Pure projection from QuotaWindow to legacy Reading");
        Reading {
            window: self.window_id,
            remaining: self.remaining,
            limit: self.limit,
            resets_at: self.resets_at,
            window_ms: self.window_ms,
            percentage: self.percentage,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraBalance {
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance_minor: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spent_minor: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_minor: Option<i64>,
    #[serde(default)]
    pub exponent: u8,
    #[serde(default)]
    pub unlimited: bool,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<String>,
    #[serde(default)]
    pub observed_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowStanding {
    pub id: String,
    pub label: String,
    pub pool: Option<String>,
    pub model: Option<String>,
    pub allowance: Allowance,
    pub percent_remaining: Option<u64>,
    pub percent_used: Option<u64>,
    pub expected: Option<u8>,
    pub pace_per_hour: Option<u64>,
    pub resets_at: Option<u64>,
    pub window_ms: Option<u64>,
    pub read_at: Option<u64>,
    pub unit: Option<String>,
    pub failed: bool,
    pub exhausted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    pub allowance: Allowance,
    pub percent: Option<u64>,
    pub expected: Option<u8>,
    pub pace_per_hour: Option<u64>,
    pub resets_at: Option<u64>,
    pub read_at: Option<u64>,
    pub failed: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Meter {
    limit: Option<u64>,
    resets_at: Option<u64>,
    read_at: u64,
    first_at: u64,
    first_remaining: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    window_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    percentage: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Ledger {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    system1: BTreeMap<String, serde_json::Value>,
    sample: Option<Sample>,
    fresh: bool,
    charges: Vec<String>,
    #[serde(default)]
    unresolved: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    charge_tasks: BTreeMap<String, String>,
    #[serde(default)]
    costs: Vec<u64>,
    #[serde(default)]
    meter: Option<Meter>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    windows: BTreeMap<String, QuotaWindow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    balances: Vec<ExtraBalance>,
    #[serde(default)]
    price: Option<u64>,
    #[serde(default)]
    stamps: BTreeMap<String, Stamp>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    token_breakdowns: BTreeMap<String, TokenCounts>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    failed: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct Stamp {
    pub(crate) at: u64,
    pub(crate) money: Option<u64>,
    #[serde(default)]
    pub(crate) reported: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) estimated_money: Option<u64>,
}

impl Stamp {
    pub(crate) fn reported_money(self) -> Option<u64> {
        orbist_trace::skip!("Pure accessor for provider-reported receipt cost");
        self.reported.then_some(self.money).flatten()
    }

    pub(crate) fn estimated_money(self) -> Option<u64> {
        orbist_trace::skip!("Pure accessor for estimated receipt cost");
        if self.reported {
            None
        } else {
            self.estimated_money.or(self.money)
        }
    }
}

const PRICED_TOKENS: u64 = 1_000_000;

pub(super) fn wall_clock() -> u64 {
    orbist_trace::skip!("Samples wall time for receipt and allowance freshness");
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .unwrap_or_default()
}

pub fn set_price(
    journal: &mut impl Durable,
    account: &str,
    micros_per_million_tokens: u64,
) -> Result<(), ReplicaError> {
    let mut ledger = ledger(journal, account)?;
    ledger.price = Some(micros_per_million_tokens);
    store(journal, account, &ledger)
}

#[derive(Debug, thiserror::Error)]
pub enum QuotaError {
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error(transparent)]
    Journal(#[from] ReplicaError),
}

fn ledger_key(account: &str) -> String {
    format!("quota/{account}")
}

fn ledger(journal: &impl Durable, account: &str) -> Result<Ledger, ReplicaError> {
    let key = ledger_key(account);
    let found = journal::entries_in::<Ledger>(journal, &key)?
        .into_iter()
        .find(|(name, _)| *name == key);
    Ok(found.map_or_else(Ledger::default, |(_, ledger)| ledger))
}

fn store(journal: &mut impl Durable, account: &str, ledger: &Ledger) -> Result<(), ReplicaError> {
    journal.record(&[journal::put(ledger_key(account), ledger)?])
}

fn accept(ledger: &mut Ledger, sample: Sample) {
    let next = match ledger.sample {
        Some(known) if sample.window < known.window => return,
        Some(known) if sample.window == known.window => Sample {
            remaining: known.remaining.min(sample.remaining),
            ..known
        },
        _ => sample,
    };
    ledger.sample = Some(next);
    ledger.fresh = true;
}

pub fn allowance(journal: &impl Durable, account: &str) -> Result<Allowance, ReplicaError> {
    let ledger = ledger(journal, account)?;
    Ok(match ledger.sample {
        None => Allowance::Unknown,
        Some(sample) if ledger.fresh => Allowance::Fresh(sample.remaining),
        Some(sample) => Allowance::Stale(sample.remaining),
    })
}

pub fn reset_allowance(
    journal: &mut impl Durable,
    account: &str,
    remaining: u64,
) -> Result<(), ReplicaError> {
    let mut ledger = ledger(journal, account)?;
    let window = ledger
        .sample
        .map_or(1, |sample| sample.window.saturating_add(1));
    accept(&mut ledger, Sample { window, remaining });
    store(journal, account, &ledger)
}

pub fn mark_stale(journal: &mut impl Durable, account: &str) -> Result<(), ReplicaError> {
    let mut ledger = ledger(journal, account)?;
    ledger.fresh = false;
    store(journal, account, &ledger)
}

enum Update {
    Ignored,
    Unchanged,
    Changed,
}

fn update_reading(ledger: &mut Ledger, outcome: Result<Option<Reading>, &str>, now: u64) -> Update {
    orbist_trace::skip!("apply_reading traces quota changes after persistence");
    if ledger.meter.is_some_and(|meter| meter.read_at > now) {
        return Update::Ignored;
    }
    match outcome {
        Ok(Some(reading)) => {
            if ledger
                .sample
                .is_some_and(|known| known.window > reading.window)
            {
                return Update::Ignored;
            }
            let same_window = ledger
                .sample
                .is_some_and(|known| known.window == reading.window);
            let (first_at, first_remaining) = ledger
                .meter
                .filter(|_| same_window)
                .map_or((now, reading.remaining), |meter| {
                    (meter.first_at, meter.first_remaining)
                });
            ledger.meter = Some(Meter {
                limit: reading.limit,
                resets_at: reading.resets_at,
                read_at: now,
                first_at,
                first_remaining,
                window_ms: reading.window_ms,
                percentage: reading.percentage,
            });
            ledger.failed = false;
            accept(
                ledger,
                Sample {
                    window: reading.window,
                    remaining: reading.remaining,
                },
            );
        }
        Ok(None) if ledger.sample.is_none() || !ledger.fresh => return Update::Unchanged,
        Ok(None) | Err(_) => {
            ledger.fresh = false;
            ledger.failed = true;
        }
    }
    Update::Changed
}

pub fn apply_reading(
    journal: &mut impl Durable,
    account: &str,
    outcome: Result<Option<Reading>, &str>,
    now: u64,
) -> Result<(), ReplicaError> {
    let mut ledger = ledger(journal, account)?;
    match update_reading(&mut ledger, outcome, now) {
        Update::Ignored => return Ok(()),
        Update::Unchanged => {}
        Update::Changed => store(journal, account, &ledger)?,
    }
    let masked = orbist_protocol::account::mask_account(account);
    match outcome {
        Ok(Some(_)) => {
            orbist_trace::event!(
                "quota.refreshed",
                "account": masked,
                "remaining": ledger.sample.map(|sample| sample.remaining),
            );
            Ok(())
        }
        Ok(None) => {
            orbist_trace::event!("quota.unavailable", "account": masked);
            Ok(())
        }
        Err(_) => {
            orbist_trace::event!("quota.refresh_failed", "account": masked);
            Ok(())
        }
    }
}

pub fn take_reading(
    journal: &mut impl Durable,
    reader: &CommandReader,
    account: &str,
    now: u64,
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("apply_reading records the quota refresh outcome");
    let outcome = reader
        .read_account(account)
        .map(Some)
        .ok_or("quota reader failed");
    apply_reading(journal, account, outcome, now)
}

#[must_use]
pub fn window_applies_to_model(window: &QuotaWindow, model: Option<&str>) -> bool {
    orbist_trace::skip!("Pure model applicability check for independent quota windows");
    let Some(scope) = window
        .model
        .as_deref()
        .map(str::trim)
        .filter(|scope| !scope.is_empty())
    else {
        return true;
    };
    let Some(target) = model.map(str::trim).filter(|target| !target.is_empty()) else {
        return false;
    };
    let scope_lower = scope.to_ascii_lowercase();
    let target_lower = target.to_ascii_lowercase();
    target_lower == scope_lower || target_lower.contains(&scope_lower)
}

#[must_use]
pub fn window_remaining_percent(window: &QuotaWindow) -> Option<u64> {
    orbist_trace::skip!("Pure remaining percentage derivation for a quota window");
    let limit = window.limit.filter(|limit| *limit > 0)?;
    Some((window.remaining.saturating_mul(100) / limit).min(100))
}

#[must_use]
pub fn tightest_applicable_window<'a>(
    windows: &'a [QuotaWindow],
    model: Option<&str>,
) -> Option<&'a QuotaWindow> {
    orbist_trace::skip!("Pure selector returning the tightest applicable quota window");
    let mut best: Option<&QuotaWindow> = None;
    for candidate in windows
        .iter()
        .filter(|window| window_applies_to_model(window, model))
    {
        best = Some(match best {
            None => candidate,
            Some(current) => match (
                window_remaining_percent(candidate),
                window_remaining_percent(current),
            ) {
                (Some(c_pct), Some(cur_pct)) if c_pct != cur_pct => {
                    if c_pct < cur_pct {
                        candidate
                    } else {
                        current
                    }
                }
                (Some(_), None) => candidate,
                (None, Some(_)) => current,
                _ if candidate.remaining < current.remaining => candidate,
                _ if candidate.remaining == current.remaining
                    && candidate.window_ms.unwrap_or(u64::MAX)
                        > current.window_ms.unwrap_or(u64::MAX) =>
                {
                    candidate
                }
                _ => current,
            },
        });
    }
    best
}

#[must_use]
pub fn merge_window(existing: Option<&QuotaWindow>, incoming: QuotaWindow) -> Option<QuotaWindow> {
    orbist_trace::skip!("Pure monotonic merge for a single identified quota window");
    let Some(prev) = existing else {
        return Some(QuotaWindow {
            first_at: incoming.first_at.or(Some(incoming.observed_at)),
            first_remaining: incoming.first_remaining.or(Some(incoming.remaining)),
            ..incoming
        });
    };
    if incoming.observed_at < prev.observed_at {
        return None;
    }
    if incoming.window_id < prev.window_id {
        return None;
    }
    let same_window = incoming.window_id == prev.window_id
        || match (prev.resets_at, incoming.resets_at) {
            (Some(a), Some(b)) => a == b || a.abs_diff(b) < 60_000,
            _ => false,
        };
    if same_window {
        let remaining = prev.remaining.min(incoming.remaining);
        Some(QuotaWindow {
            remaining,
            first_at: prev.first_at.or(Some(prev.observed_at)),
            first_remaining: prev.first_remaining.or(Some(prev.remaining)),
            ..incoming
        })
    } else {
        Some(QuotaWindow {
            first_at: incoming.first_at.or(Some(incoming.observed_at)),
            first_remaining: incoming.first_remaining.or(Some(incoming.remaining)),
            ..incoming
        })
    }
}

fn expected_elapsed_pct(resets_at: Option<u64>, window_ms: Option<u64>, now: u64) -> Option<u8> {
    orbist_trace::skip!("Pure linear elapsed share calculation for a quota window");
    let reset = resets_at?;
    let duration = window_ms.filter(|&ms| ms > 0)?;
    let start = reset.saturating_sub(duration);
    let elapsed = now.saturating_sub(start).min(duration);
    let pct = u128::from(elapsed).saturating_mul(100) / u128::from(duration);
    u8::try_from(pct.min(100)).ok()
}

#[must_use]
pub fn window_standing(
    window: &QuotaWindow,
    fresh: bool,
    failed: bool,
    now: u64,
) -> WindowStanding {
    orbist_trace::skip!("Pure standing projection for one independent quota window");
    let expired = window.resets_at.is_some_and(|reset| now >= reset);
    let current = now.saturating_sub(window.observed_at) <= quota_ttl_ms();
    let allowance = if expired {
        Allowance::Unknown
    } else if fresh && current {
        Allowance::Fresh(window.remaining)
    } else {
        Allowance::Stale(window.remaining)
    };
    let percent_remaining = if expired {
        None
    } else {
        window_remaining_percent(window)
    };
    let percent_used = percent_remaining.map(|left| 100_u64.saturating_sub(left));
    let expected = if expired {
        None
    } else {
        expected_elapsed_pct(window.resets_at, window.window_ms, now)
    };
    let pace_per_hour = if expired {
        None
    } else {
        window
            .first_at
            .zip(window.first_remaining)
            .and_then(|(first_at, first_remaining)| {
                let elapsed = window.observed_at.checked_sub(first_at)?;
                let used = first_remaining.saturating_sub(window.remaining);
                used.saturating_mul(HOUR).checked_div(elapsed)
            })
    };
    let exhausted = !expired && window.remaining == 0;
    WindowStanding {
        id: window.id.clone(),
        label: window.label.clone(),
        pool: window.pool.clone(),
        model: window.model.clone(),
        allowance,
        percent_remaining,
        percent_used,
        expected,
        pace_per_hour,
        resets_at: window.resets_at,
        window_ms: window.window_ms,
        read_at: Some(window.observed_at),
        unit: window.unit.clone(),
        failed,
        exhausted,
    }
}

pub fn apply_snapshot(
    journal: &mut impl Durable,
    account: &str,
    outcome: Result<(&[QuotaWindow], &[ExtraBalance]), &str>,
    now: u64,
) -> Result<(), ReplicaError> {
    let mut ledger = ledger(journal, account)?;
    let masked = orbist_protocol::account::mask_account(account);
    if let Ok((incoming_windows, incoming_balances)) = outcome {
        if incoming_windows.is_empty() && incoming_balances.is_empty() {
            if (!ledger.windows.is_empty() || ledger.sample.is_some()) && ledger.fresh {
                ledger.fresh = false;
                ledger.failed = true;
                store(journal, account, &ledger)?;
            }
            orbist_trace::event!("quota.unavailable", "account": masked);
            return Ok(());
        }
        let mut updated_any = false;
        for window in incoming_windows {
            let mut stamped = window.clone();
            if stamped.observed_at == 0 {
                stamped.observed_at = now;
            }
            let prev = ledger.windows.get(&stamped.id);
            if let Some(merged) = merge_window(prev, stamped) {
                ledger.windows.insert(merged.id.clone(), merged);
                updated_any = true;
            }
        }
        if !incoming_balances.is_empty() {
            ledger.balances = incoming_balances
                .iter()
                .cloned()
                .map(|mut balance| {
                    if balance.observed_at == 0 {
                        balance.observed_at = now;
                    }
                    balance
                })
                .collect();
            updated_any = true;
        }
        if !updated_any {
            return Ok(());
        }
        let active_windows: Vec<QuotaWindow> = ledger
            .windows
            .values()
            .filter(|w| w.resets_at.is_none_or(|reset| now < reset))
            .cloned()
            .collect();
        let mirror = tightest_applicable_window(&active_windows, None)
            .or_else(|| {
                active_windows
                    .iter()
                    .min_by_key(|w| (window_remaining_percent(w).unwrap_or(u64::MAX), w.remaining))
            })
            .or_else(|| ledger.windows.values().next());
        if let Some(chosen) = mirror {
            ledger.sample = Some(Sample {
                window: chosen.window_id,
                remaining: chosen.remaining,
            });
            ledger.meter = Some(Meter {
                limit: chosen.limit,
                resets_at: chosen.resets_at,
                read_at: chosen.observed_at,
                first_at: chosen.first_at.unwrap_or(chosen.observed_at),
                first_remaining: chosen.first_remaining.unwrap_or(chosen.remaining),
                window_ms: chosen.window_ms,
                percentage: chosen.percentage,
            });
        }
        ledger.fresh = true;
        ledger.failed = false;
        store(journal, account, &ledger)?;
        orbist_trace::event!(
            "quota.snapshot_applied",
            "account": masked,
            "windows": ledger.windows.len(),
            "balances": ledger.balances.len(),
        );
        Ok(())
    } else {
        ledger.fresh = false;
        ledger.failed = true;
        store(journal, account, &ledger)?;
        orbist_trace::event!("quota.refresh_failed", "account": masked);
        Ok(())
    }
}

pub fn windows(
    journal: &impl Durable,
    account: &str,
    now: u64,
) -> Result<Vec<WindowStanding>, ReplicaError> {
    orbist_trace::skip!("Read-only projection of independent quota windows");
    let ledger = ledger(journal, account)?;
    if !ledger.windows.is_empty() {
        return Ok(ledger
            .windows
            .values()
            .map(|window| window_standing(window, ledger.fresh, ledger.failed, now))
            .collect());
    }
    let Some(sample) = ledger.sample else {
        return Ok(Vec::new());
    };
    let meter = ledger.meter;
    let legacy = QuotaWindow {
        id: "provider".to_owned(),
        label: "Provider".to_owned(),
        pool: None,
        model: None,
        window_id: sample.window,
        remaining: sample.remaining,
        limit: meter.and_then(|m| m.limit),
        percentage: meter.is_some_and(|m| m.percentage),
        unit: meter.and_then(|m| m.percentage.then(|| "%".to_owned())),
        resets_at: meter.and_then(|m| m.resets_at),
        window_ms: meter.and_then(|m| m.window_ms),
        observed_at: meter.map_or(now, |m| m.read_at),
        first_at: meter.map(|m| m.first_at),
        first_remaining: meter.map(|m| m.first_remaining),
    };
    Ok(vec![window_standing(
        &legacy,
        ledger.fresh,
        ledger.failed,
        now,
    )])
}

pub fn balances(journal: &impl Durable, account: &str) -> Result<Vec<ExtraBalance>, ReplicaError> {
    orbist_trace::skip!("Read-only projection of account extra usage and credit balances");
    Ok(ledger(journal, account)?.balances)
}

pub fn effective_standing_for_model(
    journal: &impl Durable,
    account: &str,
    model: Option<&str>,
    now: u64,
) -> Result<Standing, ReplicaError> {
    orbist_trace::skip!("Read-only model-aware quota standing projection");
    let ledger = ledger(journal, account)?;
    if ledger.windows.is_empty() {
        return standing(journal, account, now);
    }
    let active: Vec<QuotaWindow> = ledger
        .windows
        .values()
        .filter(|w| w.resets_at.is_none_or(|reset| now < reset))
        .cloned()
        .collect();
    let Some(chosen) = tightest_applicable_window(&active, model) else {
        return Ok(Standing {
            allowance: Allowance::Unknown,
            percent: None,
            expected: None,
            pace_per_hour: None,
            resets_at: None,
            read_at: ledger.windows.values().map(|w| w.observed_at).max(),
            failed: ledger.failed,
        });
    };
    let ws = window_standing(chosen, ledger.fresh, ledger.failed, now);
    Ok(Standing {
        allowance: ws.allowance,
        percent: ws.percent_remaining,
        expected: ws.expected,
        pace_per_hour: ws.pace_per_hour,
        resets_at: ws.resets_at,
        read_at: ws.read_at,
        failed: ws.failed,
    })
}

fn current_allowance(ledger: &Ledger, now: u64, ttl: u64) -> (Option<Sample>, Allowance) {
    orbist_trace::skip!("Read-only sample expiry and freshness projection");
    let meter = ledger.meter;
    let resets_at = meter.and_then(|meter| meter.resets_at);
    let sample = ledger
        .sample
        .filter(|_| resets_at.is_none_or(|reset| now < reset));
    let current = meter.is_none_or(|meter| now.saturating_sub(meter.read_at) <= ttl);
    let allowance = match sample {
        None => Allowance::Unknown,
        Some(sample) if ledger.fresh && current => Allowance::Fresh(sample.remaining),
        Some(sample) => Allowance::Stale(sample.remaining),
    };
    (sample, allowance)
}

pub fn standing(journal: &impl Durable, account: &str, now: u64) -> Result<Standing, ReplicaError> {
    orbist_trace::skip!("Read-only quota standing projection");
    let ledger = ledger(journal, account)?;
    let meter = ledger.meter;
    let resets_at = meter.and_then(|meter| meter.resets_at);
    let (sample, allowance) = current_allowance(&ledger, now, meter.map_or(0, |_| quota_ttl_ms()));
    let measured = sample.zip(meter);
    let expected =
        measured.and_then(|(_, meter)| expected_elapsed_pct(meter.resets_at, meter.window_ms, now));
    Ok(Standing {
        allowance,
        percent: measured.and_then(|(sample, meter)| {
            let limit = meter.limit.filter(|limit| *limit > 0)?;
            Some(sample.remaining.saturating_mul(100) / limit)
        }),
        expected,
        pace_per_hour: measured.and_then(|(sample, meter)| {
            let elapsed = meter.read_at.checked_sub(meter.first_at)?;
            let used = meter.first_remaining.saturating_sub(sample.remaining);
            used.saturating_mul(HOUR).checked_div(elapsed)
        }),
        resets_at,
        read_at: meter.map(|meter| meter.read_at),
        failed: ledger.failed,
    })
}

pub fn quota_as_of(journal: &impl Durable) -> Result<Option<u64>, ReplicaError> {
    orbist_trace::skip!("Read-only aggregation of the latest quota read timestamp");
    Ok(journal::scan::<Ledger>(journal, "quota/")?
        .into_iter()
        .filter_map(|ledger| ledger.meter.map(|meter| meter.read_at))
        .max())
}

pub fn charges(journal: &impl Durable, account: &str) -> Result<Vec<String>, ReplicaError> {
    Ok(ledger(journal, account)?.charges)
}

pub fn refresh_quota(
    journal: &mut impl Durable,
    reader: &impl QuotaReader,
    account: &str,
) -> Result<(), ReplicaError> {
    let mut ledger = ledger(journal, account)?;
    if let Some(sample) = reader.read(account) {
        ledger.failed = false;
        accept(&mut ledger, sample);
    } else {
        ledger.fresh = false;
        ledger.failed = true;
    }
    store(journal, account, &ledger)?;
    orbist_trace::event!(
        "quota.refreshed",
        "account": orbist_protocol::account::mask_account(account),
        "fresh": ledger.fresh,
    );
    Ok(())
}

pub fn report_quota(
    journal: &mut impl Durable,
    home: &Coordinator,
    peer: &PeerIdentity,
    account: &str,
    sample: Sample,
) -> Result<(), QuotaError> {
    if peer != home.identity() {
        home.confirms(peer)?;
        if !home.capabilities(&peer.node_key).contains(QUOTA_READER) {
            return Err(Refusal::OutOfScope.into());
        }
    }
    let mut ledger = ledger(journal, account)?;
    accept(&mut ledger, sample);
    Ok(store(journal, account, &ledger)?)
}

fn charge_once(ledger: &mut Ledger, charge: &str, amount: u64, at: u64) -> bool {
    orbist_trace::skip!(
        "Internal quota ledger helper; callers record quota.spend or usage.recorded"
    );
    if ledger.charges.iter().any(|known| known == charge) {
        return false;
    }
    ledger.charges.push(charge.to_owned());
    ledger.costs.push(amount);
    let money = ledger.price.map(|price| {
        let micros = (u128::from(amount) * u128::from(price)).div_ceil(u128::from(PRICED_TOKENS));
        u64::try_from(micros).unwrap_or(u64::MAX)
    });
    ledger.stamps.insert(
        charge.to_owned(),
        Stamp {
            at,
            money,
            reported: false,
            estimated_money: None,
        },
    );
    ledger.unresolved.remove(charge);
    if !ledger.meter.is_some_and(|m| m.percentage)
        && let Some(sample) = &mut ledger.sample
    {
        sample.remaining = sample.remaining.saturating_sub(amount);
    }
    true
}

pub fn spend(
    journal: &mut impl Durable,
    account: &str,
    charge: &str,
    amount: u64,
) -> Result<(), ReplicaError> {
    spend_at(journal, account, charge, amount, wall_clock())
}

pub(crate) fn shared_run_charged(
    journal: &impl Durable,
    account: &str,
    workspace: &str,
    run: &str,
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of the original workspace admission across restarts");
    let charge = serde_json::to_string(&("shared", workspace, run))?;
    Ok(ledger(journal, account)?.charges.contains(&charge))
}

pub fn admit_shared_run(
    journal: &mut impl Durable,
    account: &str,
    workspace: &str,
    run: &str,
    at: u64,
) -> Result<bool, ReplicaError> {
    orbist_trace::event!("quota.shared_admission");
    if journal.authority().is_none()
        || [account, workspace, run]
            .iter()
            .any(|s| s.trim().is_empty())
    {
        return Ok(false);
    }
    if !matches!(
        standing(journal, account, at)?.allowance,
        Allowance::Fresh(1..)
    ) {
        return Ok(false);
    }
    let mut ledger = ledger(journal, account)?;
    let charge = serde_json::to_string(&("shared", workspace, run))?;
    if !charge_once(&mut ledger, &charge, 1, at) {
        return Ok(false);
    }
    store(journal, account, &ledger)?;
    Ok(true)
}

pub fn observe_spend(
    journal: &mut impl Durable,
    account: &str,
    charge: &str,
    tokens: u64,
    billed: Option<u64>,
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Replace cumulative provider observations without charging a turn twice");
    let mut ledger = ledger(journal, account)?;
    let at = wall_clock();
    if let Some(index) = ledger.charges.iter().position(|id| id == charge) {
        let Some(previous) = ledger.costs.get_mut(index) else {
            return Err(ReplicaError::Contested);
        };
        let delta = tokens.saturating_sub(*previous);
        *previous = (*previous).max(tokens);
        if !ledger.meter.is_some_and(|m| m.percentage)
            && let Some(sample) = &mut ledger.sample
        {
            sample.remaining = sample.remaining.saturating_sub(delta);
        }
        if let Some(stamp) = ledger.stamps.get_mut(charge)
            && !stamp.reported
        {
            stamp.money = ledger.price.map(|price| {
                let micros =
                    (u128::from(*previous) * u128::from(price)).div_ceil(u128::from(PRICED_TOKENS));
                u64::try_from(micros).unwrap_or(u64::MAX)
            });
        }
    } else {
        charge_once(&mut ledger, charge, tokens, at);
    }
    if let Some(money) = billed
        && let Some(stamp) = ledger.stamps.get_mut(charge)
    {
        stamp.money = Some(stamp.reported_money().unwrap_or_default().max(money));
        stamp.reported = true;
    }
    store(journal, account, &ledger)
}

pub fn spend_at(
    journal: &mut impl Durable,
    account: &str,
    charge: &str,
    amount: u64,
    at: u64,
) -> Result<(), ReplicaError> {
    let mut ledger = ledger(journal, account)?;
    if charge_once(&mut ledger, charge, amount, at) {
        store(journal, account, &ledger)?;
        orbist_trace::event!(
            "quota.spend",
            "account": account,
            "charge": charge,
            "tokens": amount,
            "remaining": ledger.sample.as_ref().map(|sample| sample.remaining),
        );
    }
    Ok(())
}

pub fn spend_reported_at(
    journal: &mut impl Durable,
    account: &str,
    charge: &str,
    amount: u64,
    usd_micros: u64,
    at: u64,
) -> Result<(), ReplicaError> {
    let mut ledger = ledger(journal, account)?;
    if charge_once(&mut ledger, charge, amount, at) {
        ledger.stamps.insert(
            charge.to_owned(),
            Stamp {
                at,
                money: Some(usd_micros),
                reported: true,
                estimated_money: None,
            },
        );
        store(journal, account, &ledger)?;
        orbist_trace::event!(
            "quota.spend",
            "account": account,
            "charge": charge,
            "tokens": amount,
            "reported_micros": usd_micros,
            "remaining": ledger.sample.as_ref().map(|sample| sample.remaining),
        );
    }
    Ok(())
}

pub fn record_usage(
    journal: &mut impl Durable,
    account: &str,
    id: &str,
    cost: Option<u64>,
) -> Result<(), ReplicaError> {
    let confirmed = effect(journal, id)?.is_some_and(|record| record.result.is_some());
    let mut ledger = ledger(journal, account)?;
    let changed = match cost {
        Some(cost) if confirmed => charge_once(&mut ledger, id, cost, wall_clock()),
        _ if ledger.charges.iter().any(|known| known == id) => false,
        _ => ledger.unresolved.insert(id.to_owned()),
    };
    if changed {
        store(journal, account, &ledger)?;
    }
    Ok(())
}

pub fn unresolved_usage(
    journal: &impl Durable,
    account: &str,
) -> Result<Vec<String>, ReplicaError> {
    Ok(ledger(journal, account)?.unresolved.into_iter().collect())
}

const PICO_PER_MICRO: u64 = 1_000_000;

pub fn record_token_usage(
    journal: &mut impl Durable,
    account: &str,
    id: &str,
    event: &UsageEvent,
    at: u64,
) -> Result<bool, ReplicaError> {
    orbist_trace::event!("usage.recorded", "account": account, "effect": id);
    let confirmed = effect(journal, id)?.is_some_and(|record| record.result.is_some());
    let mut ledger = ledger(journal, account)?;
    if ledger.charges.iter().any(|known| known == id) {
        return Ok(false);
    }
    if let (true, Some(counts)) = (confirmed, event.tokens) {
        let total = counts.total_tokens();
        if !charge_once(&mut ledger, id, total, at) {
            return Ok(false);
        }
        ledger.token_breakdowns.insert(id.to_owned(), counts);
        if let Some(reported_pico) = event.reported_cost_pico {
            ledger.stamps.insert(
                id.to_owned(),
                Stamp {
                    at,
                    money: Some(reported_pico / PICO_PER_MICRO),
                    reported: true,
                    estimated_money: None,
                },
            );
        } else if let Some(estimated_pico) = event.estimated_cost_pico {
            let existing_money = ledger.stamps.get(id).and_then(|stamp| stamp.money);
            ledger.stamps.insert(
                id.to_owned(),
                Stamp {
                    at,
                    money: existing_money,
                    reported: false,
                    estimated_money: Some(estimated_pico / PICO_PER_MICRO),
                },
            );
        }
        store(journal, account, &ledger)?;
        Ok(true)
    } else {
        if ledger.unresolved.insert(id.to_owned()) {
            store(journal, account, &ledger)?;
        }
        Ok(false)
    }
}

pub fn token_breakdown(
    journal: &impl Durable,
    account: &str,
    id: &str,
) -> Result<Option<TokenCounts>, ReplicaError> {
    orbist_trace::skip!("Read-only token breakdown lookup");
    Ok(ledger(journal, account)?.token_breakdowns.get(id).copied())
}

pub fn account_token_totals(
    journal: &impl Durable,
    account: &str,
) -> Result<TokenCounts, ReplicaError> {
    orbist_trace::skip!("Read-only token total aggregation");
    let mut totals = TokenCounts::default();
    for counts in ledger(journal, account)?.token_breakdowns.values() {
        totals.add_assign(counts);
    }
    Ok(totals)
}

pub(super) fn spent_micros(
    journal: &impl Durable,
    tasks: &BTreeSet<String>,
) -> Result<Option<u64>, ReplicaError> {
    orbist_trace::skip!("Only task family receipts, including unpriced attempts");
    Ok(total_spend(
        journal::scan::<Ledger>(journal, "quota/")?,
        |task| tasks.contains(task),
    ))
}

pub(crate) fn account_spend(
    journal: &impl Durable,
    account: &str,
) -> Result<Option<u64>, ReplicaError> {
    orbist_trace::skip!("Read one account's receipts at admission and continuation");
    Ok(total_spend([ledger(journal, account)?], |_| true))
}

pub(crate) fn project_spend(
    home: &orbist_fleet::Coordinator,
    tasks: &std::collections::HashSet<String>,
) -> Result<Option<u64>, ReplicaError> {
    orbist_trace::skip!("Restrict recorded and unresolved receipts to the project's tasks");
    Ok(total_spend(
        journal::list::<Ledger>(home, "quota/")?,
        |task| tasks.contains(task),
    ))
}

fn visit_receipts(
    ledger: &Ledger,
    includes: impl Fn(&str) -> bool,
    mut visit: impl FnMut(&str, Option<u64>),
) {
    orbist_trace::skip!("Attribute unknown and priced receipts with the same task lookup");
    let belongs = |id: &str| {
        includes(ledger.charge_tasks.get(id).map_or_else(
            || id.split_once('/').map_or(id, |(task, _)| task),
            String::as_str,
        ))
    };
    for id in &ledger.unresolved {
        if belongs(id) {
            visit(id, None);
        }
    }
    for id in &ledger.charges {
        if belongs(id) && !id.starts_with(r#"["shared","#) {
            visit(
                id,
                ledger
                    .stamps
                    .get(id)
                    .and_then(|stamp| stamp.reported_money().or_else(|| stamp.estimated_money())),
            );
        }
    }
}

fn total_spend(
    ledgers: impl IntoIterator<Item = Ledger>,
    includes: impl Fn(&str) -> bool,
) -> Option<u64> {
    orbist_trace::skip!("Account and project limits never accept unpriced receipts");
    let mut total = Some(0);
    for ledger in ledgers {
        visit_receipts(&ledger, &includes, |_, money| {
            total = orbist_policy::spending::add(total, money);
        });
    }
    total
}

type MissingReceipts = BTreeSet<(String, String)>;

pub(super) fn family_receipts(
    journal: &impl Durable,
    tasks: &BTreeSet<String>,
) -> Result<(u64, MissingReceipts), ReplicaError> {
    orbist_trace::skip!("Only an explicit task grant can exclude these exact unpriced charges");
    let mut known = 0u64;
    let mut missing = BTreeSet::new();
    for (account, ledger) in journal::entries_in::<Ledger>(journal, "quota/")? {
        visit_receipts(
            &ledger,
            |task| tasks.contains(task),
            |id, money| match money {
                Some(value) => known = known.saturating_add(value),
                None => {
                    missing.insert((account.clone(), id.to_owned()));
                }
            },
        );
    }
    Ok((known, missing))
}

pub(crate) fn costs(journal: &impl Durable, account: &str) -> Result<Vec<u64>, ReplicaError> {
    Ok(ledger(journal, account)?.costs)
}

use super::usage::{Entry, Operation, System1Receipt};

pub(super) fn receipts(journal: &impl Durable) -> Result<Vec<Entry>, ReplicaError> {
    let mut entries = vec![];
    for ledger in journal::scan::<Ledger>(journal, "quota/")? {
        for value in ledger.system1.into_values().filter(|v| v["version"] == 1) {
            entries.push(serde_json::from_value(value)?);
        }
    }
    Ok(entries)
}

fn system1_charge(
    ledger: &mut Ledger,
    op: &Operation,
    charge: &str,
    spend: &orbist_system1::Spend,
) {
    orbist_trace::skip!("Attribute managed System 1 receipts to the owning task");
    if matches!(op.source, super::Source::Managed) {
        ledger
            .charge_tasks
            .insert(charge.to_owned(), op.session.clone());
    }
    if let Some(amount) = spend.input.and_then(|i| i.checked_add(spend.output?)) {
        charge_once(ledger, charge, amount, op.timestamp);
        ledger.stamps.insert(
            charge.to_owned(),
            Stamp {
                at: op.timestamp,
                money: spend.usd_micros,
                reported: spend.usd_micros.is_some(),
                estimated_money: None,
            },
        );
    } else if !ledger.charges.iter().any(|s| s == charge) {
        ledger.unresolved.insert(charge.to_owned());
    }
}

pub fn record_system1(
    journal: &mut impl Durable,
    op: &Operation,
    receipt: &System1Receipt,
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!(
        "Records System 1 usage receipts under the quota ledger; callers trace delivery"
    );
    let valid =
        |s: &str| !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(char::is_control);
    let identity = [
        &op.machine,
        &op.account,
        &op.project,
        &op.session,
        &op.operation,
    ];
    if !identity.iter().all(|s| valid(s)) {
        return Ok(false);
    }
    let attempt = match receipt {
        System1Receipt::Delivery {
            features,
            estimator,
            savings,
        } => {
            if estimator != "utf8-v1"
                || features.is_empty()
                || features.len() > 16
                || !features.iter().all(|s| valid(s))
                || savings.saved != savings.before.saturating_sub(savings.after)
            {
                return Ok(false);
            }
            None
        }
        System1Receipt::Attempt {
            id,
            turn,
            provider,
            model,
            ..
        } => {
            if !valid(id)
                || !valid(model)
                || !valid(provider)
                || turn.as_ref().is_some_and(|v| !valid(v))
            {
                return Ok(false);
            }
            Some(id)
        }
    };
    let key = serde_json::to_string(&(identity, attempt))?;
    let mut ledger = ledger(journal, &op.account)?;
    if ledger.system1.contains_key(&key) {
        return Ok(false);
    }
    if let System1Receipt::Attempt { turn, spend, .. } = receipt {
        let mut charge = key.as_str();
        if let Some(turn) = turn {
            let mut shared = false;
            for entry in ledger
                .system1
                .values()
                .filter(|v| v["receipt"]["attempt"]["turn"] == *turn)
            {
                let origin = &entry["operation"];
                if origin["machine"] == op.machine
                    && origin["project"] == op.project
                    && origin["session"] == op.session
                {
                    return Ok(false);
                }
                shared = true;
            }
            if !shared {
                charge = turn;
            }
        }
        system1_charge(&mut ledger, op, charge, spend);
    }
    ledger.system1.insert(
        key,
        serde_json::to_value(Entry {
            version: 1,
            operation: op.clone(),
            receipt: receipt.clone(),
        })?,
    );
    store(journal, &op.account, &ledger)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::effects::{Admission, ExternalService, commit_intent, invoke};
    use orbist_domain::recovery::EffectOutcome;
    use orbist_remote::usage::CodexUsage;
    use orbist_store::Store;

    struct Confirmed;

    impl ExternalService for Confirmed {
        fn invoke(&mut self, _effect: &str, _operation: &str) -> Option<String> {
            Some("ok".to_owned())
        }

        fn reconcile(&mut self, _effect: &str) -> (EffectOutcome, Option<String>) {
            (EffectOutcome::ConfirmedSuccess, Some("ok".to_owned()))
        }
    }

    #[test]
    fn record_token_usage_splits_cache_prevents_duplicates_and_refuses_estimate_billing()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("orbist.redb");
        {
            let mut journal = Store::open(&path)?;
            reset_allowance(&mut journal, "pro", 10_000)?;
            for effect_id in ["eff-reported", "eff-estimated"] {
                if let Admission::Invoke(committed) =
                    commit_intent(&mut journal, effect_id, "turn", &[])?
                {
                    invoke(&mut journal, &mut Confirmed, committed)?;
                }
            }

            let reported_counts = TokenCounts::from(CodexUsage {
                input_tokens: 1000,
                cached_input_tokens: 400,
                cache_write_input_tokens: 100,
                output_tokens: 200,
                reasoning_output_tokens: 50,
                total_tokens: Some(1200),
            });
            let reported_event = UsageEvent {
                tokens: Some(reported_counts),
                reported_cost_pico: Some(25_000_000),
                estimated_cost_pico: Some(99_000_000),
            };
            assert!(record_token_usage(
                &mut journal,
                "pro",
                "eff-reported",
                &reported_event,
                100
            )?);
            assert!(!record_token_usage(
                &mut journal,
                "pro",
                "eff-reported",
                &reported_event,
                101
            )?);

            let estimated_only = UsageEvent {
                tokens: TokenCounts::claude(100, 300, Some(50), None, None, 50, 0),
                reported_cost_pico: None,
                estimated_cost_pico: Some(40_000_000),
            };
            assert!(record_token_usage(
                &mut journal,
                "pro",
                "eff-estimated",
                &estimated_only,
                200
            )?);

            assert!(!record_token_usage(
                &mut journal,
                "pro",
                "eff-unconfirmed",
                &reported_event,
                300
            )?);
        }

        let reopened = Store::open(&path)?;
        assert_eq!(allowance(&reopened, "pro")?, Allowance::Fresh(8300));
        assert_eq!(unresolved_usage(&reopened, "pro")?, ["eff-unconfirmed"]);
        let saved = ledger(&reopened, "pro")?;
        let reported = saved.stamps["eff-reported"];
        let estimated = saved.stamps["eff-estimated"];
        assert_eq!(reported.money, Some(25));
        assert_eq!(reported.reported_money(), Some(25));
        assert_eq!(reported.estimated_money(), None);
        assert_eq!(estimated.money, None);
        assert_eq!(estimated.reported_money(), None);
        assert_eq!(estimated.estimated_money(), Some(40));
        let split = token_breakdown(&reopened, "pro", "eff-reported")?.ok_or("missing split")?;
        assert_eq!(split.input_tokens, 500);
        assert_eq!(split.cache_read_tokens, 400);
        assert_eq!(split.cache_write_tokens, 100);
        let totals = account_token_totals(&reopened, "pro")?;
        assert_eq!(totals.input_tokens, 600);
        assert_eq!(totals.cache_read_tokens, 700);
        assert_eq!(totals.cache_write_tokens, 150);
        assert_eq!(totals.total_tokens(), 1700);
        Ok(())
    }

    #[test]
    fn legacy_stamp_deserializes_as_estimated_without_reported_flag()
    -> Result<(), Box<dyn std::error::Error>> {
        let legacy: Stamp = serde_json::from_str(r#"{"at":100,"money":2000000}"#)?;
        assert_eq!(legacy.at, 100);
        assert_eq!(legacy.money, Some(2_000_000));
        assert!(!legacy.reported);
        assert_eq!(legacy.reported_money(), None);
        assert_eq!(legacy.estimated_money(), Some(2_000_000));

        let unpriced: Stamp = serde_json::from_str(r#"{"at":200,"money":null}"#)?;
        assert_eq!(unpriced.reported_money(), None);
        assert_eq!(unpriced.estimated_money(), None);
        Ok(())
    }

    fn make_window(
        id: &str,
        label: &str,
        model: Option<&str>,
        remaining: u64,
        resets_at: u64,
        window_ms: u64,
        observed_at: u64,
    ) -> QuotaWindow {
        QuotaWindow {
            id: id.to_owned(),
            label: label.to_owned(),
            pool: Some("claude".to_owned()),
            model: model.map(str::to_owned),
            window_id: resets_at / 60_000,
            remaining,
            limit: Some(100),
            percentage: true,
            unit: Some("%".to_owned()),
            resets_at: Some(resets_at),
            window_ms: Some(window_ms),
            observed_at,
            first_at: None,
            first_remaining: None,
        }
    }

    #[test]
    fn independent_windows_do_not_mask_exhausted_weekly_or_block_unrelated_models()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let mut journal = Store::open(&dir.path().join("orbist.redb"))?;
        let now = 1_000_000_000_000_u64;
        let session = make_window(
            "session",
            "5-hour session",
            None,
            80,
            now + 3 * HOUR,
            5 * HOUR,
            now,
        );
        let weekly = make_window(
            "weekly",
            "Weekly",
            None,
            0,
            now + 48 * HOUR,
            7 * 24 * HOUR,
            now,
        );
        let fable = make_window(
            "weekly:fable",
            "Fable weekly",
            Some("fable"),
            0,
            now + 72 * HOUR,
            7 * 24 * HOUR,
            now,
        );
        apply_snapshot(
            &mut journal,
            "cl-1",
            Ok((&[session, weekly, fable], &[])),
            now,
        )?;
        let saved = windows(&journal, "cl-1", now)?;
        assert_eq!(saved.len(), 3);
        let overall = standing(&journal, "cl-1", now)?;
        assert_eq!(overall.allowance, Allowance::Fresh(0));

        let reset_weekly = make_window(
            "weekly",
            "Weekly",
            None,
            60,
            now + 200 * HOUR,
            7 * 24 * HOUR,
            now + 1000,
        );
        let healthy_session = make_window(
            "session",
            "5-hour session",
            None,
            85,
            now + 3 * HOUR,
            5 * HOUR,
            now + 1000,
        );
        let exhausted_fable = make_window(
            "weekly:fable",
            "Fable weekly",
            Some("fable"),
            0,
            now + 72 * HOUR,
            7 * 24 * HOUR,
            now + 1000,
        );
        apply_snapshot(
            &mut journal,
            "cl-1",
            Ok((&[healthy_session, reset_weekly, exhausted_fable], &[])),
            now + 1000,
        )?;
        assert_eq!(
            effective_standing_for_model(&journal, "cl-1", Some("claude-sonnet-5.5"), now + 1000)?
                .allowance,
            Allowance::Fresh(60)
        );
        assert_eq!(
            effective_standing_for_model(&journal, "cl-1", Some("claude-fable-5.1"), now + 1000)?
                .allowance,
            Allowance::Fresh(0)
        );
        Ok(())
    }

    #[test]
    fn window_merge_stays_monotonic_and_error_marks_stale() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let mut journal = Store::open(&dir.path().join("orbist.redb"))?;
        let now = 1_000_000_000_000_u64;
        let reset_weekly = make_window(
            "weekly",
            "Weekly",
            None,
            60,
            now + 200 * HOUR,
            7 * 24 * HOUR,
            now + 1000,
        );
        apply_snapshot(&mut journal, "cl-1", Ok((&[reset_weekly], &[])), now + 1000)?;
        let bogus_replenish = make_window(
            "weekly",
            "Weekly",
            None,
            95,
            now + 200 * HOUR,
            7 * 24 * HOUR,
            now + 2000,
        );
        apply_snapshot(
            &mut journal,
            "cl-1",
            Ok((&[bogus_replenish], &[])),
            now + 2000,
        )?;
        assert_eq!(
            effective_standing_for_model(&journal, "cl-1", Some("claude-sonnet-5.5"), now + 2000)?
                .allowance,
            Allowance::Fresh(60)
        );
        let older = make_window(
            "weekly",
            "Weekly",
            None,
            10,
            now + 200 * HOUR,
            7 * 24 * HOUR,
            now,
        );
        assert!(
            merge_window(
                Some(&make_window(
                    "weekly",
                    "Weekly",
                    None,
                    60,
                    now + 200 * HOUR,
                    7 * 24 * HOUR,
                    now + 2000
                )),
                older
            )
            .is_none()
        );
        apply_snapshot(&mut journal, "cl-1", Err("offline"), now + 3000)?;
        let after_err = windows(&journal, "cl-1", now + 3000)?;
        assert_eq!(after_err.len(), 1);
        assert!(
            after_err
                .iter()
                .all(|w| w.failed && matches!(w.allowance, Allowance::Stale(_)))
        );
        Ok(())
    }

    #[test]
    fn legacy_single_reading_projects_as_one_window() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let mut journal = Store::open(&dir.path().join("orbist.redb"))?;
        let now = 1_000_000_000_000_u64;
        apply_reading(
            &mut journal,
            "legacy-1",
            Ok(Some(Reading {
                window: 100,
                remaining: 42,
                limit: Some(100),
                resets_at: Some(now + 2 * HOUR),
                window_ms: Some(5 * HOUR),
                percentage: true,
            })),
            now,
        )?;
        let projected = windows(&journal, "legacy-1", now)?;
        assert_eq!(projected.len(), 1);
        assert_eq!(projected[0].id, "provider");
        assert_eq!(projected[0].percent_remaining, Some(42));
        assert_eq!(projected[0].percent_used, Some(58));
        Ok(())
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    fn tightest_applicable_window__exhausted_weekly_cannot_be_masked_by_healthy_session() {
        orbist_trace::skip!("Bounded Kani proof harness");
        let session_left: u64 = kani::any();
        kani::assume(session_left <= 100);
        let session = QuotaWindow {
            id: String::new(),
            label: String::new(),
            pool: None,
            model: None,
            window_id: 10,
            remaining: session_left,
            limit: Some(100),
            percentage: true,
            unit: None,
            resets_at: Some(1000),
            window_ms: Some(300),
            observed_at: 100,
            first_at: None,
            first_remaining: None,
        };
        let weekly = QuotaWindow {
            window_id: 20,
            remaining: 0,
            window_ms: Some(10080),
            ..session.clone()
        };
        let arr = [session, weekly];
        kani::cover!(session_left > 0);
        let chosen = tightest_applicable_window(&arr, None);
        assert!(chosen.is_some());
        if let Some(w) = chosen {
            assert_eq!(w.remaining, 0);
        }
    }

    #[kani::proof]
    fn merge_window__merge_window_rejects_older_observation_and_monotonic_same_window() {
        orbist_trace::skip!("Bounded Kani proof harness");
        let prev_obs: u64 = kani::any();
        let next_obs: u64 = kani::any();
        let prev_rem: u64 = kani::any();
        let next_rem: u64 = kani::any();
        kani::assume(prev_rem <= 100 && next_rem <= 100);
        let prev = QuotaWindow {
            id: String::new(),
            label: String::new(),
            pool: None,
            model: None,
            window_id: 50,
            remaining: prev_rem,
            limit: Some(100),
            percentage: true,
            unit: None,
            resets_at: Some(500_000),
            window_ms: Some(300_000),
            observed_at: prev_obs,
            first_at: None,
            first_remaining: None,
        };
        let incoming = QuotaWindow {
            observed_at: next_obs,
            remaining: next_rem,
            ..prev.clone()
        };
        kani::cover!(next_obs >= prev_obs && next_rem > prev_rem);
        let merged = merge_window(Some(&prev), incoming);
        if next_obs < prev_obs {
            assert!(merged.is_none());
        } else if let Some(m) = merged {
            assert!(m.remaining <= prev_rem);
            assert!(m.remaining <= next_rem);
        }
    }

    fn reading() -> Reading {
        Reading {
            window: kani::any(),
            remaining: kani::any(),
            limit: None,
            resets_at: kani::any(),
            window_ms: None,
            percentage: false,
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn accept__window_order() {
        let mut ledger = Ledger {
            sample: kani::any::<Option<(u64, u64)>>()
                .map(|(window, remaining)| Sample { window, remaining }),
            fresh: kani::any(),
            ..Ledger::default()
        };
        let old = ledger.sample;
        let fresh = ledger.fresh;
        let incoming = Sample {
            window: kani::any(),
            remaining: kani::any(),
        };
        accept(&mut ledger, incoming);
        match old {
            Some(previous) if previous.window > incoming.window => {
                assert!(ledger.sample == old && ledger.fresh == fresh);
            }
            Some(previous) if previous.window == incoming.window => {
                let kept = ledger.sample.unwrap();
                assert!(ledger.fresh && (kept == previous || kept == incoming));
                assert!(
                    kept.remaining <= previous.remaining && kept.remaining <= incoming.remaining
                );
            }
            _ => assert!(ledger.fresh && ledger.sample == Some(incoming)),
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn update_reading__retry() {
        let mut ledger = Ledger::default();
        let first = reading();
        let at = kani::any();
        assert!(matches!(
            update_reading(&mut ledger, Ok(Some(first)), at),
            Update::Changed
        ));
        let failure = if kani::any() {
            Err("offline")
        } else {
            Ok(None)
        };
        let failed_at = kani::any();
        let result = update_reading(&mut ledger, failure, failed_at);
        assert!(matches!(result, Update::Ignored) == (failed_at < at));
        assert!(ledger.fresh == (failed_at < at) && ledger.failed == (failed_at >= at));
        let retry = reading();
        let now = kani::any();
        let result = update_reading(&mut ledger, Ok(Some(retry)), now);
        let meter = ledger.meter.unwrap();
        let sample = ledger.sample.unwrap();
        if now < at || retry.window < first.window {
            assert!(matches!(result, Update::Ignored));
            assert!(meter.read_at == at && meter.resets_at == first.resets_at);
            assert!(ledger.fresh == (failed_at < at) && ledger.failed == (failed_at >= at));
            assert!(sample.window == first.window && sample.remaining == first.remaining);
        } else {
            assert!(matches!(result, Update::Changed) && ledger.fresh && !ledger.failed);
            assert!(meter.read_at == now && meter.resets_at == retry.resets_at);
            assert!(sample.window == retry.window);
            if retry.window == first.window {
                assert!(meter.first_at == at && meter.first_remaining == first.remaining);
                assert!(sample.remaining == first.remaining.min(retry.remaining));
            } else {
                assert!(meter.first_at == now && meter.first_remaining == retry.remaining);
                assert!(sample.remaining == retry.remaining);
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn update_reading__missing() {
        let mut ledger = Ledger::default();
        let result = update_reading(&mut ledger, Ok(None), kani::any());
        assert!(matches!(result, Update::Unchanged));
        assert!(!ledger.failed && !ledger.fresh && ledger.sample.is_none());
        let result = update_reading(&mut ledger, Err("offline"), kani::any());
        assert!(matches!(result, Update::Changed));
        assert!(ledger.failed && !ledger.fresh && ledger.sample.is_none());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn current_allowance__expiry() {
        let mut ledger = Ledger::default();
        let read = reading();
        let at = kani::any();
        if kani::any() {
            assert!(matches!(
                update_reading(&mut ledger, Ok(Some(read)), at),
                Update::Changed
            ));
            if kani::any() {
                ledger.meter = None;
            }
        }
        ledger.fresh = kani::any();
        let now = kani::any();
        let ttl = kani::any();
        let (sample, allowance) = current_allowance(&ledger, now, ttl);
        if ledger.sample.is_none()
            || ledger.meter.is_some() && read.resets_at.is_some_and(|reset| now >= reset)
        {
            assert!(sample.is_none() && allowance == Allowance::Unknown);
        } else {
            assert!(sample == ledger.sample);
            if !ledger.fresh || ledger.meter.is_some() && now > at.saturating_add(ttl) {
                assert!(allowance == Allowance::Stale(read.remaining));
            } else {
                assert!(allowance == Allowance::Fresh(read.remaining));
            }
        }
    }
}
