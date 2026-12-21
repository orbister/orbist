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
        if job.scope != scope || pid.is_some_and(|p| p != job.pid) || job.pid == 0 {
            continue;
        }
        if !processes.supports_identity() {
            cleanup.unresolved.push(job.pid);
            continue;
        }
        match processes.identity(job.pid) {
            Some(running) if running != job.identity => {
                cleanup.unresolved.push(job.pid);
                continue;
            }
            Some(_) if !processes.terminate_registered(job.pid, &job.identity) => {
                cleanup.unresolved.push(job.pid);
                continue;
            }
            Some(_) => cleanup.terminated.push(job.pid),
            None if processes.confirmed_exited(job.pid) => {}
            None => {
                cleanup.unresolved.push(job.pid);
                continue;
            }
        }
        settled.push(Change::Delete {
            scope: Scope::Engine,
            key: record.key,
        });
    }
    journal.record(&settled)?;
    Ok(cleanup)
}
