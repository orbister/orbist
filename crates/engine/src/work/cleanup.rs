use std::collections::BTreeSet;
use std::fmt;

use orbist_domain::tasks::TaskId;
use orbist_fleet::{Cleanup, ControlState, Coordinator, Identity, Job, Processes, ReplicaError};
use orbist_protocol::{DeviceControl, NodeKey, SessionCleanupOptions};
use orbist_store::Scope;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionCleanupInput {
    pub running: bool,
    pub pinned: bool,
    pub has_dependents: bool,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionCleanupPlan {
    pub stop_local_process: bool,
    pub queue_remote_stop: bool,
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
    Ok(SessionCleanupPlan {
        stop_local_process: opts.stop_process && !input.remote_offline,
        queue_remote_stop: opts.stop_process && input.remote_offline,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingRemoteCleanup {
    pub task: String,
    pub worker: String,
    pub request_id: String,
    pub stop_process: bool,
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

fn valid_task_id(task: &str) -> bool {
    orbist_trace::skip!("Pure task-id segment validator for exact journal key boundaries");
    !task.is_empty() && !task.contains('/')
}

fn all_task_history_keys(
    home: &Coordinator,
    task: &TaskId,
) -> Result<Vec<String>, ReplicaError> {
    orbist_trace::skip!("Collects all replicated keys owned by a single task");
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
    for (key, note) in journal::entries::<serde_json::Value>(home, "desktop/pinned_note/")? {
        if note.get("task").and_then(serde_json::Value::as_str) == Some(task.0.as_str()) {
            keys.insert(key);
        }
    }
    Ok(keys.into_iter().collect())
}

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
    let keys = all_task_history_keys(home, task)?;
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
        .count();
    let pinned = is_pinned(home, task)?;
    let has_dependents = has_dependents(home, task)?;
    Ok(TaskDeletionPreview {
        task: task.0.clone(),
        turns,
        desktop_turns,
        inbox_messages,
        checkpoints,
        records: keys.len(),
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
    let keys = all_task_history_keys(home, task)?;
    let count = keys.len();
    let changes: Vec<_> = keys.into_iter().map(journal::delete).collect();
    home.commit_with(None, &changes)
        .map_err(|_| ReplicaError::Unreplicated)?;
    orbist_trace::event!(
        "session.history_deleted",
        "task": task.0.clone(),
        "records": count,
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
        if let DeviceControl::CleanSession { task } = &controlled.order.action {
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
            orbist_trace::skip!("Another device control order is already in flight for this worker");
            return Ok(settled);
        }
    }

    let pending = pending_remote_session_cleanups(home, &worker.0)?;
    let mut dispatched = false;
    if let Some(mut next) = pending.into_iter().find(|item| item.stop_process) {
        let order_id = home.order_control(
            worker,
            DeviceControl::CleanSession {
                task: next.task.clone(),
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
        item.applied_at = Some(now);
        let change = journal::put(pending_remote_key(&item.worker, &item.task), &item)?;
        home.commit_with(None, &[change])
            .map_err(|_| ReplicaError::Unreplicated)?;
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

pub fn clean_task_session(
    home: &mut Coordinator,
    task: &TaskId,
    input: SessionCleanupInput,
    remote_worker: Option<&str>,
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

    if plan.queue_remote_stop || (plan.stop_local_process && remote_worker.is_some()) {
        let worker = remote_worker.unwrap_or("remote").to_owned();
        let entry = PendingRemoteCleanup {
            task: task.0.clone(),
            worker: worker.clone(),
            request_id: if request_id.is_empty() {
                format!("clean-{}-{now}", task.0)
            } else {
                request_id.to_owned()
            },
            stop_process: true,
            created_at: now,
            control_order_id: None,
            applied_at: None,
        };
        queue_remote_session_cleanup(home, &entry).map_err(|error| error.to_string())?;
        queued_remote = Some(worker);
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
        deleted_records = delete_task_history(home, task).map_err(|error| error.to_string())?;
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
            remote_offline: false,
            options: defaults(),
        });
        assert_eq!(
            plan,
            Ok(SessionCleanupPlan {
                stop_local_process: true,
                queue_remote_stop: false,
                forget_session: true,
                close_task: true,
                delete_history: false,
            })
        );
    }

    #[test]
    fn queues_remote_stop_when_remote_worker_is_offline() {
        let plan = plan_session_cleanup(SessionCleanupInput {
            running: false,
            pinned: false,
            has_dependents: false,
            remote_offline: true,
            options: defaults(),
        });
        assert_eq!(
            plan,
            Ok(SessionCleanupPlan {
                stop_local_process: false,
                queue_remote_stop: true,
                forget_session: true,
                close_task: true,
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
