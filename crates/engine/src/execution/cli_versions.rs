use std::path::Path;

use orbist_fleet::{Durable, ReplicaError};
use serde::{Deserialize, Serialize};

use super::{
    Harness, HarnessSnapshot, Model, SignIn, apply_reading, apply_snapshot, driver_command,
    normalize_cli_version, refresh_models,
};
use crate::journal;

const PREFIX: &str = "cli-version/";
const UPDATING_PREFIX: &str = "cli-updating/";
const SLOTS: &str = "slot/";
const ROLES: &str = "role/";
const CODEX_SELF_UPDATE_MIN: (u64, u64, u64) = (0, 126, 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CliInstallMethod {
    Direct,
    Homebrew,
    Npm,
    Winget,
    Nix,
    Mise,
    SystemPackage,
    Unknown,
}

impl CliInstallMethod {
    #[must_use]
    pub const fn label(self) -> &'static str {
        orbist_trace::skip!("Pure static install method label lookup");
        match self {
            Self::Direct => "Direct",
            Self::Homebrew => "Homebrew",
            Self::Npm => "npm",
            Self::Winget => "Winget",
            Self::Nix => "Nix",
            Self::Mise => "mise",
            Self::SystemPackage => "System package",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliUpdatePlan {
    pub runnable: bool,
    pub program: Option<String>,
    pub args: Vec<String>,
    pub manual_command: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateGate {
    Allowed,
    Busy { active_sessions: usize },
    ManualOnly,
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrokenRouteReason {
    ModelUnlisted,
    AccountMissing,
    CliMissing,
    LoginRequired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrokenRoute {
    pub slot: String,
    pub harness: Harness,
    pub model: String,
    pub reason: BrokenRouteReason,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCliStatus {
    pub host: String,
    pub harness: Harness,
    pub installed: Option<String>,
    pub available: Option<String>,
    pub install_method: CliInstallMethod,
    pub writable: bool,
    pub update_plan: CliUpdatePlan,
    pub update_available: bool,
    pub checked_at: Option<u64>,
    pub active_sessions: usize,
    pub last_error: Option<String>,
    pub login_ok: Option<bool>,
    pub models_checked: bool,
    pub quota_checked: bool,
    pub broken_routes: Vec<BrokenRoute>,
    pub recheck_pending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliUpdateOutcome {
    pub status: HostCliStatus,
    pub gate: UpdateGate,
    pub updated: bool,
}

pub trait CliHostOps {
    fn installed_version(&self, harness: Harness) -> Option<String>;
    fn install_info(&self, harness: Harness) -> (CliInstallMethod, bool);
    fn available_version(&self, harness: Harness, method: CliInstallMethod) -> Option<String>;
    fn run_update(&self, harness: Harness, plan: &CliUpdatePlan) -> Result<(), String>;
    fn check_login(&self, harness: Harness, account: &str) -> Result<bool, String>;
    fn list_models(&self, harness: Harness) -> Result<Vec<Model>, String>;
    fn read_quota(&self, harness: Harness, account: &str) -> Result<HarnessSnapshot, String>;
}

#[must_use]
pub fn harness_key(harness: Harness) -> &'static str {
    orbist_trace::skip!("Pure harness key formatter");
    match harness {
        Harness::Claude => "claude",
        Harness::Codex => "codex",
        Harness::Antigravity => "antigravity",
        Harness::Cursor => "cursor",
        Harness::Grok => "grok",
        Harness::Pi => "pi",
    }
}

#[must_use]
pub fn parse_harness_key(raw: &str) -> Option<Harness> {
    orbist_trace::skip!("Pure harness key parser");
    match raw.trim().to_ascii_lowercase().as_str() {
        "claude" => Some(Harness::Claude),
        "codex" => Some(Harness::Codex),
        "antigravity" | "agy" => Some(Harness::Antigravity),
        "cursor" => Some(Harness::Cursor),
        "grok" => Some(Harness::Grok),
        "pi" => Some(Harness::Pi),
        _ => None,
    }
}

#[must_use]
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    orbist_trace::skip!("Pure semver extractor for CLI version banners");
    let normalized = normalize_cli_version(raw)?;
    let stripped = normalized
        .strip_suffix(" (Claude Code)")
        .unwrap_or(&normalized);
    let token = stripped
        .split_whitespace()
        .find(|part| part.bytes().any(|b| b.is_ascii_digit()))?;
    let token = token
        .strip_prefix("rust-v")
        .or_else(|| token.strip_prefix('v'))
        .or_else(|| token.strip_prefix('V'))
        .unwrap_or(token);
    let core = token.split(['-', '+']).next().unwrap_or(token);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next().map_or(Some(0), |p| p.parse::<u64>().ok())?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

#[must_use]
pub fn compare_versions(left: &str, right: &str) -> Option<std::cmp::Ordering> {
    orbist_trace::skip!("Pure semver ordering comparator");
    Some(parse_semver(left)?.cmp(&parse_semver(right)?))
}

#[must_use]
pub fn is_outdated(installed: Option<&str>, available: Option<&str>) -> bool {
    orbist_trace::skip!("Pure outdated check between installed and available versions");
    match (installed, available) {
        (Some(have), Some(latest)) => compare_versions(have, latest).is_some_and(|ord| ord.is_lt()),
        _ => false,
    }
}

#[must_use]
pub fn detect_install_method(path: &Path, writable: bool) -> CliInstallMethod {
    orbist_trace::skip!("Pure install method classification from executable path");
    let normalized = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if normalized.starts_with("/nix/store/") || normalized.contains("/.nix-profile/") {
        CliInstallMethod::Nix
    } else if normalized.contains("/winget/packages/") {
        CliInstallMethod::Winget
    } else if normalized.contains("/mise/installs/") {
        CliInstallMethod::Mise
    } else if normalized.contains("/opt/homebrew/")
        || normalized.contains("/usr/local/cellar/")
        || normalized.contains("/usr/local/caskroom/")
        || normalized.contains("/home/linuxbrew/")
    {
        CliInstallMethod::Homebrew
    } else if normalized.contains("/node_modules/") || normalized.contains("/.npm-global/") {
        CliInstallMethod::Npm
    } else if normalized.starts_with("/usr/bin/")
        || normalized.starts_with("/bin/")
        || normalized.starts_with("/usr/lib/")
    {
        CliInstallMethod::SystemPackage
    } else if writable {
        CliInstallMethod::Direct
    } else if normalized.is_empty() {
        CliInstallMethod::Unknown
    } else {
        CliInstallMethod::SystemPackage
    }
}

fn manual_only_plan(command: impl Into<String>, note: impl Into<String>) -> CliUpdatePlan {
    orbist_trace::skip!("Pure manual-only update plan builder");
    CliUpdatePlan {
        runnable: false,
        program: None,
        args: Vec::new(),
        manual_command: command.into(),
        note: Some(note.into()),
    }
}

fn runnable_plan(program: &str, args: &[&str]) -> CliUpdatePlan {
    orbist_trace::skip!("Pure runnable update plan builder");
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let manual_command = std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    CliUpdatePlan {
        runnable: true,
        program: Some(program.to_owned()),
        args,
        manual_command,
        note: None,
    }
}

fn package_manager_command(harness: Harness, method: CliInstallMethod) -> Option<String> {
    orbist_trace::skip!("Pure package manager upgrade command lookup");
    match (harness, method) {
        (Harness::Claude, CliInstallMethod::Homebrew) => {
            Some("brew upgrade --cask claude-code".into())
        }
        (Harness::Claude, CliInstallMethod::Npm) => {
            Some("npm install -g @anthropic-ai/claude-code@latest".into())
        }
        (Harness::Claude, CliInstallMethod::Winget) => {
            Some("winget upgrade --id Anthropic.ClaudeCode -e".into())
        }
        (Harness::Claude, CliInstallMethod::Mise) => Some("mise upgrade claude".into()),
        (Harness::Codex, CliInstallMethod::Homebrew) => Some("brew upgrade --cask codex".into()),
        (Harness::Codex, CliInstallMethod::Npm) => {
            Some("npm install -g @openai/codex@latest".into())
        }
        (Harness::Codex, CliInstallMethod::Winget) => {
            Some("winget upgrade --id OpenAI.Codex -e".into())
        }
        (Harness::Codex, CliInstallMethod::Mise) => Some("mise upgrade codex".into()),
        (Harness::Antigravity, CliInstallMethod::Homebrew) => {
            Some("brew upgrade --cask antigravity".into())
        }
        (Harness::Antigravity, CliInstallMethod::Mise) => Some("mise upgrade antigravity".into()),
        (Harness::Pi, CliInstallMethod::Npm) => {
            Some("npm install -g @mariozechner/pi-coding-agent@latest".into())
        }
        (_, CliInstallMethod::Nix) => Some("Update through your Nix configuration".into()),
        _ => None,
    }
}

#[must_use]
pub fn build_update_plan(
    harness: Harness,
    installed: Option<&str>,
    method: CliInstallMethod,
    writable: bool,
) -> CliUpdatePlan {
    orbist_trace::skip!("Pure installation-aware CLI update plan builder");
    if driver_command(harness).is_none() {
        return manual_only_plan(
            "No Orbist driver",
            "Update this tool directly outside Orbist",
        );
    }
    if let Some(command) = package_manager_command(harness, method) {
        return manual_only_plan(
            command,
            "Managed externally; run the upgrade command manually",
        );
    }
    if installed.is_none() {
        return match harness {
            Harness::Claude => manual_only_plan(
                "curl -fsSL https://claude.ai/install.sh | bash",
                "CLI is not installed on this host",
            ),
            Harness::Codex => manual_only_plan(
                "npm install -g @openai/codex@latest",
                "CLI is not installed on this host",
            ),
            Harness::Antigravity => manual_only_plan(
                "https://antigravity.google/",
                "CLI is not installed on this host",
            ),
            Harness::Pi => manual_only_plan(
                "npm install -g @mariozechner/pi-coding-agent@latest",
                "CLI is not installed on this host",
            ),
            Harness::Cursor | Harness::Grok => manual_only_plan(
                "No Orbist driver",
                "Update this tool directly outside Orbist",
            ),
        };
    }
    if method != CliInstallMethod::Direct || !writable {
        let fallback = match harness {
            Harness::Claude => "claude update",
            Harness::Codex => "codex update",
            Harness::Antigravity => "agy update",
            Harness::Pi => "npm install -g @mariozechner/pi-coding-agent@latest",
            Harness::Cursor | Harness::Grok => "No Orbist driver",
        };
        return manual_only_plan(
            fallback,
            "Install directory is not writable or is managed outside Orbist",
        );
    }
    match harness {
        Harness::Claude => runnable_plan("claude", &["update"]),
        Harness::Codex => {
            if installed
                .and_then(parse_semver)
                .is_some_and(|version| version >= CODEX_SELF_UPDATE_MIN)
            {
                runnable_plan("codex", &["update"])
            } else {
                manual_only_plan(
                    "npm install -g @openai/codex@latest",
                    "This Codex version predates codex update; upgrade manually",
                )
            }
        }
        Harness::Antigravity => manual_only_plan(
            "agy update",
            "Run the Antigravity CLI updater manually, then recheck",
        ),
        Harness::Pi => manual_only_plan(
            "npm install -g @mariozechner/pi-coding-agent@latest",
            "Update Pi through npm, then recheck",
        ),
        Harness::Cursor | Harness::Grok => manual_only_plan(
            "No Orbist driver",
            "Update this tool directly outside Orbist",
        ),
    }
}

#[must_use]
pub const fn can_update_cli(
    active_sessions: usize,
    plan: &CliUpdatePlan,
    offline: bool,
) -> UpdateGate {
    orbist_trace::skip!("Pure CLI update admission gate");
    if offline {
        UpdateGate::Offline
    } else if active_sessions > 0 {
        UpdateGate::Busy { active_sessions }
    } else if !plan.runnable {
        UpdateGate::ManualOnly
    } else {
        UpdateGate::Allowed
    }
}

fn status_key(host: &str, harness: Harness) -> String {
    orbist_trace::skip!("Pure journal key builder for host CLI status");
    format!("{PREFIX}{host}/{}", harness_key(harness))
}

pub fn load_cli_status(
    journal: &impl Durable,
    host: &str,
    harness: Harness,
) -> Result<Option<HostCliStatus>, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of a host CLI version record");
    journal::read(journal, &status_key(host, harness))
}

pub fn list_cli_statuses(journal: &impl Durable) -> Result<Vec<HostCliStatus>, ReplicaError> {
    orbist_trace::skip!("Read-only scan of all host CLI version records");
    let mut rows: Vec<HostCliStatus> = journal::scan(journal, PREFIX)?;
    rows.sort_by(|left, right| {
        left.host
            .cmp(&right.host)
            .then_with(|| left.harness.cmp(&right.harness))
    });
    Ok(rows)
}

pub fn save_cli_status(
    journal: &mut impl Durable,
    status: &HostCliStatus,
) -> Result<(), ReplicaError> {
    orbist_trace::event!(
        "cli.status_saved",
        "host": status.host,
        "harness": harness_key(status.harness),
        "update_available": status.update_available,
        "broken_routes": status.broken_routes.len()
    );
    journal.record(&[journal::put(
        status_key(&status.host, status.harness),
        status,
    )?])
}

#[derive(Deserialize)]
struct StoredSlot {
    name: String,
    harness: Harness,
    model: Model,
    vanished: bool,
}

#[derive(Deserialize)]
struct StoredRole {
    driver: String,
    account: String,
    model: String,
}

pub fn check_routes(
    journal: &impl Durable,
    harness: Harness,
    cli_present: bool,
    login_ok: Option<bool>,
) -> Result<Vec<BrokenRoute>, ReplicaError> {
    orbist_trace::skip!("Read-only route check; never replaces selected models");
    let listing: Option<Vec<Model>> = journal::read(journal, &format!("models/{}", harness as u8))?;
    let sign_ins: Vec<SignIn> = journal::scan(journal, "sign-in/")?;
    let mut broken = Vec::new();
    for slot in journal::scan::<StoredSlot>(journal, SLOTS)? {
        if slot.harness != harness {
            continue;
        }
        let reason = if !cli_present {
            Some(BrokenRouteReason::CliMissing)
        } else if login_ok == Some(false) {
            Some(BrokenRouteReason::LoginRequired)
        } else if slot.vanished
            || listing
                .as_ref()
                .is_some_and(|models| !models.is_empty() && !models.contains(&slot.model))
        {
            Some(BrokenRouteReason::ModelUnlisted)
        } else {
            None
        };
        if let Some(reason) = reason {
            broken.push(BrokenRoute {
                slot: slot.name,
                harness,
                model: slot.model.name,
                reason,
            });
        }
    }
    for (key, role) in journal::entries_in::<StoredRole>(journal, ROLES)? {
        if parse_harness_key(&role.driver) != Some(harness) {
            continue;
        }
        let slot_name = format!("role/{}", key.strip_prefix(ROLES).unwrap_or(&key));
        let account_models: Option<Vec<String>> =
            journal::read(journal, &format!("account-models/{}", role.account))?;
        let account_present = sign_ins.iter().any(|s| s.identity == role.account);
        let model_listed = account_models.as_ref().map_or_else(
            || {
                listing.as_ref().is_none_or(|models| {
                    models.is_empty() || models.iter().any(|m| m.name == role.model)
                })
            },
            |models| models.iter().any(|m| m == &role.model),
        );
        let reason = if !cli_present {
            Some(BrokenRouteReason::CliMissing)
        } else if !account_present {
            Some(BrokenRouteReason::AccountMissing)
        } else if login_ok == Some(false) {
            Some(BrokenRouteReason::LoginRequired)
        } else if !model_listed {
            Some(BrokenRouteReason::ModelUnlisted)
        } else {
            None
        };
        if let Some(reason) = reason {
            broken.push(BrokenRoute {
                slot: slot_name,
                harness,
                model: role.model,
                reason,
            });
        }
    }
    broken.sort_by(|left, right| left.slot.cmp(&right.slot));
    Ok(broken)
}

fn record_recheck_quota(
    journal: &mut impl Durable,
    account: &str,
    outcome: Result<HarnessSnapshot, String>,
    now: u64,
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Delegates persistence to apply_snapshot and apply_reading");
    match outcome {
        Ok(snapshot) => {
            if !snapshot.windows.is_empty() || !snapshot.balances.is_empty() {
                apply_snapshot(
                    journal,
                    account,
                    Ok((&snapshot.windows, &snapshot.balances)),
                    now,
                )?;
            } else {
                apply_reading(journal, account, Ok(snapshot.reading), now)?;
            }
            Ok(true)
        }
        Err(_) => {
            apply_reading(journal, account, Err("Quota check failed"), now)?;
            Ok(false)
        }
    }
}

#[derive(Debug, Clone)]
struct StatusUpdate<'a> {
    previous: Option<&'a HostCliStatus>,
    host: &'a str,
    harness: Harness,
    installed: Option<String>,
    available: Option<String>,
    install_method: CliInstallMethod,
    writable: bool,
    update_plan: CliUpdatePlan,
    active_sessions: usize,
    broken_routes: Vec<BrokenRoute>,
    checked_at: Option<u64>,
    last_error: Option<String>,
    recheck_pending: bool,
}

fn build_preserved_status(update: StatusUpdate<'_>) -> HostCliStatus {
    orbist_trace::skip!("Pure status snapshot builder preserving previous checks");
    let previous = update.previous;
    HostCliStatus {
        host: update.host.to_owned(),
        harness: update.harness,
        update_available: is_outdated(update.installed.as_deref(), update.available.as_deref()),
        installed: update.installed,
        available: update.available,
        install_method: update.install_method,
        writable: update.writable,
        update_plan: update.update_plan,
        checked_at: update.checked_at,
        active_sessions: update.active_sessions,
        last_error: update.last_error,
        login_ok: previous.and_then(|s| s.login_ok),
        models_checked: previous.is_some_and(|s| s.models_checked),
        quota_checked: previous.is_some_and(|s| s.quota_checked),
        broken_routes: update.broken_routes,
        recheck_pending: update.recheck_pending,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CliRecheckRequest<'a> {
    pub host: &'a str,
    pub harness: Harness,
    pub accounts: &'a [String],
    pub active_sessions: usize,
    pub now: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct CliUpdateRequest<'a> {
    pub host: &'a str,
    pub harness: Harness,
    pub accounts: &'a [String],
    pub active_sessions: usize,
    pub offline: bool,
    pub now: u64,
}

pub fn recheck_harness_cli(
    journal: &mut impl Durable,
    request: CliRecheckRequest<'_>,
    ops: &impl CliHostOps,
) -> Result<HostCliStatus, ReplicaError> {
    let installed = ops
        .installed_version(request.harness)
        .and_then(|v| normalize_cli_version(&v));
    let (install_method, writable) = ops.install_info(request.harness);
    let available = ops
        .available_version(request.harness, install_method)
        .and_then(|v| normalize_cli_version(&v));
    let update_plan = build_update_plan(
        request.harness,
        installed.as_deref(),
        install_method,
        writable,
    );
    let update_available = is_outdated(installed.as_deref(), available.as_deref());
    let mut errors = Vec::new();
    let mut login_ok = None;
    for account in request.accounts {
        match ops.check_login(request.harness, account) {
            Ok(valid) => login_ok = Some(login_ok.unwrap_or(true) && valid),
            Err(_) => {
                errors.push("Login check failed");
                login_ok = Some(false);
            }
        }
    }
    let models_checked = match ops.list_models(request.harness) {
        Ok(models) => {
            refresh_models(journal, request.harness, &models)?;
            true
        }
        Err(_) => {
            errors.push("Model check failed");
            false
        }
    };
    let mut quota_checked = true;
    for account in request.accounts {
        let outcome = ops.read_quota(request.harness, account);
        if outcome.is_err() {
            errors.push("Quota check failed");
        }
        let ok = record_recheck_quota(journal, account, outcome, request.now)?;
        quota_checked &= ok;
    }
    let broken_routes = check_routes(journal, request.harness, installed.is_some(), login_ok)?;
    let status = HostCliStatus {
        host: request.host.to_owned(),
        harness: request.harness,
        installed,
        available,
        install_method,
        writable,
        update_plan,
        update_available,
        checked_at: Some(request.now),
        active_sessions: request.active_sessions,
        last_error: (!errors.is_empty()).then(|| errors.join("; ")),
        login_ok,
        models_checked,
        quota_checked,
        broken_routes,
        recheck_pending: false,
    };
    orbist_trace::event!(
        "cli.rechecked",
        "host": request.host,
        "harness": harness_key(request.harness),
        "models_checked": status.models_checked,
        "quota_checked": status.quota_checked,
        "broken_routes": status.broken_routes.len()
    );
    save_cli_status(journal, &status)?;
    Ok(status)
}

struct StoppedUpdate<'a> {
    previous: Option<&'a HostCliStatus>,
    request: CliUpdateRequest<'a>,
    installed: Option<String>,
    available: Option<String>,
    install_method: CliInstallMethod,
    writable: bool,
    update_plan: CliUpdatePlan,
    last_error: Option<String>,
    recheck_pending: bool,
}

fn record_stopped_update(
    journal: &mut impl Durable,
    stopped: StoppedUpdate<'_>,
) -> Result<HostCliStatus, ReplicaError> {
    orbist_trace::skip!("Caller emits cli.update_blocked or cli.update_failed event");
    let broken_routes = check_routes(
        journal,
        stopped.request.harness,
        stopped.installed.is_some(),
        stopped.previous.and_then(|s| s.login_ok),
    )?;
    let checked_at = if stopped.recheck_pending {
        Some(stopped.request.now)
    } else {
        stopped.previous.and_then(|s| s.checked_at)
    };
    let status = build_preserved_status(StatusUpdate {
        previous: stopped.previous,
        host: stopped.request.host,
        harness: stopped.request.harness,
        installed: stopped.installed,
        available: stopped.available,
        install_method: stopped.install_method,
        writable: stopped.writable,
        update_plan: stopped.update_plan,
        active_sessions: stopped.request.active_sessions,
        broken_routes,
        checked_at,
        last_error: stopped.last_error,
        recheck_pending: stopped.recheck_pending,
    });
    save_cli_status(journal, &status)?;
    Ok(status)
}

fn updating_key(host: &str, harness: Harness) -> String {
    orbist_trace::skip!("Pure journal key builder for in-progress CLI updates");
    format!("{UPDATING_PREFIX}{host}/{}", harness_key(harness))
}

pub fn is_cli_updating(
    journal: &impl Durable,
    host: &str,
    harness: Harness,
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only check of whether a CLI update currently holds new work");
    Ok(journal::read::<bool>(journal, &updating_key(host, harness))?.unwrap_or(false))
}

pub fn set_cli_updating(
    journal: &mut impl Durable,
    host: &str,
    harness: Harness,
    updating: bool,
) -> Result<(), ReplicaError> {
    let key = updating_key(host, harness);
    let change = if updating {
        journal::put(key, &true)?
    } else {
        journal::delete(key)
    };
    journal.record(&[change])?;
    orbist_trace::event!(
        "cli.update_hold_changed",
        "host": host,
        "harness": harness_key(harness),
        "updating": updating
    );
    Ok(())
}

fn begin_cli_update_record(
    journal: &mut impl Durable,
    status: &HostCliStatus,
) -> Result<bool, ReplicaError> {
    let hold_key = updating_key(&status.host, status.harness);
    if journal::read::<bool>(journal, &hold_key)?.unwrap_or(false) {
        return Ok(false);
    }
    let status_key = format!("{PREFIX}{}/{}", status.host, harness_key(status.harness));
    journal.record(&[
        journal::put(status_key, status)?,
        journal::put(hold_key, &true)?,
    ])?;
    orbist_trace::event!(
        "cli.update_started",
        "host": status.host,
        "harness": harness_key(status.harness),
        "recheck_pending": status.recheck_pending
    );
    Ok(true)
}

#[derive(Debug, Clone)]
pub struct PendingCliUpdate {
    previous: Option<HostCliStatus>,
    installed: Option<String>,
    available: Option<String>,
    install_method: CliInstallMethod,
    writable: bool,
    pub update_plan: CliUpdatePlan,
    pub gate: UpdateGate,
}

pub fn begin_harness_update(
    journal: &mut impl Durable,
    request: CliUpdateRequest<'_>,
    ops: &impl CliHostOps,
) -> Result<Result<PendingCliUpdate, CliUpdateOutcome>, ReplicaError> {
    let previous = load_cli_status(journal, request.host, request.harness)?;
    let installed = ops
        .installed_version(request.harness)
        .and_then(|v| normalize_cli_version(&v))
        .or_else(|| previous.as_ref().and_then(|s| s.installed.clone()));
    let (install_method, writable) = ops.install_info(request.harness);
    let available = ops
        .available_version(request.harness, install_method)
        .and_then(|v| normalize_cli_version(&v))
        .or_else(|| previous.as_ref().and_then(|s| s.available.clone()));
    let update_plan = build_update_plan(
        request.harness,
        installed.as_deref(),
        install_method,
        writable,
    );
    let gate = can_update_cli(request.active_sessions, &update_plan, request.offline);
    if gate != UpdateGate::Allowed {
        let status = record_stopped_update(
            journal,
            StoppedUpdate {
                previous: previous.as_ref(),
                request,
                installed,
                available,
                install_method,
                writable,
                update_plan,
                last_error: previous.as_ref().and_then(|s| s.last_error.clone()),
                recheck_pending: previous.as_ref().is_some_and(|s| s.recheck_pending),
            },
        )?;
        orbist_trace::event!(
            "cli.update_blocked",
            "host": request.host,
            "harness": harness_key(request.harness),
            "active_sessions": request.active_sessions
        );
        return Ok(Err(CliUpdateOutcome {
            status,
            gate,
            updated: false,
        }));
    }
    let pending_status = build_preserved_status(StatusUpdate {
        previous: previous.as_ref(),
        host: request.host,
        harness: request.harness,
        installed: installed.clone(),
        available: available.clone(),
        install_method,
        writable,
        update_plan: update_plan.clone(),
        active_sessions: request.active_sessions,
        broken_routes: check_routes(
            journal,
            request.harness,
            installed.is_some(),
            previous.as_ref().and_then(|s| s.login_ok),
        )?,
        checked_at: Some(request.now),
        last_error: None,
        recheck_pending: true,
    });
    if !begin_cli_update_record(journal, &pending_status)? {
        return Ok(Err(CliUpdateOutcome {
            status: pending_status,
            gate: UpdateGate::Busy {
                active_sessions: request.active_sessions.max(1),
            },
            updated: false,
        }));
    }
    Ok(Ok(PendingCliUpdate {
        previous,
        installed,
        available,
        install_method,
        writable,
        update_plan,
        gate,
    }))
}

pub fn finish_harness_update(
    journal: &mut impl Durable,
    request: CliUpdateRequest<'_>,
    pending: PendingCliUpdate,
    run_result: Result<(), String>,
    ops: &impl CliHostOps,
) -> Result<CliUpdateOutcome, ReplicaError> {
    set_cli_updating(journal, request.host, request.harness, false)?;
    if let Err(err) = run_result {
        let message = if err.trim().is_empty() {
            "CLI update failed".to_owned()
        } else {
            err
        };
        let status = record_stopped_update(
            journal,
            StoppedUpdate {
                previous: pending.previous.as_ref(),
                request,
                installed: pending.installed,
                available: pending.available,
                install_method: pending.install_method,
                writable: pending.writable,
                update_plan: pending.update_plan,
                last_error: Some(message),
                recheck_pending: true,
            },
        )?;
        orbist_trace::event!(
            "cli.update_failed",
            "host": request.host,
            "harness": harness_key(request.harness)
        );
        return Ok(CliUpdateOutcome {
            status,
            gate: pending.gate,
            updated: false,
        });
    }
    orbist_trace::event!(
        "cli.updated",
        "host": request.host,
        "harness": harness_key(request.harness)
    );
    let status = recheck_harness_cli(
        journal,
        CliRecheckRequest {
            host: request.host,
            harness: request.harness,
            accounts: request.accounts,
            active_sessions: request.active_sessions,
            now: request.now,
        },
        ops,
    )?;
    Ok(CliUpdateOutcome {
        status,
        gate: pending.gate,
        updated: true,
    })
}

pub fn update_harness_cli(
    journal: &mut impl Durable,
    request: CliUpdateRequest<'_>,
    ops: &impl CliHostOps,
) -> Result<CliUpdateOutcome, ReplicaError> {
    orbist_trace::skip!("begin_harness_update and finish_harness_update emit the lifecycle events");
    let pending = match begin_harness_update(journal, request, ops)? {
        Ok(pending) => pending,
        Err(outcome) => return Ok(outcome),
    };
    let run_result = ops.run_update(request.harness, &pending.update_plan);
    finish_harness_update(journal, request, pending, run_result, ops)
}

pub fn probe_host_status(
    journal: &mut impl Durable,
    host: &str,
    harness: Harness,
    active_sessions: usize,
    ops: &impl CliHostOps,
    now: u64,
) -> Result<HostCliStatus, ReplicaError> {
    orbist_trace::skip!("save_cli_status emits cli.status_saved for the probed host");
    let previous = load_cli_status(journal, host, harness)?;
    let installed = ops
        .installed_version(harness)
        .and_then(|v| normalize_cli_version(&v));
    let (install_method, writable) = ops.install_info(harness);
    let available = ops
        .available_version(harness, install_method)
        .and_then(|v| normalize_cli_version(&v));
    let update_plan = build_update_plan(harness, installed.as_deref(), install_method, writable);
    let broken_routes = check_routes(
        journal,
        harness,
        installed.is_some(),
        previous.as_ref().and_then(|s| s.login_ok),
    )?;
    let status = build_preserved_status(StatusUpdate {
        previous: previous.as_ref(),
        host,
        harness,
        installed,
        available,
        install_method,
        writable,
        update_plan,
        active_sessions,
        broken_routes,
        checked_at: Some(now),
        last_error: None,
        recheck_pending: previous.as_ref().is_some_and(|s| s.recheck_pending),
    });
    save_cli_status(journal, &status)?;
    Ok(status)
}

#[cfg(kani)]
mod proofs {
    use super::{CliUpdatePlan, UpdateGate, can_update_cli};

    #[kani::proof]
    fn kani_cli_update_requires_idle_online_and_runnable() {
        orbist_trace::skip!("Bounded proof of the CLI update gate");
        let active: usize = kani::any();
        let offline: bool = kani::any();
        let plan = CliUpdatePlan {
            runnable: kani::any(),
            program: None,
            args: Vec::new(),
            manual_command: String::new(),
            note: None,
        };
        assert_eq!(
            can_update_cli(active, &plan, offline) == UpdateGate::Allowed,
            active == 0 && !offline && plan.runnable
        );
    }
}
