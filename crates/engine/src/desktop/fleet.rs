pub mod config;
mod moves;
pub mod pairing;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use orbist_domain::{
    projects::{NavigationTarget, ProjectId},
    tasks::{AttemptId, AttemptRef, TaskId},
};
use orbist_fleet::{
    ControlState, Coordinator, Execution, Liveness, MoveStatus, ReplicaError, StartupPhase,
};
use orbist_protocol::{
    AttemptState, DeviceControl, NodeKey, Refusal, Timestamp,
    control::{DeviceSettings, SettingKey, SettingValue},
    fleet::{self, Participation, Placement},
    workload::{Order, Profile},
};
use orbist_remote::control::Status;
use orbist_routing::{
    Admission, Connection, Priority, Resources, Slots, Task, WorkKind, Worker, rank,
};
use orbist_store::Change;
use serde::{Deserialize, Serialize};

use super::{
    Journal, PinnedTargetState, RulePlacement, Run, RunState, Turn, host, projects, records,
};
use crate::{
    execution, journal,
    personal_cloud::{
        self, EmergencyRevocationReceipt, FleetProfile, RetirementError, RetirementOptions,
        RetirementPreview, RetirementRecord, RetirementState,
    },
    work,
};

const MAX_AGE_MS: u64 = 15_000;
const ORIGIN: &str = "desktop/origin/";
const WAKE: &str = "desktop/wake/";
const RETIRE_PREVIEW: &str = "desktop/retirement_preview/";
const VAGUE_NO_WORKER: &str =
    "No eligible worker. Check connectivity, project access, provider and capacity in Devices.";
const LEASE_HELD_ELSEWHERE: &str = "The account lease is held by another computer. Move the account to this computer in Devices or choose its holder.";
const CONSTRAINT_RULES: [(&str, &[&str]); 6] = [
    (
        "Locality",
        &[
            "project folder",
            "git repository",
            "original computer",
            "without git",
            "not approved",
            "approve this git repository",
            "approve a git project",
        ],
    ),
    (
        "Capability",
        &[
            "no sign-in",
            "sign in",
            "not installed on this computer",
            "pinned account is not available",
            "cannot run the required tool",
        ],
    ),
    (
        "Capacity",
        &[
            "capacity exhausted",
            "all worker slots are reserved",
            "all crew slots are busy",
            "waiting for the provider's active account",
            "higher priority",
            "busy",
        ],
    ),
    (
        "Quota",
        &[
            "account exhausted",
            "quota exhausted",
            "quota shortfall",
            "rate limit",
            "usage limit",
            "exhausted",
            "allowance",
            "cut off",
        ],
    ),
    (
        "Policy",
        &[
            "account not allowed",
            "over budget",
            "exceed the runtime limit",
            "project access has been revoked",
            "trust revoked",
            "observation only",
            "explicit-only",
            "explicit selection required",
            "account lease is held by another computer",
            "login held elsewhere",
            "account out of scope",
            "caller revoked",
            "consent",
        ],
    ),
    (
        "Availability",
        &[
            "offline",
            "paused",
            "stale readings",
            "has not reported its settings",
            "machine unavailable",
            "model unavailable",
        ],
    ),
];

#[must_use]
pub fn constraint(reason: &str) -> Option<&'static str> {
    orbist_trace::skip!("Pure classification of a run wait reason into a constraint label");
    let lower = reason.trim().to_ascii_lowercase();
    if lower.is_empty()
        || lower.contains("check connectivity, project access, provider and capacity")
    {
        return None;
    }
    CONSTRAINT_RULES
        .iter()
        .find(|(_, patterns)| patterns.iter().any(|pattern| lower.contains(pattern)))
        .map(|(label, _)| *label)
}

fn mode_key(node: &NodeKey) -> String {
    orbist_trace::skip!("Pure journal key formatter for a participation record");
    format!("desktop/participation/{}", node.0)
}

fn placement_key(project: ProjectId) -> String {
    orbist_trace::skip!("Pure journal key formatter for a placement record");
    format!("desktop/placement/{}", project.0)
}

fn retire_preview_key(node: &str) -> String {
    orbist_trace::skip!("Pure journal key formatter for a retirement preview");
    format!("{RETIRE_PREVIEW}{node}")
}

pub fn placement(home: &Coordinator, project: ProjectId) -> Result<Placement, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of the stored placement; set_placement records changes");
    Ok(journal::get(home, &placement_key(project))?.unwrap_or_default())
}

pub fn participation(home: &Coordinator, node: &NodeKey) -> Result<Participation, ReplicaError> {
    orbist_trace::skip!(
        "Read-only lookup of the stored participation mode; set_participation records changes"
    );
    Ok(journal::get(home, &mode_key(node))?.unwrap_or_default())
}

fn commit(home: &mut Coordinator, change: Change) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Thin commit wrapper; each caller records the transition it commits");
    home.commit_with(None, &[change])
        .map_err(|_| ReplicaError::Unreplicated)
}

pub fn set_participation(
    home: &mut Coordinator,
    node: &NodeKey,
    mode: Participation,
) -> Result<(), ReplicaError> {
    orbist_trace::event!("fleet.participation_set", "node": node.0.clone());
    if home
        .status(node, home.now())
        .is_none_or(|s| !s.role.runs_work() || s.liveness == Liveness::Revoked)
    {
        return Err(ReplicaError::NotLeader);
    }
    commit(home, journal::put(mode_key(node), &mode)?)
}

fn project_folder(home: &Coordinator, id: ProjectId) -> Result<Option<PathBuf>, ReplicaError> {
    orbist_trace::skip!("Read-only project folder lookup");
    Ok(super::all_projects(home)?
        .into_iter()
        .find(|p| p.id == id)
        .map(|p| p.folder))
}

pub fn set_placement(
    home: &mut Coordinator,
    project: ProjectId,
    choice: &Placement,
    now: u64,
) -> Result<(), String> {
    orbist_trace::event!("fleet.placement_set", "project": project.0.to_string());
    let folder = project_folder(home, project)
        .map_err(text)?
        .ok_or("Unknown project")?;
    if let Placement::Worker(node) = choice {
        if work::local_folder(home, project).map_err(text)? {
            return Err("A folder without Git stays on its original computer.".into());
        }
        let repository = work::repository_identity(&folder).map_err(text)?;
        let worker = workers(home, now)
            .map_err(text)?
            .into_iter()
            .find(|w| w.id == *node)
            .ok_or("The worker has not reported its settings yet.")?;
        if let Some(reason) = worker.reason {
            return Err(reason);
        }
        if !home.worker_profiles().any(|(peer, profiles, _, _)| {
            peer == node
                && profiles
                    .iter()
                    .any(|p| p.project == project.0 && p.repository == repository)
        }) {
            return Err("Approve this Git repository on the destination first.".into());
        }
    }
    commit(
        home,
        journal::put(placement_key(project), choice).map_err(text)?,
    )
    .map_err(text)
}

fn text<E: std::fmt::Display>(error: E) -> String {
    orbist_trace::skip!("Pure error to message conversion; the message is not traced");
    let message = error.to_string();
    drop(error);
    message
}

pub(super) fn routing_mode(mode: Participation, settings: &DeviceSettings) -> Participation {
    orbist_trace::skip!("Installed routing can only restrict participation");
    if mode == Participation::Automatic
        && settings.installed.get(&SettingKey::Routing) == Some(&SettingValue::ExplicitOnly)
    {
        Participation::ExplicitOnly
    } else {
        mode
    }
}

pub(super) fn workers(home: &Coordinator, now: u64) -> Result<Vec<fleet::Worker>, ReplicaError> {
    orbist_trace::skip!("Read-only assembly of worker view rows from the coordinator");
    let mut workers = Vec::new();
    for (node, profiles, observed, capacity) in home.worker_profiles() {
        let Some(status) = home.status(node, Timestamp(now)) else {
            continue;
        };
        let settings = home.device_settings(node)?;
        let mode = routing_mode(participation(home, node)?, &settings);
        let held = home.pending_executions(node);
        let limit = super::machine::device_capacity(home, node)?
            .agent_slots(0)
            .capacity;
        let free_slots = capacity
            .min(limit.saturating_sub(u32::try_from(status.running.len()).unwrap_or(u32::MAX)))
            .saturating_sub(u32::try_from(held).unwrap_or(u32::MAX))
            .min(status.free_slots);
        let reason = match status.liveness {
            Liveness::Revoked => Some("Trust revoked. Pair this computer again."),
            Liveness::Offline => Some("Offline. Reconnect the worker."),
            Liveness::Online if !status.role.runs_work() => Some("Observation only."),
            Liveness::Online
                if mode == Participation::Paused
                    || execution::check_destination(home, node).is_err() =>
            {
                Some("Paused. Resume new work in Devices.")
            }
            Liveness::Online if now.checked_sub(observed).is_none_or(|age| age > MAX_AGE_MS) => {
                Some("Stale readings. Refresh the worker.")
            }
            Liveness::Online if profiles.is_empty() => {
                Some("Approve a Git project and provider on the worker.")
            }
            Liveness::Online if settings.pending() => Some("Pending device settings"),
            Liveness::Online if free_slots == 0 => Some("All worker slots are reserved."),
            Liveness::Online => None,
        };
        workers.push(fleet::Worker {
            id: node.clone(),
            name: home.member_name(node).unwrap_or(&node.0).to_owned(),
            mode,
            projects: profiles
                .iter()
                .map(|p| p.project)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            rule_agents: profiles
                .iter()
                .map(|p| (p.project, p.driver.clone(), p.account.clone()))
                .collect(),
            last_contact_ms: status.last_seen.0,
            observed_ms: observed,
            free_slots,
            reason: reason.map(str::to_owned),
        });
    }
    Ok(workers)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Origin {
    parent: String,
    grants: Vec<String>,
}

pub fn delegate(
    home: &mut Coordinator,
    parent: &str,
    task: &str,
    criterion: &str,
) -> Result<(), ReplicaError> {
    if criterion.trim().is_empty() {
        return Err(ReplicaError::MissingCriteria);
    }
    orbist_trace::event!("task.delegated", "parent": parent, "task": task);
    let Some(source) = super::task_of(home, parent)? else {
        return Err(ReplicaError::NotLeader);
    };
    if children(home, task)?.contains(parent)
        || origin(home, task)?.is_some_and(|o| o.parent != parent)
    {
        return Err(ReplicaError::Contested);
    }
    let approved = effective_grants(home, &source)?;
    let origin = Origin {
        parent: parent.to_owned(),
        grants: approved,
    };
    let mut changes = vec![
        work::definition(home, &TaskId(task.to_owned()), criterion, true)?,
        journal::put(format!("{ORIGIN}{task}"), &origin)?,
    ];
    if let Some(caller) = journal::get::<serde_json::Value>(home, &Coordinator::caller_key(parent))?
    {
        changes.push(journal::put(Coordinator::caller_key(task), &caller)?);
    }
    home.commit_with(None, &changes)
        .map_err(|_| ReplicaError::Unreplicated)
}

fn directs(own: bool, child: bool, mate: bool) -> bool {
    orbist_trace::skip!("Pure task scope decision for steering and assignment");
    own || child || mate
}

fn covers(given: Option<NavigationTarget>, target: NavigationTarget) -> bool {
    orbist_trace::skip!("Pure match of the owner-given target against a task target");
    given.is_some_and(|given| given == NavigationTarget::Global || given == target)
}

pub fn may_direct(home: &Coordinator, agent: &str, task: &str) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Resolve roles from durable task origins before tool dispatch");
    let Some(target) = super::task_of(home, task)? else {
        return Ok(false);
    };
    let child = may_relaunch(home, agent, task)?;
    Ok(directs(
        agent == task,
        child,
        mate_over(home, agent, &target)?,
    ))
}

