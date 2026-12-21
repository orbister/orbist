use std::collections::BTreeSet;
use std::fmt;

use orbist_domain::tasks::TaskId;
use orbist_fleet::{Cleanup, ControlState, Coordinator, Identity, Job, Processes, ReplicaError};
use orbist_protocol::{DeviceControl, NodeKey, SessionCleanupOptions};
use orbist_store::{Change, Scope};
use serde::{Deserialize, Serialize};

use super::{blocked, crew::has_plan_dependents, is_pinned, retention};
use crate::journal;

const TARGET: &str = "cleanup/";
const PENDING_REMOTE: &str = "pending-cleanup/";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub machine: String,
    pub file: String,
}

fn key(target: &Target) -> String {
    format!("{TARGET}{}/{}", target.machine, target.file)
}

pub fn confirm_cleanup(home: &mut Coordinator, targets: &[Target]) -> Result<(), ReplicaError> {
    let changes = targets
        .iter()
        .map(|target| journal::put(key(target), target))
        .collect::<Result<Vec<_>, _>>()?;
    home.commit_with(None, &changes)
        .map_err(|_| ReplicaError::Unreplicated)
}

pub fn pending_cleanup(home: &Coordinator) -> Result<Vec<Target>, ReplicaError> {
    journal::list(home, TARGET)
}

pub fn settle_cleanup(home: &mut Coordinator, target: &Target) -> Result<(), ReplicaError> {
    home.commit_with(None, &[journal::delete(key(target))])
        .map_err(|_| ReplicaError::Unreplicated)
}

