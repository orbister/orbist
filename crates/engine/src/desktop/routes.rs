use orbist_fleet::{Coordinator, ReplicaError};

use super::{Journal, RunState, accounts, fleet, host, runs};
use crate::{
    execution::{self, Allowance},
    journal,
};

pub type RouteDetails = Vec<(String, String)>;

pub fn latest_route(home: &mut Coordinator) -> Result<RouteDetails, ReplicaError> {
    orbist_trace::skip!("Read-only settings projection, never advances the router");
    let task = runs(home)?
        .into_iter()
        .max_by_key(|r| (r.started.max(r.ended), r.task.clone()))
        .map(|r| r.task);
    if let Some(task) = task {
        return route_details(home, &task);
    }
    for prefix in ["route-job/", "reservation/"] {
        if let Some(key) = journal::keys(home, prefix)?.last() {
            return route_details(home, &key[prefix.len()..]);
        }
    }
    Ok(Vec::new())
}

pub(super) fn local_model(
    home: &Coordinator,
    run: &super::Run,
) -> Result<Option<String>, ReplicaError> {
    orbist_trace::skip!(
        "Reads the model slot for the already selected login without advancing rotation"
    );
    let harness = execution::harness_for(&run.provider);
    if !matches!(
        harness,
        execution::Harness::Claude | execution::Harness::Codex
    ) {
        return Ok(None);
    }
    Ok(super::slots(home)?
        .into_iter()
        .filter(|slot| {
            !slot.vanished && slot.harness == harness && !slot.model.name.trim().is_empty()
        })
        .filter(|slot| slot.name == run.account || slot.name == "mate")
        .min_by_key(|slot| slot.name != run.account)
        .map(|slot| slot.model.name))
}

fn decide_label(known: &[super::Account], id: &str) -> String {
    orbist_trace::skip!("Formats an account label or masks the raw identity");
    known.iter().find(|a| a.sign_in.identity == id).map_or_else(
        || orbist_protocol::account::mask_account(id),
        |a| a.label.clone(),
    )
}

fn append_route_meta(
    details: &mut RouteDetails,
    decision: Option<&execution::Decision>,
    job: Option<&execution::RouteJob>,
    run: Option<&super::Run>,
    journal: &Journal<'_>,
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Appends preview, tier, budget and cache metadata to route details");
    let decision_tier = decision.and_then(|d| Some((d.tier.clone()?, d.tier_reason.clone())));
    if let Some((id, model)) = decision.and_then(|d| d.comparison.as_ref()) {
        let known = accounts(journal.0)?;
        details.push((
            "Preview".into(),
            format!("{model} · {}", decide_label(&known, id)),
        ));
    } else if job.is_none()
        && execution::routing_mode(journal)?.as_deref() == Some("Preview")
        && let Some(run) = run
        && let Some(model) = local_model(journal.0, run)?
    {
        let known = accounts(journal.0)?;
        details.push((
            "Preview".into(),
            format!("{model} · {}", decide_label(&known, &run.account)),
        ));
    }
    if let Some(job) = job {
        let tier_line = match &decision_tier {
            Some((tier, _)) => format!("{tier} · {}", job.stage),
            None => format!("{} · {}", job.level, job.stage),
        };
        details.push(("Tier".into(), tier_line));
        if let Some((_, Some(reason))) = decision_tier {
            details.push(("Tier reason".into(), reason));
        }
        if let Some(budget) = job.budget {
            details.push(("Budget".into(), budget.to_string()));
        }
    } else if let Some((tier, reason)) = decision_tier {
        details.push(("Tier".into(), tier));
        if let Some(reason) = reason {
            details.push(("Tier reason".into(), reason));
        }
    }
    Ok(())
}

