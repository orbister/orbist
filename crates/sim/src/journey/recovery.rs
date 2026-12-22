use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use orbist_engine::execution::{EffectPhase, EffectRecord};
use orbist_fleet::{
    AttemptId, Checkpoint, Coordinator, Durable, Fence, Follower as _, OrderError, ReplicaError,
    Reply, Request, Takeover, TurnEvidence, accept_request, approvals, approve, capture, requests,
    restore, revoke, spend,
};
use orbist_store::{Scope, Store};

use super::{Unsupported, execution};
use crate::world::{FAILED, Scratch, World};

const ATTEMPT: &str = "workspace";

struct Workspace {
    directory: Scratch,
    repository: bool,
    captures: u64,
}

struct Copy {
    store: Store,
    _directory: Scratch,
}

#[derive(Default)]
pub(crate) struct Checkpoints {
    workspaces: BTreeMap<String, Workspace>,
    restored: BTreeMap<String, Scratch>,
    copy: Option<Copy>,
    transfers: Vec<String>,
}

impl Checkpoints {
    fn workspace(&self, device: &str) -> Result<&Workspace, Unsupported> {
        self.workspaces
            .get(device)
            .ok_or(Unsupported("no workspace"))
    }

    fn path(&self, device: &str, name: &str) -> Result<PathBuf, Unsupported> {
        Ok(self.workspace(device)?.directory.path().join(name))
    }

    pub(super) fn has(&self, device: &str) -> bool {
        self.workspace(device).is_ok()
    }

    pub(super) fn create(&mut self, device: &str, repository: bool) -> Result<(), Unsupported> {
        let directory = Scratch::new()?;
        if repository {
            git(directory.path(), &["init", "-q"])?;
        }
        let workspace = Workspace {
            directory,
            repository,
            captures: 0,
        };
        self.workspaces.insert(device.to_owned(), workspace);
        Ok(())
    }

    pub(super) fn edit(&self, device: &str, name: &str, content: &str) -> Result<(), Unsupported> {
        fs::write(self.path(device, name)?, content).map_err(|_| FAILED)
    }

    pub(super) fn delete(&self, device: &str, name: &str) -> Result<(), Unsupported> {
        fs::remove_file(self.path(device, name)?).map_err(|_| FAILED)
    }

    pub(super) fn rename(&self, device: &str, from: &str, to: &str) -> Result<(), Unsupported> {
        fs::rename(self.path(device, from)?, self.path(device, to)?).map_err(|_| FAILED)
    }

    pub(super) fn stage(&self, device: &str, name: &str) -> Result<(), Unsupported> {
        git(
            self.workspace(device)?.directory.path(),
            &["add", "--", name],
        )
        .map(drop)
    }

    pub(super) fn commit(&self, device: &str, message: &str) -> Result<(), Unsupported> {
        let directory = self.workspace(device)?.directory.path();
        git(directory, &["add", "-A"])?;
        git(directory, &["commit", "-qm", message]).map(drop)
    }

    pub(super) fn checkpoint(&mut self, device: &str) -> Result<(), Unsupported> {
        let copy = if let Some(copy) = self.copy.take() {
            copy
        } else {
            let directory = Scratch::new()?;
            let store = Store::open(&directory.path().join("copy.redb")).map_err(|_| FAILED)?;
            Copy {
                store,
                _directory: directory,
            }
        };
        let copy = self.copy.insert(copy);
        let workspace = self
            .workspaces
            .get_mut(device)
            .ok_or(Unsupported("no workspace"))?;
        let evidence = TurnEvidence {
            attempt: AttemptId(ATTEMPT.to_owned()),
            objective: String::new(),
            acceptance: Vec::new(),
            completed: Vec::new(),
            tool_results: Vec::new(),
            provider_session: None,
            artifacts: Vec::new(),
        };
        let captured = capture(
            workspace.directory.path(),
            evidence,
            &mut copy.store,
            workspace.captures,
        )
        .map_err(|_| FAILED)?;
        let base = match (workspace.repository, workspace.captures) {
            (true, 0) => Some("git"),
            (false, 0) => Some("snapshot"),
            _ => None,
        };
        let changed = !captured.transferred.is_empty() && (workspace.repository || base.is_none());
        let delta = changed.then_some("delta");
        self.transfers
            .extend(base.into_iter().chain(delta).map(str::to_owned));
        workspace.captures += 1;
        Ok(())
    }

