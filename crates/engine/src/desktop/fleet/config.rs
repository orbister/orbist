use std::collections::BTreeMap;

use orbist_fleet::machine::config_key;
pub use orbist_fleet::machine::{MachineConfigRecord, SettingRecord, record_worker_revision};
use orbist_fleet::{Coordinator, Liveness, ReplicaError};
use orbist_protocol::{
    NodeKey,
    cloud::Profile,
    fleet::{EffectiveSettingView, MachineConfigurationView, SettingConflictView},
};

use crate::journal;

use orbist_fleet::machine::{launch_reads, saved_only};

/// Every edit arrives over the owner's local socket today.
pub const LOCAL_EDITOR: &str = "local";

/// Machine settings the service accepts. Credential, Skill and Version are
/// stored for compatibility only.
const MACHINE_KEYS: [&str; 6] = ["Harness", "Account", "Environment", "Credential", "Skill", "Version"];

pub const SETTING_KEYS: [&str; 9] = [
    "Harness",
    "Account",
    "Credential",
    "Environment",
    "MCP",
    "Skill",
    "Version",
    "Permission",
    "Routing",
];

fn profile_key(node: &NodeKey) -> String {
    orbist_trace::skip!("Pure journal key formatter for machine access profile");
    format!("desktop/member_profile/{}", node.0)
}

pub fn set_member_profile(
    home: &mut Coordinator,
    node: &NodeKey,
    profile: Profile,
) -> Result<(), ReplicaError> {
    orbist_trace::event!("fleet.profile_set", "node": node.0.clone());
    super::commit(home, journal::put(profile_key(node), &profile)?)
}

pub fn member_profile(home: &Coordinator, node: &NodeKey) -> Result<Profile, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of a member's access profile");
    Ok(journal::get(home, &profile_key(node))?.unwrap_or(Profile::Worker))
}

fn load_record(home: &Coordinator, node: &NodeKey) -> Result<MachineConfigRecord, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of stored machine configuration");
    Ok(
        journal::get(home, &config_key(node))?.unwrap_or_else(|| MachineConfigRecord {
            desired_rev: 1,
            applied_rev: 1,
            last_verified_ms: None,
            failed_revision: None,
            failed_reason: None,
            overrides: BTreeMap::new(),
        }),
    )
}

fn save_record(
    home: &mut Coordinator,
    node: &NodeKey,
    record: &MachineConfigRecord,
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Persists updated machine configuration record");
    super::commit(home, journal::put(config_key(node), record)?)
}

fn enforce_policy_limit(key: &str, raw_value: &str) -> Result<(String, Option<String>), String> {
    orbist_trace::skip!("Pure managed policy and harness limit check");
    let value = raw_value.trim();
    if value.is_empty() {
        return Err("Setting value cannot be empty.".to_owned());
    }
    if key.eq_ignore_ascii_case("Credential")
        && !value.starts_with("vault://")
        && !matches!(value, "system" | "keyring" | "default")
    {
        return Ok((
            "vault://restricted".to_owned(),
            Some("Credentials must use a vault reference or system login".to_owned()),
        ));
    }
    let lower = value.to_ascii_lowercase();
    if key.eq_ignore_ascii_case("Environment") && lower.contains("danger-full-access") {
        return Ok((
            "workspace-write".to_owned(),
            Some("Clamped to workspace-write by harness sandbox limit".to_owned()),
        ));
    }
    if key.eq_ignore_ascii_case("Environment") && !matches!(value, "workspace-write" | "read-only")
    {
        return Err("Environment accepts workspace-write or read-only".to_owned());
    }
    Ok((value.to_owned(), None))
}

fn machine_label(home: &Coordinator, node: &NodeKey) -> String {
    orbist_trace::skip!("Pure lookup of machine display name");
    if *node == home.identity().node_key {
        let name = home.identity().device_name.as_str();
        if name.is_empty() || name == "embedded" {
            return "This computer".to_owned();
        }
        return name.to_owned();
    }
    home.member_name(node)
        .filter(|name| !name.is_empty())
        .unwrap_or(&node.0)
        .to_owned()
}