pub fn route_details(home: &mut Coordinator, task: &str) -> Result<RouteDetails, ReplicaError> {
    orbist_trace::skip!(
        "Read-only explanation of task routing, including sensitive account labels"
    );
    let run = host::run_of(home, task)?;
    let journal = Journal(home);
    let job = execution::route_job(&journal, task)?;
    let decision = execution::decide_route(&journal, task)?;
    let routed = execution::routed(&journal, task)?;
    let binding = execution::assignment(&journal, task)?;
    let hold = execution::held_reason(&journal, task)?;
    let wait = wait_reason(
        run.as_ref(),
        binding.as_ref(),
        decision.as_ref(),
        hold.as_deref(),
    );
    let account = run
        .as_ref()
        .map(|r| r.account.as_str())
        .filter(|a| !a.is_empty())
        .or_else(|| routed.as_ref()?.account.as_deref())
        .or_else(|| binding.as_ref()?.account.as_deref())
        .or_else(|| decision.as_ref().map(|d| d.account.as_str()));
    if account.is_none() && wait.is_none() && routed.is_none() && job.is_none() {
        return Ok(Vec::new());
    }
    let known = accounts(journal.0)?;
    let stamp = execution::attempt_stamp(&journal, task)?;
    let model = stamp
        .as_ref()
        .map(|s| s.applied().model.as_str())
        .filter(|m| !m.is_empty())
        .or_else(|| Some(routed.as_ref()?.model.as_ref()?.name.as_str()))
        .or_else(|| {
            decision
                .as_ref()
                .filter(|d| Some(d.account.as_str()) == account)
                .map(|d| d.model.as_str())
        })
        .unwrap_or("Unknown");
    let allowance = certainty(&journal, account)?;
    let mut skipped = decision
        .as_ref()
        .map_or_else(Vec::new, |d| d.skipped.clone());
    if binding.as_ref().is_some_and(|a| a.cut_off) {
        skipped.push("Previous account cut off".into());
    }
    let mut details = vec![
        ("Task".into(), task.into()),
        ("Model".into(), model.into()),
        (
            "Account".into(),
            account.map_or_else(|| "Unassigned".into(), |id| decide_label(&known, id)),
        ),
        (
            "Skipped".into(),
            if skipped.is_empty() {
                "None".into()
            } else {
                skipped.join(", ")
            },
        ),
        ("Allowance".into(), allowance.into()),
        ("Waiting".into(), wait.unwrap_or("No").into()),
    ];
    if let Some(constraint) = wait.and_then(fleet::constraint) {
        details.push(("Constraint".into(), constraint.into()));
    }
    append_route_meta(
        &mut details,
        decision.as_ref(),
        job.as_ref(),
        run.as_ref(),
        &journal,
    )?;
    details.push((
        "Availability weighting".into(),
        weighting(&journal, task)?.into(),
    ));
    if let Some(summary) = execution::limits::cache_summary(&journal, task, host::now())? {
        details.push(("Prompt cache".into(), summary));
    }
    Ok(details)
}

fn wait_reason<'a>(
    run: Option<&'a super::Run>,
    binding: Option<&'a execution::Assignment>,
    decision: Option<&execution::Decision>,
    hold: Option<&'a str>,
) -> Option<&'a str> {
    orbist_trace::skip!("Selects the applicable reason for an existing route");
    run.filter(|r| {
        matches!(
            r.state,
            RunState::Failed | RunState::Waiting | RunState::WaitingOnUser
        ) && !r.detail.is_empty()
    })
    .map(|r| r.detail.as_str())
    .or_else(|| {
        binding
            .filter(|a| a.held)
            .map(|a| a.blocked.as_deref().unwrap_or("Account pool on hold"))
    })
    .or(hold)
    .or_else(|| {
        decision
            .filter(|d| d.waiting_for_quota && run.is_none())
            .map(|_| "Waiting for quota")
    })
}

