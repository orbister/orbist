mod activity;
mod approvals;
mod cards;
mod catalog;
mod checkpoints;
pub mod cli_versions;
mod commands;
mod decisions;
pub mod fleet;
mod host;
mod journal;
pub mod machine;
mod projects;
mod records;
mod restore;
mod routes;
pub(crate) mod runner;
pub use routes::{
    RouteDetails, RouteSimulation, latest_route, route_details, simulate_route, simulate_task_route,
};

pub use activity::{
    CostKind, DailyUsage, HostProcesses, Member, Spend, Trace, check_jobs, diagnostic_events, jobs,
    members, quota_window_matches_model, remove_job, spends, task_visible_in_workspace, traces,
    usage_by_day, usage_filter_matches,
};
pub use approvals::{
    Approval, Ruled, approve_proxy, decide, decide_approval, decide_approval_always,
    decide_waiting, load_policy, pending_approvals, permissions, request_approval, revoke_grant,
};
pub use cards::{pin_note, pinned_notes, project_cards, task_cards, unpin_note, upgrade_card};
pub use catalog::{
    Account, AccountChange, Listed, Rule, RulePlacement, Runbook, Secret, SecretUse, Slot,
    accounts, change_account, integrations, refresh_account_versions, remove_integration,
    remove_rule, remove_secret, rules, runbooks, save_rule, save_rule_at, save_secret, secrets,
    slots,
};
pub use checkpoints::{
    CaptureError, RecoveryView, capture_run, capture_runs, checkpoint_result, recovery_summary,
    recovery_view,
};
pub use commands::{
    HEAVY_SCOPE, allow_task_commands, applied_device_settings, apply_device_setting,
    export_history, heavy_status, run_task_command, start_heavy_command, stop_heavy_job,
    task_commands_allowed, withdraw_task_commands,
};
pub use decisions::{Decision, answer, decisions, record_decision};
pub(crate) use host::working;
pub use host::{
    Order, Run, RunState, Setup, admit_workspace, choose_login, dispatch_recovery, drive,
    drive_checked, login_mode, monitor_budget, note_session, observation, prepare_runs,
    publish_report, queue_run, recover_runs, resume_pools, review_available, runs, scrubbed,
    settle_run, spending_hold, switch_held_account, system_logins, task_of,
};
pub use journal::Journal;
pub use projects::{
    AssignError, Destination, Navigation, Project, Settings, all_projects, assign, navigate,
    navigation, projects, publish_summary, save_project, summaries,
};
pub use records::{
    Author, Call, Proposal, Turn, approve_proposal, dismiss_proposal, identity_of,
    pending_proposals, propose_runbook, record_turn, save_identity, turns,
};
pub use restore::restore_checkpoint;
pub use runner::{
    PinnedTargetState, RuleEvent, RulePlacementDecision, RulePlacementInput, RuleReason, RuleRun,
    RuleSimulation, RuleWarning, RunnerError, decide_rule_placement, declaration_matches,
    default_branch, next_run, next_runs, note_run, pause_runner_rule, resolve_default_time_zone,
    retry_rule_run, rule_paused, rule_runs, rule_simulation, run_rules, simulate_rule,
    system_time_zone, time_zone_offset_label, time_zone_options,
};

pub fn install_machine_revision(
    data: &std::path::Path,
    revision: u64,
    values: &orbist_protocol::control::MachineValues,
) -> Result<(), String> {
    orbist_trace::skip!("The worker reports installation only after exact read-back");
    if !orbist_protocol::control::valid_machine_values(values) {
        return Err("unsupported machine setting".into());
    }
    let value = serde_json::to_string(values).map_err(|e| e.to_string())?;
    let receipt = apply_device_setting(data, "machine.overrides", revision, &value)?;
    if receipt.revision != revision
        || receipt.value != value
        || installed_machine_settings(data)? != *values
        || std::fs::read_to_string(data.join("settings/machine.overrides"))
            .map_err(|e| e.to_string())?
            != value
    {
        return Err("Edited elsewhere — review".into());
    }
    Ok(())
}

pub fn installed_machine_settings(
    data: &std::path::Path,
) -> Result<orbist_protocol::control::MachineValues, String> {
    orbist_trace::skip!("Verified worker settings contain private account references");
    let Some(row) = applied_device_settings(data)?
        .into_iter()
        .find(|row| row.name == "machine.overrides")
    else {
        return Ok(orbist_protocol::control::MachineValues::default());
    };
    let values = serde_json::from_str(&row.value).map_err(|e| e.to_string())?;
    if !orbist_protocol::control::valid_machine_values(&values) {
        return Err("Invalid machine settings".into());
    }
    Ok(values)
}

pub fn install_revision(
    data: &std::path::Path,
    revision: u64,
    values: &orbist_protocol::control::Values,
) -> Result<(), String> {
    orbist_trace::skip!("apply_device_setting records each verified receipt");
    if values.is_empty() || values.iter().any(|(k, v)| !k.choices().contains(v)) {
        return Err("unsupported setting".into());
    }
    for (key, value) in values {
        let name = format!("device.{key:?}");
        let value = format!("{value:?}");
        let receipt = apply_device_setting(data, &name, revision, &value)?;
        if receipt.revision != revision || receipt.value != value {
            return Err("Edited elsewhere — review".into());
        }
    }
    Ok(())
}

pub fn installed_setting(
    data: &std::path::Path,
    key: orbist_protocol::control::SettingKey,
) -> Result<Option<orbist_protocol::control::SettingValue>, String> {
    orbist_trace::skip!("Read verified typed receipt without exposing installation values");
    let name = format!("device.{key:?}");
    applied_device_settings(data)?
        .into_iter()
        .find(|row| row.name == name)
        .map(|row| {
            key.choices()
                .iter()
                .copied()
                .find(|value| format!("{value:?}") == row.value)
                .ok_or_else(|| "unsupported setting".to_owned())
        })
        .transpose()
}