fn is_remote_offline(home: &Coordinator, node: &NodeKey) -> bool {
    orbist_trace::skip!("Read-only check of whether a remote member is offline");
    *node != home.identity().node_key
        && home
            .status(node, home.now())
            .is_none_or(|status| status.liveness != Liveness::Online)
}

fn is_revoked(home: &Coordinator, node: &NodeKey) -> bool {
    orbist_trace::skip!("Read-only check of whether a member has been revoked");
    *node != home.identity().node_key
        && home
            .status(node, home.now())
            .is_some_and(|status| status.liveness == Liveness::Revoked)
}

fn has_pending_or_conflict(record: &MachineConfigRecord) -> bool {
    orbist_trace::skip!("Pure check for unapplied revisions or unresolved conflicts");
    record.applied_rev < record.desired_rev
        || record
            .overrides
            .values()
            .any(|entry| entry.applied_rev < entry.desired_rev || entry.conflict.is_some())
}

fn device_key(key: &str) -> bool {
    orbist_trace::skip!("Typed settings must use the device revision protocol");
    [
        "Cap",
        "Preset",
        "Routing",
        "Permission",
        "MCP",
        "Diagnostics",
        "Reference",
    ]
    .iter()
    .any(|name| key.trim().eq_ignore_ascii_case(name))
}

pub fn edit_machine_setting(
    home: &mut Coordinator,
    target: &str,
    key: &str,
    raw_value: &str,
    now_ms: u64,
) -> Result<MachineConfigurationView, String> {
    orbist_trace::skip!("edit_machine_setting_by traces the edit");
    edit_machine_setting_by(home, target, key, raw_value, now_ms, LOCAL_EDITOR)
}

fn resolve_node(home: &Coordinator, target: &str) -> NodeKey {
    orbist_trace::skip!("Pure lookup of a member by name or key");
    super::resolve_member(home, target).unwrap_or_else(|| {
        if target == "This computer" || target == home.identity().device_name || target.is_empty()
        {
            home.identity().node_key.clone()
        } else {
            NodeKey(target.to_owned())
        }
    })
}

/// Values a launch on `node` can honour for `key`, or `None` when any value is accepted.
fn offered_values(home: &Coordinator, node: &NodeKey, key: &str) -> Option<Vec<String>> {
    orbist_trace::skip!("Read-only list of harnesses and accounts set up on a device");
    let local = node == &home.identity().node_key;
    let pick = |driver: bool| -> Vec<String> {
        if local {
            crate::journal::list::<crate::execution::Login>(home, "login/")
                .unwrap_or_default()
                .into_iter()
                .map(|login| if driver { login.provider } else { login.account })
                .collect()
        } else {
            home.worker_profiles()
                .find(|(peer, _, _, _)| *peer == node)
                .map_or_else(Vec::new, |(_, profiles, _, _)| {
                    profiles
                        .iter()
                        .map(|p| if driver { p.driver.clone() } else { p.account.clone() })
                        .collect()
                })
        }
    };
    match key {
        "Harness" => Some(pick(true)),
        "Account" => Some(pick(false)),
        _ => None,
    }
}

