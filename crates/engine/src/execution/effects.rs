use crate::journal;
use orbist_domain::recovery::{EffectDecision, EffectOutcome, recover_effect};
use orbist_fleet::{Durable, ReplicaError};
use orbist_store::{Change, Record, Scope};
use serde::{Deserialize, Serialize};

pub trait ExternalService {
    fn invoke(&mut self, effect: &str, operation: &str) -> Option<String>;

    fn reconcile(&mut self, effect: &str) -> (EffectOutcome, Option<String>);
}

#[derive(Debug, thiserror::Error)]
pub enum EffectError {
    #[error("the effect journal is unavailable: {0}")]
    Journal(#[from] ReplicaError),
    #[error("the effect outcome is uncertain and held for reconciliation")]
    Held,
    #[error("the effect id already names another operation")]
    Changed,
    #[error("no such effect")]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectPhase {
    Intent,
    Absent,
    Confirmed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectRecord {
    pub operation: String,
    pub trail: Vec<EffectPhase>,
    pub result: Option<String>,
    #[serde(default)]
    pub retrying: bool,
}

impl EffectRecord {
    #[must_use]
    pub fn awaits_retry(&self) -> bool {
        self.result.is_none() && !self.retrying && self.trail.last() == Some(&EffectPhase::Absent)
    }
}

#[derive(Debug)]
#[must_use]
pub struct Committed {
    id: String,
    record: EffectRecord,
}

#[derive(Debug)]
pub enum Admission {
    Invoke(Committed),
    Recorded(String),
}

pub fn awaits_outcome(
    journal: &impl Durable,
    dependencies: &[String],
) -> Result<bool, ReplicaError> {
    for dependency in dependencies {
        if effect(journal, dependency)?.is_some_and(|record| record.result.is_none()) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn pending_effects(
    journal: &impl Durable,
    task: &str,
) -> Result<Vec<(String, String)>, ReplicaError> {
    orbist_trace::skip!(
        "Read only held effect identifiers and action names, never their arguments"
    );
    let mut pending = Vec::new();
    for row in journal.records(Scope::Effects)? {
        let record: EffectRecord = serde_json::from_value(row.value)?;
        if record.result.is_none()
            && !record.awaits_retry()
            && let Ok(operation) =
                serde_json::from_str::<orbist_policy::Operation>(&record.operation)
            && operation.task == task
        {
            pending.push((row.key, operation.action));
        }
    }
    Ok(pending)
}

pub fn effect(journal: &impl Durable, id: &str) -> Result<Option<EffectRecord>, ReplicaError> {
    journal
        .records(Scope::Effects)?
        .into_iter()
        .find(|record| record.key == id)
        .map(|record| serde_json::from_value(record.value))
        .transpose()
        .map_err(Into::into)
}

fn put(id: &str, record: &EffectRecord) -> Result<Change, ReplicaError> {
    Ok(Change::Put(Record {
        scope: Scope::Effects,
        key: id.to_owned(),
        updated_at: 0,
        value: serde_json::to_value(record)?,
    }))
}

pub(super) fn commit_intent(
    journal: &mut impl Durable,
    id: &str,
    operation: &str,
    alongside: &[Change],
) -> Result<Admission, EffectError> {
    orbist_trace::skip!("Persist intent before handing off to invoke");
    let prior = effect(journal, id)?;
    let fresh = prior.is_none();
    let admission = admit_effect(id, operation, prior, !alongside.is_empty())?;
    if let Admission::Invoke(committed) = &admission {
        if fresh {
            let mut changes = vec![put(id, &committed.record)?];
            changes.extend_from_slice(alongside);
            journal.record(&changes)?;
        } else {
            save(journal, id, &committed.record)?;
        }
    }
    Ok(admission)
}

fn admit_effect(
    id: &str,
    operation: &str,
    prior: Option<EffectRecord>,
    alongside: bool,
) -> Result<Admission, EffectError> {
    orbist_trace::skip!("Classify a durable intent without logging its operation");
    let record = match prior {
        None => EffectRecord {
            operation: operation.to_owned(),
            trail: vec![EffectPhase::Intent],
            result: None,
            retrying: false,
        },
        Some(record) if record.operation != operation => return Err(EffectError::Changed),
        Some(_) if alongside => return Err(EffectError::Held),
        Some(EffectRecord {
            result: Some(result),
            ..
        }) => return Ok(Admission::Recorded(result)),
        Some(record) if record.awaits_retry() => EffectRecord {
            retrying: true,
            ..record
        },
        Some(_) => return Err(EffectError::Held),
    };
    Ok(Admission::Invoke(Committed {
        id: id.to_owned(),
        record,
    }))
}

pub fn invoke(
    journal: &mut impl Durable,
    service: &mut impl ExternalService,
    committed: Committed,
) -> Result<String, EffectError> {
    let Committed { id, record } = committed;
    let Some(result) = service.invoke(&id, &record.operation) else {
        orbist_trace::event!("effect.invoked", "effect": id, "success": false);
        return Err(EffectError::Held);
    };
    confirm(journal, &id, record, result.clone())?;
    orbist_trace::event!("effect.invoked", "effect": id, "success": true);
    Ok(result)
}

pub fn reconcile(
    journal: &mut impl Durable,
    service: &mut impl ExternalService,
    id: &str,
) -> Result<(), EffectError> {
    orbist_trace::skip!("Each reconciliation outcome emits its own event");
    let mut record = effect(journal, id)?.ok_or(EffectError::Unknown)?;
    if record.result.is_some() {
        return Ok(());
    }
    let (outcome, result) = service.reconcile(id);
    match resolve(&mut record, outcome, result) {
        Some(EffectPhase::Absent) => {
            save(journal, id, &record)?;
            orbist_trace::event!("effect.reconciled", "effect": id, "outcome": "absent");
            Ok(())
        }
        Some(EffectPhase::Confirmed) => {
            save(journal, id, &record)?;
            orbist_trace::event!("effect.reconciled", "effect": id, "outcome": "confirmed");
            Ok(())
        }
        _ => {
            journal.record(&[journal::put(unknown_key(id), &UNKNOWN_OUTCOME)?])?;
            orbist_trace::event!("effect.reconciled", "effect": id, "outcome": "held");
            Err(EffectError::Held)
        }
    }
}

pub(super) const UNKNOWN_OUTCOME: &str = "unknown outcome";

pub(super) fn unknown_key(id: &str) -> String {
    format!("unknown-outcome/{id}")
}

fn confirm(
    journal: &mut impl Durable,
    id: &str,
    mut record: EffectRecord,
    result: String,
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Invocation records success after persistence");
    mark_confirmed(&mut record, result);
    save(journal, id, &record)
}

fn mark_confirmed(record: &mut EffectRecord, result: String) {
    orbist_trace::skip!("Results can contain private service output");
    record.trail.push(EffectPhase::Confirmed);
    record.result = Some(result);
}

fn resolve(
    record: &mut EffectRecord,
    outcome: EffectOutcome,
    result: Option<String>,
) -> Option<EffectPhase> {
    orbist_trace::skip!("Reconcile traces the persisted outcome");
    match (recover_effect(outcome), result) {
        (EffectDecision::MayAttempt, _) => {
            if record.trail.last() != Some(&EffectPhase::Absent) {
                record.trail.push(EffectPhase::Absent);
            }
            record.retrying = false;
            Some(EffectPhase::Absent)
        }
        (EffectDecision::PreserveSuccess, Some(result)) => {
            mark_confirmed(record, result);
            Some(EffectPhase::Confirmed)
        }
        _ => None,
    }
}

fn save(journal: &mut impl Durable, id: &str, record: &EffectRecord) -> Result<(), ReplicaError> {
    journal.record(&[put(id, record)?, journal::delete(unknown_key(id))])
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    #[kani::unwind(5)]
    fn effect_record_awaits_retry__absence_only() {
        let mut trail = vec![];
        if kani::any() {
            trail.push(if kani::any() {
                EffectPhase::Absent
            } else if kani::any() {
                EffectPhase::Confirmed
            } else {
                EffectPhase::Intent
            });
        }
        let record = EffectRecord {
            operation: String::new(),
            trail,
            result: kani::any::<bool>().then(String::new),
            retrying: kani::any(),
        };
        let ready = record.awaits_retry();
        if record.retrying || record.result.is_some() {
            assert!(!ready);
        } else {
            assert_eq!(
                ready,
                matches!(record.trail.as_slice(), [EffectPhase::Absent])
            );
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn admit_effect__intent_and_retry_cannot_replay() {
        let Ok(Admission::Invoke(first)) = admit_effect("i", "a", None, kani::any()) else {
            panic!()
        };
        assert!(first.id == "i" && first.record.operation == "a");
        assert!(matches!(
            first.record.trail.as_slice(),
            [EffectPhase::Intent]
        ));
        let mut record = first.record;
        let absent = kani::any();
        if absent {
            record.trail.push(EffectPhase::Absent);
        }
        let changed = kani::any();
        let alongside = kani::any();
        let next = admit_effect(
            "i",
            if changed { "b" } else { "a" },
            Some(record),
            alongside,
        );
        if changed {
            assert!(matches!(next, Err(EffectError::Changed)));
        } else if !absent || alongside {
            assert!(matches!(next, Err(EffectError::Held)));
        } else {
            let Ok(Admission::Invoke(retry)) = next else {
                panic!()
            };
            assert!(retry.record.retrying);
            assert!(matches!(
                admit_effect("i", "a", Some(retry.record), false),
                Err(EffectError::Held)
            ));
        }
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn resolve__retry_preserve_or_hold() {
        let retrying = kani::any();
        let mut record = EffectRecord {
            operation: "a".into(),
            trail: if retrying {
                vec![EffectPhase::Intent, EffectPhase::Absent]
            } else {
                vec![EffectPhase::Intent]
            },
            retrying,
            result: None,
        };
        let outcome = if kani::any() {
            EffectOutcome::ConfirmedNotApplied
        } else if kani::any() {
            EffectOutcome::ConfirmedSuccess
        } else {
            EffectOutcome::Uncertain
        };
        let receipt = kani::any::<bool>();
        let phase = resolve(&mut record, outcome, receipt.then(|| "r".into()));
        let count = record.trail.len();
        let next = admit_effect("i", "a", Some(record), false);
        match outcome {
            EffectOutcome::ConfirmedNotApplied => {
                assert!(phase == Some(EffectPhase::Absent) && count == 2);
                assert!(matches!(next, Ok(Admission::Invoke(_))));
            }
            EffectOutcome::ConfirmedSuccess if receipt => {
                assert!(phase == Some(EffectPhase::Confirmed));
                assert!(matches!(next, Ok(Admission::Recorded(value)) if value == "r"));
            }
            _ => {
                assert!(phase.is_none());
                assert!(matches!(next, Err(EffectError::Held)));
            }
        }
    }
}