#[must_use]
pub fn task_job_scope(task: &str) -> String {
    orbist_trace::skip!("Pure registered-job scope builder for a task session");
    format!("task/{task}")
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionCleanupInput {
    pub running: bool,
    pub pinned: bool,
    pub has_dependents: bool,
    pub remote_assigned: bool,
    pub remote_offline: bool,
    pub options: SessionCleanupOptions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCleanupRefusal {
    TaskRunning,
    DeleteHistoryUnconfirmed,
    TaskPinned,
    TaskHasDependents,
    NothingSelected,
}

impl fmt::Display for SessionCleanupRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        orbist_trace::skip!("Pure display formatting for session cleanup refusal");
        match self {
            Self::TaskRunning => {
                f.write_str("Task is still running. Stop it before cleaning up its session.")
            }
            Self::DeleteHistoryUnconfirmed => {
                f.write_str("Confirm deleting the transcript and history before proceeding.")
            }
            Self::TaskPinned => {
                f.write_str("Task is pinned. Unpin it before deleting its transcript and history.")
            }
            Self::TaskHasDependents => f.write_str(
                "Other tasks depend on this task. Resolve those dependencies before deleting its history.",
            ),
            Self::NothingSelected => f.write_str("Choose at least one cleanup action."),
        }
    }
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionCleanupPlan {
    pub stop_local_process: bool,
    pub queue_remote_stop: bool,
    pub queue_remote_forget: bool,
    pub forget_session: bool,
    pub close_task: bool,
    pub delete_history: bool,
}

pub fn plan_session_cleanup(
    input: SessionCleanupInput,
) -> Result<SessionCleanupPlan, SessionCleanupRefusal> {
    orbist_trace::skip!("Pure eligibility decision for session cleanup");
    if input.running {
        return Err(SessionCleanupRefusal::TaskRunning);
    }
    let opts = input.options;
    if !opts.stop_process && !opts.forget_session && !opts.close_task && !opts.delete_history {
        return Err(SessionCleanupRefusal::NothingSelected);
    }
    if opts.delete_history {
        if !opts.delete_history_confirmed {
            return Err(SessionCleanupRefusal::DeleteHistoryUnconfirmed);
        }
        if input.pinned {
            return Err(SessionCleanupRefusal::TaskPinned);
        }
        if input.has_dependents {
            return Err(SessionCleanupRefusal::TaskHasDependents);
        }
    }
    let is_remote = input.remote_assigned || input.remote_offline;
    Ok(SessionCleanupPlan {
        stop_local_process: opts.stop_process && !is_remote,
        queue_remote_stop: opts.stop_process && is_remote,
        queue_remote_forget: opts.forget_session && is_remote,
        forget_session: opts.forget_session,
        close_task: opts.close_task && !opts.delete_history,
        delete_history: opts.delete_history,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessMatch {
    SkipOutOfScope,
    SkipInvalidPid,
    AlreadyExited,
    UnresolvedIdentityMismatch,
    Terminate,
}

#[must_use]
pub fn decide_registered_job(
    job: &Job,
    observed: Option<&Identity>,
    target_scope: &str,
) -> ProcessMatch {
    orbist_trace::skip!("Pure process-identity match decision for registered-job cleanup");
    if job.scope != target_scope {
        return ProcessMatch::SkipOutOfScope;
    }
    if job.pid == 0 {
        return ProcessMatch::SkipInvalidPid;
    }
    match observed {
        None => ProcessMatch::AlreadyExited,
        Some(running) if running == &job.identity => ProcessMatch::Terminate,
        Some(_) => ProcessMatch::UnresolvedIdentityMismatch,
    }
}

fn default_true() -> bool {
    orbist_trace::skip!("Serde default helper for additive remote cleanup flags");
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingRemoteCleanup {
    pub task: String,
    pub worker: String,
    pub request_id: String,
    pub stop_process: bool,
    #[serde(default = "default_true")]
    pub forget_session: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<String>,
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_order_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteCleanupAction {
    Queue,
    AlreadyQueued,
    AlreadyApplied,
}

#[must_use]
pub fn decide_remote_cleanup(
    existing: Option<&PendingRemoteCleanup>,
    incoming_request_id: &str,
) -> RemoteCleanupAction {
    orbist_trace::skip!("Pure deduplication decision for queued remote session cleanup");
    match existing {
        None => RemoteCleanupAction::Queue,
        Some(held) if held.applied_at.is_some() => {
            if !incoming_request_id.is_empty() && held.request_id == incoming_request_id {
                RemoteCleanupAction::AlreadyApplied
            } else {
                RemoteCleanupAction::Queue
            }
        }
        Some(_) => RemoteCleanupAction::AlreadyQueued,
    }
}

fn pending_remote_key(worker: &str, task: &str) -> String {
    orbist_trace::skip!("Pure key builder for pending remote cleanup");
    format!("{PENDING_REMOTE}{worker}/{task}")
}

pub fn has_dependents(home: &Coordinator, task: &TaskId) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only dependent check for session history deletion");
    Ok(!blocked(home, &task.0)?.is_empty() || has_plan_dependents(home, task)?)
}

pub fn is_pinned_for_cleanup(home: &Coordinator, task: &TaskId) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only pin and pinned-note check for session history deletion");
    if is_pinned(home, task)? {
        return Ok(true);
    }
    for (_, note) in journal::entries::<serde_json::Value>(home, "desktop/pinned_note/")? {
        if note.get("task").and_then(serde_json::Value::as_str) == Some(task.0.as_str()) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn valid_task_id(task: &str) -> bool {
    orbist_trace::skip!("Pure task-id segment validator for exact journal key boundaries");
    !task.is_empty() && !task.contains('/')
}

fn is_session_key(key: &str, task: &str) -> bool {
    orbist_trace::skip!("Pure filter identifying provider-session state keys for a task");
    key == format!("agent-session/{task}")
        || key == format!("generation/{task}")
        || key == format!("desktop/restart/{task}")
        || key == format!("desktop/restore/{task}")
        || key == format!("desktop/checkpoint-lag/{task}")
        || key.starts_with(&format!("mail/{task}/"))
}

fn task_checkpoint_scope_keys(
    home: &Coordinator,
    task: &TaskId,
) -> Result<Vec<String>, ReplicaError> {
    orbist_trace::skip!("Collects Scope::Checkpoints keys owned by a single task");
    if !valid_task_id(&task.0) {
        return Ok(Vec::new());
    }
    let mut attempts = BTreeSet::new();
    attempts.insert(task.0.clone());
    for (attempt, _) in home.assignments() {
        if attempt.task_id == *task && !attempt.attempt_id.0.is_empty() {
            attempts.insert(attempt.attempt_id.0.clone());
        }
    }
    let mut keys = BTreeSet::new();
    for record in home.records(Scope::Checkpoints)? {
        if attempts.iter().any(|attempt| {
            record.key == *attempt
                || record
                    .key
                    .strip_prefix(attempt)
                    .is_some_and(|rest| rest.starts_with('@'))
        }) {
            keys.insert(record.key);
        }
    }
    Ok(keys.into_iter().collect())
}

fn all_task_history_keys(
    home: &Coordinator,
    task: &TaskId,
    include_session: bool,
) -> Result<Vec<String>, ReplicaError> {
    orbist_trace::skip!("Collects all replicated engine keys owned by a single task");
    if !valid_task_id(&task.0) {
        return Ok(Vec::new());
    }
    let existing: BTreeSet<String> = home
        .records(Scope::Engine)?
        .into_iter()
        .map(|record| record.key)
        .collect();
    let mut keys = BTreeSet::new();
    for key in retention::task_history_keys(home, task)? {
        if existing.contains(&key) {
            keys.insert(key);
        }
    }
    let exact = [
        format!("desktop/run/{}", task.0),
        format!("desktop/restart/{}", task.0),
        format!("desktop/restore/{}", task.0),
        format!("desktop/checkpoint-lag/{}", task.0),
        format!("desktop/pending-prompt/{}", task.0),
        format!("desktop/task_needs/{}", task.0),
        format!("agent-session/{}", task.0),
        format!("generation/{}", task.0),
        format!("inbox-cursor/{}", task.0),
        format!("evidence/{}", task.0),
        format!("criteria/{}", task.0),
        format!("checkpoint/{}", task.0),
        format!("retry-limit/{}", task.0),
        format!("route-job/{}", task.0),
        format!("long-job/{}", task.0),
    ];
    for key in exact {
        if existing.contains(&key) {
            keys.insert(key);
        }
    }
    let prefixes = [
        format!("desktop/turn/{}/", task.0),
        format!("desktop/rewound/{}/", task.0),
        format!("checkpoint/{}/", task.0),
    ];
    for prefix in prefixes {
        for key in journal::keys(home, &prefix)? {
            keys.insert(key);
        }
    }
    if !include_session {
        keys.retain(|key| !is_session_key(key, &task.0));
    }
    Ok(keys.into_iter().collect())
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskDeletionPreview {
    pub task: String,
    pub turns: usize,
    pub desktop_turns: usize,
    pub inbox_messages: usize,
    pub checkpoints: usize,
    pub records: usize,
    pub pinned: bool,
    pub has_dependents: bool,
    pub running: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_worker: Option<String>,
    pub remote_offline: bool,
}

pub fn preview_task_deletion(
    home: &Coordinator,
    task: &TaskId,
    running: bool,
    remote_worker: Option<String>,
    remote_offline: bool,
) -> Result<TaskDeletionPreview, ReplicaError> {
    orbist_trace::skip!("Read-only preview of records affected by session cleanup");
    let keys = all_task_history_keys(home, task, true)?;
    let checkpoint_scope_keys = task_checkpoint_scope_keys(home, task)?;
    let turns = keys.iter().filter(|k| k.starts_with("turn/")).count();
    let desktop_turns = keys
        .iter()
        .filter(|k| k.starts_with(&format!("desktop/turn/{}/", task.0)))
        .count();
    let inbox_messages = keys
        .iter()
        .filter(|k| {
            k.starts_with(&format!("inbox/{}/", task.0))
                || k.starts_with(&format!("mail/{}/", task.0))
        })
        .count();
    let checkpoint_exact = format!("checkpoint/{}", task.0);
    let checkpoint_prefix = format!("checkpoint/{}/", task.0);
    let checkpoints = keys
        .iter()
        .filter(|k| *k == &checkpoint_exact || k.starts_with(&checkpoint_prefix))
        .count()
        + checkpoint_scope_keys.len();
    let pinned = is_pinned_for_cleanup(home, task)?;
    let has_dependents = has_dependents(home, task)?;
    Ok(TaskDeletionPreview {
        task: task.0.clone(),
        turns,
        desktop_turns,
        inbox_messages,
        checkpoints,
        records: keys.len() + checkpoint_scope_keys.len(),
        pinned,
        has_dependents,
        running,
        remote_worker,
        remote_offline,
    })
}

pub fn forget_task_session(home: &mut Coordinator, task: &TaskId) -> Result<bool, ReplicaError> {
    let session_key = format!("agent-session/{}", task.0);
    let restart_key = format!("desktop/restart/{}", task.0);
    let restore_key = format!("desktop/restore/{}", task.0);
    let lag_key = format!("desktop/checkpoint-lag/{}", task.0);
    let had_session = journal::get::<serde_json::Value>(home, &session_key)?.is_some()
        || journal::get::<serde_json::Value>(home, &restart_key)?.is_some();
    let next_generation = super::generation(home, task)? + 1;
    let mut changes = vec![
        journal::delete(session_key),
        journal::delete(restart_key),
        journal::delete(restore_key),
        journal::delete(lag_key),
        journal::put(format!("generation/{}", task.0), &next_generation)?,
    ];
    for key in journal::keys(home, &format!("mail/{}/", task.0))? {
        changes.push(journal::delete(key));
    }
    home.commit_with(None, &changes)
        .map_err(|_| ReplicaError::Unreplicated)?;
    super::turns::expire_session(&mut crate::desktop::Journal(home), task)?;
    orbist_trace::event!(
        "session.forgotten",
        "task": task.0.clone(),
        "had_session": had_session,
        "generation": next_generation,
    );
    Ok(had_session)
}

pub fn delete_task_history(home: &mut Coordinator, task: &TaskId) -> Result<usize, ReplicaError> {
    orbist_trace::skip!("Delegates to delete_task_history_with_session including session records");
    delete_task_history_with_session(home, task, true)
}

fn delete_task_history_with_session(
    home: &mut Coordinator,
    task: &TaskId,
    include_session: bool,
) -> Result<usize, ReplicaError> {
    let engine_keys = all_task_history_keys(home, task, include_session)?;
    let checkpoint_keys = task_checkpoint_scope_keys(home, task)?;
    let count = engine_keys.len() + checkpoint_keys.len();
    let mut changes: Vec<Change> = engine_keys.into_iter().map(journal::delete).collect();
    for key in checkpoint_keys {
        changes.push(Change::Delete {
            scope: Scope::Checkpoints,
            key,
        });
    }
    if !changes.is_empty() {
        home.commit_with(None, &changes)
            .map_err(|_| ReplicaError::Unreplicated)?;
    }
    if include_session {
        super::turns::expire_session(&mut crate::desktop::Journal(home), task)?;
    }
    orbist_trace::event!(
        "session.history_deleted",
        "task": task.0.clone(),
        "records": count,
        "include_session": include_session,
    );
    Ok(count)
}

pub fn queue_remote_session_cleanup(
    home: &mut Coordinator,
    entry: &PendingRemoteCleanup,
) -> Result<bool, ReplicaError> {
    let storage_key = pending_remote_key(&entry.worker, &entry.task);
    let existing = journal::get::<PendingRemoteCleanup>(home, &storage_key)?;
    let action = decide_remote_cleanup(existing.as_ref(), &entry.request_id);
    let queued = action == RemoteCleanupAction::Queue;
    if queued {
        let change = journal::put(storage_key, entry)?;
        home.commit_with(None, &[change])
            .map_err(|_| ReplicaError::Unreplicated)?;
    }
    orbist_trace::event!(
        "session.cleanup_queued_remote",
        "task": entry.task.clone(),
        "worker": entry.worker.clone(),
        "queued": queued,
    );
    Ok(queued)
}

pub fn pending_remote_session_cleanups(
    home: &Coordinator,
    worker: &str,
) -> Result<Vec<PendingRemoteCleanup>, ReplicaError> {
    orbist_trace::skip!("Read-only listing of pending remote cleanups for a worker");
    let prefix = format!("{PENDING_REMOTE}{worker}/");
    Ok(journal::list::<PendingRemoteCleanup>(home, &prefix)?
        .into_iter()
        .filter(|item| item.applied_at.is_none())
        .collect())
}

pub fn dispatch_pending_remote_cleanups(
    home: &mut Coordinator,
    worker: &NodeKey,
    now: u64,
) -> Result<Vec<String>, ReplicaError> {
    let mut settled = Vec::new();
    let control = home.control(worker)?;
    if let Some(controlled) = &control {
        if let DeviceControl::CleanSession { task, .. } = &controlled.order.action {
            match &controlled.state {
                ControlState::Done => {
                    let key = pending_remote_key(&worker.0, task);
                    if let Some(mut item) = journal::get::<PendingRemoteCleanup>(home, &key)?
                        && item.applied_at.is_none()
                        && (item.control_order_id == Some(controlled.order.id)
                            || item.control_order_id.is_none())
                    {
                        item.applied_at = Some(now);
                        let change = journal::put(key, &item)?;
                        home.commit_with(None, &[change])
                            .map_err(|_| ReplicaError::Unreplicated)?;
                        settled.push(task.clone());
                    }
                }
                ControlState::Waiting | ControlState::Sent => {
                    orbist_trace::skip!("A remote session cleanup order is already in flight");
                    return Ok(settled);
                }
                ControlState::Failed(_) => {}
            }
        } else if matches!(controlled.state, ControlState::Waiting | ControlState::Sent) {
            orbist_trace::skip!(
                "Another device control order is already in flight for this worker"
            );
            return Ok(settled);
        }
    }

    let pending = pending_remote_session_cleanups(home, &worker.0)?;
    let mut dispatched = false;
    if let Some(mut next) = pending
        .into_iter()
        .find(|item| item.stop_process || item.forget_session)
    {
        let order_id = home.order_control(
            worker,
            DeviceControl::CleanSession {
                task: next.task.clone(),
                stop_process: next.stop_process,
                forget_session: next.forget_session,
                attempt: next.attempt.clone(),
            },
        )?;
        next.control_order_id = Some(order_id);
        let change = journal::put(pending_remote_key(&next.worker, &next.task), &next)?;
        home.commit_with(None, &[change])
            .map_err(|_| ReplicaError::Unreplicated)?;
        dispatched = true;
    }

    if !settled.is_empty() || dispatched {
        orbist_trace::event!(
            "session.cleanup_remote_dispatched",
            "worker": worker.0.as_str(),
            "settled": settled.len(),
            "dispatched": dispatched,
        );
    } else {
        orbist_trace::skip!("No pending remote session cleanups to dispatch or settle");
    }
    Ok(settled)
}

pub fn apply_pending_remote_cleanups(
    home: &mut Coordinator,
    worker: &str,
    processes: &mut impl Processes,
    now: u64,
) -> Result<Vec<(String, Cleanup)>, ReplicaError> {
    let pending = pending_remote_session_cleanups(home, worker)?;
    let mut applied = Vec::new();
    for mut item in pending {
        let cleanup = if item.stop_process {
            orbist_fleet::cleanup_jobs(
                &mut crate::desktop::Journal(home),
                processes,
                &task_job_scope(&item.task),
            )?
        } else {
            Cleanup::default()
        };
        if cleanup.unresolved.is_empty() {
            item.applied_at = Some(now);
            let change = journal::put(pending_remote_key(&item.worker, &item.task), &item)?;
            home.commit_with(None, &[change])
                .map_err(|_| ReplicaError::Unreplicated)?;
        }
        applied.push((item.task, cleanup));
    }
    orbist_trace::event!(
        "session.cleanup_remote_applied",
        "worker": worker,
        "count": applied.len(),
    );
    Ok(applied)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionCleanupOutcome {
    pub task: String,
    pub stopped_pids: Vec<u32>,
    pub unresolved_pids: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued_remote: Option<String>,
    pub session_forgotten: bool,
    pub closed: bool,
    pub history_deleted: bool,
    pub deleted_records: usize,
}

#[allow(clippy::too_many_arguments)]
pub fn clean_task_session(
    home: &mut Coordinator,
    task: &TaskId,
    input: SessionCleanupInput,
    remote_worker: Option<&str>,
    remote_attempt: Option<&str>,
    request_id: &str,
    now: u64,
    processes: &mut impl Processes,
) -> Result<SessionCleanupOutcome, String> {
    if !valid_task_id(&task.0) {
        return Err("Invalid task ID.".to_owned());
    }
    let plan = plan_session_cleanup(input).map_err(|refusal| refusal.to_string())?;
    let mut stopped_pids = Vec::new();
    let mut unresolved_pids = Vec::new();
    let mut queued_remote = None;

    if plan.queue_remote_stop || plan.queue_remote_forget {
        let Some(worker) = remote_worker.filter(|worker| !worker.is_empty()) else {
            return Err("Missing remote worker identity for remote session cleanup.".to_owned());
        };
        let entry = PendingRemoteCleanup {
            task: task.0.clone(),
            worker: worker.to_owned(),
            request_id: if request_id.is_empty() {
                format!("clean-{}-{now}", task.0)
            } else {
                request_id.to_owned()
            },
            stop_process: plan.queue_remote_stop,
            forget_session: plan.queue_remote_forget,
            attempt: remote_attempt
                .filter(|attempt| !attempt.is_empty())
                .map(str::to_owned),
            created_at: now,
            control_order_id: None,
            applied_at: None,
        };
        let queued =
            queue_remote_session_cleanup(home, &entry).map_err(|error| error.to_string())?;
        if queued
            || pending_remote_session_cleanups(home, worker)
                .map_err(|error| error.to_string())?
                .iter()
                .any(|item| item.task == task.0)
        {
            queued_remote = Some(worker.to_owned());
        }
    } else if plan.stop_local_process {
        let cleanup = orbist_fleet::cleanup_jobs(
            &mut crate::desktop::Journal(home),
            processes,
            &task_job_scope(&task.0),
        )
        .map_err(|error| error.to_string())?;
        stopped_pids = cleanup.terminated;
        unresolved_pids = cleanup.unresolved;
    }

    let mut session_forgotten = false;
    if plan.forget_session && !plan.delete_history {
        forget_task_session(home, task).map_err(|error| error.to_string())?;
        session_forgotten = true;
    }

    let mut closed = false;
    if plan.close_task {
        retention::close_task(home, task, now).map_err(|refusal| format!("{refusal:?}"))?;
        closed = true;
    }

    let mut history_deleted = false;
    let mut deleted_records = 0;
    if plan.delete_history {
        deleted_records = delete_task_history_with_session(home, task, plan.forget_session)
            .map_err(|error| error.to_string())?;
        history_deleted = true;
        session_forgotten = plan.forget_session;
    }

    orbist_trace::event!(
        "session.cleaned",
        "task": task.0.clone(),
        "stopped": stopped_pids.len(),
        "unresolved": unresolved_pids.len(),
        "queued_remote": queued_remote.is_some(),
        "forgotten": session_forgotten,
        "closed": closed,
        "deleted_history": history_deleted,
    );

    Ok(SessionCleanupOutcome {
        task: task.0.clone(),
        stopped_pids,
        unresolved_pids,
        queued_remote,
        session_forgotten,
        closed,
        history_deleted,
        deleted_records,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> SessionCleanupOptions {
        SessionCleanupOptions::default()
    }

    #[test]
    fn refuses_running_task_regardless_of_options() {
        let res = plan_session_cleanup(SessionCleanupInput {
            running: true,
            pinned: false,
            has_dependents: false,
            remote_assigned: false,
            remote_offline: false,
            options: defaults(),
        });
        assert_eq!(res, Err(SessionCleanupRefusal::TaskRunning));
    }

    #[test]
    fn refuses_history_deletion_without_confirmation_or_when_pinned_or_depended_on() {
        let unconfirmed = SessionCleanupOptions {
            delete_history: true,
            delete_history_confirmed: false,
            ..defaults()
        };
        assert_eq!(
            plan_session_cleanup(SessionCleanupInput {
                running: false,
                pinned: false,
                has_dependents: false,
                remote_assigned: false,
                remote_offline: false,
                options: unconfirmed,
            }),
            Err(SessionCleanupRefusal::DeleteHistoryUnconfirmed)
        );

        let confirmed = SessionCleanupOptions {
            delete_history: true,
            delete_history_confirmed: true,
            ..defaults()
        };
        assert_eq!(
            plan_session_cleanup(SessionCleanupInput {
                running: false,
                pinned: true,
                has_dependents: false,
                remote_assigned: false,
                remote_offline: false,
                options: confirmed,
            }),
            Err(SessionCleanupRefusal::TaskPinned)
        );
        assert_eq!(
            plan_session_cleanup(SessionCleanupInput {
                running: false,
                pinned: false,
                has_dependents: true,
                remote_assigned: false,
                remote_offline: false,
                options: confirmed,
            }),
            Err(SessionCleanupRefusal::TaskHasDependents)
        );
    }

    #[test]
    fn allows_cleanup_for_pinned_or_depended_on_task_when_history_is_kept() {
        let plan = plan_session_cleanup(SessionCleanupInput {
            running: false,
            pinned: true,
            has_dependents: true,
            remote_assigned: false,
            remote_offline: false,
            options: defaults(),
        });
        assert_eq!(
            plan,
            Ok(SessionCleanupPlan {
                stop_local_process: true,
                queue_remote_stop: false,
                queue_remote_forget: false,
                forget_session: true,
                close_task: true,
                delete_history: false,
            })
        );
    }

    #[test]
    fn queues_remote_cleanup_for_online_and_offline_remote_workers_and_never_signals_local() {
        let offline = plan_session_cleanup(SessionCleanupInput {
            running: false,
            pinned: false,
            has_dependents: false,
            remote_assigned: true,
            remote_offline: true,
            options: defaults(),
        });
        assert_eq!(
            offline,
            Ok(SessionCleanupPlan {
                stop_local_process: false,
                queue_remote_stop: true,
                queue_remote_forget: true,
                forget_session: true,
                close_task: true,
                delete_history: false,
            })
        );

        let online_forget_only = plan_session_cleanup(SessionCleanupInput {
            running: false,
            pinned: false,
            has_dependents: false,
            remote_assigned: true,
            remote_offline: false,
            options: SessionCleanupOptions {
                stop_process: false,
                forget_session: true,
                close_task: false,
                delete_history: false,
                delete_history_confirmed: false,
            },
        });
        assert_eq!(
            online_forget_only,
            Ok(SessionCleanupPlan {
                stop_local_process: false,
                queue_remote_stop: false,
                queue_remote_forget: true,
                forget_session: true,
                close_task: false,
                delete_history: false,
            })
        );
    }

    #[test]
    fn registered_job_matching_requires_exact_scope_pid_and_identity() {
        let id = Identity {
            started: 42,
            command: "claude".into(),
        };
        let job = Job {
            pid: 9001,
            identity: id.clone(),
            scope: "task/t-1".into(),
        };
        assert_eq!(
            decide_registered_job(&job, Some(&id), "task/t-1"),
            ProcessMatch::Terminate
        );
        assert_eq!(
            decide_registered_job(&job, Some(&id), "task/t-2"),
            ProcessMatch::SkipOutOfScope
        );
        assert_eq!(
            decide_registered_job(&job, None, "task/t-1"),
            ProcessMatch::AlreadyExited
        );
        let reused = Identity {
            started: 99,
            command: "claude".into(),
        };
        assert_eq!(
            decide_registered_job(&job, Some(&reused), "task/t-1"),
            ProcessMatch::UnresolvedIdentityMismatch
        );
    }

    #[test]
    fn remote_cleanup_deduplicates_queued_and_applied_requests() {
        let pending = PendingRemoteCleanup {
            task: "t-1".into(),
            worker: "worker-a".into(),
            request_id: "req-1".into(),
            stop_process: true,
            forget_session: true,
            attempt: Some("att-1".into()),
            created_at: 100,
            control_order_id: None,
            applied_at: None,
        };
        assert_eq!(
            decide_remote_cleanup(None, "req-1"),
            RemoteCleanupAction::Queue
        );
        assert_eq!(
            decide_remote_cleanup(Some(&pending), "req-1"),
            RemoteCleanupAction::AlreadyQueued
        );
        let applied = PendingRemoteCleanup {
            applied_at: Some(200),
            ..pending
        };
        assert_eq!(
            decide_remote_cleanup(Some(&applied), "req-1"),
            RemoteCleanupAction::AlreadyApplied
        );
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    #[kani::proof]
    fn verify_plan_session_cleanup_eligibility() {
        orbist_trace::skip!("Bounded Kani proof harness; never runs in production");
        let options = SessionCleanupOptions {
            stop_process: kani::any(),
            forget_session: kani::any(),
            close_task: kani::any(),
            delete_history: kani::any(),
            delete_history_confirmed: kani::any(),
        };
        let input = SessionCleanupInput {
            running: kani::any(),
            pinned: kani::any(),
            has_dependents: kani::any(),
            remote_assigned: kani::any(),
            remote_offline: kani::any(),
            options,
        };
        let any_option = options.stop_process
            || options.forget_session
            || options.close_task
            || options.delete_history;
        let is_remote = input.remote_assigned || input.remote_offline;

        let result = plan_session_cleanup(input);
        match result {
            Err(SessionCleanupRefusal::TaskRunning) => {
                assert!(input.running);
                kani::cover!(true, "running task refused");
            }
            Err(SessionCleanupRefusal::NothingSelected) => {
                assert!(!input.running && !any_option);
                kani::cover!(true, "empty selection refused");
            }
            Err(SessionCleanupRefusal::DeleteHistoryUnconfirmed) => {
                assert!(
                    !input.running && options.delete_history && !options.delete_history_confirmed
                );
                kani::cover!(true, "unconfirmed history deletion refused");
            }
            Err(SessionCleanupRefusal::TaskPinned) => {
                assert!(
                    !input.running
                        && options.delete_history
                        && options.delete_history_confirmed
                        && input.pinned
                );
                kani::cover!(true, "pinned history deletion refused");
            }
            Err(SessionCleanupRefusal::TaskHasDependents) => {
                assert!(
                    !input.running
                        && options.delete_history
                        && options.delete_history_confirmed
                        && !input.pinned
                        && input.has_dependents
                );
                kani::cover!(true, "depended-on history deletion refused");
            }
            Ok(plan) => {
                assert!(!input.running);
                assert!(any_option);
                assert_eq!(plan.stop_local_process, options.stop_process && !is_remote);
                assert_eq!(plan.queue_remote_stop, options.stop_process && is_remote);
                assert_eq!(
                    plan.queue_remote_forget,
                    options.forget_session && is_remote
                );
                if is_remote {
                    assert!(!plan.stop_local_process);
                }
                assert_eq!(plan.forget_session, options.forget_session);
                assert_eq!(plan.delete_history, options.delete_history);
                assert_eq!(
                    plan.close_task,
                    options.close_task && !options.delete_history
                );
                if plan.delete_history {
                    assert!(options.delete_history_confirmed);
                    assert!(!input.pinned);
                    assert!(!input.has_dependents);
                    assert!(!plan.close_task);
                }
                kani::cover!(
                    input.remote_offline && options.stop_process,
                    "offline remote stop queued"
                );
                kani::cover!(
                    input.pinned && !options.delete_history,
                    "pinned non-destructive cleanup allowed"
                );
                kani::cover!(
                    input.has_dependents && !options.delete_history,
                    "depended-on non-destructive cleanup allowed"
                );
                kani::cover!(
                    plan.delete_history,
                    "confirmed eligible history deletion allowed"
                );
            }
        }
    }
}