pub fn mate_over(
    home: &Coordinator,
    agent: &str,
    target: &work::Task,
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only check that the owner gave the caller the task's target");
    Ok(match super::task_of(home, agent)? {
        Some(source) if source.workspace == target.workspace && !delegated(home, agent)? => {
            covers(work::owner_given(home, &source.id)?, target.target)
        }
        _ => false,
    })
}

pub fn may_relaunch(home: &Coordinator, agent: &str, task: &str) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of the delegating parent");
    Ok(origin(home, task)?.is_some_and(|link| link.parent == agent))
}

pub fn awaits_owner_message(home: &Coordinator, agent: &str) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of a task the owner has not yet confirmed");
    let Some(task) = super::task_of(home, agent)? else {
        return Ok(false);
    };
    Ok(!delegated(home, agent)? && work::owner_given(home, &task.id)?.is_none())
}

pub fn record_owner_message(home: &mut Coordinator, task: &str) -> Result<(), ReplicaError> {
    if !awaits_owner_message(home, task)? {
        return Ok(());
    }
    let Some(held) = super::task_of(home, task)? else {
        return Ok(());
    };
    orbist_trace::event!("task.owner_confirmed", "task": task);
    home.commit_with(
        None,
        &[journal::put(work::owner_given_key(&held.id), &held.target)?],
    )
    .map_err(|_| ReplicaError::Unreplicated)
}

pub fn delegated(home: &Coordinator, task: &str) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only role lookup from durable task delegation");
    Ok(origin(home, task)?.is_some())
}

fn origin(home: &Coordinator, task: &str) -> Result<Option<Origin>, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of the stored delegation origin");
    journal::get(home, &format!("{ORIGIN}{task}"))
}

fn effective_grants(home: &Coordinator, task: &work::Task) -> Result<Vec<String>, ReplicaError> {
    orbist_trace::skip!("Pure grant intersection; delegate and task_order record the outcome");
    let mut grants = work::grants(home, &task.target.conversation().0)?;
    let mut seen = BTreeSet::from([task.id.0.clone()]);
    let mut link = origin(home, &task.id.0)?;
    while let Some(inherited) = link {
        grants.retain(|g| inherited.grants.contains(g));
        if !seen.insert(inherited.parent.clone()) {
            break;
        }
        if let Some(parent) = super::task_of(home, &inherited.parent)? {
            let current = work::grants(home, &parent.target.conversation().0)?;
            grants.retain(|g| current.contains(g));
        }
        link = origin(home, &inherited.parent)?;
    }
    Ok(grants)
}

fn lease_holders(home: &mut Coordinator) -> Result<BTreeMap<String, String>, ReplicaError> {
    orbist_trace::skip!("Read-only lease lookup; place records the placement or hold");
    let accounts: BTreeSet<String> = home
        .worker_profiles()
        .flat_map(|(_, profiles, _, _)| profiles.iter().map(|p| p.account.clone()))
        .collect();
    let journal = Journal(home);
    let mut holders = BTreeMap::new();
    for account in accounts {
        if let Some(held) = execution::lease(&journal, &account)? {
            holders.insert(account, held.holder);
        }
    }
    Ok(holders)
}

fn task_order(
    home: &mut Coordinator,
    policy: &execution::limits::Limits,
    task: &work::Task,
    node: &NodeKey,
    profile: &Profile,
    attempt: AttemptRef,
) -> Result<Order, ReplicaError> {
    orbist_trace::skip!("Pure order assembly from stored grants; place records the placement");
    let mut applied = profile.clone();
    let allowed = effective_grants(home, task)?;
    applied.grants.retain(|g| allowed.contains(g));
    let origin =
        origin(home, &task.id.0)?.map_or_else(|| task.target.conversation().0, |o| o.parent);
    let remaining_micros =
        execution::limits::budget(&Journal(home), &task.id.0)?.map(|budget| budget.remaining());
    Ok(Order {
        limits: (remaining_micros.is_some() || *policy != execution::limits::Limits::default())
            .then_some(orbist_protocol::workload::RunLimits {
                remaining_micros,
                silence: policy.silence,
                no_progress: policy.no_progress,
                wall_clock: policy.wall_clock,
                context: policy.context,
            }),
        attempt,
        worker: node.clone(),
        origin,
        profile: applied,
        prompt: host::with_definition(
            home,
            task,
            &work::preference_prompt(home, ProjectId(profile.project), &task.input)?,
            false,
        )?,
        instructions: work::instructions(home, task.target)?,
        handoff: None,
    })
}

#[must_use]
pub fn next_attempt(home: &Coordinator, task: &TaskId) -> Option<AttemptRef> {
    orbist_trace::skip!("Read-only computation of the next attempt id");
    let previous = home
        .assignments()
        .filter(|(a, _)| a.task_id == *task)
        .map(|(a, _)| a.attempt_id.0.parse::<u64>().unwrap_or(u64::MAX))
        .max()
        .unwrap_or_default();
    Some(AttemptRef {
        task_id: task.clone(),
        attempt_id: AttemptId(previous.checked_add(1)?.to_string()),
    })
}

pub(super) fn hold(home: &mut Coordinator, run: &Run, message: &str) -> Result<bool, ReplicaError> {
    orbist_trace::event!("run.held", "task": run.task);
    if run.detail != message {
        host::save(
            home,
            &Run {
                detail: message.to_owned(),
                ..run.clone()
            },
        )?;
    }
    Ok(true)
}

pub(super) fn parent_hold(
    home: &mut Coordinator,
    task: &str,
) -> Result<Option<String>, ReplicaError> {
    orbist_trace::skip!("Read-only admission check before either local or fleet placement");
    let Some(origin) = origin(home, task)? else {
        return Ok(None);
    };
    let parent = origin.parent;
    let pending: Vec<String> = journal::get(home, &pending_prompt(&parent))?.unwrap_or_default();
    if journal::keys(home, &wake_prefix(&parent))?.len() + pending.len() >= 5 {
        return Ok(Some(format!(
            "Parent unavailable · {parent} · 5 unconsumed reports"
        )));
    }
    if let Some(run) = host::run_of(home, &parent)? {
        let blocked = matches!(run.state, RunState::WaitingOnUser | RunState::Failed)
            || run.detail.starts_with("Allowance ")
            || run.detail.starts_with("Parent unavailable");
        let unavailable = !run.account.is_empty()
            && (execution::resolve_mode(&super::Journal(home), &run.account).is_err()
                || !execution::available(
                    &super::Journal(home),
                    &run.account,
                    &run.provider,
                    host::now(),
                )?);
        if blocked || unavailable {
            return Ok(Some(format!("Parent unavailable · {parent}")));
        }
    }
    Ok(None)
}

pub type RuleAgent = (String, String, String, String);

pub fn rule_agents(home: &Coordinator, project: u64) -> Result<Vec<RuleAgent>, ReplicaError> {
    orbist_trace::skip!("Read-only list of paired profiles for the rule editor");
    let id = ProjectId(project);
    let Some(folder) = project_folder(home, id)? else {
        return Ok(Vec::new());
    };
    let Ok(repo) = work::repository_identity(&folder) else {
        return Ok(Vec::new());
    };
    if work::local_folder(home, id)? || !work::project_enabled(home, id)? {
        return Ok(Vec::new());
    }
    let mut agents = Vec::new();
    for (node, profiles, _, _) in home.worker_profiles() {
        for profile in profiles {
            if profile.project == project && profile.repository == repo {
                agents.push((
                    node.0.clone(),
                    home.member_name(node).unwrap_or(&node.0).to_owned(),
                    profile.driver.clone(),
                    profile.account.clone(),
                ));
            }
        }
    }
    Ok(agents)
}

fn rule_profile<'a>(
    home: &'a Coordinator,
    worker: &fleet::Worker,
    project: ProjectId,
    repository: &str,
    pin: &RulePlacement,
    now: u64,
) -> Result<Result<&'a Profile, PinnedTargetState>, ReplicaError> {
    orbist_trace::skip!("Read only the worker's approved profiles, leases, scope and quota");
    let RulePlacement::Pinned {
        harness,
        account,
        model,
        ..
    } = pin
    else {
        return Ok(Err(PinnedTargetState::Unavailable));
    };
    let mut reason = PinnedTargetState::Unavailable;
    let profiles = home
        .worker_profiles()
        .filter(|(node, _, _, _)| *node == &worker.id)
        .flat_map(|(_, profiles, _, _)| profiles);
    for profile in profiles {
        if profile.project != project.0
            || profile.repository != repository
            || profile.driver != *harness
            || account.as_ref().is_some_and(|id| *id != profile.account)
            || model.is_some()
        {
            continue;
        }
        match account_blocker(home, worker, profile, now)? {
            None => return Ok(Ok(profile)),
            Some(blocker) => reason = blocker,
        }
    }
    Ok(Err(reason))
}

