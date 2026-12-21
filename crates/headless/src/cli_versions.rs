use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
    time::Duration,
};

use orbist_engine::{
    desktop,
    execution::{
        Harness, HarnessSnapshot, Model, Programs, QuotaTransport,
        cli_versions::{
            CliHostOps, CliInstallMethod, CliUpdatePlan, detect_install_method, parse_harness_key,
            parse_semver,
        },
        driver_command, probe_harness_version_fresh,
    },
};
use orbist_fleet::Coordinator;
use orbist_protocol::local::LocalReply;
use serde_json::json;

use crate::service::Service;

const HTTP_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_RELEASE_BYTES: u64 = 64 * 1024;

pub(crate) struct RealCliHost {
    programs: Programs,
    transport: Arc<dyn QuotaTransport>,
    allow_network: bool,
    allow_claude_usage: bool,
    snapshots: RefCell<BTreeMap<(Harness, String), Result<HarnessSnapshot, String>>>,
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
            snapshots: RefCell::new(BTreeMap::new()),
        }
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

fn looks_like_auth_failure(message: &str) -> bool {
    orbist_trace::skip!("Pure substring classification for CLI auth errors");
    let lower = message.to_ascii_lowercase();
    lower.contains("unauthorized")
        || lower.contains("401")
        || lower.contains("sign in")
        || lower.contains("signed out")
        || lower.contains("login")
        || lower.contains("expired")
        || lower.contains("not authenticated")
        || lower.contains("invalid token")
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
        let status = command
            .args(&plan.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|_| "Could not run CLI update".to_owned())?;
        if !status.success() {
            return Err("CLI update failed".to_owned());
        }
        self.snapshots.borrow_mut().clear();
        Ok(())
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

fn refused(reason: impl ToString) -> LocalReply {
    orbist_trace::skip!("Formats a refusal reply payload");
    LocalReply::Refused {
        reason: reason.to_string(),
    }
}

pub(crate) fn list(home: &mut Coordinator) -> LocalReply {
    orbist_trace::skip!("Read-only projection of per-host CLI versions");
    desktop::cli_versions::cli_statuses(home).map_or_else(refused, |statuses| {
        match serde_json::to_value(statuses) {
            Ok(value) => LocalReply::Output(value),
            Err(error) => refused(error),
        }
    })
}

pub(crate) fn check(service: &Service, home: &mut Coordinator) -> LocalReply {
    if !service.allows_network() {
        orbist_trace::event!(
            "network.blocked",
            "surface": "cli_versions",
            "mode": "offline"
        );
        return refused("Network access is disabled in offline mode");
    }
    let ops = service.cli_host(home);
    let now = super::view::millis();
    desktop::cli_versions::check_cli_versions(home, &ops, now).map_or_else(refused, |statuses| {
        match serde_json::to_value(statuses) {
            Ok(value) => LocalReply::Output(value),
            Err(error) => refused(error),
        }
    })
}

pub(crate) fn update(
    service: &Service,
    home: &mut Coordinator,
    host: &str,
    harness: &str,
) -> LocalReply {
    orbist_trace::skip!(
        "update_cli_on_host emits cli.updated, cli.update_blocked or cli.update_failed"
    );
    let Some(harness) = parse_harness_key(harness) else {
        return refused(format!("unknown harness: {harness}"));
    };
    let offline = !service.allows_network();
    let local_name = home.identity().device_name.clone();
    if host != local_name {
        return refused("Update this CLI directly on its own computer");
    }
    let ops = service.cli_host(home);
    let now = super::view::millis();
    desktop::cli_versions::update_cli_on_host(home, host, harness, &ops, offline, now).map_or_else(
        refused,
        |outcome| {
            LocalReply::Output(json!({
                "status": outcome.status,
                "gate": outcome.gate,
                "updated": outcome.updated,
            }))
        },
    )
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
        return refused("Network access is disabled in offline mode");
    }
    let Some(harness) = parse_harness_key(harness) else {
        return refused(format!("unknown harness: {harness}"));
    };
    let local_name = home.identity().device_name.clone();
    if host != local_name {
        return refused("Recheck this CLI directly on its own computer");
    }
    let ops = service.cli_host(home);
    let now = super::view::millis();
    desktop::cli_versions::recheck_cli_on_host(home, host, harness, &ops, now).map_or_else(
        refused,
        |status| match serde_json::to_value(status) {
            Ok(value) => LocalReply::Output(value),
            Err(error) => refused(error),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use orbist_engine::execution::Reading;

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
    fn auth_failure_classification_flags_login_errors() {
        assert!(looks_like_auth_failure("401 Unauthorized"));
        assert!(looks_like_auth_failure("Please sign in again"));
        assert!(looks_like_auth_failure("token expired"));
        assert!(!looks_like_auth_failure("connection reset by peer"));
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
                reading: Reading(None),
                windows: Vec::new(),
                balances: Vec::new(),
                models: vec![Model {
                    name: "claude-sonnet-4".into(),
                    reasoning: None,
                    speed: None,
                }],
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
