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
    let decision = execution::displayed_route(&journal, task, job.as_ref())?;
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

struct RouteChoices {
    options: Vec<execution::RouteOption>,
    rejected: Vec<(String, String)>,
}

fn rejection(
    home: &mut Coordinator,
    account: &super::Account,
    task: Option<&str>,
) -> Result<Option<&'static str>, ReplicaError> {
    orbist_trace::skip!("Explain account restrictions using the same local capacity as launch");
    let id = account.sign_in.identity.as_str();
    if account.paused {
        return Ok(Some("Paused"));
    }
    if let Some(withdrawal) = execution::withdrawn(&Journal(home), id)? {
        return Ok(Some(withdrawal.reason()));
    }
    if matches!(account.allowance, Allowance::Fresh(0)) {
        return Ok(Some("Quota exhausted"));
    }
    if !route_in_scope(home, id, task)? {
        return Ok(Some("Account not allowed for this project"));
    }
    if account.machines.is_empty() {
        return Ok(Some("No eligible computer capacity"));
    }
    capacity_rejection(home, id)
}

fn route_in_scope(
    home: &mut Coordinator,
    id: &str,
    task: Option<&str>,
) -> Result<bool, ReplicaError> {
    use orbist_domain::projects::NavigationTarget;
    orbist_trace::skip!("Apply persisted project restrictions to all saved options");
    let target = match task {
        Some(task) => host::task_of(home, task)?.map(|t| t.target),
        None => crate::work::selected(home, "local")?,
    };
    let project = match target {
        Some(NavigationTarget::Project(id)) => id.0.to_string(),
        _ => "global".into(),
    };
    execution::allows_project(&Journal(home), id, Some(&project))
}

fn capacity_rejection(
    home: &mut Coordinator,
    id: &str,
) -> Result<Option<&'static str>, ReplicaError> {
    orbist_trace::skip!("Apply launch caps to saved options even without a connected account card");
    Ok(match host::account_capacity(home, id, None)? {
        host::Capacity::Busy => Some("No eligible computer capacity"),
        host::Capacity::Spent => Some("Account spending budget reached"),
        host::Capacity::Ready => None,
    })
}

fn route_choices(
    home: &mut Coordinator,
    connected: &[super::Account],
    task: Option<&str>,
    kind: &str,
    level: &str,
) -> Result<RouteChoices, ReplicaError> {
    orbist_trace::skip!("Resolve saved options or named slots in order without rotating accounts");
    let mut rejected = Vec::new();
    let mut usable = Vec::new();
    for account in connected {
        if let Some(reason) = rejection(home, account, task)? {
            rejected.push((account.label.clone(), reason.to_owned()));
        } else {
            usable.push(&account.sign_in);
        }
    }
    let mut options = execution::route_options(&Journal(home))?;
    if options.is_empty() {
        let slots = super::slots(home)?;
        for name in [kind, level, &format!("{level}-fallback"), "mate"] {
            let Some(slot) = slots.iter().find(|s| {
                s.name.eq_ignore_ascii_case(name) && !s.vanished && !s.model.name.trim().is_empty()
            }) else {
                continue;
            };
            for login in &usable {
                if slot.harness == login.harness {
                    options.push(execution::RouteOption {
                        account: login.identity.clone(),
                        model: slot.model.name.clone(),
                        local: true,
                    });
                }
            }
        }
        if let Some(first) = options.first().cloned() {
            options.push(execution::RouteOption {
                local: false,
                ..first
            });
        }
    } else {
        let now_ms = host::now().saturating_mul(1000);
        let mut kept = Vec::new();
        for option in options {
            let is_connected = connected
                .iter()
                .any(|account| account.sign_in.identity == option.account);
            if is_connected && !usable.iter().any(|login| login.identity == option.account) {
                continue;
            }
            if !is_connected && !route_in_scope(home, &option.account, task)? {
                rejected.push((
                    decide_label(connected, &option.account),
                    "Account not allowed for this project".into(),
                ));
                continue;
            }
            if !is_connected
                && matches!(
                    execution::standing(&Journal(home), &option.account, now_ms)?.allowance,
                    Allowance::Fresh(0)
                )
            {
                rejected.push((
                    decide_label(connected, &option.account),
                    "Quota exhausted".to_owned(),
                ));
                continue;
            }
            if !is_connected && let Some(reason) = capacity_rejection(home, &option.account)? {
                rejected.push((decide_label(connected, &option.account), reason.to_owned()));
                continue;
            }
            kept.push(option);
        }
        options = kept;
    }
    Ok(RouteChoices { options, rejected })
}