pub fn edit_machine_setting_by(
    home: &mut Coordinator,
    target: &str,
    key: &str,
    raw_value: &str,
    now_ms: u64,
    editor: &str,
) -> Result<MachineConfigurationView, String> {
    let key = key.trim();
    if device_key(key) {
        return Err("Use device settings for this key".into());
    }
    if !MACHINE_KEYS.contains(&key) {
        return Err(format!("Unknown setting {key}"));
    }
    let node = resolve_node(home, target);
    let remote = node != home.identity().node_key;
    if remote && !home.member_nodes().any(|member| *member == node) {
        return Err("Unknown device".into());
    }
    if is_revoked(home, &node) {
        return Err("This device was removed".into());
    }
    if remote
        && !home
            .capabilities(&node)
            .contains(orbist_protocol::control::MACHINE_SETTINGS)
    {
        return Err("Update this device to change settings".into());
    }
    let (value, policy_limit) = enforce_policy_limit(key, raw_value)?;
    if let Some(offered) = offered_values(home, &node, key)
        && !offered
            .iter()
            .any(|known| orbist_fleet::machine::same_harness(known, &value))
    {
        return Err(format!("{value} is not set up on {}", machine_label(home, &node)));
    }
    if node != home.identity().node_key
        && !orbist_protocol::control::valid_machine_values(&BTreeMap::from([(
            key.to_owned(),
            value.clone(),
        )]))
    {
        return Err("Unsupported machine setting".into());
    }
    let mut record = load_record(home, &node).map_err(super::text)?;
    let machine = machine_label(home, &node);
    let offline = is_remote_offline(home, &node);
    let next_rev = record.desired_rev.saturating_add(1).max(2);
    let source = if remote {
        format!("device.{machine}")
    } else {
        "device.local".to_owned()
    };

    apply_setting_edit(
        &mut record,
        key,
        value,
        policy_limit,
        source,
        machine,
        remote,
        (next_rev, now_ms),
        editor,
    );
    orbist_trace::event!(
        "fleet.setting_edited",
        "node": node.0.clone(),
        "key": key,
        "offline": offline
    );
    save_record(home, &node, &record).map_err(super::text)?;
    machine_configuration(home, &node.0).map_err(super::text)
}

#[allow(clippy::too_many_arguments)]
fn apply_setting_edit(
    record: &mut MachineConfigRecord,
    key: &str,
    value: String,
    policy_limit: Option<String>,
    source: String,
    machine: String,
    deferred: bool,
    (next_rev, now_ms): (u64, u64),
    editor: &str,
) {
    orbist_trace::skip!("Updates a single machine setting record in memory before commit");
    if let Some(mut prev) = record.overrides.get(key).cloned() {
        if competing_edit(&prev, &value, editor) {
            prev.conflict = Some(SettingConflictView {
                ours: prev.value.clone(),
                theirs: value,
                reason: "Competing edit while prior revision is still pending".to_owned(),
            });
            prev.policy_limit = policy_limit.or(prev.policy_limit);
            record.overrides.insert(key.to_owned(), prev);
            return;
        }
        let applied_rev = if deferred { prev.applied_rev } else { next_rev };
        let applied_value = if deferred {
            prev.applied_value
        } else {
            Some(value.clone())
        };
        record.desired_rev = next_rev;
        if !deferred {
            record.applied_rev = next_rev;
            record.last_verified_ms = Some(now_ms);
        }
        record.overrides.insert(
            key.to_owned(),
            SettingRecord {
                value,
                applied_value,
                source,
                target: machine,
                desired_rev: next_rev,
                applied_rev,
                policy_limit,
                conflict: None,
                editor: Some(editor.to_owned()),
            },
        );
        return;
    }
    let base_rev = record.applied_rev.max(1);
    record.desired_rev = next_rev;
    let (applied_rev, applied_value) = if deferred {
        (base_rev, None)
    } else {
        record.applied_rev = next_rev;
        record.last_verified_ms = Some(now_ms);
        (next_rev, Some(value.clone()))
    };
    record.overrides.insert(
        key.to_owned(),
        SettingRecord {
            value,
            applied_value,
            source,
            target: machine,
            desired_rev: next_rev,
            applied_rev,
            policy_limit,
            conflict: None,
            editor: Some(editor.to_owned()),
        },
    );
}

/// A pending value conflicts only with a different editor's change; the same
/// editor's later change replaces it.
fn competing_edit(prev: &SettingRecord, value: &str, editor: &str) -> bool {
    orbist_trace::skip!("Pure conflict check between two editors");
    prev.desired_rev > prev.applied_rev
        && prev.value != value
        && prev.editor.as_deref().unwrap_or(LOCAL_EDITOR) != editor
}

