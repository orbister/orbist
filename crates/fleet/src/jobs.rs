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
    fn supports_identity(&self) -> bool {
        orbist_trace::skip!("Default capability check for process identity verification");
        true
    }

    fn identity(&self, pid: u32) -> Option<Identity>;

    fn confirmed_exited(&self, _pid: u32) -> bool {
        orbist_trace::skip!("Missing process information alone cannot establish exit");
        false
    }

    fn terminate(&mut self, pid: u32) -> bool;

    fn terminate_registered(&mut self, pid: u32, _identity: &Identity) -> bool {
        orbist_trace::skip!("Process tables without native handles use the verified table entry");
        self.terminate(pid)
    }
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
        if !processes.supports_identity() {
            cleanup.unresolved.push(self.pid);
            return false;
        }
        match processes.identity(self.pid) {
            Some(running)
                if running != self.identity
                    || !processes.terminate_registered(self.pid, &self.identity) =>
            {
                cleanup.unresolved.push(self.pid);
                false
            }
            Some(_) => {
                cleanup.terminated.push(self.pid);
                true
            }
            None if processes.confirmed_exited(self.pid) => true,
            None => {
                cleanup.unresolved.push(self.pid);
                false
            }
        }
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
        supported: bool,
        exited: bool,
    }
    impl Processes for Table {
        fn supports_identity(&self) -> bool {
            self.supported
        }
        fn confirmed_exited(&self, pid: u32) -> bool {
            assert_eq!(pid, self.pid);
            self.exited
        }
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
            supported: kani::any(),
            exited: kani::any(),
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
            && processes.supported
            && processes.present
            && job.identity.started == processes.started
            && processes.same_command;
        assert_eq!(processes.called, stop);
        assert_eq!(
            settled,
            (target && processes.supported && !processes.present && processes.exited)
                || (stop && processes.signal_ok)
        );
        assert_eq!(
            cleanup.terminated.len(),
            usize::from(stop && processes.signal_ok)
        );
        assert_eq!(
            cleanup.unresolved.len(),
            usize::from(target && !settled)
        );
        kani::cover!(target && processes.present && job.identity.started != processes.started);
        kani::cover!(settled && processes.called);
        kani::cover!(processes.called && !settled);
        kani::cover!(target && !processes.present && !processes.exited && !settled);
    }
}
