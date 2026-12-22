use orbist_fleet::{Durable, ReplicaError};
use serde::{Deserialize, Serialize};

use super::{AgentError, agent_launches, disown_login, record_login};
use crate::journal;

const BOUND_ORIGINS: [&str; 3] = ["system", "OS-keychain-only", "enterprise-bound"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lease {
    pub account: String,
    pub holder: String,
    pub epoch: u64,
    pub bound: bool,
    pub refreshing: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum LeaseError {
    #[error("no lease")]
    Unknown,
    #[error("stale epoch")]
    Stale,
    #[error("busy")]
    Busy,
    #[error("device bound")]
    Bound,
    #[error("device revoked")]
    Revoked,
    #[error(transparent)]
    Login(#[from] AgentError),
    #[error(transparent)]
    Journal(#[from] ReplicaError),
}

fn key(account: &str) -> String {
    format!("lease/{account}")
}

fn barred_key(device: &str) -> String {
    format!("barred/{device}")
}

pub fn bar_device(journal: &mut impl Durable, device: &str) -> Result<(), ReplicaError> {
    journal.record(&[journal::put(barred_key(device), &true)?])
}

fn barred(journal: &impl Durable, device: &str) -> Result<bool, ReplicaError> {
    Ok(journal::read(journal, &barred_key(device))?.unwrap_or_default())
}

pub fn lease(journal: &impl Durable, account: &str) -> Result<Option<Lease>, ReplicaError> {
    journal::read(journal, &key(account))
}

fn held(journal: &impl Durable, account: &str) -> Result<Lease, LeaseError> {
    if account.trim().is_empty() {
        return Err(LeaseError::Unknown);
    }
    lease(journal, account)?
        .filter(|lease| lease.account == account)
        .ok_or(LeaseError::Unknown)
}

pub fn store_lease(journal: &mut impl Durable, lease: &Lease) -> Result<(), ReplicaError> {
    journal.record(&[journal::put(key(&lease.account), lease)?])
}

pub fn import_login(
    journal: &mut impl Durable,
    account: &str,
    provider: &str,
    device: &str,
    origin: &str,
) -> Result<Lease, LeaseError> {
    if account.trim().is_empty() || device.trim().is_empty() {
        return Err(LeaseError::Unknown);
    }
    if barred(journal, device)? {
        return Err(LeaseError::Revoked);
    }
    if let Some(known) = lease(journal, account)? {
        return Ok(known);
    }
    record_login(journal, account, provider)?;
    if origin == "other user" {
        disown_login(journal, account)?;
    }
    let lease = Lease {
        account: account.to_owned(),
        holder: device.to_owned(),
        epoch: 1,
        bound: BOUND_ORIGINS.contains(&origin),
        refreshing: false,
    };
    store_lease(journal, &lease)?;
    Ok(lease)
}

fn busy(journal: &impl Durable, lease: &Lease) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Check for active launches before transferring custody");
    Ok(agent_launches(journal)?
        .iter()
        .any(|launch| launch.account == lease.account))
}

pub fn transfer_lease(
    journal: &mut impl Durable,
    account: &str,
    target: &str,
    epoch: u64,
) -> Result<Lease, LeaseError> {
    let lease = held(journal, account)?;
    orbist_trace::skip!("Persist only a permitted transfer");
    let moved = transfer(
        lease,
        target,
        epoch,
        |device| barred(journal, device),
        |lease| busy(journal, lease),
    )?;
    store_lease(journal, &moved)?;
    Ok(moved)
}

fn transfer(
    lease: Lease,
    target: &str,
    epoch: u64,
    revoked: impl Fn(&str) -> Result<bool, ReplicaError>,
    occupied: impl FnOnce(&Lease) -> Result<bool, ReplicaError>,
) -> Result<Lease, LeaseError> {
    orbist_trace::skip!("Check custody without logging device or account identifiers");
    if lease.bound {
        return Err(LeaseError::Bound);
    }
    if revoked(target)? || revoked(&lease.holder)? {
        return Err(LeaseError::Revoked);
    }
    if lease.epoch != epoch
        || lease.holder.trim().is_empty()
        || target.trim().is_empty()
        || target == lease.holder
    {
        return Err(LeaseError::Stale);
    }
    if lease.refreshing || occupied(&lease)? {
        return Err(LeaseError::Busy);
    }
    Ok(Lease {
        holder: target.to_owned(),
        epoch: epoch.checked_add(1).ok_or(LeaseError::Stale)?,
        ..lease
    })
}

pub fn authorize_epoch(
    journal: &impl Durable,
    account: &str,
    device: &str,
    epoch: u64,
) -> Result<Lease, LeaseError> {
    let lease = held(journal, account)?;
    orbist_trace::skip!("Check current lease ownership");
    authorize_holder(lease, device, epoch, barred(journal, device)?)
}

fn authorize_holder(
    lease: Lease,
    device: &str,
    epoch: u64,
    revoked: bool,
) -> Result<Lease, LeaseError> {
    orbist_trace::skip!("Check holder and generation without exposing account details");
    if revoked {
        return Err(LeaseError::Revoked);
    }
    if device.trim().is_empty() || lease.holder != device || lease.epoch != epoch {
        return Err(LeaseError::Stale);
    }
    Ok(lease)
}

#[derive(Debug)]
pub struct RefreshAttempt {
    lease: Lease,
    sequence: u64,
}

fn refresh_key(account: &str) -> String {
    format!("refresh-sequence/{account}")
}

pub fn begin_refresh(
    journal: &mut impl Durable,
    account: &str,
    device: &str,
    epoch: u64,
) -> Result<RefreshAttempt, LeaseError> {
    orbist_trace::skip!("Persist refresh ownership and sequence together");
    let lease = authorize_epoch(journal, account, device, epoch)?;
    let counter = refresh_key(account);
    let attempt = start_refresh(lease, || journal::read(journal, &counter))?;
    journal.record(&[
        journal::put(key(account), &attempt.lease)?,
        journal::put(counter, &attempt.sequence)?,
    ])?;
    Ok(attempt)
}

fn start_refresh(
    mut lease: Lease,
    previous: impl FnOnce() -> Result<Option<u64>, ReplicaError>,
) -> Result<RefreshAttempt, LeaseError> {
    orbist_trace::skip!("Reserve one refresh sequence for the current holder");
    if lease.refreshing {
        return Err(LeaseError::Busy);
    }
    let sequence = previous()?
        .unwrap_or_default()
        .checked_add(1)
        .ok_or(LeaseError::Stale)?;
    lease.refreshing = true;
    Ok(RefreshAttempt { lease, sequence })
}

pub fn finish_refresh(
    journal: &mut impl Durable,
    attempt: &RefreshAttempt,
) -> Result<(), LeaseError> {
    let expected = &attempt.lease;
    orbist_trace::skip!("Persist only a matching refresh completion");
    let actual = authorize_epoch(journal, &expected.account, &expected.holder, expected.epoch)?;
    let completed = complete_refresh(actual, attempt, || {
        journal::read(journal, &refresh_key(&expected.account))
    })?;
    store_lease(journal, &completed)?;
    Ok(())
}

fn complete_refresh(
    mut actual: Lease,
    attempt: &RefreshAttempt,
    sequence: impl FnOnce() -> Result<Option<u64>, ReplicaError>,
) -> Result<Lease, LeaseError> {
    orbist_trace::skip!("Fence obsolete refresh attempts");
    if actual != attempt.lease || sequence()? != Some(attempt.sequence) {
        return Err(LeaseError::Stale);
    }
    actual.refreshing = false;
    Ok(actual)
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    fn current() -> Lease {
        Lease {
            account: "x".into(),
            holder: "a".into(),
            epoch: kani::any(),
            bound: kani::any(),
            refreshing: kani::any(),
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn transfer__exclusive_idle_custody() {
        let lease = current();
        let epoch = kani::any();
        let source_barred = kani::any();
        let target_barred = kani::any();
        let active = kani::any();
        let target = if kani::any() {
            "b"
        } else if kani::any() {
            "a"
        } else {
            " "
        };
        let result = transfer(
            lease.clone(),
            target,
            epoch,
            |device| {
                Ok(if device == "a" {
                    source_barred
                } else {
                    target_barred
                })
            },
            |_| Ok(active),
        );
        let eligible = !lease.bound
            && !source_barred
            && !target_barred
            && target == "b"
            && epoch == lease.epoch
            && epoch < u64::MAX
            && !lease.refreshing
            && !active;
        assert_eq!(result.is_ok(), eligible);
        kani::cover!(result.is_ok());
        if let Ok(next) = result {
            assert!(next.account == lease.account && next.holder == "b" && next.epoch == epoch + 1);
            assert!(!next.bound && !next.refreshing);
            assert!(authorize_holder(next.clone(), "a", next.epoch, false).is_err());
            assert!(authorize_holder(next.clone(), "b", epoch, false).is_err());
            assert!(authorize_holder(next, "b", epoch + 1, false).is_ok());
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn authorize_holder__current_unrevoked_only() {
        let lease = current();
        let epoch = kani::any();
        let revoked = kani::any();
        let device = if kani::any() { "a" } else { "b" };
        let result = authorize_holder(lease.clone(), device, epoch, revoked);
        assert_eq!(
            result.is_ok(),
            !revoked && device == "a" && epoch == lease.epoch
        );
        if let Ok(authorized) = result {
            assert!(authorized == lease);
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn start_refresh__no_overlap_or_sequence_reuse() {
        let lease = current();
        let previous: Option<u64> = kani::any();
        let result = start_refresh(lease.clone(), || Ok(previous));
        assert_eq!(
            result.is_ok(),
            !lease.refreshing && previous != Some(u64::MAX)
        );
        kani::cover!(result.is_ok() && previous.is_some());
        if let Ok(attempt) = result {
            assert!(attempt.sequence == previous.unwrap_or_default() + 1);
            assert!(
                attempt.lease.refreshing
                    && attempt.lease.epoch == lease.epoch
                    && attempt.lease.holder == lease.holder
            );
            assert!(matches!(
                start_refresh(attempt.lease, || Ok(Some(attempt.sequence))),
                Err(LeaseError::Busy)
            ));
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn complete_refresh__single_matching_attempt() {
        let mut lease = current();
        lease.refreshing = true;
        let attempt = RefreshAttempt {
            lease: lease.clone(),
            sequence: kani::any(),
        };
        let sequence: Option<u64> = kani::any();
        lease.epoch = kani::any();
        lease.refreshing = kani::any();
        let result = complete_refresh(lease.clone(), &attempt, || Ok(sequence));
        assert_eq!(
            result.is_ok(),
            lease.refreshing
                && lease.epoch == attempt.lease.epoch
                && sequence == Some(attempt.sequence)
        );
        kani::cover!(result.is_ok());
        if let Ok(done) = result {
            lease.refreshing = false;
            assert!(done == lease);
            assert!(complete_refresh(done, &attempt, || Ok(sequence)).is_err());
        }
    }
}