    pub(super) fn restore(&mut self, device: &str) -> Result<(), Unsupported> {
        let store = &self.copy.as_ref().ok_or(Unsupported("no copy"))?.store;
        let checkpoint = Checkpoint::latest(store, &AttemptId(ATTEMPT.to_owned()))
            .map_err(|_| FAILED)?
            .ok_or(Unsupported("no checkpoint"))?;
        let directory = Scratch::new()?;
        restore(store, &checkpoint, directory.path()).map_err(|_| FAILED)?;
        self.restored.insert(device.to_owned(), directory);
        Ok(())
    }

    pub(super) fn file(&self, device: &str, name: &str) -> Result<Vec<String>, Unsupported> {
        let directory = self.restored.get(device).ok_or(Unsupported("no copy"))?;
        Ok(fs::read_to_string(directory.path().join(name))
            .ok()
            .into_iter()
            .collect())
    }

    pub(super) fn staged(&self, device: &str) -> Result<Vec<String>, Unsupported> {
        let directory = self.restored.get(device).ok_or(Unsupported("no copy"))?;
        Ok(git(directory.path(), &["diff", "--cached", "--name-only"])?
            .lines()
            .map(str::to_owned)
            .collect())
    }

    pub(super) fn copied(&self) -> bool {
        self.copy.is_some() || !self.restored.is_empty()
    }

    pub(super) fn transfers(&self) -> Vec<String> {
        self.transfers.clone()
    }
}

fn git(directory: &Path, arguments: &[&str]) -> Result<String, Unsupported> {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=sim",
            "-c",
            "user.email=sim@example.invalid",
        ])
        .arg("-C")
        .arg(directory)
        .args(arguments)
        .output()
        .map_err(|_| FAILED)?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(FAILED)
    }
}

fn order_refusal(outcome: &Result<(), OrderError>) -> Result<Option<&'static str>, Unsupported> {
    match outcome {
        Ok(()) | Err(OrderError::Durability(ReplicaError::Unreplicated)) => Ok(None),
        Err(OrderError::Revoked) => Ok(Some("revoked")),
        Err(OrderError::Spent) => Ok(Some("spent")),
        Err(OrderError::Expired) => Ok(Some("expired")),
        Err(OrderError::OutOfScope) => Ok(Some("out of scope")),
        Err(_) => Err(FAILED),
    }
}

fn fence_evidence(
    running: bool,
    connected: bool,
    request: impl FnOnce() -> Result<Option<Reply>, Unsupported>,
) -> Result<Option<Fence>, Unsupported> {
    if !running {
        return Ok(Some(Fence::VerifiedOff));
    }
    if !connected {
        return Ok(None);
    }
    match request()? {
        Some(Reply::Fenced(Some(receipt))) => Ok(Some(Fence::Receipt(receipt))),
        _ => Err(FAILED),
    }
}

impl World {
    pub(super) fn record_item(
        &mut self,
        device: &str,
        item: &str,
        task: &str,
    ) -> Result<(), Unsupported> {
        let mut journal = self.journal(device)?;
        super::operations::tolerated(&match item {
            "request" => accept_request(&mut journal, item, task),
            "approval" => approve(&mut journal, item, task),
            _ => return Err(Unsupported("record kind")),
        })
    }

    pub(super) fn grant(
        &mut self,
        device: &str,
        approval: &str,
        mode: &str,
    ) -> Result<(), Unsupported> {
        self.gated.insert(approval.to_owned());
        if self.service.crashed_at([device, device], "before approval") {
            return Ok(());
        }
        self.approve(device, approval, mode)
    }

    pub(super) fn consume(&mut self, device: &str, approval: &str) -> Result<(), Unsupported> {
        let mut journal = self.journal(device)?;
        let scope = approvals(&journal)
            .map_err(|_| FAILED)?
            .into_iter()
            .find(|(id, _)| id == approval)
            .map(|(_, approval)| approval.scope)
            .ok_or(Unsupported("no such approval"))?;
        let outcome = spend(&mut journal, approval, &scope);
        self.settle_order(device, &outcome)
    }

