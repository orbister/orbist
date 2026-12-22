use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use orbist_engine::{
    desktop,
    execution::{
        Harness, HarnessSnapshot, Model, Programs, QuotaTransport,
        cli_versions::{
            CliHostOps, CliInstallMethod, CliUpdatePlan, CliUpdateRequest, ManagedChild,
            PendingCliUpdate, begin_harness_update, detect_install_method, finish_harness_update,
            parse_harness_key, parse_semver, process_start_time,
        },
        driver_command, probe_harness_version_fresh,
    },
};
use orbist_fleet::Coordinator;
use orbist_protocol::local::LocalReply;
use serde_json::json;

use crate::service::Service;

const HTTP_TIMEOUT: Duration = Duration::from_secs(5);
const UPDATE_TIMEOUT: Duration = Duration::from_secs(120);
const UPDATE_POLL_INTERVAL: Duration = Duration::from_millis(20);
const MAX_RELEASE_BYTES: u64 = 64 * 1024;

type SpawnedUpdater = (ManagedChild, u32, Option<u64>);

pub(crate) struct RealCliHost {
    programs: Programs,
    transport: Arc<dyn QuotaTransport>,
    allow_network: bool,
    allow_claude_usage: bool,
    update_timeout: Duration,
    cancel: Arc<AtomicBool>,
    snapshots: RefCell<BTreeMap<(Harness, String), Result<HarnessSnapshot, String>>>,
}

pub(crate) struct CliUpdateDone {
    pub host: String,
    pub harness: Harness,
    pub accounts: Vec<String>,
    pub active_sessions: usize,
    pub offline: bool,
    pub pending: PendingCliUpdate,
    pub result: Result<(), String>,
}

impl RealCliHost {
    pub(crate) fn new(
        programs: Programs,
        transport: Arc<dyn QuotaTransport>,
        allow_network: bool,
        allow_claude_usage: bool,
    ) -> Self {
        orbist_trace::skip!("Constructs a per-request CLI host adapter");
        Self {
            programs,
            transport,
            allow_network,
            allow_claude_usage,
            update_timeout: UPDATE_TIMEOUT,
            cancel: Arc::new(AtomicBool::new(false)),
            snapshots: RefCell::new(BTreeMap::new()),
        }
    }

    pub(crate) fn with_update_controls(
        mut self,
        timeout: Duration,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        orbist_trace::skip!("Configures CLI update timeout and cancel flag");
        self.update_timeout = timeout;
        self.cancel = cancel;
        self
    }