fn account_blocker(
    home: &Coordinator,
    worker: &fleet::Worker,
    profile: &Profile,
    now: u64,
) -> Result<Option<PinnedTargetState>, ReplicaError> {
    orbist_trace::skip!("Inspect leases, scope and quota without charging the selected account");
    let id = &profile.account;
    let preview = execution::account_preview(home, id)?;
    if execution::lease(&preview, id)?
        .is_some_and(|lease| lease.holder != worker.id.0 && lease.holder != worker.name)
        || journal::get::<Vec<String>>(home, &format!("use-on/{id}"))?
            .is_some_and(|allowed| !allowed.contains(&profile.project.to_string()))
    {
        return Ok(Some(PinnedTargetState::Unavailable));
    }
    if !execution::available(&preview, id, &profile.driver, now / 1000)?
        || matches!(
            execution::allowance(&preview, id)?,
            execution::Allowance::Fresh(0) | execution::Allowance::Stale(_)
        )
    {
        return Ok(Some(PinnedTargetState::OutOfQuota));
    }
    Ok(None)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TargetLiveness {
    Missing,
    Revoked,
    Offline,
    Online,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TargetPolicy {
    Paused,
    Workload,
    Automatic,
    ExplicitOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WorkerAvailability {
    Missing,
    Full,
    Blocked,
    Available,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RuleTargetInput {
    pub liveness: TargetLiveness,
    pub policy: TargetPolicy,
    pub worker: WorkerAvailability,
    pub project_ready: bool,
    pub profile_error: Option<PinnedTargetState>,
}

pub(super) fn classify_rule_target(input: RuleTargetInput) -> PinnedTargetState {
    use PinnedTargetState as State;
    orbist_trace::skip!("Pure worker target classification shared with the bounded proof");
    if matches!(
        input.liveness,
        TargetLiveness::Missing | TargetLiveness::Revoked
    ) {
        return State::Removed;
    }
    match input.policy {
        TargetPolicy::Paused => return State::Paused,
        TargetPolicy::Workload => return State::Workload,
        TargetPolicy::Automatic | TargetPolicy::ExplicitOnly => {}
    }
    if input.liveness == TargetLiveness::Offline {
        return State::Offline;
    }
    match input.worker {
        WorkerAvailability::Missing | WorkerAvailability::Blocked => return State::Unavailable,
        WorkerAvailability::Full => return State::Workload,
        WorkerAvailability::Available => {}
    }
    if !input.project_ready {
        return State::Unavailable;
    }
    if let Some(reason) = input.profile_error {
        return reason;
    }
    if input.policy == TargetPolicy::ExplicitOnly {
        State::ExplicitOnly
    } else {
        State::Ready
    }
}

fn queued_blocker(
    home: &Coordinator,
    worker: &fleet::Worker,
    account: &str,
) -> Result<Option<PinnedTargetState>, ReplicaError> {
    orbist_trace::skip!("Read pending rule reservations before admitting another task");
    let mut slots = 0;
    let mut quota = 0;
    for run in super::runs(home)?
        .into_iter()
        .filter(|run| run.state == RunState::Waiting)
    {
        if let Some(RulePlacement::Pinned {
            device,
            account: reserved,
            ..
        }) = journal::get(home, &format!("desktop/rule-placement/{}", run.task))?
            && device == worker.id.0
        {
            slots += 1;
            if reserved.as_deref().is_none_or(|id| id == account) {
                quota += 1;
            }
        }
    }
    if slots >= worker.free_slots {
        return Ok(Some(PinnedTargetState::Workload));
    }
    let preview = execution::account_preview(home, account)?;
    Ok(matches!(execution::allowance(&preview, account)?, execution::Allowance::Fresh(left) if left <= quota).then_some(PinnedTargetState::OutOfQuota))
}

pub(super) fn rule_target(
    home: &Coordinator,
    node: &NodeKey,
    project: Option<ProjectId>,
    placement: &RulePlacement,
    admitting: bool,
    now: u64,
) -> Result<PinnedTargetState, ReplicaError> {
    use PinnedTargetState as State;
    orbist_trace::skip!("Read-only worker admission shared by simulation and scheduled dispatch");
    let Some(status) = home.status(node, Timestamp(now)) else {
        return Ok(classify_rule_target(RuleTargetInput {
            liveness: TargetLiveness::Missing,
            policy: TargetPolicy::Automatic,
            worker: WorkerAvailability::Missing,
            project_ready: false,
            profile_error: None,
        }));
    };
    let liveness = match status.liveness {
        Liveness::Revoked => TargetLiveness::Revoked,
        Liveness::Offline => TargetLiveness::Offline,
        Liveness::Online => TargetLiveness::Online,
    };
    let revoked = liveness == TargetLiveness::Revoked;
    let paused = !revoked && participation(home, node)? == Participation::Paused;
    let destination_blocked = !revoked && execution::check_destination(home, node).is_err();
    let rule_blocked =
        !revoked && !paused && !destination_blocked && super::machine::rule_blocked(home, node)?;
    let worker = if !revoked
        && !paused
        && !destination_blocked
        && !rule_blocked
        && liveness != TargetLiveness::Offline
    {
        workers(home, now)?.into_iter().find(|w| w.id == *node)
    } else {
        None
    };
    let policy = if paused || destination_blocked {
        TargetPolicy::Paused
    } else if rule_blocked {
        TargetPolicy::Workload
    } else if worker
        .as_ref()
        .is_some_and(|w| w.mode == Participation::ExplicitOnly)
    {
        TargetPolicy::ExplicitOnly
    } else {
        TargetPolicy::Automatic
    };
    let worker_availability = match &worker {
        None => WorkerAvailability::Missing,
        Some(w) if w.reason.is_some() && w.free_slots == 0 => WorkerAvailability::Full,
        Some(w) if w.reason.is_some() => WorkerAvailability::Blocked,
        Some(_) => WorkerAvailability::Available,
    };
    let mut project_ready = false;
    let mut profile_error = None;
    if let Some(worker) = &worker
        && worker_availability == WorkerAvailability::Available
        && let Some(project) = project
        && let Some(folder) = project_folder(home, project)?
        && let Ok(repository) = work::repository_identity(&folder)
        && work::project_enabled(home, project)?
        && !work::local_folder(home, project)?
    {
        project_ready = true;
        profile_error = if matches!(placement, RulePlacement::Auto) {
            let mut unavailable = Some(State::Unavailable);
            for profile in home
                .worker_profiles()
                .filter(|(id, ..)| *id == node)
                .flat_map(|(_, profiles, ..)| profiles)
                .filter(|p| p.project == project.0 && p.repository == repository)
            {
                unavailable = account_blocker(home, worker, profile, now)?;
                if unavailable.is_none() {
                    break;
                }
            }
            unavailable
        } else {
            match rule_profile(home, worker, project, &repository, placement, now)? {
                Ok(profile) if admitting => queued_blocker(home, worker, &profile.account)?,
                Ok(_) => None,
                Err(state) => Some(state),
            }
        };
    }
    Ok(classify_rule_target(RuleTargetInput {
        liveness,
        policy,
        worker: worker_availability,
        project_ready,
        profile_error,
    }))
}

#[allow(unexpected_cfgs)]
mod rule_target_proof {
    #[cfg(kani)]
    #[kani::proof]
    fn rule_target_never_admits_ineligible_worker() {
        use super::{
            PinnedTargetState as State, RuleTargetInput, TargetLiveness, TargetPolicy,
            WorkerAvailability, classify_rule_target,
        };
        orbist_trace::skip!("Bounded proof of independent worker-target safety invariants");
        let liveness = match kani::any::<u8>() {
            0 => TargetLiveness::Missing,
            1 => TargetLiveness::Revoked,
            2 => TargetLiveness::Offline,
            _ => TargetLiveness::Online,
        };
        let policy = match kani::any::<u8>() {
            0 => TargetPolicy::Paused,
            1 => TargetPolicy::Workload,
            2 => TargetPolicy::ExplicitOnly,
            _ => TargetPolicy::Automatic,
        };
        let worker = match kani::any::<u8>() {
            0 => WorkerAvailability::Missing,
            1 => WorkerAvailability::Full,
            2 => WorkerAvailability::Blocked,
            _ => WorkerAvailability::Available,
        };
        let profile_error = match kani::any::<u8>() {
            0 => None,
            1 => Some(State::OutOfQuota),
            2 => Some(State::Unavailable),
            3 => Some(State::Paused),
            4 => Some(State::Workload),
            5 => Some(State::Offline),
            _ => Some(State::Removed),
        };
        let input = RuleTargetInput {
            liveness,
            policy,
            worker,
            project_ready: kani::any(),
            profile_error,
        };
        let result = classify_rule_target(input);
        let ineligible = input.liveness != TargetLiveness::Online
            || matches!(input.policy, TargetPolicy::Paused | TargetPolicy::Workload)
            || input.worker != WorkerAvailability::Available
            || !input.project_ready
            || input.profile_error.is_some();
        if ineligible {
            assert!(!matches!(result, State::Ready | State::ExplicitOnly));
        }
        if matches!(
            input.liveness,
            TargetLiveness::Missing | TargetLiveness::Revoked
        ) {
            assert!(result == State::Removed);
        }
        if input.liveness != TargetLiveness::Missing
            && input.liveness != TargetLiveness::Revoked
            && input.policy == TargetPolicy::Paused
        {
            assert!(result == State::Paused);
        }
        if result == State::Ready {
            assert!(input.policy == TargetPolicy::Automatic);
        }
        if result == State::ExplicitOnly {
            assert!(input.policy == TargetPolicy::ExplicitOnly);
        }
    }
}

#[cfg(test)]
mod rule_target_tests {
    use super::{
        PinnedTargetState as State, RuleTargetInput, TargetLiveness, TargetPolicy,
        WorkerAvailability, classify_rule_target,
    };

    #[test]
    fn classify_rule_target_satisfies_safety_invariants() {
        orbist_trace::skip!("Exhaustive unit check matching the bounded proof invariants");
        let livenesses = [
            TargetLiveness::Missing,
            TargetLiveness::Revoked,
            TargetLiveness::Offline,
            TargetLiveness::Online,
        ];
        let policies = [
            TargetPolicy::Paused,
            TargetPolicy::Workload,
            TargetPolicy::Automatic,
            TargetPolicy::ExplicitOnly,
        ];
        let workers = [
            WorkerAvailability::Missing,
            WorkerAvailability::Full,
            WorkerAvailability::Blocked,
            WorkerAvailability::Available,
        ];
        let errors = [
            None,
            Some(State::OutOfQuota),
            Some(State::Unavailable),
            Some(State::Paused),
            Some(State::Workload),
            Some(State::Offline),
            Some(State::Removed),
        ];
        for liveness in livenesses {
            for policy in policies {
                for worker in workers {
                    for project_ready in [false, true] {
                        for profile_error in errors {
                            let input = RuleTargetInput {
                                liveness,
                                policy,
                                worker,
                                project_ready,
                                profile_error,
                            };
                            let result = classify_rule_target(input);
                            let ineligible = input.liveness != TargetLiveness::Online
                                || matches!(
                                    input.policy,
                                    TargetPolicy::Paused | TargetPolicy::Workload
                                )
                                || input.worker != WorkerAvailability::Available
                                || !input.project_ready
                                || input.profile_error.is_some();
                            if ineligible {
                                assert!(!matches!(result, State::Ready | State::ExplicitOnly));
                            }
                            if matches!(
                                input.liveness,
                                TargetLiveness::Missing | TargetLiveness::Revoked
                            ) {
                                assert_eq!(result, State::Removed);
                            }
                            if input.liveness != TargetLiveness::Missing
                                && input.liveness != TargetLiveness::Revoked
                                && input.policy == TargetPolicy::Paused
                            {
                                assert_eq!(result, State::Paused);
                            }
                            if result == State::Ready {
                                assert_eq!(input.policy, TargetPolicy::Automatic);
                            }
                            if result == State::ExplicitOnly {
                                assert_eq!(input.policy, TargetPolicy::ExplicitOnly);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn worker_candidate<'a>(
    home: &'a Coordinator,
    worker: &fleet::Worker,
    project: ProjectId,
    repo: &str,
    mode: &str,
    fallback_at: Option<u64>,
) -> Result<Option<&'a Profile>, ReplicaError> {
    orbist_trace::skip!(
        "Read the worker's acknowledged account preference and recheck fallback quota"
    );
    let settings = home.device_settings(&worker.id)?;
    let device = DeviceChoice {
        harness: config::applied_override(home, &worker.id, "Harness")?,
        account: config::applied_override(home, &worker.id, "Account")?,
    };
    let Some((_, profiles, _, _)) = home
        .worker_profiles()
        .find(|(node, _, _, _)| *node == &worker.id)
    else {
        return Ok(None);
    };
    if let Some(now) = fallback_at {
        let mut eligible = Vec::new();
        for profile in profiles {
            if profile.project == project.0
                && profile.repository == repo
                && account_blocker(home, worker, profile, now)?.is_none()
            {
                eligible.push(profile);
            }
        }
        return Ok(candidate(eligible, &settings, &device, project, repo, mode));
    }
    Ok(candidate(profiles, &settings, &device, project, repo, mode))
}

#[derive(Default)]
struct DeviceChoice {
    harness: Option<String>,
    account: Option<String>,
}

fn candidate<'a>(
    profiles: impl IntoIterator<Item = &'a Profile>,
    settings: &DeviceSettings,
    device: &DeviceChoice,
    project: ProjectId,
    repo: &str,
    mode: &str,
) -> Option<&'a Profile> {
    orbist_trace::skip!("Pure profile match for a worker; place records the chosen worker");
    let pin = mode.strip_prefix("Pinned:");
    let preferred = settings
        .installed
        .get(&SettingKey::Reference)
        .and_then(|value| value.reference());
    profiles
        .into_iter()
        .filter(|p| {
            p.project == project.0
                && p.repository == repo
                && pin.is_none_or(|account| p.account == account)
                && (pin.is_some()
                    || (device.harness.as_deref().is_none_or(|harness| {
                        orbist_fleet::machine::same_harness(harness, &p.driver)
                    }) && device
                        .account
                        .as_deref()
                        .is_none_or(|account| p.account == account)))
        })
        .min_by_key(|p| mode == "Auto" && preferred.is_some_and(|account| p.account != account))
}

fn rank_worker<'a>(
    workers: &'a [fleet::Worker],
    eligible: &BTreeMap<&str, &Profile>,
) -> Option<&'a NodeKey> {
    orbist_trace::skip!("Pure worker ranking; place records the chosen worker");
    let task = Task {
        required_permissions: &[],
        config: "applied",
        pinned_machine: None,
        kind: WorkKind::Agent,
        priority: Priority::Interactive,
        demand: Resources::default(),
    };
    let models = workers
        .iter()
        .filter(|w| eligible.contains_key(w.id.0.as_str()))
        .map(|w| {
            let slots = Slots {
                active: 0,
                capacity: w.free_slots,
                interactive_reserve: 0,
            };
            (
                w.id.0.as_str(),
                Worker {
                    permissions: &[],
                    config: Some("applied"),
                    trusted: true,
                    connection: Connection::Remote {
                        online: true,
                        tailscale_connected: true,
                    },
                    agent_slots: slots,
                    build_slots: slots,
                    admission: Admission::UNRESTRICTED,
                    quality: w.free_slots,
                },
            )
        })
        .collect();
    let best = rank(&task, &models).ok()?.into_iter().next()?;
    workers.iter().find(|w| w.id.0 == best).map(|w| &w.id)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Blocker {
    Availability,
    Locality,
    Capability,
    Policy,
    Capacity,
}

fn blocker_rank(reason: &str) -> Blocker {
    orbist_trace::skip!("Pure blocker ranking for fleet placement attribution");
    match constraint(reason) {
        Some("Capacity") => Blocker::Capacity,
        Some("Policy" | "Quota") => Blocker::Policy,
        Some("Capability") => Blocker::Capability,
        Some("Locality") => Blocker::Locality,
        _ => Blocker::Availability,
    }
}

fn record_blocker<'a>(best: &mut Option<(Blocker, &'a str)>, rank: Blocker, reason: &'a str) {
    orbist_trace::skip!("Pure selection of the furthest placement blocker");
    if best.as_ref().is_none_or(|(current, _)| rank > *current) {
        *best = Some((rank, reason));
    }
}

fn missing_candidate_reason(
    home: &Coordinator,
    worker: &fleet::Worker,
    project: ProjectId,
    repo: &str,
    mode: &str,
) -> (Blocker, &'static str) {
    orbist_trace::skip!("Pure attribution when a worker has no matching profile");
    let Some((_, profiles, _, _)) = home.worker_profiles().find(|(n, _, _, _)| *n == &worker.id)
    else {
        return (
            Blocker::Availability,
            "The worker has not reported its settings yet.",
        );
    };
    if mode.strip_prefix("Pinned:").is_some()
        && profiles
            .iter()
            .any(|p| p.project == project.0 && p.repository == repo)
    {
        return (
            Blocker::Capability,
            "The pinned account is not available on the worker.",
        );
    }
    (
        Blocker::Locality,
        "The project repository is not approved on the worker.",
    )
}

pub(super) fn candidates(
    home: &mut Coordinator,
    now: u64,
    task: &str,
) -> Result<Vec<fleet::Worker>, ReplicaError> {
    orbist_trace::skip!("Apply machine holds before ranking the remaining candidates");
    let mut workers = workers(home, now)?;
    let limited = execution::limits::budget(&Journal(home), task)?.is_some();
    for worker in &mut workers {
        if limited
            && !home
                .capabilities(&worker.id)
                .contains(orbist_protocol::workload::TASK_SPENDING)
        {
            worker.reason = Some(format!("Update Orbist on {}", worker.name));
        } else if worker.reason.is_none() {
            worker.reason = super::machine::worker_blocked(home, worker, task)?.map(str::to_owned);
        }
    }
    Ok(workers)
}

fn worker_policy_blocker(
    home: &Coordinator,
    worker: &fleet::Worker,
    actions: &[&str],
    pinned: bool,
) -> Option<&'static str> {
    orbist_trace::skip!("Read-only worker eligibility check before place records the decision");
    if !actions.is_empty() {
        let capabilities = home.capabilities(&worker.id);
        if !actions.iter().all(|action| capabilities.contains(*action)) {
            return Some("This automation requires an unavailable action.");
        }
    }
    (!pinned && worker.mode == Participation::ExplicitOnly).then_some(
        "Explicit-only participation. Pin this project or allow automatic placement in Devices.",
    )
}

fn no_worker_message(best: Option<(Blocker, &str)>, pinned: bool) -> String {
    orbist_trace::skip!("Pure hold message; hold records the placement refusal");
    match best {
        Some((_, reason)) => format!("No eligible worker. {reason}"),
        None if pinned => {
            "No eligible worker. The worker has not reported its settings yet.".to_owned()
        }
        None => VAGUE_NO_WORKER.to_owned(),
    }
}

fn leased_elsewhere(
    holders: &BTreeMap<String, String>,
    profile: &Profile,
    worker: &fleet::Worker,
) -> bool {
    orbist_trace::skip!("Read-only account lease check during placement");
    holders
        .get(&profile.account)
        .is_some_and(|holder| *holder != worker.id.0 && *holder != worker.name)
}

#[allow(clippy::too_many_lines)]
fn worker_pending_hold(
    home: &Coordinator,
    worker: &fleet::Worker,
    profile: &Profile,
) -> Result<Option<String>, ReplicaError> {
    orbist_trace::skip!("Checks the settings this launch reads against unconfirmed ones");
    Ok(
        config::pending_launch_setting(home, &worker.id, &profile.driver)?
            .map(|key| format!("Waiting for {} to confirm its {key} setting.", worker.name)),
    )
}

fn current_rule_pin(
    home: &mut Coordinator,
    run: &Run,
    task: &work::Task,
    now: u64,
) -> Result<Result<Option<RulePlacement>, String>, ReplicaError> {
    orbist_trace::skip!("Settle an automation's fallback; place records the decision");
    let mut rule_pin = journal::get::<super::RulePlacement>(
        home,
        &format!("desktop/rule-placement/{}", run.task),
    )?;
    if let (Some(pin @ RulePlacement::Pinned { device, .. }), NavigationTarget::Project(project)) =
        (&rule_pin, &task.target)
        && let Some((id, occurrence)) =
            journal::get::<(u64, String)>(home, &format!("desktop/rule-fallback/{}", run.task))?
    {
        let target_state = rule_target(
            home,
            &NodeKey(device.clone()),
            Some(*project),
            pin,
            false,
            now,
        )?;
        let decision = super::decide_rule_placement(&super::RulePlacementInput {
            rule_placement: pin,
            fallback_to_auto: true,
            project_pinned: placement(home, *project)? != Placement::Auto,
            target_state,
        });
        match &decision {
            super::RulePlacementDecision::Hold { reason } => return Ok(Err(reason.clone())),
            super::RulePlacementDecision::FollowProjectPin { note }
            | super::RulePlacementDecision::RunAuto { note } => {
                let key = super::runner::run_key(id, &occurrence);
                let mut history: super::RuleRun =
                    journal::get(home, &key)?.ok_or(ReplicaError::Contested)?;
                history.note.clone_from(note);
                history.reason = Some(decision.structured_reason());
                rule_pin = Some(RulePlacement::Auto);
                home.commit_with(
                    None,
                    &[
                        journal::put(key, &history)?,
                        journal::put(
                            format!("desktop/rule-placement/{}", run.task),
                            &RulePlacement::Auto,
                        )?,
                    ],
                )
                .map_err(|_| ReplicaError::Unreplicated)?;
            }
            super::RulePlacementDecision::RunPinned { .. } => {}
        }
    }
    Ok(Ok(rule_pin))
}

struct PlacementAsk<'a> {
    project: ProjectId,
    repository: &'a str,
    mode: &'a str,
    actions: &'a [&'a str],
    pin: Option<&'a NodeKey>,
    rule_pin: Option<&'a RulePlacement>,
    holders: &'a BTreeMap<String, String>,
    now: u64,
}

type ChosenWorker<'a> = (&'a NodeKey, &'a Profile);

fn choose_worker<'a>(
    home: &'a Coordinator,
    workers: &'a [fleet::Worker],
    ask: &PlacementAsk<'_>,
) -> Result<Result<ChosenWorker<'a>, String>, ReplicaError> {
    orbist_trace::skip!("Rank eligible workers read-only; place records the decision");
    let &PlacementAsk {
        project,
        repository,
        mode,
        actions,
        pin,
        rule_pin,
        holders,
        now,
    } = ask;
    let pinned_rule = rule_pin.filter(|pin| matches!(pin, RulePlacement::Pinned { .. }));
    let mut choices = BTreeMap::new();
    let mut best_blocker: Option<(Blocker, &str)> = None;
    let mut pending_hold: Option<String> = None;
    for worker in workers {
        if pin.is_some_and(|id| *id != worker.id) {
            continue;
        }
        if let Some(reason) = worker_policy_blocker(home, worker, actions, pin.is_some()) {
            record_blocker(&mut best_blocker, Blocker::Policy, reason);
            continue;
        }
        if let Some(reason) = &worker.reason {
            if pin.is_some() {
                return Ok(Err(reason.clone()));
            }
            record_blocker(&mut best_blocker, blocker_rank(reason), reason.as_str());
            continue;
        }
        let candidate = if let Some(rule) = pinned_rule {
            let Ok(profile) = rule_profile(home, worker, project, repository, rule, now)? else {
                return Ok(Err("Waiting for the pinned agent or account.".to_owned()));
            };
            Some(profile)
        } else {
            worker_candidate(
                home,
                worker,
                project,
                repository,
                mode,
                rule_pin.map(|_| now),
            )?
        };
        if let Some(profile) = candidate {
            if let Some(reason) = worker_pending_hold(home, worker, profile)? {
                pending_hold = Some(reason);
                continue;
            }
            if leased_elsewhere(holders, profile, worker) {
                if pin.is_some() {
                    return Ok(Err(LEASE_HELD_ELSEWHERE.to_owned()));
                }
                record_blocker(&mut best_blocker, Blocker::Policy, LEASE_HELD_ELSEWHERE);
                continue;
            }
            choices.insert(worker.id.0.as_str(), profile);
        } else {
            let (rank, reason) = missing_candidate_reason(home, worker, project, repository, mode);
            record_blocker(&mut best_blocker, rank, reason);
        }
    }
    Ok(match rank_worker(workers, &choices) {
        Some(node) => Ok((node, choices[node.0.as_str()])),
        None => Err(pending_hold.unwrap_or_else(|| no_worker_message(best_blocker, pin.is_some()))),
    })
}

