use std::collections::{BTreeMap, BTreeSet};

use crate::sources::{
    AccountQuotaView, Amount, CostBreakdown, CostKind, Day, ModelSpend, System1Usage, TaskSpend,
    Tone, UsageBoard, UsageFilter, WorkShare,
};

pub const DAY_MS: u64 = 86_400_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BillingKind {
    Subscription,
    ApiCharged,
    Unknown,
}

#[must_use]
pub fn classify_billing(
    method: Option<orbist_engine::execution::Method>,
    cost_kind: Option<CostKind>,
) -> BillingKind {
    orbist_trace::skip!("Pure classification of spend tokens into subscription, API, or unknown");
    if cost_kind == Some(CostKind::Reported) {
        return BillingKind::ApiCharged;
    }
    match method {
        Some(
            orbist_engine::execution::Method::Key
            | orbist_engine::execution::Method::CustomEndpoint,
        ) => BillingKind::ApiCharged,
        Some(orbist_engine::execution::Method::Subscription) => BillingKind::Subscription,
        None => BillingKind::Unknown,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenFormat {
    Exact,
    Compact,
}

impl TokenFormat {
    #[must_use]
    pub fn tokens(self, value: u64) -> String {
        orbist_trace::skip!("Pure token count formatter");
        match self {
            Self::Exact => value.to_string(),
            Self::Compact => {
                if value >= 1_000_000 {
                    let tenths = (value + 50_000) / 100_000;
                    format!("{}.{}M", tenths / 10, tenths % 10)
                } else if value >= 1_000 {
                    format!("{}k", (value + 500) / 1_000)
                } else {
                    value.to_string()
                }
            }
        }
    }

    #[must_use]
    pub fn money(self, micros: u64) -> String {
        orbist_trace::skip!("Pure microdollar currency formatter");
        match self {
            Self::Exact => format!("${}.{:02}", micros / 1_000_000, micros % 1_000_000 / 10_000),
            Self::Compact => {
                let cents = (micros + 5_000) / 10_000;
                format!("${}.{:02}", cents / 100, cents % 100)
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct UsageSpendRow {
    pub key: String,
    pub title: String,
    pub provider: String,
    pub account_id: String,
    pub account_label: String,
    pub model: String,
    pub computer: String,
    pub work_id: Option<String>,
    pub work_name: Option<String>,
    pub tokens: u64,
    pub money_micros: Option<u64>,
    pub cost_kind: CostKind,
    pub billing: BillingKind,
    pub at_ms: Option<u64>,
    pub token_parts: [u64; 4],
    pub tone: Tone,
}

#[derive(Clone, Debug)]
pub struct UsageAccountRef {
    pub id: String,
    pub label: String,
    pub provider: String,
    pub holder: Option<String>,
    pub machines: Vec<String>,
    pub quota: AccountQuotaView,
}

#[derive(Clone, Debug)]
pub struct UsageWorkChoice {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct UsageSavingsRow {
    pub hooks: Vec<String>,
    pub work_id: Option<String>,
    pub account_id: Option<String>,
    pub computer: Option<String>,
    pub at_ms: Option<u64>,
    pub before: u64,
    pub after: u64,
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub usd_micros: Option<u64>,
}

pub struct UsageProjectionInput {
    pub now_ms: u64,
    pub days: u16,
    pub filter: UsageFilter,
    pub works: Vec<UsageWorkChoice>,
    pub spends: Vec<UsageSpendRow>,
    pub accounts: Vec<UsageAccountRef>,
    pub savings: Vec<UsageSavingsRow>,
    pub local_computer: String,
    pub format: TokenFormat,
    pub reverse_recent: bool,
    pub unknown_work_label: String,
    pub day_label: fn(u64) -> String,
}

pub struct UsageProjectionOutput {
    pub board: UsageBoard,
    pub kept_account_ids: Vec<String>,
}

#[derive(Clone, Copy, Default)]
struct Summed {
    tokens: u64,
    subscription_tokens: u64,
    api_tokens: u64,
    unknown_tokens: u64,
    reported_money: Option<u64>,
    estimated_money: Option<u64>,
}

impl Summed {
    fn of<'a>(rows: impl IntoIterator<Item = &'a UsageSpendRow>) -> Self {
        orbist_trace::skip!("Pure usage aggregation separating subscription, API, and unknown");
        rows.into_iter().fold(Self::default(), |mut acc, row| {
            acc.tokens = acc.tokens.saturating_add(row.tokens);
            match row.billing {
                BillingKind::Subscription => {
                    acc.subscription_tokens = acc.subscription_tokens.saturating_add(row.tokens);
                }
                BillingKind::ApiCharged => {
                    acc.api_tokens = acc.api_tokens.saturating_add(row.tokens);
                }
                BillingKind::Unknown => {
                    acc.unknown_tokens = acc.unknown_tokens.saturating_add(row.tokens);
                }
            }
            if let Some(money) = row.money_micros {
                match row.cost_kind {
                    CostKind::Reported => {
                        acc.reported_money =
                            Some(acc.reported_money.unwrap_or_default().saturating_add(money));
                    }
                    CostKind::Estimated | CostKind::Unknown => {
                        acc.estimated_money = Some(
                            acc.estimated_money
                                .unwrap_or_default()
                                .saturating_add(money),
                        );
                    }
                }
            }
            acc
        })
    }

    fn split(self, divisor: u64) -> Self {
        orbist_trace::skip!("Pure average calculation over non-zero divisor");
        if divisor == 0 {
            return Self::default();
        }
        Self {
            tokens: self.tokens / divisor,
            subscription_tokens: self.subscription_tokens / divisor,
            api_tokens: self.api_tokens / divisor,
            unknown_tokens: self.unknown_tokens / divisor,
            reported_money: self.reported_money.map(|m| m / divisor),
            estimated_money: self.estimated_money.map(|m| m / divisor),
        }
    }

    fn amount(self, format: TokenFormat) -> Amount {
        orbist_trace::skip!("Pure formatting of summed usage totals");
        let (money, cost_kind) = match (self.reported_money, self.estimated_money) {
            (Some(reported), None) => (Some(reported), CostKind::Reported),
            (None, Some(estimated)) => (Some(estimated), CostKind::Estimated),
            (Some(reported), Some(estimated)) => (
                Some(reported.saturating_add(estimated)),
                CostKind::Estimated,
            ),
            (None, None) => (None, CostKind::Unknown),
        };
        Amount {
            tokens: format.tokens(self.tokens),
            cost: money.map_or_else(|| "—".to_owned(), |micros| format.money(micros)),
            cost_kind,
        }
    }

    fn breakdown(self, format: TokenFormat) -> CostBreakdown {
        orbist_trace::skip!("Pure breakdown with subscription, API, and unknown tokens");
        CostBreakdown {
            subscription_tokens: format.tokens(self.subscription_tokens),
            api_tokens: format.tokens(self.api_tokens),
            unknown_tokens: format.tokens(self.unknown_tokens),
            reported_api_cost: self
                .reported_money
                .map_or_else(|| "—".to_owned(), |m| format.money(m)),
            estimated_api_cost: self
                .estimated_money
                .map_or_else(|| "—".to_owned(), |m| format.money(m)),
        }
    }
}

fn push_unique(list: &mut Vec<String>, value: &str) {
    orbist_trace::skip!("Pure deduplication for filter options");
    if !value.trim().is_empty() && !list.iter().any(|existing| existing == value) {
        list.push(value.to_owned());
    }
}

pub(crate) fn share(part: u64, whole: u64) -> u8 {
    orbist_trace::skip!("Pure percentage share calculation");
    if whole == 0 {
        return 0;
    }
    u8::try_from((part.saturating_mul(100) / whole).min(100)).unwrap_or(100)
}

fn short_tag(id: &str, ordinal: usize) -> String {
    orbist_trace::skip!("Pure non-secret short disambiguator for duplicate account labels");
    let clean: String = id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(4)
        .collect();
    if clean.len() == 4 {
        clean
    } else {
        format!("#{ordinal}")
    }
}

fn build_account_options(
    accounts: &[UsageAccountRef],
    spends: &[UsageSpendRow],
    all_label: &str,
) -> (Vec<String>, Vec<String>) {
    orbist_trace::skip!("Builds account filter dropdown keyed by account ID with unique labels");
    let mut entries: Vec<(String, String, String)> = Vec::new();
    let mut seen_ids = BTreeSet::new();
    for account in accounts {
        if !account.id.trim().is_empty() && seen_ids.insert(account.id.clone()) {
            entries.push((
                account.id.clone(),
                account.label.clone(),
                account.provider.clone(),
            ));
        }
    }
    for row in spends {
        if !row.account_id.trim().is_empty() && seen_ids.insert(row.account_id.clone()) {
            entries.push((
                row.account_id.clone(),
                row.account_label.clone(),
                row.provider.clone(),
            ));
        }
    }
    let mut label_counts = BTreeMap::<String, usize>::new();
    for (_, label, _) in &entries {
        *label_counts.entry(label.clone()).or_default() += 1;
    }
    let mut labels = vec![all_label.to_owned()];
    let mut ids = vec![String::new()];
    let mut seen_per_label = BTreeMap::<String, usize>::new();
    for (id, label, provider) in entries {
        let count = label_counts.get(&label).copied().unwrap_or(1);
        let display = if count > 1 {
            let ordinal = seen_per_label.entry(label.clone()).or_default();
            *ordinal += 1;
            let tag = short_tag(&id, *ordinal);
            if provider.is_empty() {
                format!("{label} ({tag})")
            } else {
                format!("{label} ({provider} · {tag})")
            }
        } else {
            label
        };
        ids.push(id);
        labels.push(display);
    }
    (ids, labels)
}

fn collect_options(
    accounts: &[UsageAccountRef],
    spends: &[UsageSpendRow],
    local_computer: &str,
) -> (Vec<String>, Vec<String>, Vec<String>, Vec<String>) {
    orbist_trace::skip!("Collects unfiltered usage dropdown options");
    let all_label = tr!("All");
    let (account_ids, account_labels) = build_account_options(accounts, spends, all_label);
    let mut models = vec![all_label.to_owned()];
    let mut computers = vec![all_label.to_owned()];
    for account in accounts {
        for window in &account.quota.windows {
            if let Some(model) = &window.model {
                push_unique(&mut models, model);
            }
        }
        for machine in &account.machines {
            push_unique(&mut computers, machine);
        }
        if let Some(holder) = &account.holder {
            push_unique(&mut computers, holder);
        }
    }
    for row in spends {
        push_unique(&mut models, &row.model);
        push_unique(&mut computers, &row.computer);
    }
    push_unique(&mut computers, local_computer);
    (account_ids, account_labels, models, computers)
}

fn filter_quotas(
    accounts: Vec<UsageAccountRef>,
    period_rows: &[&UsageSpendRow],
    work_filtered: bool,
    chosen_account_id: Option<&str>,
    chosen_model: Option<&str>,
    chosen_computer: Option<&str>,
    local_computer: &str,
) -> (Vec<AccountQuotaView>, Vec<String>) {
    orbist_trace::skip!("Filters account capacity windows by all active usage filters");
    let mut kept = Vec::new();
    let mut kept_ids = Vec::new();
    for account in accounts {
        let has_selected = period_rows.iter().any(|row| row.account_id == account.id);
        if chosen_account_id.is_some_and(|id| account.id != id) {
            continue;
        }
        if let Some(comp) = chosen_computer {
            let computer_ok = has_selected
                || account.machines.iter().any(|m| m == comp)
                || account.holder.as_deref() == Some(comp)
                || (account.machines.is_empty()
                    && account.holder.is_none()
                    && comp == local_computer);
            if !computer_ok {
                continue;
            }
        }
        if work_filtered && !has_selected {
            continue;
        }
        let mut quota = account.quota;
        if let Some(model) = chosen_model {
            let had_windows = !quota.windows.is_empty();
            quota.windows.retain(|window| {
                orbist_engine::desktop::quota_window_matches_model(
                    window.model.as_deref(),
                    window.pool.as_deref(),
                    model,
                )
            });
            quota.stale = quota.windows.iter().any(|window| window.stale);
            if !has_selected && (!had_windows || quota.windows.is_empty()) {
                continue;
            }
        }
        kept_ids.push(account.id);
        kept.push(quota);
    }
    (kept, kept_ids)
}

fn filter_savings(
    rows: Vec<UsageSavingsRow>,
    since_ms: u64,
    now_ms: u64,
    chosen_work_id: Option<&str>,
    chosen_account_id: Option<&str>,
    chosen_model: Option<&str>,
    chosen_computer: Option<&str>,
) -> Vec<System1Usage> {
    orbist_trace::skip!("Filters System 1 savings by active Usage & costs filters");
    if chosen_model.is_some() {
        return Vec::new();
    }
    rows.into_iter()
        .filter(|row| {
            let in_period = row.at_ms.is_some_and(|at| at >= since_ms && at <= now_ms);
            let work_ok = chosen_work_id.is_none_or(|work| row.work_id.as_deref() == Some(work));
            let account_ok =
                chosen_account_id.is_none_or(|id| row.account_id.as_deref() == Some(id));
            let computer_ok =
                chosen_computer.is_none_or(|comp| row.computer.as_deref() == Some(comp));
            in_period && work_ok && account_ok && computer_ok
        })
        .map(|row| System1Usage {
            hooks: row.hooks,
            before: row.before,
            after: row.after,
            input: row.input,
            output: row.output,
            usd_micros: row.usd_micros,
        })
        .collect()
}

fn build_daily(
    period_rows: &[&UsageSpendRow],
    today_day: u64,
    days: u16,
    format: TokenFormat,
    day_label: fn(u64) -> String,
) -> Vec<Day> {
    orbist_trace::skip!("Computes daily usage bars from dated period spends");
    let used: Vec<(u64, Summed)> = (0..u64::from(days))
        .rev()
        .map(|ago| {
            let day = today_day.saturating_sub(ago);
            let on = period_rows
                .iter()
                .copied()
                .filter(|row| row.at_ms.is_some_and(|at| at / DAY_MS == day));
            (day, Summed::of(on))
        })
        .collect();
    let most = used.iter().map(|(_, u)| u.tokens).max().unwrap_or(0);
    used.into_iter()
        .map(|(day, u)| Day {
            date: day_label(day),
            amount: u.amount(format),
            share: share(u.tokens, most),
        })
        .collect()
}

fn build_work_shares(
    period_rows: &[&UsageSpendRow],
    total_tokens: u64,
    unknown_work_label: &str,
) -> Vec<WorkShare> {
    orbist_trace::skip!("Groups filtered period spends by work share");
    let mut totals: Vec<(String, u64)> = Vec::new();
    for row in period_rows {
        let name = row.work_name.as_deref().unwrap_or(unknown_work_label);
        match totals.iter_mut().find(|(known, _)| known == name) {
            Some((_, total)) => *total = total.saturating_add(row.tokens),
            None => totals.push((name.to_owned(), row.tokens)),
        }
    }
    totals.sort_by_key(|(_, total)| std::cmp::Reverse(*total));
    totals
        .into_iter()
        .map(|(name, tokens)| WorkShare {
            name,
            share: share(tokens, total_tokens),
        })
        .collect()
}

fn build_models(period_rows: &[&UsageSpendRow], format: TokenFormat) -> Vec<ModelSpend> {
    orbist_trace::skip!("Groups filtered period spends by model");
    let mut order = Vec::<String>::new();
    for row in period_rows {
        push_unique(&mut order, &row.model);
    }
    let mut groups: Vec<(String, u64, Vec<&UsageSpendRow>)> = order
        .into_iter()
        .map(|model| {
            let matching: Vec<&UsageSpendRow> = period_rows
                .iter()
                .copied()
                .filter(|row| row.model == model)
                .collect();
            let tokens = matching
                .iter()
                .map(|r| r.tokens)
                .fold(0_u64, u64::saturating_add);
            (model, tokens, matching)
        })
        .collect();
    groups.sort_by_key(|(_, tokens, _)| std::cmp::Reverse(*tokens));
    let most = groups.first().map_or(0, |(_, tokens, _)| *tokens);
    groups
        .into_iter()
        .map(|(model, tokens, matching)| {
            let provider = matching
                .first()
                .map_or_else(String::new, |row| row.provider.clone());
            let mut sums = [0_u64; 4];
            for row in &matching {
                for (acc, part) in sums.iter_mut().zip(row.token_parts) {
                    *acc = acc.saturating_add(part);
                }
            }
            let part_total: u64 = sums.iter().copied().fold(0_u64, u64::saturating_add);
            let parts = if part_total == 0 {
                std::array::from_fn(|_| (String::new(), 0))
            } else {
                sums.map(|val| (format.tokens(val), share(val, part_total)))
            };
            ModelSpend {
                model,
                provider,
                amount: Summed::of(matching).amount(format),
                share: share(tokens, most),
                parts,
            }
        })
        .collect()
}

fn build_recent(
    period_rows: &[&UsageSpendRow],
    format: TokenFormat,
    reverse: bool,
) -> Vec<TaskSpend> {
    orbist_trace::skip!("Projects dated contributing task rows from the filtered period");
    let iter: Box<dyn Iterator<Item = &UsageSpendRow>> = if reverse {
        Box::new(period_rows.iter().copied().rev())
    } else {
        Box::new(period_rows.iter().copied())
    };
    iter.zip(1_u32..)
        .map(|(row, rank)| TaskSpend {
            key: row.key.clone(),
            title: row.title.clone(),
            provider: row.provider.clone(),
            account: row.account_label.clone(),
            model: row.model.clone(),
            computer: row.computer.clone(),
            amount: Summed::of([row]).amount(format),
            rank,
            tone: row.tone,
        })
        .collect()
}

#[must_use]
#[allow(clippy::too_many_lines)]
pub fn project_usage(input: UsageProjectionInput) -> UsageProjectionOutput {
    orbist_trace::skip!("Shared pure usage filtering, totals, capacity, and savings projection");
    let (filter_account_ids, filter_accounts, filter_models, filter_computers) =
        collect_options(&input.accounts, &input.spends, &input.local_computer);
    let chosen_work_id = input
        .filter
        .work
        .checked_sub(1)
        .and_then(|index| input.works.get(index))
        .map(|w| w.id.as_str());
    let chosen_account_id = UsageFilter::selected(&filter_account_ids, input.filter.account);
    let chosen_model = UsageFilter::selected(&filter_models, input.filter.model);
    let chosen_computer = UsageFilter::selected(&filter_computers, input.filter.computer);

    let selected: Vec<&UsageSpendRow> = input
        .spends
        .iter()
        .filter(|row| {
            orbist_engine::desktop::usage_filter_matches(
                chosen_work_id,
                chosen_account_id,
                chosen_model,
                chosen_computer,
                row.work_id.as_deref(),
                &row.account_id,
                &row.model,
                &row.computer,
            )
        })
        .collect();

    let undated_rows: Vec<&UsageSpendRow> = selected
        .iter()
        .copied()
        .filter(|row| row.at_ms.is_none())
        .collect();
    let has_future = selected
        .iter()
        .any(|row| row.at_ms.is_some_and(|at| at > input.now_ms));
    let incomplete_dates = !undated_rows.is_empty() || has_future;
    let undated = (!undated_rows.is_empty()).then(|| Summed::of(undated_rows).amount(input.format));

    let today_day = input.now_ms / DAY_MS;
    let week_since = today_day.saturating_sub(6);
    let since_day = today_day.saturating_sub(u64::from(input.days.max(1)) - 1);

    let dated_selected: Vec<&UsageSpendRow> = selected
        .iter()
        .copied()
        .filter(|row| row.at_ms.is_some_and(|at| at <= input.now_ms))
        .collect();
    let today_rows: Vec<&UsageSpendRow> = dated_selected
        .iter()
        .copied()
        .filter(|row| row.at_ms.is_some_and(|at| at / DAY_MS == today_day))
        .collect();
    let week_rows: Vec<&UsageSpendRow> = dated_selected
        .iter()
        .copied()
        .filter(|row| {
            row.at_ms
                .is_some_and(|at| (week_since..=today_day).contains(&(at / DAY_MS)))
        })
        .collect();
    let period_rows: Vec<&UsageSpendRow> = dated_selected
        .iter()
        .copied()
        .filter(|row| {
            row.at_ms
                .is_some_and(|at| (since_day..=today_day).contains(&(at / DAY_MS)))
        })
        .collect();

    let covered_days = u64::try_from(
        period_rows
            .iter()
            .filter_map(|row| row.at_ms.map(|at| at / DAY_MS))
            .collect::<BTreeSet<u64>>()
            .len(),
    )
    .unwrap_or(u64::MAX);
    let distinct_tasks = u64::try_from(
        period_rows
            .iter()
            .map(|row| row.key.as_str())
            .collect::<BTreeSet<&str>>()
            .len(),
    )
    .unwrap_or(u64::MAX);

    let period_sum = Summed::of(period_rows.iter().copied());
    let (quotas, kept_account_ids) = filter_quotas(
        input.accounts,
        &period_rows,
        chosen_work_id.is_some(),
        chosen_account_id,
        chosen_model,
        chosen_computer,
        &input.local_computer,
    );
    let savings = filter_savings(
        input.savings,
        since_day.saturating_mul(DAY_MS),
        input.now_ms,
        chosen_work_id,
        chosen_account_id,
        chosen_model,
        chosen_computer,
    );
    let board = UsageBoard {
        today: (!today_rows.is_empty()).then(|| Summed::of(today_rows).amount(input.format)),
        last_seven_days: (!week_rows.is_empty())
            .then(|| Summed::of(week_rows).amount(input.format)),
        undated,
        covered_days,
        incomplete_dates,
        context_days: Vec::new(),
        savings,
        days: input.days,
        total: period_sum.amount(input.format),
        per_day: period_sum.split(covered_days).amount(input.format),
        per_task: period_sum.split(distinct_tasks).amount(input.format),
        breakdown: period_sum.breakdown(input.format),
        quotas,
        daily: build_daily(
            &period_rows,
            today_day,
            input.days,
            input.format,
            input.day_label,
        ),
        work: build_work_shares(&period_rows, period_sum.tokens, &input.unknown_work_label),
        models: build_models(&period_rows, input.format),
        recent: build_recent(&period_rows, input.format, input.reverse_recent),
        shortages: Vec::new(),
        stale_as_of: None,
        filter_accounts,
        filter_account_ids,
        filter_models,
        filter_computers,
        offline: false,
        claude_polling: None,
    };
    UsageProjectionOutput {
        board,
        kept_account_ids,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn row(
        key: &str,
        account_id: &str,
        account_label: &str,
        model: &str,
        computer: &str,
        work: &str,
        tokens: u64,
        billing: BillingKind,
        at_ms: Option<u64>,
    ) -> UsageSpendRow {
        UsageSpendRow {
            key: key.into(),
            title: key.into(),
            provider: "Claude".into(),
            account_id: account_id.into(),
            account_label: account_label.into(),
            model: model.into(),
            computer: computer.into(),
            work_id: Some(work.into()),
            work_name: Some(work.into()),
            tokens,
            money_micros: (billing == BillingKind::ApiCharged).then_some(500_000),
            cost_kind: if billing == BillingKind::ApiCharged {
                CostKind::Reported
            } else {
                CostKind::Unknown
            },
            billing,
            at_ms,
            token_parts: [tokens, 0, 0, 0],
            tone: Tone::Fine,
        }
    }

    fn day_stub(day: u64) -> String {
        format!("d{day}")
    }

    #[test]
    fn undated_savings_are_excluded_from_period_totals() {
        let now = 10 * DAY_MS + 1000;
        let out = project_usage(UsageProjectionInput {
            now_ms: now,
            days: 7,
            filter: UsageFilter::default(),
            works: vec![],
            spends: vec![],
            accounts: vec![],
            savings: vec![
                UsageSavingsRow {
                    hooks: vec![],
                    work_id: None,
                    account_id: None,
                    computer: None,
                    at_ms: Some(10 * DAY_MS),
                    before: 200,
                    after: 100,
                    input: Some(10),
                    output: Some(5),
                    usd_micros: Some(1000),
                },
                UsageSavingsRow {
                    hooks: vec![],
                    work_id: None,
                    account_id: None,
                    computer: None,
                    at_ms: None,
                    before: 9_000,
                    after: 1_000,
                    input: Some(100),
                    output: Some(50),
                    usd_micros: Some(90_000),
                },
            ],
            local_computer: "mac".into(),
            format: TokenFormat::Exact,
            reverse_recent: false,
            unknown_work_label: "Other".into(),
            day_label: day_stub,
        });
        assert_eq!(out.board.savings.len(), 1);
        assert_eq!(out.board.savings[0].before, 200);
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn billing_buckets_sum_to_total_and_exclude_undated_from_period() {
        let now = 10 * DAY_MS + 1000;
        let out = project_usage(UsageProjectionInput {
            now_ms: now,
            days: 7,
            filter: UsageFilter::default(),
            works: vec![UsageWorkChoice {
                id: "p1".into(),
                label: "p1".into(),
            }],
            spends: vec![
                row(
                    "t1",
                    "acc-a",
                    "Personal",
                    "m1",
                    "mac",
                    "p1",
                    100,
                    BillingKind::Subscription,
                    Some(10 * DAY_MS),
                ),
                row(
                    "t2",
                    "acc-b",
                    "Personal",
                    "m1",
                    "mac",
                    "p1",
                    200,
                    BillingKind::ApiCharged,
                    Some(9 * DAY_MS),
                ),
                row(
                    "t3",
                    "acc-c",
                    "Other",
                    "m2",
                    "box",
                    "p1",
                    300,
                    BillingKind::Unknown,
                    Some(9 * DAY_MS),
                ),
                row(
                    "t-undated",
                    "acc-a",
                    "Personal",
                    "m1",
                    "mac",
                    "p1",
                    9_000,
                    BillingKind::Subscription,
                    None,
                ),
            ],
            accounts: Vec::new(),
            savings: Vec::new(),
            local_computer: "mac".into(),
            format: TokenFormat::Exact,
            reverse_recent: false,
            unknown_work_label: "Other".into(),
            day_label: day_stub,
        });
        let b = &out.board;
        assert_eq!(b.total.tokens, "600");
        assert_eq!(b.breakdown.subscription_tokens, "100");
        assert_eq!(b.breakdown.api_tokens, "200");
        assert_eq!(b.breakdown.unknown_tokens, "300");
        assert_eq!(b.covered_days, 2);
        assert_eq!(b.per_day.tokens, "300");
        assert_eq!(b.undated.as_ref().map(|a| a.tokens.as_str()), Some("9000"));
        assert!(b.incomplete_dates);

        assert_eq!(b.filter_account_ids.len(), 4);
        assert_ne!(b.filter_accounts[1], b.filter_accounts[2]);
        assert!(b.filter_accounts[1].contains("Personal"));
        assert!(b.filter_accounts[2].contains("Personal"));

        let filtered = project_usage(UsageProjectionInput {
            now_ms: now,
            days: 7,
            filter: UsageFilter {
                account: 1,
                ..UsageFilter::default()
            },
            works: vec![],
            spends: vec![
                row(
                    "t1",
                    "acc-1",
                    "Personal",
                    "m1",
                    "mac",
                    "p1",
                    100,
                    BillingKind::Subscription,
                    Some(10 * DAY_MS),
                ),
                row(
                    "t2",
                    "acc-2",
                    "Personal",
                    "m1",
                    "mac",
                    "p1",
                    200,
                    BillingKind::ApiCharged,
                    Some(10 * DAY_MS),
                ),
            ],
            accounts: Vec::new(),
            savings: Vec::new(),
            local_computer: "mac".into(),
            format: TokenFormat::Exact,
            reverse_recent: false,
            unknown_work_label: "Other".into(),
            day_label: day_stub,
        });
        assert_eq!(filtered.board.total.tokens, "100");
        assert_eq!(filtered.board.breakdown.subscription_tokens, "100");
        assert_eq!(filtered.board.breakdown.api_tokens, "0");
    }
}