    pub(crate) fn spawn_update(
        &self,
        harness: Harness,
        plan: &CliUpdatePlan,
    ) -> Result<SpawnedUpdater, String> {
        if !plan.runnable {
            return Err(plan.manual_command.clone());
        }
        let program = plan
            .program
            .as_deref()
            .ok_or_else(|| plan.manual_command.clone())?;
        let resolved = self
            .programs
            .resolve(program)
            .ok_or_else(|| format!("{program} is not installed"))?;
        orbist_trace::event!("cli.update_exec", "harness": format!("{harness:?}"));
        let mut command = Command::new(resolved);
        if let Some(path) = self.programs.launch_path() {
            command.env("PATH", path);
        }
        command
            .args(&plan.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let child =
            ManagedChild::spawn(command).map_err(|_| "Could not run CLI update".to_owned())?;
        let pid = child.id();
        let start_time = process_start_time(pid);
        Ok((child, pid, start_time))
    }

    pub(crate) fn wait_for_update(
        &self,
        harness: Harness,
        mut child: ManagedChild,
    ) -> Result<(), String> {
        let started = Instant::now();
        let status = loop {
            if self.cancel.load(Ordering::Relaxed) {
                child.kill_tree();
                orbist_trace::event!("cli.update_cancelled", "harness": format!("{harness:?}"));
                return Err("CLI update cancelled".to_owned());
            }
            if started.elapsed() >= self.update_timeout {
                child.kill_tree();
                orbist_trace::event!("cli.update_timed_out", "harness": format!("{harness:?}"));
                return Err("CLI update timed out".to_owned());
            }
            match child
                .try_wait()
                .map_err(|_| "Could not monitor CLI update".to_owned())?
            {
                Some(status) => break status,
                None => thread::sleep(UPDATE_POLL_INTERVAL),
            }
        };
        if !status.success() {
            return Err("CLI update failed".to_owned());
        }
        self.snapshots.borrow_mut().clear();
        Ok(())
    }

    fn snapshot(&self, harness: Harness, account: &str) -> Result<HarnessSnapshot, String> {
        orbist_trace::skip!("Per-request snapshot cache avoiding duplicate probes");
        let key = (harness, account.to_owned());
        if let Some(cached) = self.snapshots.borrow().get(&key) {
            return cached.clone();
        }
        let outcome = self.transport.read_snapshot_with_options(
            harness,
            account,
            true,
            self.allow_claude_usage,
        );
        self.snapshots.borrow_mut().insert(key, outcome.clone());
        outcome
    }
}

fn dir_writable(path: &Path) -> bool {
    orbist_trace::skip!("Read-only metadata check for CLI install writability");
    let Some(parent) = path.parent() else {
        return false;
    };
    let probe = parent.join(format!(".orbist-write-probe-{}", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            drop(fs::remove_file(probe));
            true
        }
        Err(_) => false,
    }
}

fn has_http_auth_status(lower: &str) -> bool {
    orbist_trace::skip!("Checks for explicit HTTP 401 or 403 auth status tokens");
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect();
    tokens.windows(2).any(|pair| {
        matches!(pair[0], "http" | "status" | "code" | "error") && matches!(pair[1], "401" | "403")
    }) || tokens.windows(2).any(|pair| {
        (pair[0] == "401" && pair[1] == "unauthorized")
            || (pair[0] == "403" && pair[1] == "forbidden")
    })
}

const EXACT_AUTH_CODES: [&str; 9] = [
    "invalid_api_key",
    "invalid_grant",
    "authentication_error",
    "unauthorized_client",
    "token_expired",
    "invalid_token",
    "not_authenticated",
    "oauth token revoked",
    "missing bearer",
];

fn looks_like_auth_failure(message: &str) -> bool {
    orbist_trace::skip!("Pure status-code and exact provider error code check for CLI auth errors");
    let lower = message.trim().to_ascii_lowercase();
    if has_http_auth_status(&lower) {
        return true;
    }
    EXACT_AUTH_CODES.iter().any(|code| lower.contains(code))
}

fn release_url(harness: Harness, method: CliInstallMethod) -> Option<&'static str> {
    orbist_trace::skip!("Pure release metadata URL lookup per harness and install method");
    match (harness, method) {
        (Harness::Claude, _) => Some("https://registry.npmjs.org/@anthropic-ai/claude-code/latest"),
        (Harness::Codex, CliInstallMethod::Npm) => {
            Some("https://registry.npmjs.org/@openai/codex/latest")
        }
        (Harness::Codex, _) => Some("https://api.github.com/repos/openai/codex/releases/latest"),
        (Harness::Pi, _) => Some("https://registry.npmjs.org/@mariozechner/pi-coding-agent/latest"),
        _ => None,
    }
}

fn fetch_latest_version(url: &str) -> Option<String> {
    orbist_trace::skip!("Bounded HTTPS lookup of published CLI version metadata");
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(HTTP_TIMEOUT))
        .build()
        .new_agent();
    let mut response = agent
        .get(url)
        .header("Accept", "application/json")
        .header("User-Agent", "orbist")
        .call()
        .ok()?;
    let mut body = String::new();
    response
        .body_mut()
        .as_reader()
        .take(MAX_RELEASE_BYTES)
        .read_to_string(&mut body)
        .ok()?;
    let parsed: serde_json::Value = serde_json::from_str(&body).ok()?;
    let raw = parsed
        .get("version")
        .or_else(|| parsed.get("tag_name"))
        .and_then(serde_json::Value::as_str)?;
    parse_semver(raw)?;
    Some(raw.strip_prefix("rust-v").unwrap_or(raw).to_owned())
}

impl CliHostOps for RealCliHost {
    fn installed_version(&self, harness: Harness) -> Option<String> {
        orbist_trace::skip!("Fresh CLI version probe; caller persists status transition");
        probe_harness_version_fresh(&self.programs, harness)
    }

    fn install_info(&self, harness: Harness) -> (CliInstallMethod, bool) {
        orbist_trace::skip!("Read-only install path and writability inspection");
        let Some((program, _)) = driver_command(harness) else {
            return (CliInstallMethod::Unknown, false);
        };
        let Some(path) = self.programs.resolve(program) else {
            return (CliInstallMethod::Unknown, false);
        };
        let resolved = fs::canonicalize(&path).unwrap_or(path);
        let writable = dir_writable(&resolved);
        let method = detect_install_method(&resolved, writable);
        (method, writable)
    }