pub(super) fn place(
    home: &mut Coordinator,
    run: &Run,
    local_ready: bool,
    now: u64,
) -> Result<bool, ReplicaError> {
    orbist_trace::event!("run.placed", "task": run.task, "local_ready": local_ready);
    if live(home).any(|(attempt, _)| attempt.task_id.0 == run.task) {
        return Ok(true);
    }
    let Some(task) = super::task_of(home, &run.task)? else {
        return Ok(false);
    };
    let rule_pin = match current_rule_pin(home, run, &task, now)? {
        Ok(rule_pin) => rule_pin,
        Err(reason) => return hold(home, run, &reason),
    };
    let pinned_rule = rule_pin
        .as_ref()
        .filter(|pin| matches!(pin, RulePlacement::Pinned { .. }));
    let NavigationTarget::Project(project) = task.target else {
        return if pinned_rule.is_some() {
            hold(home, run, "A pinned worker requires a Git project.")
        } else {
            Ok(false)
        };
    };
    let choice = match &rule_pin {
        Some(RulePlacement::Pinned { device, .. }) => Placement::Worker(NodeKey(device.clone())),
        Some(RulePlacement::Auto) | None => placement(home, project)?,
    };
    let pin = match &choice {
        Placement::Worker(node) => Some(node),
        _ => None,
    };
    let required =
        journal::get::<Vec<String>>(home, &format!("desktop/rule-actions/{}", run.task))?
            .unwrap_or_default();
    let actions = required.iter().map(String::as_str).collect::<Vec<_>>();
    if !super::runner::supported_on(home, &actions, pin) {
        return hold(home, run, "This automation requires an unavailable action.");
    }
    if matches!(choice, Placement::Here) || work::local_folder(home, project)? {
        if pinned_rule.is_some() {
            return hold(home, run, "A pinned worker requires a Git project.");
        }
        return Ok(false);
    }
    if pin.is_none() && (local_ready || home.worker_profiles().next().is_none()) {
        return Ok(false);
    }
    let Some(folder) = project_folder(home, project)? else {
        return hold(home, run, "The project folder is unavailable.");
    };
    let Ok(repository) = work::repository_identity(&folder) else {
        return hold(home, run, "The Git repository could not be verified.");
    };
    if !work::project_enabled(home, project)? {
        return hold(home, run, "Project access has been revoked.");
    }
    let mode = host::role_mode(home, &task, &project.0.to_string())?;
    let workers = candidates(home, now, &run.task)?;
    let holders = lease_holders(home)?;
    let policy = execution::limits::policy(&Journal(home), &task.id.0)?;
    let ask = PlacementAsk {
        project,
        repository: &repository,
        mode: &mode,
        actions: &actions,
        pin,
        rule_pin: rule_pin.as_ref(),
        holders: &holders,
        now,
    };
    let (node, profile) = match choose_worker(home, &workers, &ask)? {
        Ok(chosen) => chosen,
        Err(reason) => return hold(home, run, &reason),
    };
    let attempt = next_attempt(home, &task.id).ok_or(ReplicaError::Contested)?;
    let order = task_order(home, &policy, &task, node, profile, attempt)?;
    if !admit_order(home, &task, &order)? {
        return hold(
            home,
            run,
            "Account unavailable for this project or workspace.",
        );
    }
    dispatch(home, run, order)
}

