use orbist_domain::tasks::TaskId;
use orbist_fleet::{Coordinator, ReplicaError};
use orbist_protocol::Refusal;
use serde::{Deserialize, Serialize};

use crate::journal;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Trail {
    task: String,
    criteria: Vec<String>,
    #[serde(default)]
    waived: bool,
    checks: Vec<String>,
    #[serde(default)]
    command: Option<(u64, usize)>,
    #[serde(default)]
    verified_check: bool,
    intended: Option<String>,
    spec: Option<String>,
    finished: bool,
    #[serde(default)]
    verified_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resume {
    Edit,
    Verify,
    Finish,
    Nothing,
}

const PREFIX: &str = "evidence/";

fn key(task: &TaskId) -> String {
    format!("{PREFIX}{}", task.0)
}

fn trail(home: &Coordinator, task: &TaskId) -> Result<Trail, ReplicaError> {
    Ok(journal::get(home, &key(task))?.unwrap_or_else(|| Trail {
        task: task.0.clone(),
        ..Trail::default()
    }))
}

fn update(
    home: &mut Coordinator,
    task: &TaskId,
    change: impl FnOnce(&mut Trail),
) -> Result<(), Refusal> {
    let mut current = trail(home, task).map_err(|_| Refusal::StorageUnavailable)?;
    change(&mut current);
    let change = journal::put(key(task), &current).map_err(|_| Refusal::StorageUnavailable)?;
    home.commit_with(None, &[change])
}

pub(crate) fn definition(
    home: &Coordinator,
    task: &TaskId,
    criterion: &str,
    delegated: bool,
) -> Result<orbist_store::Change, ReplicaError> {
    orbist_trace::skip!("The intake or delegation commit records the definition");
    let mut current = trail(home, task)?;
    current.waived = delegated && criterion == "No automated check";
    current.criteria = vec![criterion.to_owned()];
    journal::put(key(task), &current)
}

pub(super) fn checkpoint_criteria(
    journal: &impl orbist_fleet::Durable,
    task: &TaskId,
) -> Result<Vec<String>, ReplicaError> {
    orbist_trace::skip!("Read-only copy for turn checkpoint");
    Ok(journal::read::<Trail>(journal, &key(task))?
        .unwrap_or_default()
        .criteria)
}

pub fn require(home: &mut Coordinator, task: &TaskId, criterion: &str) -> Result<(), Refusal> {
    update(home, task, |trail| {
        trail.criteria.push(criterion.to_owned());
    })
}

pub fn criteria(home: &Coordinator, task: &TaskId) -> Result<Vec<String>, ReplicaError> {
    Ok(trail(home, task)?.criteria)
}

pub fn intend_edit(home: &mut Coordinator, task: &TaskId, digest: &str) -> Result<(), Refusal> {
    update(home, task, |trail| trail.intended = Some(digest.to_owned()))
}

pub fn record_check(home: &mut Coordinator, task: &TaskId, result: &str) -> Result<(), Refusal> {
    orbist_trace::skip!("Trusted check recorded by the verification workflow");
    update(home, task, |trail| {
        trail.command = None;
        trail.verified_check = result == "passed";
        trail.checks.push(result.to_owned());
    })
}

fn passes(succeeded: bool, designated: bool, same_command: bool) -> bool {
    orbist_trace::skip!("Pure check decision over the latest recorded command");
    succeeded && designated && same_command
}

fn success(
    home: &Coordinator,
    task: &TaskId,
    check: Option<&str>,
) -> Result<Option<(u64, usize)>, Refusal> {
    orbist_trace::skip!("Read-only lookup of the latest command in this task generation");
    let record = super::command_record(home, task).map_err(|_| Refusal::StorageUnavailable)?;
    let generation = super::generation(home, task).map_err(|_| Refusal::StorageUnavailable)?;
    let latest = record.last_success.filter(|(run, _)| *run == generation);
    if let Some(text) = check {
        let criteria = trail(home, task)
            .map_err(|_| Refusal::StorageUnavailable)?
            .criteria;
        let claim = text.trim();
        let designated = !claim.is_empty() && criteria.iter().any(|named| named.trim() == claim);
        let same = record.last_command == Some(super::tools::command_digest(claim));
        if !passes(latest.is_some(), designated, same) {
            return Ok(None);
        }
    }
    Ok(latest)
}

pub fn report_evidence(
    home: &mut Coordinator,
    task: &TaskId,
    criterion: Option<&str>,
    check: Option<&str>,
    agent: bool,
) -> Result<(), Refusal> {
    let command = check
        .map(|text| success(home, task, Some(text)))
        .transpose()?
        .flatten();
    let matched = command.is_some();
    orbist_trace::event!("task.evidence_reported", "task": task.0, "matched": matched);
    update(home, task, |trail| {
        trail.command = command;
        for text in criterion.into_iter().chain(check) {
            trail.checks.push(if agent {
                format!("Reported by agent: {text}")
            } else {
                text.to_owned()
            });
        }
    })
}

#[cfg(kani)]
#[kani::proof]
fn only_designated_successes_pass() {
    orbist_trace::skip!("Bounded command evidence policy");
    let (ok, designated, same) = (kani::any(), kani::any(), kani::any());
    assert_eq!(passes(ok, designated, same), ok && designated && same);
    assert!(!passes(ok, false, same));
}

pub fn finish_task(
    home: &mut Coordinator,
    task: &TaskId,
    spec: Option<&str>,
) -> Result<(), Refusal> {
    orbist_trace::event!("task.finish_requested", "task": task.0);
    update(home, task, |trail| {
        trail.spec = spec.map(str::to_owned);
        if !trail.finished {
            trail.verified_ms = journal::recorded_ms();
        }
        trail.finished = true;
    })
}

pub fn finish_verified(home: &mut Coordinator, tasks: &[TaskId]) -> Result<Vec<TaskId>, Refusal> {
    let mut verified = Vec::new();
    for task in tasks {
        orbist_trace::event!("task.verification_requested","task":task.0);
        let current = trail(home, task).map_err(|_| Refusal::StorageUnavailable)?;
        if current.criteria.iter().any(|c| !c.trim().is_empty())
            && (current.verified_check
                || (current.command.is_some() && current.command == success(home, task, None)?)
                || current.waived)
        {
            finish_task(home, task, None)?;
            verified.push(task.clone());
        }
    }
    Ok(verified)
}

pub fn evidence(home: &Coordinator, task: &TaskId) -> Result<Vec<String>, ReplicaError> {
    let trail = trail(home, task)?;
    Ok(trail
        .criteria
        .into_iter()
        .chain(trail.checks)
        .chain(trail.spec)
        .collect())
}

pub(crate) fn verified_ms(home: &Coordinator, task: &TaskId) -> Result<Option<u64>, ReplicaError> {
    orbist_trace::skip!("Read-only verification timestamp for corpus export");
    Ok(trail(home, task)?.verified_ms)
}

pub fn finished_tasks(home: &Coordinator) -> Result<Vec<String>, ReplicaError> {
    Ok(journal::list::<Trail>(home, PREFIX)?
        .into_iter()
        .filter(|trail| trail.finished)
        .map(|trail| trail.task)
        .collect())
}

pub fn resume_point(
    home: &Coordinator,
    task: &TaskId,
    present: Option<&str>,
) -> Result<Resume, ReplicaError> {
    let trail = trail(home, task)?;
    Ok(if trail.finished {
        Resume::Nothing
    } else if trail.intended.as_deref() != present {
        Resume::Edit
    } else if trail.checks.is_empty() {
        Resume::Verify
    } else {
        Resume::Finish
    })
}
