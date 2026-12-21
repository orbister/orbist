use jiff::{Timestamp, ToSpan, civil::Weekday};
use orbist_domain::{
    projects::{NavigationTarget, ProjectId},
    tasks::TaskId,
};
use orbist_fleet::{Coordinator, ReplicaError};
use orbist_protocol::{Capture, Command, RequestId};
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
    pub note: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum RunnerError {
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
    commit(home, &[change])?;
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
    Ok(scheduled
        .into_iter()
        .chain(heard)
        .filter(|(occurrence, _)| {
            known
                .iter()
                .all(|run| run.occurrence != *occurrence || run.task.is_none())
        })
        .collect())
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinnedTargetState {
    Ready,
    ExplicitOnly,
    Paused,
    Offline,
    Unavailable,
    OutOfQuota,
    Removed,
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
    FollowProjectPin,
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

/// Pure placement decision for an automation rule.
/// Precedence: rule pin -> project pin -> Auto.
/// Target computer Pause policy always wins; `ExplicitOnly` accepts a rule pin;
/// a removed pinned computer never fires or falls back silently.
#[must_use]
pub fn decide_rule_placement(input: &RulePlacementInput<'_>) -> RulePlacementDecision {
    orbist_trace::skip!("Pure placement decision; caller records the outcome");
    let RulePlacement::Pinned {
        device,
        harness,
        account,
        model,
    } = input.rule_placement
    else {
        return if input.project_pinned {
            RulePlacementDecision::FollowProjectPin
        } else {
            RulePlacementDecision::RunAuto { note: None }
        };
    };
    match input.target_state {
        PinnedTargetState::Removed => RulePlacementDecision::Hold {
            reason: "Pinned computer removed: choose another or switch to Auto".to_owned(),
        },
        PinnedTargetState::Paused => RulePlacementDecision::Hold {
            reason: format!("Waiting for {device}: paused"),
        },
        PinnedTargetState::Ready => RulePlacementDecision::RunPinned {
            device: device.clone(),
            harness: harness.clone(),
            account: account.clone(),
            model: model.clone(),
            explicit_only_override: false,
        },
        PinnedTargetState::ExplicitOnly => RulePlacementDecision::RunPinned {
            device: device.clone(),
            harness: harness.clone(),
            account: account.clone(),
            model: model.clone(),
            explicit_only_override: true,
        },
        PinnedTargetState::Offline
        | PinnedTargetState::Unavailable
        | PinnedTargetState::OutOfQuota => {
            let reason = match input.target_state {
                PinnedTargetState::Offline => "offline",
                PinnedTargetState::OutOfQuota => "out of quota",
                _ => "unavailable",
            };
            if input.fallback_to_auto {
                RulePlacementDecision::RunAuto {
                    note: Some(format!("Fell back to Auto: {device} {reason}")),
                }
            } else {
                RulePlacementDecision::Hold {
                    reason: format!("Waiting for {device}: {reason}"),
                }
            }
        }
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
}

fn target_state_for_device(home: &Coordinator, device: &str, now: u64) -> PinnedTargetState {
    orbist_trace::skip!("Read-only target availability check for rule placement");
    let Some(worker) = super::fleet::workers(home, now).ok().and_then(|workers| {
        workers
            .into_iter()
            .find(|w| w.id.0 == device || w.name == device)
    }) else {
        return PinnedTargetState::Removed;
    };
    if worker.mode == orbist_protocol::fleet::Participation::Paused {
        return PinnedTargetState::Paused;
    }
    if let Some(reason) = &worker.reason {
        let lower = reason.to_ascii_lowercase();
        if lower.contains("offline") || lower.contains("disconnected") {
            return PinnedTargetState::Offline;
        }
        if lower.contains("quota") || lower.contains("allowance") {
            return PinnedTargetState::OutOfQuota;
        }
        return PinnedTargetState::Unavailable;
    }
    if worker.mode == orbist_protocol::fleet::Participation::ExplicitOnly {
        return PinnedTargetState::ExplicitOnly;
    }
    PinnedTargetState::Ready
}

#[must_use]
pub fn simulate_rule(home: &Coordinator, rule: &Rule, now: u64) -> RuleSimulation {
    orbist_trace::skip!("Read-only dry-run simulation of an automation rule; zero side effects");
    let is_scheduled = rule.when.starts_with("every ");
    let upcoming = if is_scheduled {
        next_runs(rule, now, 3)
    } else {
        Vec::new()
    };
    let valid_schedule = !is_scheduled || !upcoming.is_empty();
    let project_pinned = rule
        .project
        .and_then(|id| super::fleet::placement(home, ProjectId(id)).ok())
        .is_some_and(|p| matches!(p, orbist_protocol::fleet::Placement::Worker(_)));
    let target_state = match &rule.placement {
        RulePlacement::Auto => PinnedTargetState::Ready,
        RulePlacement::Pinned { device, .. } => target_state_for_device(home, device, now),
    };
    let decision = decide_rule_placement(&RulePlacementInput {
        rule_placement: &rule.placement,
        fallback_to_auto: rule.fallback_to_auto,
        project_pinned,
        target_state,
    });
    let mut warnings = Vec::new();
    if !valid_schedule {
        warnings.push("Schedule is invalid — no upcoming runs found.".to_owned());
    }
    let (placement_summary, held_reason) = match decision {
        RulePlacementDecision::FollowProjectPin => ("Follows project pin".to_owned(), None),
        RulePlacementDecision::RunAuto { note: Some(note) } => {
            warnings.push(note.clone());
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
    let required = rule.requirements();
    let pin_node = match &rule.placement {
        RulePlacement::Pinned { device, .. } => Some(device.as_str()),
        RulePlacement::Auto => None,
    };
    if !required.is_empty()
        && !supported_on(home, rule.project, &required, pin_node).unwrap_or(false)
    {
        warnings.push("Required actions are not supported on the target.".to_owned());
    }
    let requires_approval = rule.approved.as_deref() != Some(rule.declared().as_str());
    RuleSimulation {
        valid_schedule,
        next_runs: upcoming,
        declared: rule.declared(),
        placement_summary,
        held_reason,
        requires_approval,
        warnings,
    }
}

pub fn retry_rule_run(
    home: &mut Coordinator,
    rule_id: u64,
    occurrence: &str,
) -> Result<(), ReplicaError> {
    let key = run_key(rule_id, occurrence);
    commit(home, &[journal::delete(key)])?;
    orbist_trace::event!("rule.run_retried", "rule": rule_id, "occurrence": occurrence);
    Ok(())
}

#[allow(clippy::too_many_lines)]
pub fn run_rules(
    home: &mut Coordinator,
    now: u64,
    events: &[RuleEvent],
) -> Result<Vec<RuleRun>, RunnerError> {
    let held = work::all_paused(home)?;
    let mut ran = Vec::new();
    for rule in rules(home)? {
        if rule.approved.is_none() || (events.is_empty() && !rule.when.starts_with("every ")) {
            continue;
        }
        let paused: Option<bool> = journal::get(home, &format!("{PAUSES}{}", rule.id))?;
        let mut changes = Vec::new();
        let mut held_due = false;
        if !held && paused != Some(true) {
            let due = due(home, &rule, now, events)?;
            let project_pinned = rule
                .project
                .and_then(|id| super::fleet::placement(home, ProjectId(id)).ok())
                .is_some_and(|p| matches!(p, orbist_protocol::fleet::Placement::Worker(_)));
            for (occurrence, at) in due {
                let required = rule.requirements();
                let target_state = match &rule.placement {
                    RulePlacement::Auto => PinnedTargetState::Ready,
                    RulePlacement::Pinned { device, .. } => {
                        target_state_for_device(home, device, now)
                    }
                };
                let decision = decide_rule_placement(&RulePlacementInput {
                    rule_placement: &rule.placement,
                    fallback_to_auto: rule.fallback_to_auto,
                    project_pinned,
                    target_state,
                });
                let (effective_placement, pin_node, note) = match decision {
                    RulePlacementDecision::Hold { reason } => {
                        held_due = true;
                        let run = RuleRun {
                            rule: rule.id,
                            at,
                            task: None,
                            note: Some(reason.clone()),
                            occurrence,
                        };
                        changes.push(journal::put(run_key(rule.id, &run.occurrence), &run)?);
                        orbist_trace::event!(
                            "rule.held",
                            "rule": rule.id,
                            "occurrence": run.occurrence,
                        );
                        ran.push(run);
                        break;
                    }
                    RulePlacementDecision::RunPinned {
                        device,
                        harness,
                        account,
                        model,
                        ..
                    } => {
                        let pin = RulePlacement::Pinned {
                            device: device.clone(),
                            harness,
                            account,
                            model,
                        };
                        (
                            Some(pin),
                            Some(device.clone()),
                            Some(format!("Pinned to {device}")),
                        )
                    }
                    RulePlacementDecision::RunAuto { note } => (
                        None,
                        None,
                        note.or_else(|| Some("Scheduled by approved automation".into())),
                    ),
                    RulePlacementDecision::FollowProjectPin => {
                        (None, None, Some("Scheduled by approved automation".into()))
                    }
                };
                if !declaration_matches(home, &rule)
                    || !supported_on(home, rule.project, &required, pin_node.as_deref())?
                {
                    held_due = true;
                    break;
                }
                let run = RuleRun {
                    rule: rule.id,
                    at,
                    task: start(home, &rule, &occurrence)?,
                    note,
                    occurrence,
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
                    if let Some(pin) = &effective_placement {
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
                    "rule": rule.id,
                    "occurrence": run.occurrence,
                    "task": run.task.as_ref().map(|t| t.0.as_str()),
                );
                ran.push(run);
            }
        }
        if !held_due {
            changes.push(journal::put(format!("{CURSORS}{}", rule.id), &now)?);
        }
        commit(home, &changes)?;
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

pub(super) fn supported_on(
    home: &Coordinator,
    project: Option<u64>,
    required: &[&str],
    pinned_device: Option<&str>,
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Validate the complete action list against rule pin, project pin, or home");
    if required.is_empty() {
        return Ok(true);
    }
    if let Some(device) = pinned_device {
        let node = orbist_protocol::NodeKey(device.to_owned());
        let capabilities = home.capabilities(&node);
        return Ok(
            work::admit_rule(required, &capabilities.iter().map(String::as_str).collect()).is_ok(),
        );
    }
    supported(home, project, required)
}

pub(super) fn supported(
    home: &Coordinator,
    project: Option<u64>,
    required: &[&str],
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!(
        "Validate the complete action list against current placement before dispatch"
    );
    if required.is_empty() {
        return Ok(true);
    }
    if let Some(id) = project
        && let orbist_protocol::fleet::Placement::Worker(node) =
            super::fleet::placement(home, ProjectId(id))?
    {
        let capabilities = home.capabilities(&node);
        return Ok(
            work::admit_rule(required, &capabilities.iter().map(String::as_str).collect()).is_ok(),
        );
    }
    Ok(work::admit_rule(required, &["ask"].into_iter().collect()).is_ok())
}

#[cfg(test)]
mod calendar_preview_tests {
    use super::*;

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
        // Rule pin overrides project pin and accepts ExplicitOnly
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
        // Paused ALWAYS holds even with fallback on
        assert!(matches!(
            decide_rule_placement(&RulePlacementInput {
                rule_placement: &pinned,
                fallback_to_auto: true,
                project_pinned: false,
                target_state: PinnedTargetState::Paused,
            }),
            RulePlacementDecision::Hold { .. }
        ));
        // Removed ALWAYS holds with the exact message even with fallback on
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
        // Offline with fallback off holds; with fallback on runs Auto with note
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
        // Auto rule follows project pin when present
        assert_eq!(
            decide_rule_placement(&RulePlacementInput {
                rule_placement: &RulePlacement::Auto,
                fallback_to_auto: false,
                project_pinned: true,
                target_state: PinnedTargetState::Ready,
            }),
            RulePlacementDecision::FollowProjectPin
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
                        PinnedTargetState::Removed | PinnedTargetState::Paused => {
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
                            if fallback {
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
}