pub fn resolve_setting_conflict(
    home: &mut Coordinator,
    target: &str,
    key: &str,
    keep_ours: bool,
    now_ms: u64,
) -> Result<MachineConfigurationView, String> {
    let node = super::resolve_member(home, target).unwrap_or_else(|| NodeKey(target.to_owned()));
    let mut record = load_record(home, &node).map_err(super::text)?;
    let Some(entry) = record.overrides.get_mut(key) else {
        return Err(format!("No pending conflict for {key}"));
    };
    let Some(conflict) = entry.conflict.take() else {
        return Err(format!("No conflict recorded for {key}"));
    };
    let chosen = if keep_ours {
        conflict.ours
    } else {
        conflict.theirs
    };
    record.desired_rev = record.desired_rev.saturating_add(1).max(2);
    entry.value.clone_from(&chosen);
    entry.desired_rev = record.desired_rev;
    let remote = node != home.identity().node_key;
    if !remote {
        entry.applied_rev = record.desired_rev;
        entry.applied_value = Some(chosen);
        let any_pending = record
            .overrides
            .values()
            .any(|item| item.applied_rev < item.desired_rev || item.conflict.is_some());
        if !any_pending {
            record.applied_rev = record.desired_rev;
            record.last_verified_ms = Some(now_ms);
        }
    }
    orbist_trace::event!(
        "fleet.setting_conflict_resolved",
        "node": node.0.clone(),
        "key": key,
        "keep_ours": keep_ours
    );
    save_record(home, &node, &record).map_err(super::text)?;
    machine_configuration(home, &node.0).map_err(super::text)
}

pub fn retry_machine_settings(
    home: &mut Coordinator,
    target: &str,
) -> Result<MachineConfigurationView, String> {
    orbist_trace::skip!("orbist_fleet::machine::retry traces the retry");
    let node = resolve_node(home, target);
    if !orbist_fleet::machine::retry(home, &node).map_err(super::text)? {
        return Err("Nothing to retry".into());
    }
    machine_configuration(home, &node.0).map_err(super::text)
}

fn push_override_view(
    key: &str,
    entry: &SettingRecord,
    show_transition: bool,
    settings: &mut Vec<EffectiveSettingView>,
    pending_settings: &mut Vec<String>,
    conflicts: &mut Vec<String>,
) {
    orbist_trace::skip!("Projects a stored setting override into a read-only view");
    let pending =
        !saved_only(key) && (entry.applied_rev < entry.desired_rev || entry.conflict.is_some());
    if pending {
        pending_settings.push(key.to_owned());
    }
    if let Some(conflict) = &entry.conflict {
        conflicts.push(format!(
            "{key}: {} vs {} ({})",
            conflict.ours, conflict.theirs, conflict.reason
        ));
    }
    let value = if show_transition && pending {
        entry.applied_value.as_deref().map_or_else(
            || entry.value.clone(),
            |applied| format!("{applied} -> {}", entry.value),
        )
    } else {
        entry.value.clone()
    };
    settings.push(EffectiveSettingView {
        key: key.to_owned(),
        value,
        source: entry.source.clone(),
        target: entry.target.clone(),
        policy_limit: entry.policy_limit.clone(),
        desired_revision: format!("rev {}", entry.desired_rev),
        applied_revision: format!("rev {}", entry.applied_rev),
        pending,
        conflict: entry.conflict.clone(),
        saved_only: saved_only(key),
        honoured_by: honoured_by(key),
    });
}

fn honoured_by(key: &str) -> Option<String> {
    orbist_trace::skip!("Pure: harness that honours a machine setting");
    (key == "Environment").then(|| "codex".to_owned())
}