    pub(super) fn withdraw(&mut self, device: &str, approval: &str) -> Result<(), Unsupported> {
        let mut journal = self.journal(device)?;
        let outcome = revoke(&mut journal, approval);
        self.settle_order(device, &outcome)
    }

    pub(super) fn settle_order(
        &mut self,
        device: &str,
        outcome: &Result<(), OrderError>,
    ) -> Result<(), Unsupported> {
        if let Some(reason) = order_refusal(outcome)? {
            self.refuse(device, reason)?;
        }
        Ok(())
    }

    pub(crate) fn refuse(&mut self, device: &str, refusal: &str) -> Result<(), Unsupported> {
        let writer = self.writer(device)?;
        self.refusals
            .entry(writer)
            .or_default()
            .push(refusal.to_owned());
        Ok(())
    }

    pub(super) fn replay(
        &mut self,
        home: &Coordinator,
        device: &str,
        id: &str,
    ) -> Result<(), Unsupported> {
        if self.gated.contains(id) || execution::journaled(self, device, id)? {
            execution::invoke(self, home, device, "t", id)
        } else {
            self.consume(device, id)
        }
    }

    pub(crate) fn report(&mut self, device: &str, id: &str, result: &str) {
        self.results
            .entry(device.to_owned())
            .or_default()
            .push(format!("{id}:{result}"));
    }

    pub(super) fn promote(&mut self, device: &str) -> Result<(), Unsupported> {
        let candidate = self.replica(device)?;
        if self.voters() > 2 {
            let mut peers = self.peers(device);
            let outcome = candidate.lock().campaign(&mut peers);
            match outcome {
                Ok(_) => {}
                Err(ReplicaError::Blocked(_)) => {
                    self.promotion = self.lost.iter().cloned().collect();
                }
                Err(_) => return Err(FAILED),
            }
        } else if self.running(&self.home) && self.connected(device, &self.home) {
            let home = self.replica(&self.home)?;
            let mut target = self.follower(&self.home, device)?;
            home.lock().hand_off(&mut target).map_err(|_| FAILED)?;
        }
        self.count_writers();
        Ok(())
    }

    pub(super) fn fence_off(&mut self, device: &str, prior: &str) -> Result<(), Unsupported> {
        self.fence = fence_evidence(self.running(prior), self.connected(device, prior), || {
            let generation = self.replica(device)?.lock().generation() + 1;
            let prior = self.follower(device, prior)?;
            Ok(prior.call(Request::Fence { generation }))
        })?;
        Ok(())
    }

    pub(super) fn recover(&mut self, device: &str, confirmed: bool) -> Result<(), Unsupported> {
        let result = self
            .replica(device)?
            .lock()
            .take_over(Takeover::Manual { confirmed }, self.fence.as_ref());
        match result {
            Ok(_) | Err(ReplicaError::Unconfirmed) => {}
            Err(ReplicaError::Blocked(_)) => self.promotion = vec!["verify fence".to_owned()],
            Err(_) => return Err(FAILED),
        }
        self.count_writers();
        Ok(())
    }

    pub(super) fn request_texts(&self, device: &str) -> Result<Vec<String>, Unsupported> {
        let replica = self.replica(&self.writer(device)?)?;
        let records = replica
            .lock()
            .records(Scope::Requests)
            .map_err(|_| FAILED)?;
        Ok(records
            .into_iter()
            .filter_map(|record| record.value.as_str().map(str::to_owned))
            .collect())
    }

    pub(super) fn acknowledged(&self, device: &str) -> Result<Vec<String>, Unsupported> {
        let journal = self.journal(device)?;
        let requested = !requests(&journal).map_err(|_| FAILED)?.is_empty();
        let approved = !approvals(&journal).map_err(|_| FAILED)?.is_empty();
        Ok(requested
            .then_some("request")
            .into_iter()
            .chain(approved.then_some("approval"))
            .map(str::to_owned)
            .collect())
    }