    fn available_version(&self, harness: Harness, method: CliInstallMethod) -> Option<String> {
        orbist_trace::skip!("Read-only published release lookup gated by allow_network");
        if !self.allow_network {
            return None;
        }
        let url = release_url(harness, method)?;
        fetch_latest_version(url)
    }

    fn run_update(&self, harness: Harness, plan: &CliUpdatePlan) -> Result<(), String> {
        orbist_trace::skip!("spawn_update and wait_for_update emit lifecycle events");
        let (child, _, _) = self.spawn_update(harness, plan)?;
        self.wait_for_update(harness, child)
    }

    fn check_login(&self, harness: Harness, account: &str) -> Result<bool, String> {
        orbist_trace::skip!("Login status probe delegated to cached quota snapshot");
        if !self.allow_network {
            return Err("Network access is disabled in offline mode".into());
        }
        match self.snapshot(harness, account) {
            Ok(_) => Ok(true),
            Err(reason) if looks_like_auth_failure(&reason) => Ok(false),
            Err(reason) => Err(reason),
        }
    }

    fn list_models(&self, harness: Harness) -> Result<Vec<Model>, String> {
        orbist_trace::skip!("Model listing read from cached harness snapshots");
        let cached = self.snapshots.borrow();
        let mut models = Vec::new();
        for ((entry_harness, _), outcome) in cached.iter() {
            if *entry_harness == harness
                && let Ok(snapshot) = outcome
            {
                for model in &snapshot.models {
                    if !models.contains(model) {
                        models.push(model.clone());
                    }
                }
            }
        }
        if models.is_empty() {
            Err("No model listing returned by harness".into())
        } else {
            Ok(models)
        }
    }

    fn read_quota(&self, harness: Harness, account: &str) -> Result<HarnessSnapshot, String> {
        orbist_trace::skip!("Quota reading returned from per-request snapshot cache");
        if !self.allow_network {
            return Err("Network access is disabled in offline mode".into());
        }
        self.snapshot(harness, account)
    }
}

fn refused(reason: &impl ToString) -> LocalReply {
    orbist_trace::skip!("Formats a refusal reply payload");
    LocalReply::Refused {
        reason: reason.to_string(),
    }
}

pub(crate) fn list(home: &mut Coordinator) -> LocalReply {
    orbist_trace::skip!("Read-only projection of per-host CLI versions");
    desktop::cli_versions::cli_statuses(home).map_or_else(
        |error| refused(&error),
        |statuses| match serde_json::to_value(statuses) {
            Ok(value) => LocalReply::Output(value),
            Err(error) => refused(&error),
        },
    )
}

pub(crate) fn check(service: &Service, home: &mut Coordinator) -> LocalReply {
    if !service.allows_network() {
        orbist_trace::event!(
            "network.blocked",
            "surface": "cli_versions",
            "mode": "offline"
        );
        return refused(&"Network access is disabled in offline mode");
    }
    let ops = service.cli_host(home);
    let now = super::view::millis();
    desktop::cli_versions::check_cli_versions(home, &ops, now).map_or_else(
        |error| refused(&error),
        |statuses| match serde_json::to_value(statuses) {
            Ok(value) => LocalReply::Output(value),
            Err(error) => refused(&error),
        },
    )
}

