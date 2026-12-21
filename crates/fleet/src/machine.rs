use crate::{Coordinator, Liveness, ReplicaError, durable::put};
use orbist_protocol::{
    ControlOrder, DeviceControl, NodeKey, control::MACHINE_BIT, fleet::SettingConflictView,
};
use orbist_store::Scope;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingRecord {
    pub value: String,
    #[serde(default)]
    pub applied_value: Option<String>,
    pub source: String,
    pub target: String,
    pub desired_rev: u64,
    pub applied_rev: u64,
    #[serde(default)]
    pub policy_limit: Option<String>,
    #[serde(default)]
    pub conflict: Option<SettingConflictView>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MachineConfigRecord {
    #[serde(default)]
    pub desired_rev: u64,
    #[serde(default)]
    pub applied_rev: u64,
    #[serde(default)]
    pub last_verified_ms: Option<u64>,
    #[serde(default)]
    pub standalone_homes: bool,
    #[serde(default)]
    pub failed_revision: Option<u64>,
    #[serde(default)]
    pub overrides: BTreeMap<String, SettingRecord>,
}

#[must_use]
pub fn config_key(node: &NodeKey) -> String {
    orbist_trace::skip!("Pure journal key formatter for machine configuration");
    format!("desktop/machine_config/{}", node.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiptDecision {
    Ignore,
    Apply(u64),
}

#[must_use]
pub fn decide_receipt(
    desired_rev: u64,
    applied_rev: u64,
    reported_rev: Option<u64>,
    has_conflict: bool,
    is_online: bool,
    is_revoked: bool,
) -> ReceiptDecision {
    orbist_trace::skip!("Pure receipt admission check; caller records accepted advances");
    if !is_online || is_revoked || has_conflict {
        return ReceiptDecision::Ignore;
    }
    let Some(rev) = reported_rev else {
        return ReceiptDecision::Ignore;
    };
    if rev <= applied_rev || rev != desired_rev {
        return ReceiptDecision::Ignore;
    }
    ReceiptDecision::Apply(rev)
}

#[must_use]
pub fn entry_matches_receipt(
    entry_desired_rev: u64,
    entry_applied_rev: u64,
    machine_desired_rev: u64,
    receipt_rev: u64,
) -> bool {
    orbist_trace::skip!("Pure check matching an override revision against a receipt");
    if entry_applied_rev >= entry_desired_rev {
        return false;
    }
    receipt_rev == machine_desired_rev && entry_desired_rev <= receipt_rev
}

pub fn record_worker_revision(
    home: &mut Coordinator,
    node: &NodeKey,
    applied_rev_hint: Option<&str>,
    verified_ms: Option<u64>,
) -> Result<(), ReplicaError> {
    let Some(mut record) = load(home, node)? else {
        return Ok(());
    };
    let status = home.status(node, home.now()).map(|s| s.liveness);
    let reported_rev = applied_rev_hint.and_then(|hint| hint.trim().parse::<u64>().ok());
    let has_conflict = record
        .overrides
        .values()
        .any(|entry| entry.conflict.is_some());
    let decision = decide_receipt(
        record.desired_rev,
        record.applied_rev,
        reported_rev,
        has_conflict,
        status == Some(Liveness::Online),
        status == Some(Liveness::Revoked),
    );
    let ReceiptDecision::Apply(rev) = decision else {
        orbist_trace::skip!(
            "Absent, stale, out-of-range, offline, conflicted, or revoked receipt ignored"
        );
        return Ok(());
    };
    orbist_trace::event!(
        "fleet.worker_revision_recorded",
        "node": node.0.clone(),
        "applied_rev": rev
    );
    record.applied_rev = rev;
    if let Some(verified) = verified_ms
        && record.last_verified_ms.is_none_or(|prev| verified > prev)
    {
        record.last_verified_ms = Some(verified);
    }
    for entry in record.overrides.values_mut() {
        if entry_matches_receipt(
            entry.desired_rev,
            entry.applied_rev,
            record.desired_rev,
            rev,
        ) {
            entry.applied_rev = entry.desired_rev;
            entry.applied_value = Some(entry.value.clone());
        }
    }
    save(home, node, &record)
}

fn load(home: &Coordinator, node: &NodeKey) -> Result<Option<MachineConfigRecord>, ReplicaError> {
    orbist_trace::skip!("Read-only lookup for the authenticated worker");
    home.lookup(Scope::Engine, &config_key(node))?
        .map(|r| serde_json::from_value(r.value).map_err(Into::into))
        .transpose()
}

fn save(
    home: &mut Coordinator,
    node: &NodeKey,
    record: &MachineConfigRecord,
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Control settlement traces the revision without the values");
    home.commit_with(None, &[put(Scope::Engine, &config_key(node), record, 0)?])
        .map_err(|_| ReplicaError::Unreplicated)
}

pub(crate) fn pending(home: &Coordinator, node: &NodeKey) -> Option<ControlOrder> {
    orbist_trace::skip!("Repeated session poll for a pending machine snapshot");
    let record = load(home, node).ok()??;
    let revision = record.desired_rev;
    if revision <= record.applied_rev
        || revision >= MACHINE_BIT
        || record.failed_revision == Some(revision)
        || record
            .overrides
            .values()
            .any(|entry| entry.conflict.is_some())
    {
        return None;
    }
    let values = record
        .overrides
        .into_iter()
        .map(|(key, entry)| (key, entry.value))
        .collect();
    orbist_protocol::control::valid_machine_values(&values).then_some(ControlOrder {
        id: MACHINE_BIT | revision,
        action: DeviceControl::Machine { values },
    })
}

pub(crate) fn settle(
    home: &mut Coordinator,
    node: &NodeKey,
    revision: u64,
    failed: bool,
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Control settlement logs the authenticated peer and outcome");
    if failed {
        if let Some(mut record) = load(home, node)?
            && record.desired_rev == revision
            && revision > record.applied_rev
        {
            record.failed_revision = Some(revision);
            save(home, node, &record)?;
        }
        return Ok(());
    }
    record_worker_revision(home, node, Some(&revision.to_string()), Some(home.now().0))
}