    pub(super) fn replicated(&self, device: &str) -> Result<Vec<String>, Unsupported> {
        let replica = self.replica(device)?;
        let replica = replica.lock();
        let mut kinds = Vec::new();
        for (scope, kind) in [(Scope::Requests, "request"), (Scope::Approvals, "approval")] {
            if !replica.records(scope).map_err(|_| FAILED)?.is_empty() {
                kinds.push(kind.to_owned());
            }
        }
        Ok(kinds)
    }

    pub(super) fn grants(&self, device: &str, id: &str) -> Result<Vec<String>, Unsupported> {
        Ok(approvals(&self.journal(device)?)
            .map_err(|_| FAILED)?
            .into_iter()
            .filter(|(approval, _)| approval == id)
            .map(|(_, approval)| {
                self.operations
                    .mode(id)
                    .map_or(approval.scope, str::to_owned)
            })
            .collect())
    }

    pub(super) fn consumed(&self, device: &str) -> Result<Vec<String>, Unsupported> {
        Ok(approvals(&self.journal(device)?)
            .map_err(|_| FAILED)?
            .into_iter()
            .filter(|(_, approval)| approval.spent)
            .map(|(id, _)| id)
            .collect())
    }

    fn effect_records(&self, device: &str) -> Result<Vec<(String, EffectRecord)>, Unsupported> {
        self.journal(device)?
            .records(Scope::Effects)
            .map_err(|_| FAILED)?
            .into_iter()
            .map(|record| {
                let effect = serde_json::from_value(record.value).map_err(|_| FAILED)?;
                Ok((record.key, effect))
            })
            .collect()
    }

    pub(super) fn held(&self, device: &str) -> Result<Vec<String>, Unsupported> {
        Ok(self
            .effect_records(device)?
            .into_iter()
            .filter(|(_, effect)| effect.result.is_none())
            .map(|(id, _)| id)
            .collect())
    }

    pub(super) fn trail(&self, device: &str, id: &str) -> Result<Vec<String>, Unsupported> {
        Ok(self
            .effect_records(device)?
            .into_iter()
            .filter(|(effect, _)| effect == id)
            .flat_map(|(_, effect)| effect.trail)
            .map(|phase| {
                match phase {
                    EffectPhase::Intent => "intent",
                    EffectPhase::Absent => "absent",
                    EffectPhase::Confirmed => "confirmed",
                }
                .to_owned()
            })
            .collect())
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    fn fence_evidence__partition_is_not_shutdown() {
        let running = kani::any();
        let connected = kani::any();
        let mut contacted = false;
        let evidence = fence_evidence(running, connected, || {
            contacted = true;
            match kani::any::<u8>() {
                0 => Err(FAILED),
                1 => Ok(None),
                2 => Ok(Some(Reply::Fenced(None))),
                3 => Ok(Some(Reply::Accepted(kani::any()))),
                _ => Ok(Some(Reply::Status {
                    generation: kani::any(),
                })),
            }
        });
        assert_eq!(contacted, running && connected);
        if !running {
            assert!(matches!(evidence, Ok(Some(Fence::VerifiedOff))));
        } else if connected {
            assert!(evidence.is_err());
        } else {
            assert!(matches!(evidence, Ok(None)));
        }
    }

    #[kani::proof]
    #[kani::unwind(14)]
    fn order_refusal__approval_and_durability() {
        let case = kani::any::<u8>();
        let outcome = match case {
            0 => Ok(()),
            1 => Err(OrderError::Durability(ReplicaError::Unreplicated)),
            2 => Err(OrderError::Revoked),
            3 => Err(OrderError::Spent),
            4 => Err(OrderError::Expired),
            5 => Err(OrderError::OutOfScope),
            6 => Err(OrderError::Unknown),
            7 => Err(OrderError::Durability(ReplicaError::Contested)),
            _ => Err(OrderError::Durability(ReplicaError::NotLeader)),
        };
        let result = order_refusal(&outcome);
        match case {
            0..=1 => {
                assert!(matches!(result, Ok(None)));
            }
            2..=5 => assert_eq!(
                result.unwrap(),
                Some(["revoked", "spent", "expired", "out of scope"][usize::from(case - 2)])
            ),
            _ => {
                assert!(result.is_err());
            }
        }
    }
}
