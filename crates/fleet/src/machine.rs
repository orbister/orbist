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
    #[serde(default)]
    pub editor: Option<String>,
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
    pub failed_revision: Option<u64>,
    #[serde(default)]
    pub failed_reason: Option<String>,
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
    is_online: bool,
    is_revoked: bool,
) -> ReceiptDecision {
    orbist_trace::skip!("Pure receipt admission check; caller records accepted advances");
    if !is_online || is_revoked {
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
    let decision = decide_receipt(
        record.desired_rev,
        record.applied_rev,
        reported_rev,
        status == Some(Liveness::Online),
        status == Some(Liveness::Revoked),
    );
    let ReceiptDecision::Apply(rev) = decision else {
        orbist_trace::skip!(
            "Absent, stale, out-of-range, offline or revoked receipt ignored"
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
    for entry in record
        .overrides
        .values_mut()
        .filter(|entry| entry.conflict.is_none())
    {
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
    {
        return None;
    }
    let values = record
        .overrides
        .into_iter()
        .filter_map(|(key, entry)| {
            if entry.conflict.is_some() {
                entry.applied_value.map(|value| (key, value))
            } else {
                Some((key, entry.value))
            }
        })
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
    failure: Option<&str>,
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Control settlement logs the authenticated peer and outcome");
    if let Some(reason) = failure {
        if let Some(mut record) = load(home, node)?
            && record.desired_rev == revision
            && revision > record.applied_rev
        {
            record.failed_revision = Some(revision);
            record.failed_reason = Some(reason.to_owned());
            save(home, node, &record)?;
        }
        return Ok(());
    }
    record_worker_revision(home, node, Some(&revision.to_string()), Some(home.now().0))
}

/// Machine settings a launch of `driver` reads. The launch and the
/// placement hold both use this list, so work waits only for what it uses.
#[must_use]
pub fn launch_reads(driver: &str) -> &'static [&'static str] {
    orbist_trace::skip!("Pure list of machine settings read by a launch");
    if same_harness("codex", driver) {
        &["Harness", "Account", "Environment"]
    } else {
        &["Harness", "Account"]
    }
}

/// Stored for compatibility but read by no launch yet.
#[must_use]
pub fn saved_only(key: &str) -> bool {
    orbist_trace::skip!("Pure classification of machine settings without a launch effect");
    matches!(key, "Credential" | "Skill" | "Version")
}

/// Worker drivers and local providers name Antigravity differently.
#[must_use]
pub fn same_harness(setting: &str, driver: &str) -> bool {
    orbist_trace::skip!("Pure harness name comparison");
    let canonical = |name: &str| {
        let name = name.trim().to_ascii_lowercase();
        if name == "agy" {
            "antigravity".to_owned()
        } else {
            name
        }
    };
    canonical(setting) == canonical(driver)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    InStep,
    /// The device holds a higher revision than this coordinator knows.
    Ahead(u64),
    /// The device lost revisions it had confirmed.
    Lost(u64),
}

/// Compare the revision a device reports holding with the coordinator's record.
#[must_use]
pub fn in_step(desired_rev: u64, applied_rev: u64, reported: u64) -> Step {
    orbist_trace::skip!("Pure comparison of a device's installed revision");
    if reported > desired_rev {
        Step::Ahead(reported.saturating_add(1).min(MACHINE_BIT - 1))
    } else if reported < applied_rev {
        Step::Lost(reported)
    } else {
        Step::InStep
    }
}

/// Bring the record back in step with the revision a device reports at connect.
/// This never confirms a revision: it only raises the desired revision above the
/// device's or withdraws confirmations the device no longer holds.
pub(crate) fn reconcile(
    home: &mut Coordinator,
    node: &NodeKey,
    reported: u64,
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Connect-time revision check; the resend is traced by the control order");
    let Some(mut record) = load(home, node)? else {
        return Ok(());
    };
    if record.overrides.is_empty() {
        return Ok(());
    }
    match in_step(record.desired_rev, record.applied_rev, reported) {
        Step::InStep => return Ok(()),
        Step::Ahead(next) => {
            record.desired_rev = next;
            for entry in record.overrides.values_mut() {
                entry.desired_rev = next;
            }
        }
        Step::Lost(held) => {
            record.applied_rev = held;
            for entry in record.overrides.values_mut() {
                if entry.applied_rev > held {
                    entry.applied_rev = held;
                    entry.applied_value = None;
                }
            }
        }
    }
    record.failed_revision = None;
    record.failed_reason = None;
    orbist_trace::event!("fleet.machine_revision_reconciled", "node": node.0.as_str(), "reported": reported);
    save(home, node, &record)
}

/// Clear a failed install so the same revision is sent again.
pub fn retry(home: &mut Coordinator, node: &NodeKey) -> Result<bool, ReplicaError> {
    orbist_trace::event!("fleet.machine_retry", "node": node.0.as_str());
    let Some(mut record) = load(home, node)? else {
        return Ok(false);
    };
    if record.failed_revision.take().is_none() {
        return Ok(false);
    }
    record.failed_reason = None;
    save(home, node, &record).map(|()| true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipt_requires_exact_revision_and_ignores_absent_stale_future_offline_or_revoked() {
        for (desired, applied, reported, online, revoked) in [
            (3, 1, None, true, false),
            (3, 2, Some(1), true, false),
            (3, 2, Some(2), true, false),
            (3, 1, Some(4), true, false),
            (3, 1, Some(3), false, false),
            (3, 1, Some(3), true, true),
            (3, 1, Some(2), true, false),
        ] {
            assert_eq!(
                decide_receipt(desired, applied, reported, online, revoked),
                ReceiptDecision::Ignore
            );
        }
        assert_eq!(
            decide_receipt(3, 1, Some(3), true, false),
            ReceiptDecision::Apply(3)
        );
        assert!(!entry_matches_receipt(3, 1, 3, 2));
        assert!(!entry_matches_receipt(2, 1, 3, 2));
        assert!(entry_matches_receipt(2, 1, 3, 3));
        assert!(entry_matches_receipt(3, 1, 3, 3));
        assert!(!entry_matches_receipt(3, 3, 3, 3));
    }

    #[test]
    fn a_device_ahead_or_behind_is_brought_back_in_step() {
        assert_eq!(in_step(4, 4, 4), Step::InStep);
        assert_eq!(in_step(4, 2, 3), Step::InStep);
        assert_eq!(in_step(4, 4, 9), Step::Ahead(10));
        assert_eq!(in_step(4, 4, 0), Step::Lost(0));
    }

    #[test]
    fn only_codex_reads_the_environment_and_antigravity_names_match() {
        assert!(launch_reads("codex").contains(&"Environment"));
        for driver in ["claude", "agy", "antigravity", "pi"] {
            assert_eq!(launch_reads(driver), ["Harness", "Account"]);
        }
        assert!(same_harness("antigravity", "agy"));
        assert!(!same_harness("claude", "codex"));
        assert!(saved_only("Credential") && !saved_only("Environment"));
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    fn a_receipt_applies_only_the_exact_pending_revision() {
        let desired: u64 = kani::any();
        let applied: u64 = kani::any();
        let reported: Option<u64> = kani::any();
        let online: bool = kani::any();
        let revoked: bool = kani::any();
        if let ReceiptDecision::Apply(rev) =
            decide_receipt(desired, applied, reported, online, revoked)
        {
            assert!(online && !revoked);
            assert_eq!(Some(rev), reported);
            assert_eq!(rev, desired);
            assert!(rev > applied);
        }
    }

    #[kani::proof]
    fn an_entry_is_confirmed_only_by_its_machine_revision() {
        let entry_desired: u64 = kani::any();
        let entry_applied: u64 = kani::any();
        let machine_desired: u64 = kani::any();
        let receipt: u64 = kani::any();
        if entry_matches_receipt(entry_desired, entry_applied, machine_desired, receipt) {
            assert!(entry_applied < entry_desired);
            assert!(entry_desired <= receipt);
            assert_eq!(receipt, machine_desired);
        }
    }

    #[kani::proof]
    fn reconcile_never_confirms() {
        let desired: u64 = kani::any();
        let applied: u64 = kani::any();
        let reported: u64 = kani::any();
        kani::assume(applied <= desired && desired < MACHINE_BIT);
        match in_step(desired, applied, reported) {
            Step::Ahead(next) => assert!(next > desired && next < MACHINE_BIT),
            Step::Lost(held) => assert!(held < applied),
            Step::InStep => assert!(reported >= applied && reported <= desired),
        }
    }
}