#[allow(clippy::too_many_arguments)]
fn default_setting_value(
    home: &Coordinator,
    node: &NodeKey,
    machine: &str,
    key: &str,
    profile: Profile,
    discovered_drivers: &[String],
    worker_profiles: &[orbist_protocol::workload::Profile],
    local_logins: &[String],
) -> Result<(String, String), ReplicaError> {
    orbist_trace::skip!("Computes a default effective setting value for a machine");
    Ok(match key {
        "Harness" => {
            if let Some(p) = worker_profiles.first() {
                (p.driver.clone(), "worker report".to_owned())
            } else if !discovered_drivers.is_empty() {
                (discovered_drivers.join(", "), "driver probe".to_owned())
            } else {
                ("auto".to_owned(), "defaults".to_owned())
            }
        }
        "Account" => {
            if !worker_profiles.is_empty() {
                let accounts: Vec<_> = worker_profiles.iter().map(|p| p.account.as_str()).collect();
                (accounts.join(", "), "account reference".to_owned())
            } else if !local_logins.is_empty() {
                (local_logins.join(", "), "local custody".to_owned())
            } else {
                ("unassigned".to_owned(), "defaults".to_owned())
            }
        }
        "Permission" => {
            let level = match profile {
                Profile::Personal => "Personal (full project grants)",
                Profile::Worker => "Worker (scoped project grants)",
                Profile::Restricted => "Restricted (no secrets, task only)",
            };
            (level.to_owned(), format!("profile.{profile:?}"))
        }
        "Routing" => {
            let mode = super::participation(home, node)?;
            (format!("{mode:?}"), format!("device.{machine}"))
        }
        _ => ("default".to_owned(), "machine default".to_owned()),
    })
}

fn machine_inputs(
    home: &Coordinator,
    node: &NodeKey,
) -> (
    Vec<String>,
    Vec<orbist_protocol::workload::Profile>,
    Vec<String>,
) {
    orbist_trace::skip!("Read existing driver, profile and login layers");
    let discovered_drivers: Vec<String> = home
        .driver_reports()
        .find(|(peer, _)| &peer.node_key == node)
        .map_or_else(Vec::new, |(_, drivers)| {
            drivers
                .iter()
                .map(|driver| format!("{} {}", driver.command, driver.version))
                .collect()
        });
    let worker_profiles: Vec<_> = home
        .worker_profiles()
        .find(|(peer, _, _, _)| *peer == node)
        .map_or_else(Vec::new, |(_, profiles, _, _)| profiles.to_vec());
    let local_logins: Vec<_> = if node == &home.identity().node_key {
        crate::journal::list::<crate::execution::Login>(home, "login/")
            .unwrap_or_default()
            .into_iter()
            .map(|login| format!("{} ({})", login.account, login.provider))
            .collect()
    } else {
        Vec::new()
    };

    (discovered_drivers, worker_profiles, local_logins)
}

pub fn machine_configuration(
    home: &Coordinator,
    target: &str,
) -> Result<MachineConfigurationView, ReplicaError> {
    orbist_trace::skip!("Read-only projection of per-machine effective configuration");
    let node = super::resolve_member(home, target).unwrap_or_else(|| {
        if target == "This computer" || target == home.identity().device_name || target.is_empty() {
            home.identity().node_key.clone()
        } else {
            NodeKey(target.to_owned())
        }
    });
    let machine = machine_label(home, &node);
    let record = load_record(home, &node)?;
    let profile = member_profile(home, &node)?;
    let desired_rev = record.desired_rev.max(1);
    let applied_rev = record.applied_rev.max(1).min(desired_rev);

    let (discovered_drivers, worker_profiles, local_logins) = machine_inputs(home, &node);
    let mut settings = Vec::new();
    let mut pending_settings = Vec::new();
    let mut conflicts = Vec::new();

    let supported = node == home.identity().node_key
        || home
            .capabilities(&node)
            .contains(orbist_protocol::control::SETTINGS);
    for key in SETTING_KEYS {
        if supported && device_key(key) {
            continue;
        }
        if let Some(entry) = record.overrides.get(key).filter(|_| !device_key(key)) {
            push_override_view(
                key,
                entry,
                true,
                &mut settings,
                &mut pending_settings,
                &mut conflicts,
            );
        } else {
            let (value, source) = default_setting_value(
                home,
                &node,
                &machine,
                key,
                profile,
                &discovered_drivers,
                &worker_profiles,
                &local_logins,
            )?;
            settings.push(EffectiveSettingView {
                key: key.to_owned(),
                value,
                source,
                target: machine.clone(),
                policy_limit: None,
                desired_revision: format!("rev {desired_rev}"),
                applied_revision: format!("rev {applied_rev}"),
                pending: false,
                conflict: None,
                saved_only: saved_only(key),
                honoured_by: honoured_by(key),
            });
        }
    }

    for (key, entry) in &record.overrides {
        if !SETTING_KEYS.contains(&key.as_str()) && !device_key(key) {
            push_override_view(
                key,
                entry,
                false,
                &mut settings,
                &mut pending_settings,
                &mut conflicts,
            );
        }
    }

    if supported {
        for row in super::super::machine::device_layers(home, &node)?.into_values() {
            if row.pending {
                pending_settings.push(row.key.clone());
            }
            settings.push(row);
        }
    }
    let update_needed = needs_update(home, &node);
    let failed = install_failure(&record);
    Ok(MachineConfigurationView {
        node,
        machine,
        desired_revision: format!("rev {desired_rev}"),
        applied_revision: format!("rev {applied_rev}"),
        pending_settings,
        settings,
        conflicts,
        update_needed,
        failed,
    })
}

