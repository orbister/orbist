use orbist_domain::tasks::TaskId;
use orbist_fleet::{Coordinator, ReplicaError};
use orbist_protocol::Refusal;
use orbist_store::{Change, Export};

use super::{Task, Turn, blocked};
use crate::{execution::Scrubber, journal};

const HISTORY: [&str; 6] = [
    "sequence/",
    "task/",
    "turn/",
    "inbox/",
    "resumed/",
    "blocked/",
];

fn pinned_key(task: &TaskId) -> String {
    format!("pinned/{}", task.0)
}

fn closed_key(task: &TaskId) -> String {
    format!("closed/{}", task.0)
}

fn delivered_key(task: &TaskId) -> String {
    orbist_trace::skip!("Pure key for the delivery timestamp");
    format!("delivered/{}", task.0)
}

fn mark<V: serde::Serialize>(
    home: &mut Coordinator,
    key: String,
    value: &V,
) -> Result<(), Refusal> {
    let change = journal::put(key, value).map_err(|_| Refusal::StorageUnavailable)?;
    home.commit_with(None, &[change])
}

pub fn pin_task(home: &mut Coordinator, task: &TaskId) -> Result<(), Refusal> {
    mark(home, pinned_key(task), &true)
}

pub fn close_task(home: &mut Coordinator, task: &TaskId, at: u64) -> Result<(), Refusal> {
    orbist_trace::event!("work.task_closed", "task": task.0.clone());
    mark(home, closed_key(task), &at)
}

pub fn reopen_task(home: &mut Coordinator, task: &TaskId) -> Result<(), Refusal> {
    orbist_trace::event!("work.task_reopened", "task": task.0.clone());
    home.commit_with(None, &[journal::delete(closed_key(task))])
}

pub fn is_closed(home: &Coordinator, task: &TaskId) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only closed-task lookup");
    Ok(journal::get::<u64>(home, &closed_key(task))?.is_some())
}

pub fn mark_delivered(home: &mut Coordinator, task: &TaskId, at: u64) -> Result<(), Refusal> {
    orbist_trace::event!("work.delivered_marked", "task": task.0.clone());
    mark(home, delivered_key(task), &at)
}

pub fn finished_at(home: &Coordinator, task: &TaskId) -> Result<Option<u64>, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of the recorded close or delivery time");
    let closed = journal::get::<u64>(home, &closed_key(task))?;
    let delivered = journal::get::<u64>(home, &delivered_key(task))?;
    Ok(first_finish(closed, delivered))
}

fn first_finish(closed: Option<u64>, delivered: Option<u64>) -> Option<u64> {
    orbist_trace::skip!("Pure selection of the earliest completion timestamp");
    closed.into_iter().chain(delivered).min()
}

pub fn is_pinned(home: &Coordinator, task: &TaskId) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only pin lookup");
    Ok(journal::get::<bool>(home, &pinned_key(task))?.unwrap_or_default())
}

fn expired(home: &Coordinator, task: &TaskId, cutoff: u64) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only retention checks before removing task history");
    let closed = journal::get::<u64>(home, &closed_key(task))?;
    can_expire(closed, cutoff, is_pinned(home, task)?, || {
        Ok(!blocked(home, &task.0)?.is_empty())
    })
}

fn can_expire(
    closed: Option<u64>,
    cutoff: u64,
    pinned: bool,
    is_blocked: impl FnOnce() -> Result<bool, ReplicaError>,
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read blocked records only for old unpinned tasks");
    Ok(closed.is_some_and(|at| at < cutoff) && !pinned && !is_blocked()?)
}

pub(super) fn task_history_keys(
    home: &Coordinator,
    task: &TaskId,
) -> Result<Vec<String>, ReplicaError> {
    orbist_trace::skip!("Pure removal key collector; the caller records the deletion");
    let owned = [
        format!("inbox/{}/", task.0),
        format!("mail/{}/", task.0),
        format!("resumed/{}/", task.0),
    ];
    let mut keys = vec![
        closed_key(task),
        Coordinator::caller_key(&task.0),
        delivered_key(task),
        format!("order/{}", task.0),
        journal::held_key(&task.0),
    ];
    for prefix in owned {
        keys.extend(journal::keys(home, &prefix)?);
    }
    for (key, record) in journal::entries::<Task>(home, "task/")? {
        if record.id == *task {
            keys.push(key);
        }
    }
    for (key, turn) in journal::entries::<Turn>(home, "turn/")? {
        if turn.task == *task {
            keys.push(key);
        }
    }
    Ok(keys)
}