fn certainty(journal: &Journal<'_>, account: Option<&str>) -> Result<&'static str, ReplicaError> {
    orbist_trace::skip!("Projects time-aware allowance certainty for the account");
    Ok(if let Some(id) = account {
        match execution::standing(journal, id, super::host::now().saturating_mul(1000))?.allowance {
            Allowance::Unknown => "Unknown",
            Allowance::Stale(_) => "Stale",
            Allowance::Fresh(0) => "Exhausted",
            Allowance::Fresh(_) => "Known",
        }
    } else {
        "Unknown"
    })
}

fn weighting(journal: &Journal<'_>, task: &str) -> Result<&'static str, ReplicaError> {
    orbist_trace::skip!("Read-only projection of the long-job flag");
    let long: bool = journal::read(journal, &format!("long-job/{task}"))?.unwrap_or(false);
    Ok(if long {
        "Eligible with sufficient history"
    } else {
        "Off"
    })
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RouteSimulation {
    pub rule: String,
    pub level: String,
    pub stage: String,
    pub model: Option<String>,
    pub account: Option<String>,
    pub computer: Option<String>,
    pub mode: String,
    pub tier: String,
    pub tier_reason: String,
    pub allowance: String,
    pub rejected: Vec<(String, String)>,
    pub assumption: String,
}

type SimCandidate = (String, String, Option<String>, Allowance);

struct SimCandidates {
    usable: Vec<SimCandidate>,
    rejected: Vec<(String, String)>,
}

fn simulation_candidates(
    home: &mut Coordinator,
    connected: &[super::Account],
    chosen_model: Option<&str>,
) -> Result<SimCandidates, ReplicaError> {
    orbist_trace::skip!("Collects eligible and rejected accounts for read-only route simulation");
    let mut rejected = Vec::new();
    let mut usable = Vec::new();
    for account in connected {
        let id = account.sign_in.identity.as_str();
        if account.paused {
            rejected.push((account.label.clone(), "Paused".to_owned()));
            continue;
        }
        if let Some(withdrawal) = execution::withdrawn(&Journal(home), id)? {
            rejected.push((account.label.clone(), withdrawal.reason().to_owned()));
            continue;
        }
        if matches!(account.allowance, Allowance::Fresh(0)) {
            rejected.push((account.label.clone(), "Quota exhausted".to_owned()));
            continue;
        }
        if account.machines.is_empty() {
            rejected.push((
                account.label.clone(),
                "No eligible computer capacity".to_owned(),
            ));
            continue;
        }
        let model = chosen_model.unwrap_or("unassigned").to_owned();
        usable.push((
            id.to_owned(),
            model,
            account.machines.first().cloned(),
            account.allowance,
        ));
    }
    Ok(SimCandidates { usable, rejected })
}

struct SimContext<'a> {
    task_kind: &'a str,
    level_name: &'a str,
    stage_name: &'a str,
    mode_name: String,
    local_name: String,
    chosen_model: Option<String>,
    tier: String,
    tier_reason: String,
    assumption: String,
}

fn format_simulation_outcome(
    ctx: SimContext<'_>,
    connected: &[super::Account],
    usable: &[SimCandidate],
    rejected: Vec<(String, String)>,
    outcome: Option<orbist_routing::routes::Outcome<'_>>,
) -> RouteSimulation {
    orbist_trace::skip!("Formats production routes::execute outcome for desktop display");
    if let Some(outcome) = outcome {
        let matched = usable
            .iter()
            .find(|(id, _, _, _)| id == outcome.executes.account);
        let label = decide_label(connected, outcome.executes.account);
        let allowance = match matched.map(|m| m.3) {
            Some(Allowance::Unknown) | None => "Unknown".to_owned(),
            Some(Allowance::Stale(n)) => format!("Stale ({n}%)"),
            Some(Allowance::Fresh(n)) => format!("Known ({n}%)"),
        };
        let computer = matched.and_then(|m| m.2.clone()).unwrap_or(ctx.local_name);
        let rule = if ctx.chosen_model.is_some() {
            format!(
                "{} · {} · {}",
                ctx.task_kind, ctx.level_name, ctx.stage_name
            )
        } else {
            format!("{} · unassigned slot ({})", ctx.task_kind, ctx.level_name)
        };
        let model = (!outcome.executes.model.is_empty() && outcome.executes.model != "unassigned")
            .then(|| outcome.executes.model.to_owned());
        RouteSimulation {
            rule,
            level: ctx.level_name.to_owned(),
            stage: ctx.stage_name.to_owned(),
            model,
            account: Some(label),
            computer: Some(computer),
            mode: ctx.mode_name,
            tier: ctx.tier,
            tier_reason: ctx.tier_reason,
            allowance,
            rejected,
            assumption: ctx.assumption,
        }
    } else {
        RouteSimulation {
            rule: "No eligible route".to_owned(),
            level: ctx.level_name.to_owned(),
            stage: ctx.stage_name.to_owned(),
            model: ctx.chosen_model,
            account: None,
            computer: None,
            mode: ctx.mode_name,
            tier: ctx.tier,
            tier_reason: ctx.tier_reason,
            allowance: "Unavailable".to_owned(),
            rejected,
            assumption: ctx.assumption,
        }
    }
}

pub fn simulate_route(
    home: &mut Coordinator,
    task_kind: &str,
    level_name: &str,
    stage_name: &str,
) -> Result<RouteSimulation, ReplicaError> {
    use orbist_routing::routes::{self, Kind, Level, Mode, Rotation, Route, Rule, Stage, Table};
    orbist_trace::skip!("Pure side-effect-free simulation calling production routes::execute");
    let kind = match task_kind.to_ascii_lowercase().as_str() {
        "verify" | "review" => Kind::Review,
        _ => Kind::Implementation,
    };
    let level = match level_name.to_ascii_lowercase().as_str() {
        "low" => Level::Low,
        "medium" => Level::Medium,
        _ => Level::High,
    };
    let stage = match stage_name.to_ascii_lowercase().as_str() {
        "plan" => Stage::Plan,
        "verify" => Stage::Verify,
        _ => Stage::Build,
    };
    let local_name = home.identity().device_name.clone();
    let mode_name = execution::routing_mode(&Journal(home))?.unwrap_or_else(|| "Active".to_owned());
    let mode = match mode_name.as_str() {
        "Active" => Mode::Active,
        "Preview" => Mode::Preview,
        _ => Mode::Upstream,
    };
    let slots = super::slots(home)?;
    let chosen_model = slots
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(level_name) && !s.vanished)
        .or_else(|| slots.iter().find(|s| s.name == "mate" && !s.vanished))
        .map(|s| s.model.name.clone());
    let connected = accounts(home)?;
    let SimCandidates { usable, rejected } =
        simulation_candidates(home, &connected, chosen_model.as_deref())?;
    let pool: Vec<Route<'_>> = usable
        .iter()
        .map(|(id, model, _, _)| Route {
            model: model.as_str(),
            account: id.as_str(),
        })
        .collect();
    let upstream = pool.first().copied().unwrap_or(Route {
        model: "",
        account: "",
    });
    let table = Table {
        rules: vec![Rule {
            kind,
            level: Some(level),
            stage: Some(stage),
            pool,
        }],
        decision: Route {
            model: "",
            account: "",
        },
    };
    let request = routes::Job {
        kind,
        level,
        stage,
        author: None,
    };
    let outcome = (!usable.is_empty() && chosen_model.is_some())
        .then(|| routes::execute(&table, &mut Rotation::default(), &request, mode, upstream))
        .flatten();
    let (tier, tier_reason) = execution::tier_explanation(level_name, false, None);
    let ctx = SimContext {
        task_kind,
        level_name,
        stage_name,
        mode_name,
        local_name,
        chosen_model,
        tier,
        tier_reason,
        assumption: "Simulated locally using production routing rules; no work launched and zero tokens spent.".to_owned(),
    };
    Ok(format_simulation_outcome(
        ctx, &connected, &usable, rejected, outcome,
    ))
}