/// A remote device too old to take machine settings.
fn needs_update(home: &Coordinator, node: &NodeKey) -> bool {
    *node != home.identity().node_key
        && !home
            .capabilities(node)
            .contains(orbist_protocol::control::MACHINE_SETTINGS)
}

/// The reason the device gave for failing the revision it was last sent.
fn install_failure(record: &MachineConfigRecord) -> Option<String> {
    record
        .failed_revision
        .filter(|failed| *failed == record.desired_rev)
        .map(|_| {
            record
                .failed_reason
                .clone()
                .unwrap_or_else(|| "Install failed".to_owned())
        })
}

pub fn machine_configurations(
    home: &Coordinator,
) -> Result<Vec<MachineConfigurationView>, ReplicaError> {
    orbist_trace::skip!("Read-only assembly of all per-machine configuration views");
    let mut views = vec![machine_configuration(home, &home.identity().node_key.0)?];
    for node in home.member_nodes() {
        if *node == home.identity().node_key {
            continue;
        }
        if is_revoked(home, node) {
            let record = load_record(home, node)?;
            if !has_pending_or_conflict(&record) {
                continue;
            }
        }
        views.push(machine_configuration(home, &node.0)?);
    }
    Ok(views)
}

/// The applied value of a machine setting on `node`. Launches read only applied values.
pub fn applied_override(
    home: &Coordinator,
    node: &NodeKey,
    key: &str,
) -> Result<Option<String>, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of a confirmed machine setting");
    Ok(load_record(home, node)?
        .overrides
        .remove(key)
        .and_then(|entry| entry.applied_value))
}

/// The first setting a launch of `driver` on `node` reads that is still pending there.
pub fn pending_launch_setting(
    home: &Coordinator,
    node: &NodeKey,
    driver: &str,
) -> Result<Option<String>, ReplicaError> {
    use orbist_protocol::control::SettingKey;
    orbist_trace::skip!("Checks the settings a launch reads against unconfirmed ones on a device");
    let record = load_record(home, node)?;
    if let Some(key) = launch_reads(driver).iter().find(|key| {
        record
            .overrides
            .get(**key)
            .is_some_and(|entry| entry.applied_rev < entry.desired_rev || entry.conflict.is_some())
    }) {
        return Ok(Some((*key).to_owned()));
    }
    if *node == home.identity().node_key {
        return Ok(None);
    }
    let config = home.device_settings(node)?;
    Ok(config
        .pending()
        .then(|| {
            [
                (SettingKey::Mcp, "MCP"),
                (SettingKey::Permission, "Permission"),
                (SettingKey::Reference, "Reference"),
            ]
            .into_iter()
            .find(|(key, _)| config.values.get(key) != config.installed.get(key))
            .map(|(_, label)| label.to_owned())
        })
        .flatten())
}
