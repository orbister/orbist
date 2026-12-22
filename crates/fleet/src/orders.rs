use orbist_store::{Change, Scope};
use serde::{Deserialize, Serialize};

use crate::{
    Durable, ReplicaError,
    durable::{find, put},
};

#[derive(Debug, thiserror::Error)]
pub enum OrderError {
    #[error("no such approval")]
    Unknown,
    #[error("the approval was revoked")]
    Revoked,
    #[error("the approval was already used")]
    Spent,
    #[error("the approval expired")]
    Expired,
    #[error("the operation is outside the approved scope")]
    OutOfScope,
    #[error(transparent)]
    Durability(#[from] ReplicaError),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub scope: String,
    pub spent: bool,
    pub revoked: bool,
    #[serde(default)]
    pub expires_at: Option<u64>,
}

pub fn accept_request(
    log: &mut impl Durable,
    request: &str,
    text: &str,
) -> Result<(), ReplicaError> {
    log.record(&[put(Scope::Requests, request, &text, 0)?])
}

pub fn request(log: &impl Durable, request: &str) -> Result<Option<String>, ReplicaError> {
    find(log, Scope::Requests, request)
}

pub fn requests(log: &impl Durable) -> Result<Vec<String>, ReplicaError> {
    log.records(Scope::Requests)?
        .into_iter()
        .map(|record| serde_json::from_value(record.value).map_err(Into::into))
        .collect()
}

pub fn approvals(log: &impl Durable) -> Result<Vec<(String, Approval)>, ReplicaError> {
    log.records(Scope::Approvals)?
        .into_iter()
        .map(|record| Ok((record.key, serde_json::from_value(record.value)?)))
        .collect()
}

pub fn approve(log: &mut impl Durable, approval: &str, scope: &str) -> Result<(), ReplicaError> {
    let record = Approval {
        scope: scope.to_owned(),
        spent: false,
        revoked: false,
        expires_at: None,
    };
    save(log, approval, &record)
}

pub fn reserve_launch(
    log: &mut impl Durable,
    approval: &str,
    digest: &str,
    now_ms: u64,
) -> Result<(), OrderError> {
    orbist_trace::event!("order.launch_reserved", "approval": approval, "now_ms": now_ms);
    match standing(log, approval, digest, now_ms) {
        Err(OrderError::Unknown) => {
            let window = crate::coordinator::HEARTBEAT_TIMEOUT.as_secs() * 1000;
            save(
                log,
                approval,
                &Approval {
                    scope: digest.to_owned(),
                    spent: false,
                    revoked: false,
                    expires_at: Some(now_ms.saturating_add(window)),
                },
            )?;
            Ok(())
        }
        other => other.map(drop),
    }
}

pub fn revoke(log: &mut impl Durable, approval: &str) -> Result<(), OrderError> {
    let mut record = load(log, approval)?;
    record.revoked = true;
    Ok(save(log, approval, &record)?)
}

pub fn expire(log: &mut impl Durable, approval: &str, at: u64) -> Result<(), OrderError> {
    let mut record = load(log, approval)?;
    record.expires_at = Some(at);
    Ok(save(log, approval, &record)?)
}

pub fn standing(
    log: &impl Durable,
    approval: &str,
    operation: &str,
    now: u64,
) -> Result<Approval, OrderError> {
    orbist_trace::skip!("Checks authorization against a durable approval without consuming it");
    let record = load(log, approval)?;
    record.validate(operation, now)?;
    Ok(record)
}

impl Approval {
    fn validate(&self, operation: &str, now: u64) -> Result<(), OrderError> {
        orbist_trace::skip!("Checks revocation, expiration and exact scope before approval use");
        if self.revoked {
            Err(OrderError::Revoked)
        } else if self.expires_at.is_some_and(|at| at <= now) {
            Err(OrderError::Expired)
        } else if self.scope != operation {
            Err(OrderError::OutOfScope)
        } else {
            Ok(())
        }
    }

    fn consume(&mut self, operation: &str, now: u64) -> Result<(), OrderError> {
        orbist_trace::skip!("Stages a single-use approval for the caller's journal transaction");
        self.validate(operation, now)?;
        if self.spent {
            return Err(OrderError::Spent);
        }
        self.spent = true;
        Ok(())
    }
}

pub fn spending(
    log: &impl Durable,
    approval: &str,
    operation: &str,
    now: u64,
) -> Result<Change, OrderError> {
    orbist_trace::skip!("Prepares a validated spent receipt without committing a change");
    let mut record = load(log, approval)?;
    record.consume(operation, now)?;
    Ok(put(Scope::Approvals, approval, &record, 0)?)
}

pub fn spend(log: &mut impl Durable, approval: &str, operation: &str) -> Result<(), OrderError> {
    let change = spending(log, approval, operation, 0)?;
    Ok(log.record(&[change])?)
}

fn load(log: &impl Durable, approval: &str) -> Result<Approval, OrderError> {
    find(log, Scope::Approvals, approval)?.ok_or(OrderError::Unknown)
}

fn save(log: &mut impl Durable, approval: &str, record: &Approval) -> Result<(), ReplicaError> {
    log.record(&[put(Scope::Approvals, approval, record, 0)?])
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    fn record() -> Approval {
        Approval {
            scope: "a".into(),
            spent: kani::any(),
            revoked: kani::any(),
            expires_at: kani::any(),
        }
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn approval_validate__revoked_then_expired_then_exact_scope() {
        let approval = record();
        let now = kani::any();
        let same = kani::any();
        let result = approval.validate(if same { "a" } else { "b" }, now);
        if approval.revoked {
            assert!(matches!(result, Err(OrderError::Revoked)));
        } else if approval.expires_at.is_some_and(|end| now >= end) {
            assert!(matches!(result, Err(OrderError::Expired)));
        } else if !same {
            assert!(matches!(result, Err(OrderError::OutOfScope)));
        } else {
            assert!(result.is_ok());
        }
        kani::cover!(!approval.revoked && approval.expires_at == Some(now));
        kani::cover!(result.is_ok() && now == u64::MAX);
        std::mem::forget(result);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn approval_consume__no_double_spending_or_mutation_on_refusal() {
        let mut approval = record();
        let was_spent = approval.spent;
        let now = kani::any();
        let same = kani::any();
        let eligible = !was_spent
            && !approval.revoked
            && same
            && approval.expires_at.is_none_or(|end| now < end);
        let result = approval.consume(if same { "a" } else { "b" }, now);
        assert_eq!(result.is_ok(), eligible);
        assert_eq!(approval.spent, was_spent || eligible);
        if eligible {
            let second = approval.consume("a", now);
            assert!(matches!(second, Err(OrderError::Spent)));
            std::mem::forget(second);
        }
        kani::cover!(eligible);
        kani::cover!(was_spent && same && !approval.revoked && approval.expires_at.is_none());
        std::mem::forget(result);
    }
}
