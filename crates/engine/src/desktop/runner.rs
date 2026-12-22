use jiff::{Timestamp, ToSpan, civil::Weekday};
use orbist_domain::{
    projects::{NavigationTarget, ProjectId},
    tasks::TaskId,
};
use orbist_fleet::{Coordinator, ReplicaError};
use orbist_protocol::{Capture, Command, NodeKey, RequestId, fleet::Placement};
use serde::{Deserialize, Serialize};

use super::{Rule, RulePlacement, rules};
use crate::{journal, work};

const ACTOR: &str = "automation";
const CURSORS: &str = "desktop/rule-cursor/";
const PAUSES: &str = "desktop/rule-paused/";
const RUNS: &str = "desktop/rule-run/";
const DAYS: [(&str, Weekday); 7] = [
    ("Monday", Weekday::Monday),
    ("Tuesday", Weekday::Tuesday),
    ("Wednesday", Weekday::Wednesday),
    ("Thursday", Weekday::Thursday),
    ("Friday", Weekday::Friday),
    ("Saturday", Weekday::Saturday),
    ("Sunday", Weekday::Sunday),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleEvent {
    pub name: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleRun {
    pub rule: u64,
    pub at: u64,
    pub occurrence: String,
    pub task: Option<TaskId>,
    #[serde(default)]
    pub missed: bool,
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<RuleReason>,
}

#[derive(Debug, thiserror::Error)]
pub enum RunnerError {
    #[error("Automation paused")]
    Paused,
    #[error("Requires exact-text approval before running")]
    Approval,
    #[error(transparent)]
    Journal(#[from] ReplicaError),
    #[error(transparent)]
    Work(#[from] work::SubmitError),
}

fn commit(home: &mut Coordinator, changes: &[orbist_store::Change]) -> Result<(), ReplicaError> {
    home.commit_with(None, changes)
        .map_err(|_| ReplicaError::Unreplicated)
}

pub fn pause_runner_rule(
    home: &mut Coordinator,
    rule: u64,
    paused: bool,
) -> Result<(), ReplicaError> {
    let change = journal::put(format!("{PAUSES}{rule}"), &paused)?;
    let mut changes = vec![change];
    if paused {
        changes.extend(discard_pending(home, rule)?);
    }
    commit(home, &changes)?;
    orbist_trace::event!("rule.paused", "rule": rule, "paused": paused);
    Ok(())
}

pub(crate) fn run_key(rule: u64, occurrence: &str) -> String {
    orbist_trace::skip!("Journal key shared by schedule and inbox commits");
    format!("{RUNS}{rule:020}/{occurrence}")
}

pub fn rule_runs(home: &Coordinator, rule: u64) -> Result<Vec<RuleRun>, ReplicaError> {
    let mut runs: Vec<RuleRun> = journal::list(home, &format!("{RUNS}{rule:020}/"))?;
    runs.sort_by_key(|run| run.at);
    Ok(runs)
}

pub(crate) fn discard_pending(
    home: &Coordinator,
    rule: u64,
) -> Result<Vec<orbist_store::Change>, ReplicaError> {
    orbist_trace::skip!("Caller commits the history changes with the pause or edit");
    rule_runs(home, rule)?
        .into_iter()
        .filter(|run| run.task.is_none() && !run.missed)
        .map(|run| {
            journal::put(
                run_key(rule, &run.occurrence),
                &RuleRun {
                    missed: true,
                    ..run
                },
            )
        })
        .collect()
}

pub fn note_run(
    home: &mut Coordinator,
    rule: u64,
    at: u64,
    note: &str,
) -> Result<(), ReplicaError> {
    let Some(run) = rule_runs(home, rule)?.into_iter().find(|run| run.at == at) else {
        return Ok(());
    };
    let key = run_key(rule, &run.occurrence);
    let noted = RuleRun {
        note: Some(note.to_owned()),
        ..run
    };
    let change = journal::put(key, &noted)?;
    commit(home, &[change])
}

fn latest_due(rule: &Rule, after: u64, now: u64) -> Option<u64> {
    orbist_trace::skip!("Pure calendar lookup for preview and runner");
    let every = rule.when.strip_prefix("every ")?;
    let every = every.split(" at ").next()?;
    let weekday = DAYS.iter().find(|(name, _)| *name == every);
    if weekday.is_none() && every != "day" {
        return None;
    }
    let today = Timestamp::from_millisecond(i64::try_from(now).ok()?)
        .ok()?
        .in_tz(&rule.zone)
        .ok()?
        .date();
    let (hour, minute) = rule.when.split_once(" at ")?.1.split_once(':')?;
    let hour = hour.parse().ok()?;
    let minute = minute.parse().ok()?;
    let time = jiff::civil::Time::new(hour, minute, 0, 0).ok()?;
    (0..=7_i64).find_map(|back| {
        let date = today.checked_sub(back.days()).ok()?;
        if weekday.is_some_and(|(_, day)| date.weekday() != *day) {
            return None;
        }
        let at = date.to_datetime(time).in_tz(&rule.zone).ok()?;
        let at = u64::try_from(at.timestamp().as_millisecond()).ok()?;
        (at > after && at <= now).then_some(at)
    })
}

pub(crate) fn held_occurrence_is_missed(has_newer_due: bool, reason: &RuleReason) -> bool {
    orbist_trace::skip!("Pure eligibility decision for held occurrences");
    has_newer_due
        || matches!(
            reason,
            RuleReason::DeclarationChanged | RuleReason::ProjectMissing
        )
}

fn due(
    home: &Coordinator,
    rule: &Rule,
    now: u64,
    events: &[RuleEvent],
) -> Result<Vec<(String, u64)>, ReplicaError> {
    orbist_trace::skip!("Read-only calculation of due occurrences not yet dispatched");
    let cursor: Option<u64> = journal::get(home, &format!("{CURSORS}{}", rule.id))?;
    let known = rule_runs(home, rule.id)?;
    let scheduled = cursor
        .and_then(|after| latest_due(rule, after, now))
        .map(|at| (at.to_string(), at));
    let heard = events
        .iter()
        .filter(|event| event.name == rule.when)
        .map(|event| (format!("event-{}", event.id), now));
    let mut pending: std::collections::BTreeMap<_, _> =
        scheduled.into_iter().chain(heard).collect();
    for run in known {
        if run.task.is_none() && !run.missed {
            pending.insert(run.occurrence, run.at);
        } else {
            pending.remove(&run.occurrence);
        }
    }
    let mut due: Vec<_> = pending.into_iter().collect();
    due.sort_by_key(|(_, at)| *at);
    Ok(due)
}

fn start(
    home: &mut Coordinator,
    rule: &Rule,
    occurrence: &str,
) -> Result<Option<TaskId>, RunnerError> {
    let text = if rule.only_if.is_empty() {
        rule.what.clone()
    } else {
        format!("{} Only if {}", rule.what, rule.only_if)
    };
    let command = Command::Ask {
        request: RequestId(format!("rule/{}/{occurrence}", rule.id)),
        target: rule.project.map_or(NavigationTarget::Global, |project| {
            NavigationTarget::Project(ProjectId(project))
        }),
        capture: Capture::Typed(text),
    };
    Ok(work::submit(home, ACTOR, &command)?.map(|submitted| submitted.task))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinnedTargetState {
    Ready,
    ExplicitOnly,
    Paused,
    Workload,
    Offline,
    Unavailable,
    OutOfQuota,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RuleReason {
    Auto,
    FollowsProjectPin,
    Pinned {
        device: String,
        harness: String,
        explicit_only_override: bool,
    },
    PinnedRemoved,
    Waiting {
        device: String,
        cause: PinnedTargetState,
    },
    FellBackToAuto {
        device: String,
        cause: PinnedTargetState,
    },
    FellBackToProject {
        device: String,
        cause: PinnedTargetState,
    },
    ProjectMissing,
    DeclarationChanged,
    UnsupportedActions,
    CannotVerifyPlacement,
}

impl RuleReason {
    fn trace_codes(&self) -> (&'static str, &'static str) {
        orbist_trace::skip!("Stable non-sensitive placement and cause codes");
        match self {
            Self::Auto => ("auto", "ready"),
            Self::FollowsProjectPin => ("project", "ready"),
            Self::Pinned { .. } => ("pinned", "ready"),
            Self::PinnedRemoved => ("hold", "removed"),
            Self::ProjectMissing => ("hold", "project_missing"),
            Self::DeclarationChanged => ("hold", "declaration_changed"),
            Self::UnsupportedActions => ("hold", "unsupported_actions"),
            Self::CannotVerifyPlacement => ("hold", "unverified"),
            Self::Waiting { cause, .. }
            | Self::FellBackToProject { cause, .. }
            | Self::FellBackToAuto { cause, .. } => {
                let placement = match self {
                    Self::FellBackToAuto { .. } => "fallback_auto",
                    Self::FellBackToProject { .. } => "fallback_project",
                    _ => "hold",
                };
                (
                    placement,
                    match cause {
                        PinnedTargetState::Paused => "paused",
                        PinnedTargetState::Workload => "workload",
                        PinnedTargetState::Offline => "offline",
                        PinnedTargetState::Unavailable => "unavailable",
                        PinnedTargetState::OutOfQuota => "out_of_quota",
                        PinnedTargetState::Removed => "removed",
                        PinnedTargetState::Ready | PinnedTargetState::ExplicitOnly => "ready",
                    },
                )
            }
        }
    }

    #[must_use]
    pub fn parse_legacy(text: &str) -> Option<Self> {
        orbist_trace::skip!("Pure parser for legacy English rule notes from older peers");
        match text {
            "Auto (Orbist decides)" => return Some(Self::Auto),
            "Follows project pin" => return Some(Self::FollowsProjectPin),
            "Pinned computer removed: choose another or switch to Auto" => {
                return Some(Self::PinnedRemoved);
            }
            "Project missing. Choose another project." => return Some(Self::ProjectMissing),
            "Rule file changed. Restore the approved text." => {
                return Some(Self::DeclarationChanged);
            }
            "Edit unsupported actions in Requires" => return Some(Self::UnsupportedActions),
            "Could not verify placement" => return Some(Self::CannotVerifyPlacement),
            _ => {}
        }
        let parse_cause = |label: &str| match label {
            "paused" => Some(PinnedTargetState::Paused),
            "workload limit" => Some(PinnedTargetState::Workload),
            "offline" => Some(PinnedTargetState::Offline),
            "out of quota" => Some(PinnedTargetState::OutOfQuota),
            "agent or account unavailable" => Some(PinnedTargetState::Unavailable),
            "available" => Some(PinnedTargetState::Ready),
            _ => None,
        };
        if let Some(rest) = text.strip_prefix("Waiting for ")
            && let Some((device, cause)) = rest.rsplit_once(": ")
        {
            return Some(Self::Waiting {
                device: device.to_owned(),
                cause: parse_cause(cause)?,
            });
        }
        for (prefix, project) in [
            ("Fell back to project placement: ", true),
            ("Fell back to Auto: ", false),
        ] {
            if let Some(rest) = text.strip_prefix(prefix) {
                for label in [
                    "agent or account unavailable",
                    "workload limit",
                    "out of quota",
                    "paused",
                    "offline",
                    "available",
                ] {
                    if let Some(device) = rest
                        .strip_suffix(label)
                        .and_then(|s| s.strip_suffix(' '))
                        .filter(|s| !s.is_empty())
                        && let Some(cause) = parse_cause(label)
                    {
                        return Some(if project {
                            Self::FellBackToProject {
                                device: device.to_owned(),
                                cause,
                            }
                        } else {
                            Self::FellBackToAuto {
                                device: device.to_owned(),
                                cause,
                            }
                        });
                    }
                }
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleWarning {
    InvalidSchedule,
    UnsupportedActions,
    SimulationOffline,
    FellBackToAuto,
    FellBackToProject,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulePlacementInput<'a> {
    pub rule_placement: &'a RulePlacement,
    pub fallback_to_auto: bool,
    pub project_pinned: bool,
    pub target_state: PinnedTargetState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RulePlacementDecision {
    FollowProjectPin {
        note: Option<String>,
    },
    RunAuto {
        note: Option<String>,
    },
    RunPinned {
        device: String,
        harness: String,
        account: Option<String>,
        model: Option<String>,
        explicit_only_override: bool,
    },
    Hold {
        reason: String,
    },
}

impl RulePlacement {
    pub fn from_fields(
        device: Option<String>,
        harness: Option<String>,
        account: Option<String>,
        model: Option<&str>,
    ) -> Result<Self, String> {
        orbist_trace::skip!("Pure conversion from protocol placement fields to RulePlacement");
        if model.is_some() {
            return Err("Model pins are not supported".into());
        }
        if device.as_ref().is_some_and(|id| id.trim().is_empty())
            || (device.is_none() && (harness.is_some() || account.is_some()))
        {
            return Err("Choose a computer".into());
        }
        Ok(match device {
            Some(device) => Self::Pinned {
                device,
                harness: harness
                    .filter(|h| !h.trim().is_empty())
                    .ok_or("Choose an agent")?,
                account: account.filter(|a| !a.trim().is_empty()),
                model: None,
            },
            None => Self::Auto,
        })
    }
}

impl RulePlacementDecision {
    #[must_use]
    pub fn structured_reason(&self) -> RuleReason {
        orbist_trace::skip!("Maps placement decision to a structured translatable reason");
        match self {
            Self::FollowProjectPin { note: Some(note) } => {
                RuleReason::parse_legacy(note).unwrap_or(RuleReason::FollowsProjectPin)
            }
            Self::FollowProjectPin { note: None } => RuleReason::FollowsProjectPin,
            Self::RunAuto { note: Some(note) } => {
                RuleReason::parse_legacy(note).unwrap_or(RuleReason::Auto)
            }
            Self::RunAuto { note: None } => RuleReason::Auto,
            Self::RunPinned {
                device,
                harness,
                explicit_only_override,
                ..
            } => RuleReason::Pinned {
                device: device.clone(),
                harness: harness.clone(),
                explicit_only_override: *explicit_only_override,
            },
            Self::Hold { reason } => {
                RuleReason::parse_legacy(reason).unwrap_or(RuleReason::CannotVerifyPlacement)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    Project,
    Auto,
    Pinned,
    Hold,
}

fn route(pinned: bool, project: bool, fallback: bool, state: PinnedTargetState) -> Route {
    orbist_trace::skip!("Pure rule placement policy shared with the bounded proof");
    if !pinned {
        return if project { Route::Project } else { Route::Auto };
    }
    match state {
        PinnedTargetState::Ready | PinnedTargetState::ExplicitOnly => Route::Pinned,
        PinnedTargetState::Removed | PinnedTargetState::Paused | PinnedTargetState::Workload => {
            Route::Hold
        }
        _ if fallback => {
            if project {
                Route::Project
            } else {
                Route::Auto
            }
        }
        _ => Route::Hold,
    }
}

#[must_use]
pub fn decide_rule_placement(input: &RulePlacementInput<'_>) -> RulePlacementDecision {
    orbist_trace::skip!("Pure placement decision; caller records the outcome");
    let pinned = matches!(input.rule_placement, RulePlacement::Pinned { .. });
    let route = route(
        pinned,
        input.project_pinned,
        input.fallback_to_auto,
        input.target_state,
    );
    let RulePlacement::Pinned {
        device,
        harness,
        account,
        model,
    } = input.rule_placement
    else {
        return if route == Route::Project {
            RulePlacementDecision::FollowProjectPin { note: None }
        } else {
            RulePlacementDecision::RunAuto { note: None }
        };
    };
    let reason = match input.target_state {
        PinnedTargetState::Removed => {
            return RulePlacementDecision::Hold {
                reason: "Pinned computer removed: choose another or switch to Auto".into(),
            };
        }
        PinnedTargetState::Paused => "paused",
        PinnedTargetState::Workload => "workload limit",
        PinnedTargetState::Offline => "offline",
        PinnedTargetState::OutOfQuota => "out of quota",
        PinnedTargetState::Unavailable => "agent or account unavailable",
        PinnedTargetState::Ready | PinnedTargetState::ExplicitOnly => "available",
    };
    match route {
        Route::Pinned => RulePlacementDecision::RunPinned {
            device: device.clone(),
            harness: harness.clone(),
            account: account.clone(),
            model: model.clone(),
            explicit_only_override: input.target_state == PinnedTargetState::ExplicitOnly,
        },
        Route::Project => RulePlacementDecision::FollowProjectPin {
            note: Some(format!("Fell back to project placement: {device} {reason}")),
        },
        Route::Auto => RulePlacementDecision::RunAuto {
            note: Some(format!("Fell back to Auto: {device} {reason}")),
        },
        Route::Hold => RulePlacementDecision::Hold {
            reason: format!("Waiting for {device}: {reason}"),
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSimulation {
    pub valid_schedule: bool,
    pub next_runs: Vec<String>,
    pub declared: String,
    pub placement_summary: String,
    pub held_reason: Option<String>,
    pub requires_approval: bool,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<RuleReason>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warning_codes: Vec<RuleWarning>,
}

fn admission(
    home: &Coordinator,
    rule: &Rule,
    now: u64,
) -> Result<(RulePlacementDecision, bool), ReplicaError> {
    orbist_trace::skip!(
        "Shared dry-run and runner placement, including effective action capabilities"
    );
    let blocked = |reason: &str, supported| {
        Ok((
            RulePlacementDecision::Hold {
                reason: reason.into(),
            },
            supported,
        ))
    };
    if let Some(id) = rule.project {
        if !super::all_projects(home)?.iter().any(|p| p.id.0 == id) {
            return blocked("Project missing. Choose another project.", true);
        }
        if rule.approved.as_ref() == Some(&rule.declared()) && !declaration_matches(home, rule) {
            return blocked("Rule file changed. Restore the approved text.", true);
        }
    }
    let project = match rule.project {
        Some(id) => super::fleet::placement(home, ProjectId(id))?,
        None => Placement::Auto,
    };
    let target_state = match &rule.placement {
        RulePlacement::Auto => PinnedTargetState::Ready,
        RulePlacement::Pinned { device, .. } => super::fleet::rule_target(
            home,
            &NodeKey(device.clone()),
            rule.project.map(ProjectId),
            &rule.placement,
            true,
            now,
        )?,
    };
    let decision = decide_rule_placement(&RulePlacementInput {
        rule_placement: &rule.placement,
        fallback_to_auto: rule.fallback_to_auto,
        project_pinned: !matches!(project, Placement::Auto),
        target_state,
    });
    let node = match (&decision, project) {
        (RulePlacementDecision::RunPinned { device, .. }, _) => Some(NodeKey(device.clone())),
        (RulePlacementDecision::FollowProjectPin { .. }, Placement::Worker(node)) => {
            let target_state = super::fleet::rule_target(
                home,
                &node,
                rule.project.map(ProjectId),
                &RulePlacement::Auto,
                true,
                now,
            )?;
            let pin = RulePlacement::Pinned {
                device: node.0.clone(),
                harness: String::new(),
                account: None,
                model: None,
            };
            let target = decide_rule_placement(&RulePlacementInput {
                rule_placement: &pin,
                fallback_to_auto: false,
                project_pinned: false,
                target_state,
            });
            if matches!(target, RulePlacementDecision::Hold { .. }) {
                return Ok((target, true));
            }
            Some(node)
        }
        _ => None,
    };
    let supported = supported_on(home, &rule.requirements(), node.as_ref());
    if !supported && !matches!(decision, RulePlacementDecision::Hold { .. }) {
        return blocked("Edit unsupported actions in Requires", false);
    }
    Ok((decision, supported))
}

#[must_use]
pub fn simulate_rule(home: &Coordinator, rule: &Rule, now: u64) -> RuleSimulation {
    orbist_trace::skip!("Read-only dry-run simulation of an automation rule; zero side effects");
    let (decision, supported) = admission(home, rule, now).unwrap_or_else(|_| {
        (
            RulePlacementDecision::Hold {
                reason: "Could not verify placement".into(),
            },
            false,
        )
    });
    rule_simulation(rule, now, decision, supported)
}

#[must_use]
pub fn rule_simulation(
    rule: &Rule,
    now: u64,
    decision: RulePlacementDecision,
    supported: bool,
) -> RuleSimulation {
    orbist_trace::skip!("Shared projection of simulation results for live and sample rules");
    let is_scheduled = rule.when.starts_with("every ");
    let upcoming = if is_scheduled {
        next_runs(rule, now, 3)
    } else {
        Vec::new()
    };
    let valid_schedule = !is_scheduled || !upcoming.is_empty();
    let mut warnings = Vec::new();
    let mut warning_codes = Vec::new();
    if !valid_schedule {
        warnings.push("Schedule is invalid — no upcoming runs found.".to_owned());
        warning_codes.push(RuleWarning::InvalidSchedule);
    }
    let structured_reason = decision.structured_reason();
    let (placement_summary, held_reason) = match decision {
        RulePlacementDecision::FollowProjectPin { note: Some(note) } => {
            warnings.push(note.clone());
            warning_codes.push(RuleWarning::FellBackToProject);
            (note, None)
        }
        RulePlacementDecision::FollowProjectPin { note: None } => {
            ("Follows project pin".to_owned(), None)
        }
        RulePlacementDecision::RunAuto { note: Some(note) } => {
            warnings.push(note.clone());
            warning_codes.push(RuleWarning::FellBackToAuto);
            (note, None)
        }
        RulePlacementDecision::RunAuto { note: None } => ("Auto (Orbist decides)".to_owned(), None),
        RulePlacementDecision::RunPinned {
            device,
            harness,
            explicit_only_override,
            ..
        } => {
            let label = if explicit_only_override {
                format!("Pinned to {device} ({harness}, explicit-only allowed)")
            } else {
                format!("Pinned to {device} ({harness})")
            };
            (label, None)
        }
        RulePlacementDecision::Hold { reason } => (reason.clone(), Some(reason)),
    };
    if !supported {
        warnings.push("Required actions are not supported on the target.".to_owned());
        warning_codes.push(RuleWarning::UnsupportedActions);
    }
    let requires_approval = rule.approved.as_ref() != Some(&rule.declared());
    RuleSimulation {
        valid_schedule,
        next_runs: upcoming,
        declared: rule.declared(),
        placement_summary,
        held_reason,
        requires_approval,
        warnings,
        reason: Some(structured_reason),
        warning_codes,
    }
}

pub fn retry_rule_run(
    home: &mut Coordinator,
    rule_id: u64,
    occurrence: &str,
) -> Result<(), RunnerError> {
    orbist_trace::event!("rule.run_retried", "rule": rule_id);
    let Some(run) = journal::get::<RuleRun>(home, &run_key(rule_id, occurrence))? else {
        return Ok(());
    };
    if run.task.is_some() {
        return Ok(());
    }
    if work::all_paused(home)? || rule_paused(home, rule_id)? {
        return Err(RunnerError::Paused);
    }
    if !rules(home)?
        .iter()
        .any(|rule| rule.id == rule_id && declaration_matches(home, rule))
    {
        return Err(RunnerError::Approval);
    }
    if !run.missed
        && rule_runs(home, rule_id)?
            .into_iter()
            .rev()
            .find(|item| item.task.is_none() && !item.missed)
            .is_some_and(|item| item.occurrence == occurrence)
    {
        run_pending(home, super::host::now(), &[], Some(&run))?;
    }
    Ok(())
}

pub fn run_rules(
    home: &mut Coordinator,
    now: u64,
    events: &[RuleEvent],
) -> Result<Vec<RuleRun>, RunnerError> {
    orbist_trace::skip!("The runner records each held or dispatched occurrence");
    run_pending(home, now, events, None)
}

#[allow(clippy::too_many_lines)]
fn run_pending(
    home: &mut Coordinator,
    now: u64,
    events: &[RuleEvent],
    retry: Option<&RuleRun>,
) -> Result<Vec<RuleRun>, RunnerError> {
    let held = work::all_paused(home)?;
    let mut ran = Vec::new();
    for rule in rules(home)? {
        if rule.approved.is_none() || retry.is_some_and(|run| run.rule != rule.id) {
            continue;
        }
        let paused: Option<bool> = journal::get(home, &format!("{PAUSES}{}", rule.id))?;
        let mut changes = Vec::new();

        if !held && paused != Some(true) {
            let due = match retry {
                Some(run) => vec![(run.occurrence.clone(), run.at)],
                None => due(home, &rule, now, events)?,
            };
            if due.is_empty() && !rule.when.starts_with("every ") {
                continue;
            }
            let mut pending = due.into_iter().peekable();
            while let Some((occurrence, at)) = pending.next() {
                let key = run_key(rule.id, &occurrence);
                if pending.peek().is_some()
                    && let Some(mut previous) = journal::get::<RuleRun>(home, &key)?
                {
                    previous.missed = true;
                    changes.push(journal::put(key, &previous)?);
                    continue;
                }
                let required = rule.requirements();
                let (decision, supported) = admission(home, &rule, now)?;
                let structured_reason = decision.structured_reason();
                let (placement, reason_code) = structured_reason.trace_codes();
                let (effective_placement, note) = match decision {
                    RulePlacementDecision::Hold { reason } => {
                        let run = RuleRun {
                            rule: rule.id,
                            at,
                            task: None,
                            missed: held_occurrence_is_missed(
                                pending.peek().is_some(),
                                &structured_reason,
                            ),
                            note: Some(reason),
                            occurrence,
                            reason: Some(structured_reason),
                        };

                        if journal::get::<RuleRun>(home, &key)?.as_ref() != Some(&run) {
                            changes.push(journal::put(key, &run)?);
                            orbist_trace::event!("rule.held", "placement": placement, "reason_code": reason_code, "rule": rule.id, "occurrence": run.occurrence);
                            ran.push(run);
                        }
                        continue;
                    }
                    RulePlacementDecision::RunPinned { device, .. } => {
                        (Some(&rule.placement), Some(format!("Pinned to {device}")))
                    }
                    RulePlacementDecision::RunAuto { note: Some(note) }
                    | RulePlacementDecision::FollowProjectPin { note: Some(note) } => {
                        (Some(&RulePlacement::Auto), Some(note))
                    }
                    RulePlacementDecision::RunAuto { note: None }
                    | RulePlacementDecision::FollowProjectPin { note: None } => {
                        (None, Some("Scheduled by approved automation".into()))
                    }
                };
                if !supported || !declaration_matches(home, &rule) {
                    break;
                }
                let run = RuleRun {
                    rule: rule.id,
                    at,
                    missed: false,
                    task: start(home, &rule, &occurrence)?,
                    note,
                    occurrence,
                    reason: Some(structured_reason),
                };
                if let Some(task) = &run.task
                    && !super::runs(home)?.iter().any(|known| known.task == task.0)
                {
                    if !required.is_empty() {
                        changes.push(journal::put(
                            format!("desktop/rule-actions/{}", task.0),
                            &required,
                        )?);
                    }
                    if rule.fallback_to_auto
                        && matches!(effective_placement, Some(RulePlacement::Pinned { .. }))
                    {
                        changes.push(journal::put(
                            format!("desktop/rule-fallback/{}", task.0),
                            &(rule.id, &run.occurrence),
                        )?);
                    }
                    if let Some(pin) = effective_placement {
                        changes.push(journal::put(
                            format!("desktop/rule-placement/{}", task.0),
                            pin,
                        )?);
                    }
                    changes.extend(super::host::queue_changes(&task.0, None)?);
                }
                changes.push(journal::put(run_key(rule.id, &run.occurrence), &run)?);
                orbist_trace::event!(
                    "rule.triggered",
                    "placement": placement, "reason_code": reason_code,
                    "rule": rule.id,
                    "occurrence": run.occurrence,
                    "task": run.task.as_ref().map(|t| t.0.as_str()),
                );
                ran.push(run);
            }
        }
        if retry.is_none() && rule.when.starts_with("every ") {
            changes.push(journal::put(format!("{CURSORS}{}", rule.id), &now)?);
        }
        if !changes.is_empty() {
            commit(home, &changes)?;
        }
    }
    Ok(ran)
}

pub fn rule_paused(home: &Coordinator, id: u64) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only rule pause flag");
    Ok(journal::get(home, &format!("{PAUSES}{id}"))?.unwrap_or_default())
}

#[must_use]
pub fn next_runs(rule: &Rule, now: u64, count: usize) -> Vec<String> {
    orbist_trace::skip!("Read-only calendar preview using the same due calculation as the runner");
    let mut after = now;
    let mut runs = Vec::new();
    for _ in 0..count.min(10) {
        let next = (1..=9).find_map(|day| {
            let until = after.checked_add(day * 86_400_000)?;
            latest_due(rule, after, until)
        });
        let Some(at) = next else { break };
        let Some(formatted) = i64::try_from(at)
            .ok()
            .and_then(|at| Timestamp::from_millisecond(at).ok())
            .and_then(|at| at.in_tz(&rule.zone).ok())
            .map(|at| at.strftime("%Y-%m-%d %H:%M %Z").to_string())
        else {
            break;
        };
        runs.push(formatted);
        after = at;
    }
    runs
}

#[must_use]
pub fn resolve_default_time_zone(system_iana: Option<&str>) -> (String, bool) {
    orbist_trace::skip!("Pure fallback for unknown or unreadable system time zones");
    if let Some(name) = system_iana
        && !name.is_empty()
        && name != "Etc/Unknown"
        && jiff::tz::TimeZone::get(name).is_ok()
    {
        return (name.to_owned(), true);
    }
    ("UTC".to_owned(), false)
}

#[must_use]
pub fn system_time_zone() -> (String, bool) {
    orbist_trace::skip!("Read computer IANA time zone via jiff, falling back to UTC");
    if let Ok(tz) = std::env::var("TZ") {
        let trimmed = tz.trim();
        if !trimmed.is_empty() {
            let stripped = trimmed.strip_prefix(':').unwrap_or(trimmed);
            if !stripped.starts_with('/') {
                return resolve_default_time_zone(Some(stripped));
            }
        }
    }
    let system = jiff::tz::TimeZone::system();
    resolve_default_time_zone(system.iana_name())
}

#[must_use]
pub fn time_zone_offset_label(zone: &str, now_ms: u64) -> Option<String> {
    orbist_trace::skip!("Format current UTC offset for an IANA time zone");
    let tz = jiff::tz::TimeZone::get(zone).ok()?;
    let ts = Timestamp::from_millisecond(i64::try_from(now_ms).ok()?).ok()?;
    let secs = tz.to_offset(ts).seconds();
    let sign = if secs < 0 { '-' } else { '+' };
    let abs = secs.unsigned_abs();
    let hours = abs / 3600;
    let minutes = (abs % 3600) / 60;
    Some(format!("UTC{sign}{hours:02}:{minutes:02}"))
}

#[must_use]
pub fn time_zone_options(system_zone: &str, now_ms: u64, query: &str) -> Vec<(String, String)> {
    orbist_trace::skip!("List system zone, UTC, and all engine-accepted IANA zones");
    let needle = query.trim().to_ascii_lowercase();
    let needle_underscore = needle.replace(' ', "_");
    let mut ordered = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push = |name: &str| {
        if name != "Etc/Unknown"
            && jiff::tz::TimeZone::get(name).is_ok()
            && seen.insert(name.to_owned())
        {
            ordered.push(name.to_owned());
        }
    };
    if !system_zone.is_empty() {
        push(system_zone);
    }
    push("UTC");
    let mut rest: Vec<String> = jiff::tz::db()
        .available()
        .map(|name| name.as_str().to_owned())
        .collect();
    rest.sort_unstable();
    for name in &rest {
        push(name);
    }
    ordered
        .into_iter()
        .filter_map(|name| {
            let offset = time_zone_offset_label(&name, now_ms)?;
            let label = format!("{name} ({offset})");
            if !needle.is_empty() {
                let lower_name = name.to_ascii_lowercase();
                let lower_label = label.to_ascii_lowercase();
                if !lower_name.contains(&needle)
                    && !lower_name.contains(&needle_underscore)
                    && !lower_label.contains(&needle)
                {
                    return None;
                }
            }
            Some((name, label))
        })
        .collect()
}

#[must_use]
pub fn next_run(rule: &Rule, now: u64) -> Option<String> {
    orbist_trace::skip!("Read-only calendar preview");
    next_runs(rule, now, 1).into_iter().next()
}

#[must_use]
pub fn default_branch(folder: &std::path::Path) -> String {
    orbist_trace::skip!("Read-only Git default branch lookup");
    work::git(
        folder,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .ok()
    .and_then(|name| name.trim().strip_prefix("origin/").map(str::to_owned))
    .unwrap_or_else(|| "main".into())
}

impl Rule {
    #[must_use]
    pub fn declared(&self) -> String {
        orbist_trace::skip!("Render the exact text displayed for approval");
        if self.only_if.is_empty() {
            format!("When {}, {}", self.when, self.what)
        } else {
            format!(
                "When {}, {} Only if {}.",
                self.when, self.what, self.only_if
            )
        }
    }
}

#[must_use]
pub fn declaration_matches(home: &Coordinator, rule: &Rule) -> bool {
    orbist_trace::skip!("Approval text and repository contents are private");
    let text = rule.declared();
    if rule.what.trim().is_empty() || rule.approved.as_ref() != Some(&text) {
        return false;
    }
    let Some(id) = rule.project else { return true };
    let Some(project) = super::all_projects(home)
        .ok()
        .and_then(|items| items.into_iter().find(|p| p.id.0 == id))
    else {
        return false;
    };
    let folder = &project.folder;
    let branch = default_branch(folder);
    let file = format!(".orbist/rules/{}.txt", rule.id);
    let object = format!("refs/heads/{branch}:{file}");
    work::git_bytes(folder, &["cat-file", "blob", &object])
        .is_ok_and(|blob| blob == text.as_bytes())
        && std::fs::read(folder.join(file)).is_ok_and(|copy| copy == text.as_bytes())
}

impl Rule {
    fn requirements(&self) -> Vec<&str> {
        orbist_trace::skip!("Read required actions without exposing the rule body");
        self.what
            .lines()
            .filter_map(|line| line.strip_prefix("Requires:"))
            .flat_map(|list| list.split(','))
            .map(str::trim)
            .collect()
    }
}

pub(super) fn supported_on(home: &Coordinator, required: &[&str], node: Option<&NodeKey>) -> bool {
    orbist_trace::skip!("Validate actions against the effective destination");
    if required.is_empty() {
        return true;
    }
    if let Some(node) = node {
        let capabilities = home.capabilities(node);
        return work::admit_rule(required, &capabilities.iter().map(String::as_str).collect())
            .is_ok();
    }
    work::admit_rule(required, &["ask"].into_iter().collect()).is_ok()
}

#[allow(unexpected_cfgs)]
mod proof {
    #[cfg(kani)]
    #[kani::proof]
    #[kani::unwind(8)]
    fn wire_pins_require_a_harness_and_no_model() {
        orbist_trace::skip!("Bounded proof for wire placement validation");
        let pinned: bool = kani::any();
        let harness: bool = kani::any();
        let model: bool = kani::any();
        let placement = super::RulePlacement::from_fields(
            pinned.then(|| "d".into()),
            harness.then(|| "h".into()),
            None,
            model.then_some("m"),
        );
        assert_eq!(placement.is_ok(), !model && pinned == harness);
        if pinned {
            assert!(!matches!(placement, Ok(super::RulePlacement::Auto)));
        }
    }

    #[cfg(kani)]
    #[kani::proof]
    fn only_latest_approved_hold_can_wait() {
        use super::{PinnedTargetState as State, RuleReason};
        orbist_trace::skip!("Bounded proof of production held-occurrence miss decision");
        let has_newer_due: bool = kani::any();
        let reason = match kani::any::<u8>() {
            0 => RuleReason::Auto,
            1 => RuleReason::FollowsProjectPin,
            2 => RuleReason::Pinned {
                device: "w".into(),
                harness: "h".into(),
                explicit_only_override: false,
            },
            3 => RuleReason::PinnedRemoved,
            4 => RuleReason::Waiting {
                device: "w".into(),
                cause: State::Offline,
            },
            5 => RuleReason::FellBackToAuto {
                device: "w".into(),
                cause: State::Offline,
            },
            6 => RuleReason::FellBackToProject {
                device: "w".into(),
                cause: State::Offline,
            },
            7 => RuleReason::ProjectMissing,
            8 => RuleReason::DeclarationChanged,
            9 => RuleReason::UnsupportedActions,
            _ => RuleReason::CannotVerifyPlacement,
        };
        let approval_lost = matches!(
            reason,
            RuleReason::DeclarationChanged | RuleReason::ProjectMissing
        );
        let missed = super::held_occurrence_is_missed(has_newer_due, &reason);
        assert_eq!(missed, has_newer_due || approval_lost);
    }

    #[cfg(kani)]
    #[kani::proof]
    fn decide_rule_placement_satisfies_safety_invariants() {
        use super::{
            PinnedTargetState as State, RulePlacement, RulePlacementDecision as Decision,
            RulePlacementInput, RuleReason, decide_rule_placement,
        };
        orbist_trace::skip!("Bounded proof of independent placement safety invariants");
        let pinned: bool = kani::any();
        let project_pinned: bool = kani::any();
        let fallback_to_auto: bool = kani::any();
        let target_state = match kani::any::<u8>() {
            0 => State::Ready,
            1 => State::ExplicitOnly,
            2 => State::Removed,
            3 => State::Paused,
            4 => State::Workload,
            5 => State::Offline,
            6 => State::Unavailable,
            _ => State::OutOfQuota,
        };
        let rule_placement = if pinned {
            RulePlacement::Pinned {
                device: "w".into(),
                harness: "h".into(),
                account: None,
                model: None,
            }
        } else {
            RulePlacement::Auto
        };
        let decision = decide_rule_placement(&RulePlacementInput {
            rule_placement: &rule_placement,
            fallback_to_auto,
            project_pinned,
            target_state,
        });
        if pinned
            && matches!(
                target_state,
                State::Removed | State::Paused | State::Workload
            )
        {
            assert!(matches!(decision, Decision::Hold { .. }));
        }
        if pinned && !fallback_to_auto {
            assert!(!matches!(
                decision,
                Decision::RunAuto { .. } | Decision::FollowProjectPin { .. }
            ));
        }
        if project_pinned {
            assert!(!matches!(decision, Decision::RunAuto { .. }));
        }
        if pinned && target_state == State::Removed {
            assert!(matches!(decision, Decision::Hold { .. }));
            assert!(decision.structured_reason() == RuleReason::PinnedRemoved);
        }
        if let Decision::RunPinned {
            explicit_only_override,
            ..
        } = decision
        {
            assert!(explicit_only_override == (target_state == State::ExplicitOnly));
        }
    }
}

#[cfg(test)]
mod calendar_preview_tests {
    use super::*;

    #[test]
    fn trace_codes_distinguish_holds_from_fallback_without_device_names() {
        orbist_trace::skip!("Verify fixed diagnostic codes only");
        let cause = PinnedTargetState::Offline;
        let device = "private".to_owned();
        assert_eq!(
            RuleReason::Waiting {
                device: device.clone(),
                cause
            }
            .trace_codes(),
            ("hold", "offline")
        );
        assert_eq!(
            RuleReason::FellBackToProject { device, cause }.trace_codes(),
            ("fallback_project", "offline")
        );
        assert!(
            RulePlacement::from_fields(Some("d".into()), Some(" ".into()), None, None).is_err()
        );
    }

    #[test]
    fn next_runs_follow_local_time_across_daylight_saving() {
        orbist_trace::skip!("Exercise calendar previews with fixed fixture dates");
        let rule = Rule {
            id: 1,
            name: "Example".into(),
            project: None,
            when: "every day at 08:30".into(),
            what: "Check".into(),
            only_if: String::new(),
            minutes: 30,
            zone: "America/New_York".into(),
            approved: None,
            placement: RulePlacement::Auto,
            fallback_to_auto: false,
        };
        let runs = next_runs(&rule, 1_741_392_000_000, 3);
        assert_eq!(
            runs,
            [
                "2025-03-08 08:30 EST",
                "2025-03-09 08:30 EDT",
                "2025-03-10 08:30 EDT"
            ]
        );
        let invalid = Rule {
            when: "every day at 99:00".into(),
            ..rule
        };
        assert_eq!(
            next_runs(&invalid, 1_741_392_000_000, 3),
            Vec::<String>::new()
        );
    }

    #[test]
    fn saved_rule_without_placement_loads_as_auto_with_fallback_off() {
        let legacy = serde_json::json!({
            "id": 7,
            "name": "Legacy",
            "project": null,
            "when": "every day at 09:00",
            "what": "Check",
            "only_if": "",
            "minutes": 30,
            "zone": "UTC",
            "approved": null
        });
        let rule: Rule = serde_json::from_value(legacy).unwrap();
        assert_eq!(rule.placement, RulePlacement::Auto);
        assert!(!rule.fallback_to_auto);
    }

    #[test]
    fn rule_placement_decision_enforces_precedence_fallback_and_policy() {
        let pinned = RulePlacement::Pinned {
            device: "workstation".into(),
            harness: "codex".into(),
            account: Some("work".into()),
            model: None,
        };
        assert_eq!(
            decide_rule_placement(&RulePlacementInput {
                rule_placement: &pinned,
                fallback_to_auto: false,
                project_pinned: true,
                target_state: PinnedTargetState::ExplicitOnly,
            }),
            RulePlacementDecision::RunPinned {
                device: "workstation".into(),
                harness: "codex".into(),
                account: Some("work".into()),
                model: None,
                explicit_only_override: true,
            }
        );
        assert!(matches!(
            decide_rule_placement(&RulePlacementInput {
                rule_placement: &pinned,
                fallback_to_auto: true,
                project_pinned: false,
                target_state: PinnedTargetState::Paused,
            }),
            RulePlacementDecision::Hold { .. }
        ));
        assert_eq!(
            decide_rule_placement(&RulePlacementInput {
                rule_placement: &pinned,
                fallback_to_auto: true,
                project_pinned: false,
                target_state: PinnedTargetState::Removed,
            }),
            RulePlacementDecision::Hold {
                reason: "Pinned computer removed: choose another or switch to Auto".into(),
            }
        );
        assert!(matches!(
            decide_rule_placement(&RulePlacementInput {
                rule_placement: &pinned,
                fallback_to_auto: false,
                project_pinned: false,
                target_state: PinnedTargetState::Offline,
            }),
            RulePlacementDecision::Hold { reason } if reason.contains("Waiting for workstation")
        ));
        assert!(matches!(
            decide_rule_placement(&RulePlacementInput {
                rule_placement: &pinned,
                fallback_to_auto: true,
                project_pinned: false,
                target_state: PinnedTargetState::OutOfQuota,
            }),
            RulePlacementDecision::RunAuto { note: Some(n) } if n.contains("Fell back to Auto")
        ));
        assert_eq!(
            decide_rule_placement(&RulePlacementInput {
                rule_placement: &RulePlacement::Auto,
                fallback_to_auto: false,
                project_pinned: true,
                target_state: PinnedTargetState::Ready,
            }),
            RulePlacementDecision::FollowProjectPin { note: None }
        );
    }
    #[test]
    fn rule_placement_exhaustively_never_bypasses_removed_or_paused_targets() {
        let pinned = RulePlacement::Pinned {
            device: "w".into(),
            harness: "codex".into(),
            account: None,
            model: None,
        };
        let states = [
            PinnedTargetState::Ready,
            PinnedTargetState::ExplicitOnly,
            PinnedTargetState::Paused,
            PinnedTargetState::Workload,
            PinnedTargetState::Offline,
            PinnedTargetState::Unavailable,
            PinnedTargetState::OutOfQuota,
            PinnedTargetState::Removed,
        ];
        for fallback in [false, true] {
            for project_pinned in [false, true] {
                for target_state in states {
                    let decision = decide_rule_placement(&RulePlacementInput {
                        rule_placement: &pinned,
                        fallback_to_auto: fallback,
                        project_pinned,
                        target_state,
                    });
                    match target_state {
                        PinnedTargetState::Removed
                        | PinnedTargetState::Paused
                        | PinnedTargetState::Workload => {
                            assert!(matches!(decision, RulePlacementDecision::Hold { .. }));
                        }
                        PinnedTargetState::Ready => {
                            assert!(matches!(
                                decision,
                                RulePlacementDecision::RunPinned {
                                    explicit_only_override: false,
                                    ..
                                }
                            ));
                        }
                        PinnedTargetState::ExplicitOnly => {
                            assert!(matches!(
                                decision,
                                RulePlacementDecision::RunPinned {
                                    explicit_only_override: true,
                                    ..
                                }
                            ));
                        }
                        PinnedTargetState::Offline
                        | PinnedTargetState::Unavailable
                        | PinnedTargetState::OutOfQuota => {
                            if fallback && project_pinned {
                                assert!(matches!(
                                    decision,
                                    RulePlacementDecision::FollowProjectPin { note: Some(_) }
                                ));
                            } else if fallback {
                                assert!(matches!(
                                    decision,
                                    RulePlacementDecision::RunAuto { note: Some(_) }
                                ));
                            } else {
                                assert!(matches!(decision, RulePlacementDecision::Hold { .. }));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn held_occurrence_is_missed_covers_all_reasons() {
        orbist_trace::skip!("Exercise production held-occurrence decision for every reason");
        let reasons = [
            (RuleReason::Auto, false),
            (RuleReason::FollowsProjectPin, false),
            (
                RuleReason::Pinned {
                    device: "w".into(),
                    harness: "h".into(),
                    explicit_only_override: false,
                },
                false,
            ),
            (RuleReason::PinnedRemoved, false),
            (
                RuleReason::Waiting {
                    device: "w".into(),
                    cause: PinnedTargetState::Offline,
                },
                false,
            ),
            (
                RuleReason::FellBackToAuto {
                    device: "w".into(),
                    cause: PinnedTargetState::Offline,
                },
                false,
            ),
            (
                RuleReason::FellBackToProject {
                    device: "w".into(),
                    cause: PinnedTargetState::Offline,
                },
                false,
            ),
            (RuleReason::ProjectMissing, true),
            (RuleReason::DeclarationChanged, true),
            (RuleReason::UnsupportedActions, false),
            (RuleReason::CannotVerifyPlacement, false),
        ];
        for (reason, expected_when_latest) in reasons {
            assert_eq!(
                held_occurrence_is_missed(false, &reason),
                expected_when_latest,
                "{reason:?}"
            );
            assert!(held_occurrence_is_missed(true, &reason), "{reason:?}");
        }
    }

    #[test]
    fn time_zones_resolve_system_fallback_search_and_dst_outside_old_three() {
        orbist_trace::skip!("Exercise IANA time zone resolution, search, offsets and DST");
        let now_ms = 1_759_492_800_000;
        assert_eq!(
            resolve_default_time_zone(Some("Asia/Tokyo")),
            ("Asia/Tokyo".to_owned(), true)
        );
        assert_eq!(
            resolve_default_time_zone(Some("Mars/Olympus")),
            ("UTC".to_owned(), false)
        );
        assert_eq!(
            resolve_default_time_zone(Some("Etc/Unknown")),
            ("UTC".to_owned(), false)
        );
        assert_eq!(resolve_default_time_zone(None), ("UTC".to_owned(), false));

        let all = time_zone_options("Asia/Tokyo", now_ms, "");
        assert_eq!(
            all[0],
            ("Asia/Tokyo".to_owned(), "Asia/Tokyo (UTC+09:00)".to_owned())
        );
        assert_eq!(all[1], ("UTC".to_owned(), "UTC (UTC+00:00)".to_owned()));
        assert!(all.len() > 100);
        let unique: std::collections::HashSet<&str> =
            all.iter().map(|(zone, _)| zone.as_str()).collect();
        assert_eq!(
            unique.len(),
            all.len(),
            "time zone list must have no duplicates"
        );
        assert!(unique.contains("Australia/Sydney"));
        assert!(unique.contains("America/New_York"));
        assert!(unique.contains("Europe/Berlin"));

        let sydney = time_zone_options("Asia/Tokyo", now_ms, "sydney");
        assert!(
            sydney
                .iter()
                .any(|(zone, label)| { zone == "Australia/Sydney" && label.contains("UTC+10:00") })
        );
        let new_york = time_zone_options("Asia/Tokyo", now_ms, "new york");
        assert!(new_york.iter().any(|(zone, _)| zone == "America/New_York"));
        assert!(!new_york.iter().any(|(zone, _)| zone == "Asia/Tokyo"));

        let dst_rule = Rule {
            id: 1,
            name: "Sydney".into(),
            project: None,
            when: "every day at 08:30".into(),
            what: "Check".into(),
            only_if: String::new(),
            minutes: 30,
            zone: "Australia/Sydney".into(),
            approved: None,
            placement: RulePlacement::Auto,
            fallback_to_auto: false,
        };
        assert_eq!(
            next_runs(&dst_rule, now_ms, 3),
            [
                "2025-10-04 08:30 AEST",
                "2025-10-05 08:30 AEDT",
                "2025-10-06 08:30 AEDT",
            ]
        );
    }
}