fn admit_order(
    home: &mut Coordinator,
    task: &work::Task,
    order: &Order,
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Placement records the dispatch after scope and workspace admission");
    let account = &order.profile.account;
    execution::set_task_project(
        &mut Journal(home),
        &task.id.0,
        &order.profile.project.to_string(),
    )?;
    Ok(execution::in_scope(&Journal(home), account, &task.id.0)?
        && host::admit_workspace(home, account, &task.workspace, &task.id.0)?)
}

fn dispatch(home: &mut Coordinator, run: &Run, order: Order) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Placement and dispatch_order record the assignment");
    let assigned = Run {
        detail: "Assigned. Waiting for the provider to start.".into(),
        ..run.clone()
    };
    match host::account_capacity(home, &order.profile.account, None)? {
        host::Capacity::Spent => return hold(home, run, host::ACCOUNT_HOLD),
        host::Capacity::Busy => {
            return hold(home, run, "Account capacity reserved by another turn.");
        }
        host::Capacity::Ready => {}
    }
    let change = journal::put(format!("{}{}", host::RUNS, run.task), &assigned)?;
    match home.dispatch_order(order, &[change]) {
        Ok(()) => Ok(true),
        Err(reason) => hold(home, run, &format!("Placement held. {reason}")),
    }
}

fn state_of(execution: &Execution) -> &'static str {
    orbist_trace::skip!("Pure status to label mapping");
    match execution.events.last().map(|event| event.report.status) {
        Some(Status::Completed) => "Completed",
        Some(Status::Failed | Status::Blocked) => "Failed",
        Some(Status::Cancelled) => "Stopped",
        Some(Status::PreparationFailed { .. }) => "Could not start",
        _ if execution.stop_requested => "Stop requested",
        Some(Status::Started | Status::Progress) => "Provider started",
        None => "Assigned",
    }
}

fn presentation(home: &Coordinator, execution: &Execution, at_ms: u64) -> Run {
    orbist_trace::skip!("Pure projection of an execution into a run row");
    let last = execution.events.last();
    let stamp = execution.events.iter().find_map(|e| e.started.as_ref());
    let state = match last.map(|e| e.report.status) {
        Some(Status::Completed) => RunState::Done,
        Some(
            Status::Failed | Status::Cancelled | Status::Blocked | Status::PreparationFailed { .. },
        ) => RunState::Failed,
        Some(Status::Started | Status::Progress) => RunState::Working,
        None => RunState::Waiting,
    };
    let name = stamp.map_or_else(
        || {
            home.member_name(&execution.order.worker)
                .unwrap_or(&execution.order.worker.0)
        },
        |s| s.machine.as_str(),
    );
    let summary = last.map_or_default(|e| host::scrubbed(&e.report.summary));
    let detail = format!("{} · {name}  {summary}", state_of(execution));
    Run {
        task: execution.order.attempt.task_id.0.clone(),
        state,
        detail: detail.trim_end().to_owned(),
        provider: stamp.map_or_else(
            || execution.order.profile.driver.clone(),
            |s| s.driver.clone(),
        ),
        account: stamp.map_or_else(String::new, |s| s.masked_account.clone()),
        directory: PathBuf::new(),
        started: stamp.map_or(0, |s| s.at_ms / 1000),
        ended: if matches!(state, RunState::Done | RunState::Failed) {
            at_ms / 1000
        } else {
            0
        },
    }
}

pub(super) fn assigned(home: &Coordinator, task: &str) -> bool {
    orbist_trace::skip!("Include remote reservations before the first provider event");
    live(home).any(|(id, _)| id.task_id.0 == task)
}

pub(super) fn account_busy(home: &Coordinator, account: &str) -> bool {
    orbist_trace::skip!("Count the signed account identity, never a masked display label");
    live(home).any(|(_, run)| run.order.profile.account == account)
}

fn live(home: &Coordinator) -> impl Iterator<Item = (&AttemptRef, &Execution)> {
    orbist_trace::skip!("Read-only iterator over live assignments");
    home.assignments().filter_map(|(id, a)| {
        a.execution
            .as_deref()
            .filter(|_| !a.state.is_final())
            .map(|run| (id, run))
    })
}

pub fn project_runs(home: &Coordinator, runs: &mut [Run]) {
    orbist_trace::skip!("Read-only projection of live executions onto run rows");
    for (id, execution) in live(home) {
        if let Some(slot) = runs.iter_mut().find(|r| r.task == id.task_id.0) {
            *slot = presentation(home, execution, 0);
        }
    }
}

fn children(home: &Coordinator, root: &str) -> Result<BTreeSet<String>, ReplicaError> {
    orbist_trace::skip!("Read-only transitive child lookup over delegation links");
    let links = journal::entries::<Origin>(home, ORIGIN)?;
    let mut subjects = BTreeSet::from([root.to_owned()]);
    loop {
        let before = subjects.len();
        for (id, edge) in &links {
            if subjects.contains(&edge.parent) {
                subjects.insert(id[ORIGIN.len()..].to_owned());
            }
        }
        if before == subjects.len() {
            return Ok(subjects);
        }
    }
}