pub(crate) fn update(
    service: &mut Service,
    home: &mut Coordinator,
    host: &str,
    harness: &str,
) -> LocalReply {
    orbist_trace::skip!(
        "begin_harness_update and finish_update emit cli.update_started, cli.updated or cli.update_failed"
    );
    let Some(parsed_harness) = parse_harness_key(harness) else {
        return refused(&format!("unknown harness: {harness}"));
    };
    let offline = !service.allows_network();
    let local_name = home.identity().device_name.clone();
    if host != local_name {
        return refused(&"Update this CLI directly on its own computer");
    }
    let active_sessions = match desktop::cli_versions::active_sessions_for(home, parsed_harness) {
        Ok(count) => count,
        Err(error) => return refused(&error),
    };
    let accounts = match desktop::cli_versions::accounts_for(home, parsed_harness) {
        Ok(accounts) => accounts,
        Err(error) => return refused(&error),
    };
    let ops = service.cli_host(home);
    let now = super::view::millis();
    let request = CliUpdateRequest {
        host,
        harness: parsed_harness,
        accounts: &accounts,
        active_sessions,
        offline,
        now,
    };
    let pending = match begin_harness_update(&mut desktop::Journal(home), request, &ops) {
        Ok(Ok(pending)) => pending,
        Ok(Err(outcome)) => {
            return LocalReply::Output(json!({
                "status": outcome.status,
                "gate": outcome.gate,
                "updated": outcome.updated,
                "started": false,
            }));
        }
        Err(error) => return refused(&error),
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let bg_ops = service
        .cli_host(home)
        .with_update_controls(UPDATE_TIMEOUT, Arc::clone(&cancel));
    let (child, pid, start_time) = match bg_ops.spawn_update(parsed_harness, &pending.update_plan) {
        Ok(spawned) => spawned,
        Err(error) => {
            if let Err(finish_err) = finish_harness_update(
                &mut desktop::Journal(home),
                CliUpdateRequest {
                    host,
                    harness: parsed_harness,
                    accounts: &accounts,
                    active_sessions,
                    offline,
                    now,
                },
                pending,
                Err(error.clone()),
                &ops,
            ) {
                orbist_trace::err!("Could not finalize failed CLI update spawn: {finish_err}");
            }
            return refused(&error);
        }
    };
    if let Some(start) = start_time
        && start != 0
        && let Err(error) =
            desktop::cli_versions::record_updater_process(home, host, parsed_harness, pid, start)
    {
        orbist_trace::err!("cannot record CLI updater process: {error}");
    }
    let key = (host.to_owned(), harness.to_owned());
    service.insert_cli_update(key, cancel);
    let reports = service.reports_sender();
    let bg_host = host.to_owned();
    thread::spawn(move || {
        let result = bg_ops.wait_for_update(parsed_harness, child);
        drop(reports.send(super::service::Report::CliUpdateDone(Box::new(
            CliUpdateDone {
                host: bg_host,
                harness: parsed_harness,
                accounts,
                active_sessions,
                offline,
                pending,
                result,
            },
        ))));
    });
    LocalReply::Output(json!({
        "updated": false,
        "started": true,
    }))
}

pub(crate) fn cancel(
    service: &mut Service,
    home: &mut Coordinator,
    host: &str,
    harness: &str,
) -> LocalReply {
    if service.cancel_cli_update(host, harness) {
        orbist_trace::event!("cli.update_cancel_requested", "host": host, "harness": harness);
        return LocalReply::Done;
    }
    let Some(parsed_harness) = parse_harness_key(harness) else {
        return refused(&format!("unknown harness: {harness}"));
    };
    let local_name = home.identity().device_name.clone();
    if host != local_name {
        return refused(&"No CLI update is currently running");
    }
    match desktop::cli_versions::cancel_surviving_update(home, host, parsed_harness) {
        Ok(Ok(true)) => {
            orbist_trace::event!(
                "cli.update_cancel_requested",
                "host": host,
                "harness": harness,
                "survived_restart": true
            );
            LocalReply::Done
        }
        Ok(Ok(false)) => refused(&"No CLI update is currently running"),
        Ok(Err(reason)) => refused(&reason),
        Err(error) => refused(&error),
    }
}

pub(crate) fn finish_update(service: &mut Service, home: &mut Coordinator, done: CliUpdateDone) {
    orbist_trace::skip!("Delegates finished CLI update recording and recheck to engine");
    let harness_str = orbist_engine::execution::cli_versions::harness_key(done.harness).to_owned();
    service.remove_cli_update(&done.host, &harness_str);
    let ops = service.cli_host(home);
    let request = CliUpdateRequest {
        host: &done.host,
        harness: done.harness,
        accounts: &done.accounts,
        active_sessions: done.active_sessions,
        offline: done.offline,
        now: super::view::millis(),
    };
    match finish_harness_update(
        &mut desktop::Journal(home),
        request,
        done.pending,
        done.result,
        &ops,
    ) {
        Ok(outcome) => {
            if outcome.updated
                && let Some(version) = outcome.status.installed.as_deref()
                && let Err(error) =
                    desktop::cli_versions::sync_updated_version(home, done.harness, version)
            {
                orbist_trace::err!("cannot sync updated CLI version: {error}");
            }
        }
        Err(error) => orbist_trace::err!("Could not finalize CLI update: {error}"),
    }
}

pub(crate) fn recheck(
    service: &Service,
    home: &mut Coordinator,
    host: &str,
    harness: &str,
) -> LocalReply {
    if !service.allows_network() {
        orbist_trace::event!(
            "network.blocked",
            "surface": "cli_recheck",
            "mode": "offline"
        );
        return refused(&"Network access is disabled in offline mode");
    }
    let Some(harness) = parse_harness_key(harness) else {
        return refused(&format!("unknown harness: {harness}"));
    };
    let local_name = home.identity().device_name.clone();
    if host != local_name {
        return refused(&"Recheck this CLI directly on its own computer");
    }
    let ops = service.cli_host(home);
    let now = super::view::millis();
    desktop::cli_versions::recheck_cli_on_host(home, host, harness, &ops, now).map_or_else(
        |error| refused(&error),
        |status| match serde_json::to_value(status) {
            Ok(value) => LocalReply::Output(value),
            Err(error) => refused(&error),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeTransport {
        result: Result<HarnessSnapshot, String>,
    }

    impl QuotaTransport for FakeTransport {
        fn read_snapshot(
            &self,
            _harness: Harness,
            _account: &str,
            _manual: bool,
        ) -> Result<HarnessSnapshot, String> {
            self.result.clone()
        }
    }

    #[test]
    fn auth_failure_classification_uses_status_codes_and_exact_errors() {
        assert!(looks_like_auth_failure("401 Unauthorized"));
        assert!(looks_like_auth_failure("HTTP 401 from provider"));
        assert!(looks_like_auth_failure("status: 403"));
        assert!(looks_like_auth_failure("error: invalid_api_key"));
        assert!(looks_like_auth_failure("authentication_error"));
        assert!(looks_like_auth_failure("invalid_grant"));
        assert!(looks_like_auth_failure("token_expired"));
        assert!(!looks_like_auth_failure("login page returned 503"));
        assert!(!looks_like_auth_failure("failed to parse login URL"));
        assert!(!looks_like_auth_failure("cache expired before read"));
        assert!(!looks_like_auth_failure("connection reset by peer"));
    }

    #[cfg(unix)]
    #[test]
    fn hanging_cli_update_times_out_and_supports_cancel_with_recheck_pending() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("claude");
        let script = "#!/bin/sh\nif [ \"$1\" = \"update\" ]; then if [ -x /bin/sleep ]; then /bin/sleep 30; else /usr/bin/sleep 30; fi; exit 0; fi\necho \"2.0.0 (Claude Code)\"\n";
        fs::write(&bin, script).unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();

        let programs = Programs::confined(dir.path(), dir.path());
        let transport: Arc<dyn QuotaTransport> = Arc::new(FakeTransport {
            result: Err("connection reset by peer".into()),
        });
        let cancel = Arc::new(AtomicBool::new(false));
        let ops = RealCliHost::new(programs.clone(), Arc::clone(&transport), true, true)
            .with_update_controls(Duration::from_millis(120), Arc::clone(&cancel));
        let plan = CliUpdatePlan {
            runnable: true,
            program: Some("claude".into()),
            args: vec!["update".into()],
            manual_command: "claude update".into(),
            note: None,
        };
        let store_path = dir.path().join("orbist.redb");
        let mut store = orbist_store::Store::open(&store_path).unwrap();
        let outcome = orbist_engine::execution::cli_versions::update_harness_cli(
            &mut store,
            orbist_engine::execution::cli_versions::CliUpdateRequest {
                host: "laptop",
                harness: Harness::Claude,
                accounts: &[],
                active_sessions: 0,
                offline: false,
                now: 100,
            },
            &ops,
        )
        .unwrap();
        assert!(!outcome.updated);
        assert_eq!(
            outcome.status.last_error.as_deref(),
            Some("CLI update timed out")
        );
        assert!(outcome.status.recheck_pending);
        assert!(
            !orbist_engine::execution::cli_versions::is_cli_updating(
                &store,
                "laptop",
                Harness::Claude
            )
            .unwrap()
        );

        drop(store);
        let reopened = orbist_store::Store::open(&store_path).unwrap();
        let saved = orbist_engine::execution::cli_versions::load_cli_status(
            &reopened,
            "laptop",
            Harness::Claude,
        )
        .unwrap()
        .unwrap();
        assert!(saved.recheck_pending);

        let cancel2 = Arc::new(AtomicBool::new(false));
        let cancel_trigger = Arc::clone(&cancel2);
        let ops2 = RealCliHost::new(programs, transport, true, true)
            .with_update_controls(Duration::from_secs(10), cancel2);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            cancel_trigger.store(true, Ordering::Relaxed);
        });
        let err = ops2.run_update(Harness::Claude, &plan).unwrap_err();
        assert_eq!(err, "CLI update cancelled");
    }

    #[cfg(unix)]
    #[test]
    fn cancelling_update_kills_whole_process_group_including_grandchild() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("grandchild.pid");
        let bin = dir.path().join("claude");
        let script = format!(
            "#!/bin/sh\nSLEEP=/usr/bin/sleep; [ -x /bin/sleep ] && SLEEP=/bin/sleep\nif [ \"$1\" = \"update\" ]; then\n  \"$SLEEP\" 30 &\n  echo $! > {}\n  wait\n  exit 0\nfi\necho \"2.0.0 (Claude Code)\"\n",
            pid_file.display()
        );
        fs::write(&bin, script).unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();

        let programs = Programs::confined(dir.path(), dir.path());
        let transport: Arc<dyn QuotaTransport> = Arc::new(FakeTransport {
            result: Err("connection reset by peer".into()),
        });
        let cancel = Arc::new(AtomicBool::new(false));
        let trigger = Arc::clone(&cancel);
        let ops = RealCliHost::new(programs, transport, true, true)
            .with_update_controls(Duration::from_secs(10), cancel);
        let plan = CliUpdatePlan {
            runnable: true,
            program: Some("claude".into()),
            args: vec!["update".into()],
            manual_command: "claude update".into(),
            note: None,
        };
        let pid_path = pid_file.clone();
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(2);
            while !pid_path.exists() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            trigger.store(true, Ordering::Relaxed);
        });
        let err = ops.run_update(Harness::Claude, &plan).unwrap_err();
        assert_eq!(err, "CLI update cancelled");
        let grandchild_pid: u32 = fs::read_to_string(&pid_file)
            .expect("grandchild pid recorded")
            .trim()
            .parse()
            .expect("valid pid");
        let deadline = Instant::now() + Duration::from_secs(2);
        while orbist_engine::execution::cli_versions::process_start_time(grandchild_pid).is_some()
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(
            orbist_engine::execution::cli_versions::process_start_time(grandchild_pid).is_none(),
            "grandchild process {grandchild_pid} must be killed with process group"
        );
    }

    #[cfg(unix)]
    #[test]
    fn real_cli_host_probes_fresh_version_and_runs_direct_update() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("claude");
        let marker = dir.path().join("updated");
        let script = format!(
            "#!/bin/sh\nif [ \"$1\" = \"update\" ]; then echo 1 > {}; exit 0; fi\nif [ -f {} ]; then echo \"2.1.0 (Claude Code)\"; else echo \"2.0.0 (Claude Code)\"; fi\n",
            marker.display(),
            marker.display(),
        );
        fs::write(&bin, script).unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();

        let programs = Programs::confined(dir.path(), dir.path());
        let transport = Arc::new(FakeTransport {
            result: Ok(HarnessSnapshot {
                reading: None,
                windows: Vec::new(),
                balances: Vec::new(),
                models: vec![Model {
                    name: "claude-sonnet-4".into(),
                    reasoning: None,
                    speed: None,
                }],
                observed_identity: None,
            }),
        });
        let ops = RealCliHost::new(programs, transport, true, true);

        assert_eq!(
            ops.installed_version(Harness::Claude).as_deref(),
            Some("2.0.0 (Claude Code)")
        );
        let (method, writable) = ops.install_info(Harness::Claude);
        assert_eq!(method, CliInstallMethod::Direct);
        assert!(writable);
        let plan = CliUpdatePlan {
            runnable: true,
            program: Some("claude".into()),
            args: vec!["update".into()],
            manual_command: "claude update".into(),
            note: None,
        };
        ops.run_update(Harness::Claude, &plan).unwrap();
        assert_eq!(
            ops.installed_version(Harness::Claude).as_deref(),
            Some("2.1.0 (Claude Code)")
        );
        assert!(ops.check_login(Harness::Claude, "acct-1").unwrap());
        assert_eq!(ops.list_models(Harness::Claude).unwrap().len(), 1);
    }

    #[test]
    fn real_cli_host_blocks_network_operations_when_offline() {
        let dir = tempfile::tempdir().unwrap();
        let programs = Programs::confined(dir.path(), dir.path());
        let transport = Arc::new(FakeTransport {
            result: Err("401 unauthorized".into()),
        });
        let ops = RealCliHost::new(programs, transport, false, false);
        assert_eq!(
            ops.available_version(Harness::Claude, CliInstallMethod::Direct),
            None
        );
        assert!(ops.check_login(Harness::Claude, "acct-1").is_err());
        assert!(ops.read_quota(Harness::Claude, "acct-1").is_err());
    }
}
