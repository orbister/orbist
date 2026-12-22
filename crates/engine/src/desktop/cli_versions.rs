use orbist_fleet::{Coordinator, ReplicaError};

use super::{Journal, RunState, host};
use crate::{
    execution::{
        self, Harness, SignIn,
        cli_versions::{
            self, CliHostOps, CliRecheckRequest, CliUpdateOutcome, CliUpdateRequest, HostCliStatus,
            check_routes, harness_key, list_cli_statuses,
        },
    },
    journal,
};

const TRACKED_HARNESSES: [Harness; 4] = [
    Harness::Claude,
    Harness::Codex,
    Harness::Antigravity,
    Harness::Pi,
];

fn commit(home: &mut Coordinator, changes: &[orbist_store::Change]) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Caller emits the domain event for committed CLI version changes");
    home.commit_with(None, changes)
        .map_err(|_| ReplicaError::Unreplicated)
}

pub fn is_harness_updating(home: &mut Coordinator, harness: Harness) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only check of whether a local CLI update holds new runs");
    let host_name = home.identity().device_name.clone();
    cli_versions::is_cli_updating(&Journal(home), &host_name, harness)
}

pub fn clear_local_update_holds(home: &mut Coordinator) -> Result<usize, ReplicaError> {
    orbist_trace::skip!("Clears stale local CLI update holds at service startup");
    let host_name = home.identity().device_name.clone();
    cli_versions::clear_local_cli_update_holds(&mut Journal(home), &host_name)
}

pub fn record_updater_process(
    home: &mut Coordinator,
    host: &str,
    harness: Harness,
    pid: u32,
    start_time: u64,
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Records the spawned CLI updater PID and start time in the active hold");
    cli_versions::record_cli_updater_process(&mut Journal(home), host, harness, pid, start_time)
}

pub fn cancel_surviving_update(
    home: &mut Coordinator,
    host: &str,
    harness: Harness,
) -> Result<Result<bool, String>, ReplicaError> {
    orbist_trace::skip!("Stops a recorded surviving CLI updater process and clears its hold");
    cli_versions::cancel_cli_update_hold(&mut Journal(home), host, harness)
}

pub fn sync_updated_version(
    home: &mut Coordinator,
    harness: Harness,
    version: &str,
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Delegates to sync_sign_in_version after background CLI update finishes");
    sync_sign_in_version(home, harness, version)
}

pub fn active_sessions_for(home: &Coordinator, harness: Harness) -> Result<usize, ReplicaError> {
    orbist_trace::skip!("Read-only count of active runs for a harness");
    Ok(host::runs(home)?
        .into_iter()
        .filter(|run| {
            matches!(
                run.state,
                RunState::Waiting | RunState::WaitingOnUser | RunState::Working
            ) && execution::harness_for(&run.provider) == harness
        })
        .count())
}

pub fn accounts_for(home: &Coordinator, harness: Harness) -> Result<Vec<String>, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of connected account IDs for a harness");
    Ok(journal::list::<SignIn>(home, "sign-in/")?
        .into_iter()
        .filter(|sign_in| sign_in.harness == harness)
        .map(|sign_in| sign_in.identity)
        .collect())
}

fn sync_sign_in_version(
    home: &mut Coordinator,
    harness: Harness,
    version: &str,
) -> Result<(), ReplicaError> {
    let mut changes = Vec::new();
    for (key, mut sign_in) in journal::entries::<SignIn>(home, "sign-in/")? {
        if sign_in.harness == harness && sign_in.version != version {
            version.clone_into(&mut sign_in.version);
            changes.push(journal::put(key, &sign_in)?);
        }
    }
    if changes.is_empty() {
        orbist_trace::skip!("No sign-in records needed a CLI version update");
        return Ok(());
    }
    let updated = changes.len();
    commit(home, &changes)?;
    orbist_trace::event!(
        "cli.sign_in_version_synced",
        "harness": harness_key(harness),
        "updated": updated
    );
    Ok(())
}

pub fn cli_statuses(home: &mut Coordinator) -> Result<Vec<HostCliStatus>, ReplicaError> {
    orbist_trace::skip!("Read-only projection of per-host CLI version records");
    let mut rows = list_cli_statuses(&Journal(home))?;
    for row in &mut rows {
        if row.host == home.identity().device_name {
            row.active_sessions = active_sessions_for(home, row.harness)?;
        }
        row.broken_routes = check_routes(
            &Journal(home),
            row.harness,
            row.installed.is_some(),
            row.login_ok,
        )?;
    }
    Ok(rows)
}

pub fn check_cli_versions(
    home: &mut Coordinator,
    ops: &impl CliHostOps,
    now: u64,
) -> Result<Vec<HostCliStatus>, ReplicaError> {
    orbist_trace::skip!("probe_host_status and sync_sign_in_version record each host transition");
    let host_name = home.identity().device_name.clone();
    let mut rows = Vec::with_capacity(TRACKED_HARNESSES.len());
    for harness in TRACKED_HARNESSES {
        let active = active_sessions_for(home, harness)?;
        let status = cli_versions::probe_host_status(
            &mut Journal(home),
            &host_name,
            harness,
            active,
            ops,
            now,
        )?;
        if let Some(version) = status.installed.as_deref() {
            sync_sign_in_version(home, harness, version)?;
        }
        rows.push(status);
    }
    Ok(rows)
}

pub fn update_cli_on_host(
    home: &mut Coordinator,
    host: &str,
    harness: Harness,
    ops: &impl CliHostOps,
    offline: bool,
    now: u64,
) -> Result<CliUpdateOutcome, ReplicaError> {
    orbist_trace::skip!(
        "update_harness_cli emits cli.updated, cli.update_blocked or cli.update_failed"
    );
    let active = active_sessions_for(home, harness)?;
    let accounts = accounts_for(home, harness)?;
    let outcome = cli_versions::update_harness_cli(
        &mut Journal(home),
        CliUpdateRequest {
            host,
            harness,
            accounts: &accounts,
            active_sessions: active,
            offline,
            now,
        },
        ops,
    )?;
    if outcome.updated
        && let Some(version) = outcome.status.installed.as_deref()
    {
        sync_sign_in_version(home, harness, version)?;
    }
    Ok(outcome)
}

pub fn recheck_cli_on_host(
    home: &mut Coordinator,
    host: &str,
    harness: Harness,
    ops: &impl CliHostOps,
    now: u64,
) -> Result<HostCliStatus, ReplicaError> {
    orbist_trace::skip!("recheck_harness_cli emits cli.rechecked");
    let active = active_sessions_for(home, harness)?;
    let accounts = accounts_for(home, harness)?;
    let status = cli_versions::recheck_harness_cli(
        &mut Journal(home),
        CliRecheckRequest {
            host,
            harness,
            accounts: &accounts,
            active_sessions: active,
            now,
        },
        ops,
    )?;
    if let Some(version) = status.installed.as_deref() {
        sync_sign_in_version(home, harness, version)?;
    }
    Ok(status)
}