pub fn stop(home: &mut Coordinator, id: &AttemptRef, tree: bool) -> Result<(), String> {
    orbist_trace::event!("attempt.stop_requested", "task": id.task_id.0, "attempt": id.attempt_id.0, "tree": tree);
    if !live(home).any(|(held, _)| held == id) {
        return Err("This attempt is no longer running.".into());
    }
    let mut ids = vec![id.clone()];
    if tree {
        let descendants = children(home, &id.task_id.0).map_err(text)?;
        ids.extend(
            live(home)
                .filter(|(child, _)| {
                    child.task_id != id.task_id && descendants.contains(&child.task_id.0)
                })
                .map(|(child, _)| child.clone()),
        );
    }
    for attempt in &ids {
        home.stop_order(attempt).map_err(text)?;
    }
    if tree {
        stop_pending_descendants(home, &id.task_id.0, &ids).map_err(text)?;
    }
    Ok(())
}

fn stop_pending_descendants(
    home: &mut Coordinator,
    root: &str,
    stopped: &[AttemptRef],
) -> Result<(), ReplicaError> {
    orbist_trace::event!("attempt.subtree_pending_stopped", "task": root);
    for task in children(home, root)? {
        if task == root || stopped.iter().any(|a| a.task_id.0 == task) {
            continue;
        }
        if let Some(run) = host::run_of(home, &task)?
            && matches!(run.state, RunState::Waiting | RunState::WaitingOnUser)
        {
            host::refuse(home, run, "Stopped with its parent task before it started.")?;
        }
    }
    Ok(())
}

pub fn preview_retirement(
    home: &Coordinator,
    worker: &NodeKey,
) -> Result<RetirementPreview, RetirementError> {
    orbist_trace::skip!("Read-only preview of what retirement would affect");
    personal_cloud::preview_retirement(home, worker, &FleetProfile::default())
}

pub fn retire_worker(
    home: &mut Coordinator,
    worker: &NodeKey,
    now_ms: u64,
) -> Result<RetirementRecord, RetirementError> {
    orbist_trace::event!("retirement.requested", "node": worker.0.clone());
    personal_cloud::retire_machine(
        home,
        worker,
        RetirementOptions::default(),
        &FleetProfile::default(),
        false,
        now_ms,
    )
}

pub fn abort_retirement(
    home: &mut Coordinator,
    worker: &NodeKey,
    now_ms: u64,
) -> Result<RetirementRecord, RetirementError> {
    orbist_trace::event!("retirement.abort_requested", "node": worker.0.clone());
    personal_cloud::abort_retirement(home, worker, now_ms)
}

pub fn emergency_revoke(
    home: &mut Coordinator,
    worker: &NodeKey,
    reason: &str,
    now_ms: u64,
) -> Result<EmergencyRevocationReceipt, RetirementError> {
    orbist_trace::event!("revocation.requested", "node": worker.0.clone());
    personal_cloud::emergency_revoke_machine(home, worker, reason, now_ms)
}