fn removals(home: &Coordinator, task: &TaskId) -> Result<Vec<Change>, ReplicaError> {
    orbist_trace::skip!("Pure removal list builder; the retention caller records the removal");
    Ok(task_history_keys(home, task)?
        .into_iter()
        .map(journal::delete)
        .collect())
}

pub fn retain_tasks(home: &mut Coordinator, cutoff: u64) -> Result<Vec<TaskId>, ReplicaError> {
    let mut removed = Vec::new();
    for task in journal::list::<Task>(home, "task/")? {
        if expired(home, &task.id, cutoff)? {
            let changes = removals(home, &task.id)?;
            home.commit_with(None, &changes)
                .map_err(|_| ReplicaError::Unreplicated)?;
            removed.push(task.id);
        }
    }
    Ok(removed)
}

#[must_use]
pub fn history_export(export: Export, scrubber: &Scrubber) -> Export {
    let records = export
        .records
        .into_iter()
        .filter(|record| HISTORY.iter().any(|kind| record.key.starts_with(kind)))
        .map(|mut record| {
            record.value = scrubber.value(&record.value).value().clone();
            record
        })
        .collect();
    Export {
        schema: export.schema,
        records,
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    #[kani::unwind(3)]
    fn first_finish__earliest_recorded_time() {
        let closed: Option<u64> = kani::any();
        let delivered: Option<u64> = kani::any();
        match first_finish(closed, delivered) {
            None => assert!(closed.is_none() && delivered.is_none()),
            Some(at) => {
                assert!(closed == Some(at) || delivered == Some(at));
                assert!(closed.is_none_or(|t| at <= t));
                assert!(delivered.is_none_or(|t| at <= t));
            }
        }
    }

    #[kani::proof]
    fn can_expire__only_strictly_old_closed_unprotected_history() {
        let closed: Option<u64> = kani::any();
        let cutoff: u64 = kani::any();
        let pinned = kani::any();
        let blocked = kani::any();
        let remove = can_expire(closed, cutoff, pinned, || Ok(blocked)).ok();
        if pinned || blocked {
            assert_eq!(remove, Some(false));
        } else {
            assert_eq!(
                remove,
                Some(matches!(closed, Some(at) if cutoff.saturating_sub(at) > 0))
            );
        }
    }

    #[kani::proof]
    fn can_expire__blocked_lookup_failure() {
        let closed: Option<u64> = kani::any();
        let cutoff = kani::any();
        let pinned = kani::any();
        let result = can_expire(closed, cutoff, pinned, || Err(ReplicaError::Unreplicated));
        if !pinned && closed.is_some_and(|t| t < cutoff) {
            assert!(matches!(result, Err(ReplicaError::Unreplicated)));
        } else {
            assert!(matches!(result, Ok(false)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orbist_domain::projects::NavigationTarget;
    use orbist_protocol::{NodeKey, PeerIdentity, TailnetId};
    use orbist_store::Store;

    #[test]
    fn history_requires_closure_even_when_a_copy_can_expire() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("home.redb")).unwrap();
        let peer = PeerIdentity {
            node_key: NodeKey("node".into()),
            tailnet_id: TailnetId("net".into()),
            device_name: "home".into(),
        };
        let mut home = Coordinator::restore(peer, ([100, 64, 0, 1], 4100).into(), store).unwrap();
        let task = Task {
            id: TaskId("t1".into()),
            target: NavigationTarget::Global,
            input: "keep".into(),
            workspace: "local".into(),
        };
        mark(&mut home, "task/t1".into(), &task).unwrap();
        mark_delivered(&mut home, &task.id, 1).unwrap();
        assert_eq!(retain_tasks(&mut home, 10).unwrap(), []);
        close_task(&mut home, &task.id, 10).unwrap();
        assert_eq!(finished_at(&home, &task.id).unwrap(), Some(1));
        assert_eq!(retain_tasks(&mut home, 10).unwrap(), []);
        mark(&mut home, "blocked/t1/q".into(), &"q").unwrap();
        assert_eq!(retain_tasks(&mut home, 11).unwrap(), []);
        home.commit_with(None, &[journal::delete("blocked/t1/q".into())])
            .unwrap();
        mark(&mut home, pinned_key(&task.id), &"invalid").unwrap();
        assert!(retain_tasks(&mut home, 11).is_err());
        assert_eq!(
            journal::list::<Task>(&home, "task/").unwrap(),
            std::slice::from_ref(&task)
        );
        mark(&mut home, pinned_key(&task.id), &false).unwrap();
        assert_eq!(
            retain_tasks(&mut home, 11).unwrap(),
            std::slice::from_ref(&task.id)
        );
        assert_eq!(finished_at(&home, &task.id).unwrap(), None);
        assert_eq!(journal::list::<Task>(&home, "task/").unwrap(), []);
    }
}
