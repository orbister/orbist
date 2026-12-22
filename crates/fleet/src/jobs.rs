use orbist_store::{Change, Scope};
use serde::{Deserialize, Serialize};

use crate::{Durable, ReplicaError, durable::put};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub started: u64,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub pid: u32,
    pub identity: Identity,
    pub scope: String,
}

pub trait Processes {
    fn identity(&self, pid: u32) -> Option<Identity>;

    fn terminate(&mut self, pid: u32) -> bool;
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cleanup {
    pub terminated: Vec<u32>,
    pub unresolved: Vec<u32>,
}

fn prefix(scope: &str) -> String {
    format!("job/{scope}/")
}

fn key(job: &Job) -> String {
    format!("{}{}", prefix(&job.scope), job.pid)
}

pub fn register_job(journal: &mut impl Durable, job: &Job) -> Result<(), ReplicaError> {
    journal.record(&[put(Scope::Engine, &key(job), job, 0)?])
}

pub fn cleanup_jobs(
    journal: &mut impl Durable,
    processes: &mut impl Processes,
    scope: &str,
) -> Result<Cleanup, ReplicaError> {
    orbist_trace::skip!("Scoped cleanup delegates to the matching job filter");
    cleanup_matching(journal, processes, scope, None)
}

pub fn cleanup_matching(
    journal: &mut impl Durable,
    processes: &mut impl Processes,
    scope: &str,
    pid: Option<u32>,
) -> Result<Cleanup, ReplicaError> {
    orbist_trace::skip!("Caller records the aggregate cleanup result");
    let prefix = prefix(scope);
    let mut cleanup = Cleanup::default();
    let mut settled = Vec::new();
    for record in journal.records(Scope::Engine)? {
        if !record.key.starts_with(&prefix) {
            continue;
        }
        let job: Job = serde_json::from_value(record.value)?;
        if !job.settle(processes, scope, pid, &mut cleanup) {
            continue;
        }
        settled.push(Change::Delete {
            scope: Scope::Engine,
            key: record.key,
        });
    }
    journal.record(&settled)?;
    Ok(cleanup)
}

impl Job {
    fn settle(
        &self,
        processes: &mut impl Processes,
        scope: &str,
        pid: Option<u32>,
        cleanup: &mut Cleanup,
    ) -> bool {
        orbist_trace::skip!(
            "Checks the registered job identity before cleanup and returns whether to forget it"
        );
        if self.scope != scope || pid.is_some_and(|p| p != self.pid) || self.pid == 0 {
            return false;
        }
        if let Some(running) = processes.identity(self.pid) {
            if running != self.identity || !processes.terminate(self.pid) {
                cleanup.unresolved.push(self.pid);
                return false;
            }
            cleanup.terminated.push(self.pid);
        }
        true
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    struct Table {
        pid: u32,
        present: bool,
        started: u64,
        same_command: bool,
        signal_ok: bool,
        called: bool,
    }
    impl Processes for Table {
        fn identity(&self, pid: u32) -> Option<Identity> {
            assert_eq!(pid, self.pid);
            if self.present {
                Some(Identity {
                    started: self.started,
                    command: if self.same_command { "x" } else { "y" }.into(),
                })
            } else {
                None
            }
        }
        fn terminate(&mut self, pid: u32) -> bool {
            assert_eq!(pid, self.pid);
            assert!(!self.called);
            self.called = true;
            self.signal_ok
        }
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn job_settle__only_targeted_process_with_matching_identity_can_be_stopped() {
        let job = Job {
            pid: kani::any(),
            identity: Identity {
                started: kani::any(),
                command: "x".into(),
            },
            scope: "s".into(),
        };
        let mut processes = Table {
            pid: job.pid,
            present: kani::any(),
            started: kani::any(),
            same_command: kani::any(),
            signal_ok: kani::any(),
            called: false,
        };
        let mut cleanup = Cleanup::default();
        let scope = kani::any();
        let pid = kani::any();
        let settled = job.settle(
            &mut processes,
            if scope { "s" } else { "z" },
            pid,
            &mut cleanup,
        );
        let target = scope && job.pid > 0 && pid.is_none_or(|p| p == job.pid);
        let stop = target
            && processes.present
            && job.identity.started == processes.started
            && processes.same_command;
        assert_eq!(processes.called, stop);
        assert_eq!(
            settled,
            (target && !processes.present) || (stop && processes.signal_ok)
        );
        assert_eq!(
            cleanup.terminated.len(),
            usize::from(stop && processes.signal_ok)
        );
        assert_eq!(
            cleanup.unresolved.len(),
            usize::from(target && processes.present && !settled)
        );
        kani::cover!(target && processes.present && job.identity.started != processes.started);
        kani::cover!(settled && processes.called);
        kani::cover!(processes.called && !settled);
    }
}