fn retirement_detail(preview: &RetirementPreview) -> String {
    orbist_trace::skip!("Pure summary formatting of retirement blockers");
    let blockers = preview.blockers();
    if blockers.is_empty() {
        "No active tasks".to_owned()
    } else {
        blockers
            .into_iter()
            .map(|blocker| blocker.summary)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub fn apply(home: &mut Coordinator, action: &fleet::Action, now_ms: u64) -> Result<(), String> {
    orbist_trace::skip!("Dispatches to operations that record their own transitions");
    match action {
        fleet::Action::Learning { enabled } => {
            work::set_preference_learning(home, *enabled).map_err(text)
        }
        fleet::Action::LivingSpec { project, enabled } => {
            work::set_maintenance(home, ProjectId(*project), *enabled).map_err(text)
        }
        fleet::Action::Place { project, placement } => {
            set_placement(home, ProjectId(*project), placement, now_ms)
        }
        fleet::Action::Participate { worker, mode } => {
            set_participation(home, worker, *mode).map_err(text)
        }
        fleet::Action::Stop { attempt } => stop(home, attempt, false),
        fleet::Action::StopTree { attempt } => stop(home, attempt, true),
        fleet::Action::TestConnection { worker } => home.test_connection(worker, now_ms),
        fleet::Action::PreviewRetirement { worker } => {
            if home.status(worker, Timestamp(now_ms)).is_none() {
                return Err("Machine is not enrolled.".into());
            }
            let _ = preview_retirement(home, worker).map_err(text)?;
            let change = journal::put(retire_preview_key(&worker.0), &now_ms).map_err(text)?;
            commit(home, change).map_err(text)
        }
        fleet::Action::Retire { worker } => {
            let _ = retire_worker(home, worker, now_ms).map_err(text)?;
            commit(home, journal::delete(retire_preview_key(&worker.0))).map_err(text)
        }
        fleet::Action::AbortRetirement { worker } => {
            commit(home, journal::delete(retire_preview_key(&worker.0))).map_err(text)?;
            if personal_cloud::retirement_status(home, worker)
                .map_err(text)?
                .is_some()
            {
                let _ = abort_retirement(home, worker, now_ms).map_err(text)?;
            }
            Ok(())
        }
        fleet::Action::EmergencyRevoke { worker, reason } => {
            commit(home, journal::delete(retire_preview_key(&worker.0))).map_err(text)?;
            let _ = emergency_revoke(home, worker, reason, now_ms).map_err(text)?;
            Ok(())
        }
        fleet::Action::Cancel { id } => {
            if let Some(mut moving) = orbist_fleet::transfer::Move::list(home)
                .map_err(text)?
                .into_iter()
                .find(|m| m.id == *id && m.open())
            {
                moving.stage = orbist_fleet::transfer::Stage::Cancelled;
                return moving.save(home).map_err(text);
            }
            commit(home, journal::delete(retire_preview_key(id))).map_err(text)
        }
        fleet::Action::PreviewMove { attempt, worker } => {
            moves::preview(home, attempt, worker, now_ms)
        }
        fleet::Action::ConfirmMove { id } => moves::confirm(home, id, now_ms),
        fleet::Action::ReviewHost { .. } => Err("Action not supported on this host.".into()),
    }
}

#[must_use]
pub fn resolve_member(home: &Coordinator, target: &str) -> Option<NodeKey> {
    orbist_trace::skip!("Read-only lookup mapping a device name or node key to a fleet member");
    let exact = NodeKey(target.to_owned());
    if home.member_nodes().any(|node| *node == exact) {
        return Some(exact);
    }
    home.member_nodes()
        .find(|node| home.member_name(node) == Some(target))
        .cloned()
}

fn device_control(
    controlled: Option<orbist_fleet::Controlled>,
) -> Option<fleet::DeviceControlView> {
    orbist_trace::skip!("Pure conversion of stored control state for display");
    let controlled = controlled?;
    Some(match (controlled.order.action, controlled.state) {
        (DeviceControl::Update { version }, ControlState::Waiting) => {
            fleet::DeviceControlView::UpdateWaiting { version }
        }
        (DeviceControl::Update { version }, ControlState::Sent) => {
            fleet::DeviceControlView::UpdateSent { version }
        }
        (DeviceControl::Update { version }, ControlState::Done) => {
            fleet::DeviceControlView::UpdateDone { version }
        }
        (DeviceControl::Update { version }, ControlState::Failed(reason)) => {
            fleet::DeviceControlView::UpdateFailed { version, reason }
        }
        (DeviceControl::Restart, ControlState::Waiting) => fleet::DeviceControlView::RestartWaiting,
        (DeviceControl::Restart, ControlState::Sent) => fleet::DeviceControlView::RestartSent,
        (DeviceControl::Restart, ControlState::Done) => fleet::DeviceControlView::RestartDone,
        (DeviceControl::Restart, ControlState::Failed(reason)) => {
            fleet::DeviceControlView::RestartFailed { reason }
        }
        (
            DeviceControl::Probe
            | DeviceControl::Configure { .. }
            | DeviceControl::Machine { .. }
            | DeviceControl::SignInCodex
            | DeviceControl::Reclaim { .. }
            | DeviceControl::LimitConcurrency { .. },
            _,
        ) => return None,
    })
}

fn device_views(home: &Coordinator, now: u64) -> Result<Vec<fleet::DeviceView>, ReplicaError> {
    orbist_trace::skip!("Read-only assembly of device rows for the Devices board");
    let discoveries = crate::execution::discoveries(home).unwrap_or_default();
    let profiles: BTreeMap<NodeKey, Vec<String>> = home
        .worker_profiles()
        .map(|(node, items, _, _)| {
            let mut names = Vec::new();
            for item in items {
                let label = if item.account.is_empty() {
                    item.driver.clone()
                } else {
                    item.account.clone()
                };
                if !label.is_empty() && !names.contains(&label) {
                    names.push(label);
                }
            }
            (node.clone(), names)
        })
        .collect();
    let mut views = Vec::new();
    for node in home.member_nodes() {
        let Some(status) = home.status(node, orbist_protocol::Timestamp(now)) else {
            continue;
        };
        if status.liveness == orbist_fleet::Liveness::Revoked {
            continue;
        }
        let name = home
            .member_name(node)
            .filter(|name| !name.is_empty())
            .unwrap_or(&node.0)
            .to_owned();
        let address = home.member_address(node).unwrap_or(&node.0).to_owned();
        let mut accounts = profiles.get(node).cloned().unwrap_or_default();
        if accounts.is_empty()
            && let Some((_, found)) = discoveries
                .iter()
                .find(|(machine, _)| *machine == name || *machine == node.0)
        {
            for report in crate::execution::reports(found) {
                if !accounts.contains(&report.command) {
                    accounts.push(report.command);
                }
            }
        }
        let capabilities = home.capabilities(node);
        let control_supported = capabilities.contains(orbist_protocol::DEVICE_CONTROL);
        let control = device_control(home.control(node)?);
        let route = home.member_route(node).map(str::to_owned).or_else(|| {
            if address.starts_with("100.") {
                Some("Tailscale".to_owned())
            } else if !address.is_empty() && address != node.0 {
                Some("Direct".to_owned())
            } else {
                None
            }
        });
        let cfg = config::machine_configuration(home, &node.0)?;
        let health_history = crate::health::read_history(home, node, now / 1000).ok();
        let last_verified_ms = health_history
            .as_ref()
            .and_then(crate::health::History::last_contact)
            .map(|secs| secs * 1000);
        views.push(fleet::DeviceView {
            node: node.clone(),
            name,
            role: status.role,
            address,
            online: status.liveness == orbist_fleet::Liveness::Online,
            accounts,
            control_supported,
            restart_supported: control_supported
                && capabilities.contains(orbist_protocol::DEVICE_RESTART),
            control,
            route,
            last_contact_ms: (status.last_seen.0 > 0).then_some(status.last_seen.0),
            desired_revision: Some(cfg.desired_revision.clone()),
            applied_revision: Some(cfg.applied_revision.clone()),
            drift: cfg.desired_revision != cfg.applied_revision || !cfg.conflicts.is_empty(),
            last_verified_ms,
        });
    }
    Ok(views)
}

fn home_move_view(home: &Coordinator) -> Result<Option<fleet::HomeMoveView>, ReplicaError> {
    orbist_trace::skip!("Read-only home move status projection");
    let mut moves = home.home_moves()?;
    moves.sort_by_key(|moving| moving.id.clone());
    let chosen = moves
        .iter()
        .find(|moving| moving.status == MoveStatus::Active)
        .or_else(|| moves.last())
        .cloned();
    Ok(chosen.map(|moving| {
        let progress = moving.progress();
        let receiver = moving.receiver.map(|phase| match phase {
            StartupPhase::Checking => "checking".to_owned(),
            StartupPhase::Installing => "installing".to_owned(),
            StartupPhase::Cloning => "cloning".to_owned(),
            StartupPhase::Starting => "starting".to_owned(),
        });
        let status = match moving.status {
            MoveStatus::Active => "active",
            MoveStatus::Completed => "completed",
            MoveStatus::Cancelled => "cancelled",
        }
        .to_owned();
        fleet::HomeMoveView {
            id: moving.id,
            source: moving.source,
            target: moving.target,
            step: moving.step.index(),
            stage: progress.stage,
            text: progress.text,
            receiver,
            status,
            steps: progress.steps.unwrap_or_default(),
        }
    }))
}

pub fn home_move_projects(home: &Coordinator) -> Result<Vec<orbist_fleet::Project>, ReplicaError> {
    orbist_trace::skip!("Read-only project list for home move shipping");
    Ok(super::all_projects(home)?
        .into_iter()
        .map(|project| orbist_fleet::Project {
            name: format!("project-{}", project.id.0),
            root: project.folder,
        })
        .collect())
}

pub fn view(home: &Coordinator, now: u64) -> Result<fleet::View, ReplicaError> {
    orbist_trace::skip!("Read-only assembly of the fleet view");
    let (last_confirmed_ms, waiting_for_copy) = home.copy_status();
    let redirect = home.redirect();
    let takeover_id = home
        .lookup(orbist_store::Scope::Engine, "phone/takeover-id")?
        .and_then(|record| serde_json::from_value::<String>(record.value).ok());
    let mut result = fleet::View {
        last_confirmed_ms,
        waiting_for_copy,
        learning: work::preference_learning(home)?,
        workers: workers(home, now)?,
        attempts: attempts(home)?,
        proposals: moves::proposals(home, now)?,
        authority: home.authority_generation(),
        home_address: home.address().to_string(),
        home_device: Some((
            home.identity().node_key.clone(),
            home.identity().device_name.clone(),
        )),
        devices: device_views(home, now)?,
        probes: home
            .member_nodes()
            .filter_map(|node| {
                home.probe_state(node, now)
                    .map(|state| (node.clone(), state))
            })
            .collect(),
        standby: home.standby_status(),
        home_move: home_move_view(home)?,
        successor: (!redirect.is_empty()).then_some(redirect),
        takeover_id,
        discovered: home.discovered().to_vec(),
        pairing: pairing::view(home, now)?,
        configurations: config::machine_configurations(home)?,
        ..fleet::View::default()
    };
    for project in projects(home)? {
        result.projects.push(fleet::Project {
            id: project.id.0,
            placement: placement(home, project.id)?,
            living_spec: work::maintenance(home, project.id)?,
            local_only: work::local_folder(home, project.id)?,
        });
    }
    let mut seen_retirements = BTreeSet::new();
    if let Ok(records) = personal_cloud::list_retirements(home) {
        for record in records {
            if matches!(
                record.state,
                RetirementState::Done | RetirementState::Aborted
            ) {
                continue;
            }
            let worker = NodeKey(record.node_id.clone());
            let title = record
                .name
                .clone()
                .unwrap_or_else(|| home.member_name(&worker).unwrap_or(&worker.0).to_owned());
            let preview = preview_retirement(home, &worker).unwrap_or(record.preview);
            seen_retirements.insert(record.node_id.clone());
            result.proposals.push(fleet::Proposal {
                id: record.node_id,
                title,
                detail: retirement_detail(&preview),
                blocked: preview.has_blockers(),
                action: fleet::Action::Retire { worker },
            });
        }
    }
    for key in journal::keys(home, RETIRE_PREVIEW)? {
        let Some(id) = key.strip_prefix(RETIRE_PREVIEW) else {
            continue;
        };
        if seen_retirements.contains(id) {
            continue;
        }
        let worker = NodeKey(id.to_owned());
        if let Ok(preview) = preview_retirement(home, &worker) {
            result.proposals.push(fleet::Proposal {
                id: id.to_owned(),
                title: home.member_name(&worker).unwrap_or(id).to_owned(),
                detail: retirement_detail(&preview),
                blocked: preview.has_blockers(),
                action: fleet::Action::Retire { worker },
            });
        }
    }
    Ok(result)
}

fn attempts(home: &Coordinator) -> Result<Vec<fleet::Attempt>, ReplicaError> {
    orbist_trace::skip!("Read-only assembly of the attempt view rows");
    let mut attempts = Vec::new();
    for (id, assignment) in home.assignments() {
        let Some(execution) = assignment.execution.as_deref() else {
            continue;
        };
        let descendants = children(home, &id.task_id.0)?;
        let pending = live(home)
            .filter(|(child, _)| {
                child.task_id != id.task_id && descendants.contains(&child.task_id.0)
            })
            .count();
        let active = !assignment.state.is_final();
        let started = execution.events.iter().find_map(|e| e.started.clone());
        let latest = next_attempt(home, &id.task_id).is_some_and(|next| {
            id.attempt_id
                .0
                .parse::<u64>()
                .ok()
                .and_then(|n| n.checked_add(1))
                .is_some_and(|number| number.to_string() == next.attempt_id.0)
        });
        let revoked = matches!(&assignment.state, AttemptState::Failed { reason } if reason == Coordinator::CALLER_REVOKED);
        attempts.push(fleet::Attempt {
            id: id.clone(),
            worker: assignment.node.clone(),
            project: execution.order.profile.project,
            active,
            movable: !active
                && !revoked
                && latest
                && started.is_some()
                && pending == 0
                && execution.parent_notified,
            state: if revoked {
                "Failed"
            } else {
                state_of(execution)
            }
            .to_owned(),
            reason: if revoked {
                Coordinator::CALLER_REVOKED.to_owned()
            } else {
                execution
                    .events
                    .last()
                    .map_or_else(String::new, |e| host::scrubbed(&e.report.summary))
            },
            started,
            origin: execution.order.origin.clone(),
            pending_children: pending,
        });
    }
    Ok(attempts)
}

fn wake_prefix(task: &str) -> String {
    orbist_trace::skip!("Pure journal key formatter for wake messages");
    format!("{WAKE}{}/{task}/", task.len())
}

fn turn_key(task: &str, id: &AttemptRef) -> String {
    orbist_trace::skip!("Pure journal key formatter for remote turns");
    format!(
        "{}{task}/remote-{}-{}",
        records::TURNS,
        id.task_id.0,
        id.attempt_id.0
    )
}

fn record_worker_receipt(home: &mut Coordinator, id: &AttemptRef) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Reconcile each started worker attempt before releasing its reservation");
    let Some(execution) = home.assignment(id).and_then(|a| a.execution.as_deref()) else {
        return Ok(());
    };
    let task = &id.task_id.0;
    if execution.events.iter().any(|ev| ev.started.is_some()) {
        let account = execution.order.profile.account.clone();
        let tokens = execution.events.last().map_or(0, |ev| ev.tokens);
        let charge = format!("{task}/worker/{}", id.attempt_id.0);
        let billed = execution.events.last().and_then(|ev| ev.billed_micros);
        if tokens == 0 && billed.is_none() {
            execution::record_usage(&mut Journal(home), &account, &charge, None)?;
        } else {
            execution::observe_spend(&mut Journal(home), &account, &charge, tokens, billed)?;
        }
    }
    Ok(())
}

pub(super) fn reconcile(home: &mut Coordinator, now_ms: u64) -> Result<(), ReplicaError> {
    moves::activate(home, now_ms)?;
    let ended: Vec<_> = home
        .assignments()
        .filter(|(_, a)| {
            a.state.is_final() && a.execution.as_ref().is_some_and(|run| !run.parent_notified)
        })
        .map(|(a, _)| a.clone())
        .collect();
    let mut changed = false;
    for id in ended {
        record_worker_receipt(home, &id)?;
        let task = &id.task_id.0;
        let hold = execution::limits::budget_status(&Journal(home), task)?.hold_reason();
        let Some(execution) = home.assignment(&id).and_then(|a| a.execution.as_deref()) else {
            continue;
        };
        let mut run = presentation(home, execution, now_ms);
        if let Some(event) = execution.events.last()
            && event.report.status == Status::Blocked
            && event.report.summary.starts_with("Budget ")
            && let Some(reason) = hold
        {
            run.state = RunState::Waiting;
            run.detail = reason.into();
        }
        match home.check_caller(task) {
            Err(Refusal::Revoked) => {
                run.state = RunState::Failed;
                Coordinator::CALLER_REVOKED.clone_into(&mut run.detail);
                run.ended = now_ms / 1000;
                let turn = Turn {
                    message: run.detail.clone(),
                    tokens: 0,
                    duration_ms: 0,
                    calls: Vec::new(),
                };
                let local = [
                    journal::put(format!("{}{task}", host::RUNS), &run)?,
                    journal::put(turn_key(task, &id), &turn)?,
                ];
                home.settle_revoked(&id, &local)
                    .map_err(|_| ReplicaError::Unreplicated)?;
                changed = true;
                continue;
            }
            Err(_) => return Err(ReplicaError::Unreplicated),
            Ok(()) => {}
        }
        let Some(event) = execution.events.last() else {
            continue;
        };
        let message = host::scrubbed(&event.report.summary);
        let turn = Turn {
            message,
            tokens: event.tokens,
            duration_ms: 0,
            calls: Vec::new(),
        };
        let mut updates = vec![
            journal::put(format!("{}{task}", host::RUNS), &run)?,
            journal::put(turn_key(task, &id), &turn)?,
        ];
        if let Some(origin) = origin(home, task)? {
            let parent = origin.parent;
            if execution.order.origin != parent {
                return Err(ReplicaError::Contested);
            }
            let mut report = event.report.clone();
            report.summary = turn.message;
            let data = report.framed();
            updates.push(journal::put(
                format!("inbox/{parent}/remote-{task}-{}", id.attempt_id.0),
                &data,
            )?);
            updates.push(journal::put(
                format!("{}{task}/{}", wake_prefix(&parent), id.attempt_id.0),
                &data,
            )?);
        }
        home.notify_parent(&id, &updates)
            .map_err(|_| ReplicaError::Unreplicated)?;
        changed = true;
    }
    for run in super::runs(home)? {
        if run.state == RunState::Done && !journal::keys(home, &wake_prefix(&run.task))?.is_empty()
        {
            super::queue_run(home, &run.task)?;
            changed = true;
        }
    }
    if changed {
        orbist_trace::event!("fleet.reconciled", "now_ms": now_ms);
    }
    Ok(())
}

pub(super) fn local_result(home: &Coordinator, run: &Run) -> Result<Vec<Change>, ReplicaError> {
    orbist_trace::skip!("Assemble parent wake and inbox entries for atomic local completion");
    let Some(link) = origin(home, &run.task)? else {
        return Ok(vec![]);
    };
    if home.check_caller(&run.task).is_err() {
        return Ok(vec![]);
    }
    let parent = link.parent;
    let position = super::turns(home, &run.task)?.len();
    let id = format!("local-{}-{position}", run.task);
    let body = orbist_remote::control::Report {
        scope: orbist_remote::control::RunScope {
            origin: parent.clone(),
            task: run.task.clone(),
            run: id.clone(),
            worker: home.identity().device_name.clone(),
        },
        sequence: 1,
        status: Status::Completed,
        summary: run.detail.clone(),
    }
    .framed();
    Ok(vec![
        journal::put(format!("inbox/{parent}/{id}"), &body)?,
        journal::put(format!("{}{id}", wake_prefix(&parent)), &body)?,
    ])
}

pub(super) fn follow_ups(
    home: &Coordinator,
    task: &str,
) -> Result<Vec<(String, String)>, ReplicaError> {
    orbist_trace::skip!("Read-only bounded list of queued follow-up messages");
    let mut messages = journal::entries(home, &wake_prefix(task))?;
    messages.sort_by(|(a, _), (b, _)| a.cmp(b));
    messages.truncate(8);
    Ok(messages)
}

pub(super) fn pending_prompt(task: &str) -> String {
    orbist_trace::skip!("Pure journal key formatter for pending prompts");
    format!("desktop/pending-prompt/{task}")
}

pub(super) fn begin(
    home: &mut Coordinator,
    run: &Run,
    messages: Vec<(String, String)>,
) -> Result<(), ReplicaError> {
    orbist_trace::event!("run.begun", "task": run.task, "messages": messages.len());
    let counter = format!("spending/turn/{}", run.task);
    let next = match journal::get::<u64>(home, &counter)? {
        Some(previous) => previous.checked_add(1).ok_or(ReplicaError::Contested)?,
        None => 0,
    };
    let mut changes = vec![
        journal::put(format!("{}{}", host::RUNS, run.task), run)?,
        journal::put(counter, &next)?,
    ];
    if messages.is_empty() {
        return records::commit(home, &changes);
    }
    let key = pending_prompt(&run.task);
    let mut pending: Vec<String> = journal::get(home, &key)?.unwrap_or_default();
    for (message, body) in messages {
        changes.push(journal::delete(message));
        pending.push(body);
    }
    changes.push(journal::put(key, &pending)?);
    records::commit(home, &changes)
}

#[test]
fn parent_hold_drains_then_releases_in_order() -> Result<(), Box<dyn std::error::Error>> {
    use orbist_protocol::{PeerIdentity, TailnetId};
    let folder = tempfile::tempdir()?;
    let store = orbist_store::Store::open(&folder.path().join("parent.redb"))?;
    let identity = PeerIdentity {
        node_key: NodeKey("node-1".into()),
        tailnet_id: TailnetId("tailnet-1".into()),
        device_name: "host".into(),
    };
    let mut home = Coordinator::restore(identity, ([100, 64, 0, 1], 4100).into(), store)?;
    let mut parent = Run::waiting("root");
    parent.state = RunState::Working;
    parent.account = "a".into();
    parent.provider = "claude".into();
    host::save(&mut home, &parent)?;
    execution::record_login(&mut super::Journal(&mut home), "a", "claude")?;
    execution::set_account_metric(&mut super::Journal(&mut home), "a", "metered", "true")?;
    let sample = execution::Reading {
        window: 1,
        remaining: 0,
        limit: None,
        resets_at: None,
        window_ms: None,
        percentage: false,
    };
    execution::apply_reading(
        &mut super::Journal(&mut home),
        "a",
        Ok(Some(sample)),
        host::now() * 1000,
    )?;
    for i in 1..=5 {
        let mut run = Run::waiting(&format!("t{i}"));
        if i <= 2 {
            run.state = RunState::Working;
        }
        host::save(&mut home, &run)?;
        commit(
            &mut home,
            journal::put(
                format!("{ORIGIN}{}", run.task),
                &Origin {
                    parent: "root".into(),
                    grants: vec![],
                },
            )?,
        )?;
    }
    let programs = execution::Programs::none();
    let setup = host::Setup {
        data: folder.path(),
        programs: &programs,
    };
    assert!(host::prepare_runs(&mut home, setup)?.is_empty());
    for i in 1..=5 {
        let run = host::run_of(&home, &format!("t{i}"))?.unwrap();
        if i <= 2 {
            assert_eq!(run.state, RunState::Working);
        } else {
            assert_eq!(run.detail, "Parent unavailable · root");
        }
    }
    execution::apply_reading(
        &mut super::Journal(&mut home),
        "a",
        Ok(Some(execution::Reading {
            window: 2,
            remaining: 1,
            ..sample
        })),
        host::now() * 1000,
    )?;
    assert_eq!(parent_hold(&mut home, "t3")?, None);
    let key = pending_prompt("root");
    commit(&mut home, journal::put(key.clone(), &vec!["result"; 5])?)?;
    assert!(
        parent_hold(&mut home, "t3")?
            .unwrap()
            .contains("5 unconsumed reports")
    );
    commit(&mut home, journal::delete(key))?;
    assert_eq!(parent_hold(&mut home, "t3")?, None);
    Ok(())
}

#[test]
fn installed_reference_prefers_only_approved_auto_profiles()
-> Result<(), Box<dyn std::error::Error>> {
    use orbist_protocol::{PeerIdentity, TailnetId};
    orbist_trace::skip!("Exercise device edits through acknowledged profile selection");
    let folder = tempfile::tempdir()?;
    let store = orbist_store::Store::open(&folder.path().join("reference.redb"))?;
    let node = NodeKey("worker".into());
    let identity = PeerIdentity {
        node_key: node.clone(),
        tailnet_id: TailnetId("team".into()),
        device_name: "worker".into(),
    };
    let mut home = Coordinator::restore(identity, ([100, 64, 0, 1], 4100).into(), store)?;
    let profile = Profile {
        project: 7,
        repository: "repo".into(),
        revision: 1,
        driver: "claude".into(),
        account: "system-claude".into(),
        grants: vec!["read".into()],
    };
    let preferred = Profile {
        account: "system-codex".into(),
        driver: "codex".into(),
        ..profile.clone()
    };
    let profiles = [
        profile,
        Profile {
            project: 8,
            ..preferred.clone()
        },
        Profile {
            repository: "other".into(),
            ..preferred.clone()
        },
        preferred,
    ];
    let choose = |settings: &DeviceSettings, mode| {
        candidate(
            &profiles,
            settings,
            &DeviceChoice::default(),
            ProjectId(7),
            "repo",
            mode,
        )
    };
    let pending = home.edit_device(&node, SettingKey::Reference, SettingValue::SystemCodex, 0)?;
    assert_eq!(choose(&pending, "Auto"), Some(&profiles[0]));
    home.settle_local_settings(pending.desired, None)?;
    let installed = home.device_settings(&node)?;
    assert_eq!(choose(&installed, "Auto"), Some(&profiles[3]));
    assert_eq!(
        choose(&installed, "Pinned:system-claude"),
        Some(&profiles[0])
    );
    assert_eq!(choose(&installed, "Pinned:missing"), None);
    let reset = home.edit_device(
        &node,
        SettingKey::Reference,
        SettingValue::Automatic,
        pending.desired,
    )?;
    home.settle_local_settings(reset.desired, None)?;
    assert_eq!(
        choose(&home.device_settings(&node)?, "Auto"),
        Some(&profiles[0])
    );
    let settings = home.device_settings(&node)?;
    let on_device = |harness: Option<&str>, account: Option<&str>, mode| {
        let device = DeviceChoice {
            harness: harness.map(str::to_owned),
            account: account.map(str::to_owned),
        };
        candidate(&profiles, &settings, &device, ProjectId(7), "repo", mode)
    };
    assert_eq!(on_device(Some("codex"), None, "Auto"), Some(&profiles[3]));
    assert_eq!(
        on_device(None, Some("system-codex"), "Auto"),
        Some(&profiles[3])
    );
    assert_eq!(on_device(Some("agy"), None, "Auto"), None);
    assert_eq!(
        on_device(Some("codex"), None, "Pinned:system-claude"),
        Some(&profiles[0])
    );
    Ok(())
}

#[test]
fn routing_cannot_relax_participation() {
    use Participation::{Automatic, ExplicitOnly, Paused};
    orbist_trace::skip!("Check worker routing policy precedence");
    let mut settings = DeviceSettings::default();
    for value in [SettingValue::Automatic, SettingValue::ExplicitOnly] {
        settings.installed.insert(SettingKey::Routing, value);
        assert_eq!(routing_mode(Paused, &settings), Paused);
        assert_eq!(routing_mode(ExplicitOnly, &settings), ExplicitOnly);
    }
    assert_eq!(routing_mode(Automatic, &settings), ExplicitOnly);
    settings
        .installed
        .insert(SettingKey::Routing, SettingValue::Automatic);
    assert_eq!(routing_mode(Automatic, &settings), Automatic);
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    fn directs__a_task_without_a_role_reaches_itself_and_its_children() {
        let own: bool = kani::any();
        let child: bool = kani::any();
        let reached = super::directs(own, child, false);
        assert_eq!(reached, own | child);
        kani::cover!(!reached);
    }

    #[kani::proof]
    fn covers__a_project_role_stays_in_its_project() {
        let project = NavigationTarget::Project(ProjectId(kani::any()));
        let other = NavigationTarget::Project(ProjectId(kani::any()));
        kani::assume(project != other);
        kani::cover!(project != other);
        assert!(!super::covers(None, project));
        assert!(!super::covers(Some(project), other));
        assert!(!super::covers(Some(project), NavigationTarget::Global));
        assert!(super::covers(Some(NavigationTarget::Global), other));
    }
}