pub(super) fn prepare_auto_route(home: &mut Coordinator, task: &str) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Persist a default build job only for configured automatic routes");
    if execution::route_job(&Journal(home), task)?.is_none()
        && (!execution::route_options(&Journal(home))?.is_empty()
            || super::slots(home)?.iter().any(|slot| {
                !slot.vanished
                    && ["build", "medium", "medium-fallback"]
                        .iter()
                        .any(|name| slot.name.eq_ignore_ascii_case(name))
            }))
    {
        let mode = execution::routing_mode(&Journal(home))?.unwrap_or_else(|| "Active".into());
        execution::keep_route_job(
            &mut Journal(home),
            task,
            &execution::RouteJob {
                mode,
                level: "medium".into(),
                stage: "build".into(),
                budget: None,
                estimate: 0,
            },
        )?;
    }
    Ok(())
}

pub(super) fn dispatch_route(
    home: &mut Coordinator,
    task: &str,
) -> Result<Option<execution::Decision>, ReplicaError> {
    use orbist_routing::routes::Kind;
    orbist_trace::skip!("Use the same ordered model slots as a new task preview");
    let Some(job) = execution::route_job(&Journal(home), task)? else {
        return Ok(None);
    };
    let connected = accounts(home)?;
    let choices = route_choices(home, &connected, Some(task), "Build", &job.level)?;
    execution::choose_route(
        &Journal(home),
        task,
        host::now(),
        &job,
        Kind::Implementation,
        &choices.options,
    )
}

pub fn simulate_route(
    home: &mut Coordinator,
    task_kind: &str,
    level_name: &str,
    stage_name: &str,
) -> Result<RouteSimulation, ReplicaError> {
    orbist_trace::skip!("Settings previews a fresh task");
    simulate_task_route(home, None, task_kind, level_name, stage_name)
}

pub fn simulate_task_route(
    home: &mut Coordinator,
    task: Option<&str>,
    task_kind: &str,
    level_name: &str,
    stage_name: &str,
) -> Result<RouteSimulation, ReplicaError> {
    use orbist_routing::routes::Kind;
    orbist_trace::skip!(
        "Simulate a fresh task without creating jobs, rotating accounts or invoking providers"
    );
    let kind = match task_kind.to_ascii_lowercase().as_str() {
        "verify" | "review" => Kind::Review,
        _ => Kind::Implementation,
    };
    let mode = execution::routing_mode(&Journal(home))?.unwrap_or_else(|| "Active".to_owned());
    let job = execution::RouteJob {
        mode: mode.clone(),
        level: level_name.to_ascii_lowercase(),
        stage: stage_name.to_ascii_lowercase(),
        budget: None,
        estimate: 0,
    };
    let connected = accounts(home)?;
    let RouteChoices {
        options,
        mut rejected,
    } = route_choices(home, &connected, task, task_kind, level_name)?;
    let hold = match task {
        Some(task) => host::spending_hold(home, task)?,
        None => host::project_hold(home, None, true)?,
    };
    let decision = if let Some(reason) = hold {
        rejected.push((task.unwrap_or_default().into(), reason.into()));
        None
    } else {
        execution::choose_route(
            &Journal(home),
            task.unwrap_or_default(),
            host::now(),
            &job,
            kind,
            &options,
        )?
    };
    let mut simulation = RouteSimulation {
        rule: "No eligible route".to_owned(),
        level: level_name.to_owned(),
        stage: stage_name.to_owned(),
        model: None,
        account: None,
        computer: None,
        mode,
        tier: "Unavailable".to_owned(),
        tier_reason: "No eligible route".to_owned(),
        allowance: "Unavailable".to_owned(),
        rejected: Vec::new(),
        assumption: "Simulated locally using production routing rules; no work launched and zero tokens spent.".to_owned(),
    };
    if let Some(decision) = decision {
        simulation.rule = format!("{task_kind} · {level_name} · {stage_name}");
        simulation.model = Some(decision.model);
        simulation.account = Some(decide_label(&connected, &decision.account));
        simulation.computer = connected
            .iter()
            .find(|a| a.sign_in.identity == decision.account)
            .and_then(|a| a.machines.first().cloned())
            .or_else(|| Some(home.identity().device_name.clone()));
        simulation.tier = decision.tier.unwrap_or_default();
        simulation.tier_reason = decision.tier_reason.unwrap_or_default();
        simulation.allowance = decision.certainty;
        rejected.extend(
            decision
                .skipped
                .into_iter()
                .map(|reason| ("Skipped".to_owned(), reason)),
        );
    }
    simulation.rejected = rejected;
    Ok(simulation)
}
