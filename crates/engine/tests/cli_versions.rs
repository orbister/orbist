use std::{
    cell::{Cell, RefCell},
    path::Path,
};

use orbist_engine::execution::{
    Harness, HarnessSnapshot, Method, Model, Reading, RoleBinding, SignIn, bind_role,
    cli_versions::{
        BrokenRouteReason, CliHostOps, CliInstallMethod, CliRecheckRequest, CliUpdatePlan,
        CliUpdateRequest, UpdateGate, build_update_plan, can_update_cli, check_routes,
        compare_versions, detect_install_method, is_outdated, list_cli_statuses, load_cli_status,
        parse_semver, probe_host_status, recheck_harness_cli, update_harness_cli,
    },
    launch_model, list_account_models, refresh_models, role_binding, select_model, standing,
};
use orbist_fleet::Durable;
use orbist_store::{Change, Record, Scope, Store};

fn model(name: &str) -> Model {
    Model {
        name: name.to_owned(),
        reasoning: None,
        speed: None,
    }
}

fn seed_account(journal: &mut impl Durable, harness: Harness, identity: &str) {
    let sign_in = SignIn {
        harness,
        method: Method::Subscription,
        identity: identity.to_owned(),
        version: "2.0.0".to_owned(),
    };
    let value = serde_json::to_value(sign_in);
    assert!(value.is_ok());
    let record = Record {
        scope: Scope::Engine,
        key: format!("sign-in/{identity}"),
        updated_at: 0,
        value: value.unwrap_or_default(),
    };
    assert!(journal.record(&[Change::Put(record)]).is_ok());
}

struct FakeCliHost {
    installed: RefCell<Option<String>>,
    available: RefCell<Option<String>>,
    method: CliInstallMethod,
    writable: bool,
    update_result: RefCell<Result<String, String>>,
    update_calls: Cell<usize>,
    login_result: RefCell<Result<bool, String>>,
    models: RefCell<Result<Vec<Model>, String>>,
    quota: RefCell<Result<HarnessSnapshot, String>>,
}

impl FakeCliHost {
    fn new(installed: &str, available: &str, method: CliInstallMethod, writable: bool) -> Self {
        Self {
            installed: RefCell::new(Some(installed.to_owned())),
            available: RefCell::new(Some(available.to_owned())),
            method,
            writable,
            update_result: RefCell::new(Ok(available.to_owned())),
            update_calls: Cell::new(0),
            login_result: RefCell::new(Ok(true)),
            models: RefCell::new(Ok(vec![model("claude-sonnet-4")])),
            quota: RefCell::new(Ok(HarnessSnapshot {
                reading: Some(Reading {
                    window: 1000,
                    remaining: 80,
                    limit: Some(100),
                    resets_at: None,
                    window_ms: None,
                    percentage: true,
                }),
                windows: Vec::new(),
                balances: Vec::new(),
                models: Vec::new(),
                observed_identity: None,
            })),
        }
    }
}

impl CliHostOps for FakeCliHost {
    fn installed_version(&self, _harness: Harness) -> Option<String> {
        self.installed.borrow().clone()
    }

    fn install_info(&self, _harness: Harness) -> (CliInstallMethod, bool) {
        (self.method, self.writable)
    }

    fn available_version(&self, _harness: Harness, _method: CliInstallMethod) -> Option<String> {
        self.available.borrow().clone()
    }

    fn run_update(&self, _harness: Harness, _plan: &CliUpdatePlan) -> Result<(), String> {
        self.update_calls.set(self.update_calls.get() + 1);
        match self.update_result.borrow().clone() {
            Ok(next) => {
                *self.installed.borrow_mut() = Some(next);
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    fn check_login(&self, _harness: Harness, _account: &str) -> Result<bool, String> {
        self.login_result.borrow().clone()
    }

    fn list_models(&self, _harness: Harness) -> Result<Vec<Model>, String> {
        self.models.borrow().clone()
    }

    fn read_quota(&self, _harness: Harness, _account: &str) -> Result<HarnessSnapshot, String> {
        self.quota.borrow().clone()
    }
}

#[test]
fn parses_and_compares_cli_version_banners() {
    assert_eq!(parse_semver("codex-cli 0.142.0"), Some((0, 142, 0)));
    assert_eq!(parse_semver("2.1.3 (Claude Code)"), Some((2, 1, 3)));
    assert_eq!(parse_semver("rust-v0.143.2"), Some((0, 143, 2)));
    assert_eq!(parse_semver("v1.5"), Some((1, 5, 0)));
    assert_eq!(parse_semver("unknown"), None);
    assert_eq!(parse_semver("   "), None);
    assert_eq!(
        compare_versions("codex-cli 0.125.9", "0.126.0"),
        Some(std::cmp::Ordering::Less)
    );
    assert!(is_outdated(Some("2.0.0"), Some("2.1.0")));
    assert!(!is_outdated(Some("2.1.0"), Some("2.1.0")));
    assert!(!is_outdated(None, Some("2.1.0")));
}

#[test]
fn detects_install_methods_and_builds_installation_aware_plans() {
    assert_eq!(
        detect_install_method(Path::new("/opt/homebrew/bin/claude"), true),
        CliInstallMethod::Homebrew
    );
    assert_eq!(
        detect_install_method(
            Path::new("/usr/local/lib/node_modules/@openai/codex/bin/codex"),
            true
        ),
        CliInstallMethod::Npm
    );
    assert_eq!(
        detect_install_method(Path::new("/nix/store/abc-claude/bin/claude"), false),
        CliInstallMethod::Nix
    );
    assert_eq!(
        detect_install_method(
            Path::new("/home/dev/.local/share/mise/installs/claude/2.1/claude"),
            true
        ),
        CliInstallMethod::Mise
    );
    assert_eq!(
        detect_install_method(
            Path::new(
                "C:\\Users\\a\\AppData\\Local\\Microsoft\\WinGet\\Packages\\OpenAI.Codex_123\\codex.exe"
            ),
            true
        ),
        CliInstallMethod::Winget
    );
    assert_eq!(
        detect_install_method(Path::new("/home/dev/.local/bin/claude"), true),
        CliInstallMethod::Direct
    );
    assert_eq!(
        detect_install_method(Path::new("/usr/bin/claude"), false),
        CliInstallMethod::SystemPackage
    );

    let direct_claude = build_update_plan(
        Harness::Claude,
        Some("2.0.0"),
        CliInstallMethod::Direct,
        true,
    );
    assert!(direct_claude.runnable);
    assert_eq!(direct_claude.manual_command, "claude update");

    let brew_claude = build_update_plan(
        Harness::Claude,
        Some("2.0.0"),
        CliInstallMethod::Homebrew,
        true,
    );
    assert!(!brew_claude.runnable);
    assert_eq!(
        brew_claude.manual_command,
        "brew upgrade --cask claude-code"
    );

    let unwritable_claude = build_update_plan(
        Harness::Claude,
        Some("2.0.0"),
        CliInstallMethod::Direct,
        false,
    );
    assert!(!unwritable_claude.runnable);

    let old_codex = build_update_plan(
        Harness::Codex,
        Some("0.125.0"),
        CliInstallMethod::Direct,
        true,
    );
    assert!(!old_codex.runnable);
    assert!(
        old_codex
            .manual_command
            .contains("npm install -g @openai/codex")
    );

    let new_codex = build_update_plan(
        Harness::Codex,
        Some("0.126.0"),
        CliInstallMethod::Direct,
        true,
    );
    assert!(new_codex.runnable);
    assert_eq!(new_codex.manual_command, "codex update");

    let cursor = build_update_plan(
        Harness::Cursor,
        Some("1.0.0"),
        CliInstallMethod::Direct,
        true,
    );
    assert!(!cursor.runnable);
}

#[test]
fn update_protects_active_sessions_and_blocks_manual_or_offline() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("orbist.redb")).unwrap();
    seed_account(&mut store, Harness::Claude, "acct-1");
    let ops = FakeCliHost::new("2.0.0", "2.1.0", CliInstallMethod::Direct, true);

    let busy = update_harness_cli(
        &mut store,
        CliUpdateRequest {
            host: "host-a",
            harness: Harness::Claude,
            accounts: &["acct-1".into()],
            active_sessions: 2,
            offline: false,
            now: 10,
        },
        &ops,
    )
    .unwrap();
    assert_eq!(busy.gate, UpdateGate::Busy { active_sessions: 2 });
    assert!(!busy.updated);
    assert_eq!(ops.update_calls.get(), 0);
    assert_eq!(busy.status.active_sessions, 2);

    let offline = update_harness_cli(
        &mut store,
        CliUpdateRequest {
            host: "host-a",
            harness: Harness::Claude,
            accounts: &["acct-1".into()],
            active_sessions: 0,
            offline: true,
            now: 11,
        },
        &ops,
    )
    .unwrap();
    assert_eq!(offline.gate, UpdateGate::Offline);
    assert!(!offline.updated);
    assert_eq!(ops.update_calls.get(), 0);

    let brew_ops = FakeCliHost::new("2.0.0", "2.1.0", CliInstallMethod::Homebrew, true);
    let manual = update_harness_cli(
        &mut store,
        CliUpdateRequest {
            host: "host-a",
            harness: Harness::Claude,
            accounts: &["acct-1".into()],
            active_sessions: 0,
            offline: false,
            now: 12,
        },
        &brew_ops,
    )
    .unwrap();
    assert_eq!(manual.gate, UpdateGate::ManualOnly);
    assert!(!manual.updated);
    assert_eq!(brew_ops.update_calls.get(), 0);
    assert_eq!(
        manual.status.update_plan.manual_command,
        "brew upgrade --cask claude-code"
    );

    let plan = build_update_plan(
        Harness::Claude,
        Some("2.0.0"),
        CliInstallMethod::Direct,
        true,
    );
    assert_eq!(can_update_cli(0, &plan, false), UpdateGate::Allowed);
}

#[test]
#[allow(clippy::too_many_lines)]
fn successful_update_rechecks_all_surfaces_and_flags_broken_routes_without_replacing_models() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("orbist.redb")).unwrap();
    seed_account(&mut store, Harness::Claude, "acct-1");
    let removed = model("claude-legacy");
    let surviving = model("claude-sonnet-4");
    refresh_models(
        &mut store,
        Harness::Claude,
        &[removed.clone(), surviving.clone()],
    )
    .unwrap();
    select_model(&mut store, "mate", Harness::Claude, &removed).unwrap();
    bind_role(
        &mut store,
        "reviewer",
        &RoleBinding {
            driver: "claude".into(),
            account: "acct-1".into(),
            model: "claude-legacy".into(),
        },
    )
    .unwrap();
    list_account_models(&mut store, "acct-1", &["claude-sonnet-4"]).unwrap();

    let ops = FakeCliHost::new("2.0.0", "2.1.0", CliInstallMethod::Direct, true);
    *ops.models.borrow_mut() = Ok(vec![surviving.clone()]);
    *ops.quota.borrow_mut() = Ok(HarnessSnapshot {
        reading: Some(Reading {
            window: 2000,
            remaining: 65,
            limit: Some(100),
            resets_at: None,
            window_ms: None,
            percentage: true,
        }),
        windows: Vec::new(),
        balances: Vec::new(),
        models: Vec::new(),
        observed_identity: None,
    });

    let outcome = update_harness_cli(
        &mut store,
        CliUpdateRequest {
            host: "host-a",
            harness: Harness::Claude,
            accounts: &["acct-1".into()],
            active_sessions: 0,
            offline: false,
            now: 2000,
        },
        &ops,
    )
    .unwrap();
    assert!(outcome.updated);
    assert_eq!(outcome.gate, UpdateGate::Allowed);
    assert_eq!(ops.update_calls.get(), 1);
    assert_eq!(outcome.status.installed.as_deref(), Some("2.1.0"));
    assert!(!outcome.status.update_available);
    assert_eq!(outcome.status.login_ok, Some(true));
    assert!(outcome.status.models_checked);
    assert!(outcome.status.quota_checked);
    assert!(outcome.status.last_error.is_none());

    assert_eq!(outcome.status.broken_routes.len(), 2);
    assert!(outcome.status.broken_routes.iter().any(|r| {
        r.slot == "mate"
            && r.model == "claude-legacy"
            && r.reason == BrokenRouteReason::ModelUnlisted
    }));
    assert!(outcome.status.broken_routes.iter().any(|r| {
        r.slot == "role/reviewer"
            && r.model == "claude-legacy"
            && r.reason == BrokenRouteReason::ModelUnlisted
    }));
    assert!(launch_model(&store, "mate").is_err());
    assert_eq!(
        role_binding(&store, "reviewer").unwrap().unwrap().model,
        "claude-legacy"
    );
    assert_eq!(
        standing(&store, "acct-1", 2000).unwrap().allowance,
        orbist_engine::execution::Allowance::Fresh(65)
    );

    *ops.models.borrow_mut() = Ok(vec![removed, surviving]);
    let rechecked = recheck_harness_cli(
        &mut store,
        CliRecheckRequest {
            host: "host-a",
            harness: Harness::Claude,
            accounts: &["acct-1".into()],
            active_sessions: 0,
            now: 3000,
        },
        &ops,
    )
    .unwrap();
    assert!(rechecked.broken_routes.iter().any(|r| r.slot == "mate"));
    assert!(
        !rechecked
            .broken_routes
            .iter()
            .any(|r| r.slot == "role/reviewer" && r.reason == BrokenRouteReason::LoginRequired)
    );
}

#[test]
fn failed_update_and_login_invalidation_preserve_state_and_flag_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("orbist.redb")).unwrap();
    seed_account(&mut store, Harness::Codex, "codex-1");
    let ops = FakeCliHost::new("0.142.0", "0.143.0", CliInstallMethod::Direct, true);
    *ops.update_result.borrow_mut() = Err("permission denied token=fixture-secret".into());
    *ops.models.borrow_mut() = Ok(vec![model("gpt-5")]);

    let failed = update_harness_cli(
        &mut store,
        CliUpdateRequest {
            host: "host-a",
            harness: Harness::Codex,
            accounts: &["codex-1".into()],
            active_sessions: 0,
            offline: false,
            now: 100,
        },
        &ops,
    )
    .unwrap();
    assert!(!failed.updated);
    assert_eq!(failed.status.installed.as_deref(), Some("0.142.0"));
    assert!(failed.status.update_available);
    assert_eq!(
        failed.status.last_error.as_deref(),
        Some("CLI update failed")
    );
    assert!(!format!("{failed:?}").contains("fixture-secret"));
    assert!(failed.status.recheck_pending);

    *ops.update_result.borrow_mut() = Ok("0.143.0".into());
    *ops.login_result.borrow_mut() = Ok(false);
    select_model(&mut store, "codex-slot", Harness::Codex, &model("gpt-5")).unwrap_err();
    refresh_models(&mut store, Harness::Codex, &[model("gpt-5")]).unwrap();
    select_model(&mut store, "codex-slot", Harness::Codex, &model("gpt-5")).unwrap();
    let after = update_harness_cli(
        &mut store,
        CliUpdateRequest {
            host: "host-a",
            harness: Harness::Codex,
            accounts: &["codex-1".into()],
            active_sessions: 0,
            offline: false,
            now: 200,
        },
        &ops,
    )
    .unwrap();
    assert!(after.updated);
    assert_eq!(after.status.login_ok, Some(false));
    assert!(
        after
            .status
            .broken_routes
            .iter()
            .any(|r| { r.slot == "codex-slot" && r.reason == BrokenRouteReason::LoginRequired })
    );
    let routes = check_routes(&store, Harness::Codex, true, Some(false)).unwrap();
    assert_eq!(routes.len(), 1);
}

#[test]
fn tracks_cli_versions_independently_per_host() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("orbist.redb")).unwrap();
    let ops_a = FakeCliHost::new("2.0.0", "2.1.0", CliInstallMethod::Direct, true);
    let ops_b = FakeCliHost::new("2.1.0", "2.1.0", CliInstallMethod::Homebrew, true);

    probe_host_status(&mut store, "laptop", Harness::Claude, 0, &ops_a, 100).unwrap();
    probe_host_status(&mut store, "builder", Harness::Claude, 1, &ops_b, 100).unwrap();

    let all = list_cli_statuses(&store).unwrap();
    assert_eq!(all.len(), 2);
    let laptop = load_cli_status(&store, "laptop", Harness::Claude)
        .unwrap()
        .unwrap();
    let builder = load_cli_status(&store, "builder", Harness::Claude)
        .unwrap()
        .unwrap();
    assert!(laptop.update_available);
    assert!(laptop.update_plan.runnable);
    assert!(!builder.update_available);
    assert!(!builder.update_plan.runnable);
    assert_eq!(builder.active_sessions, 1);
}

#[test]
#[allow(clippy::too_many_lines)]
fn update_persists_recheck_pending_and_hold_before_running() {
    use orbist_engine::execution::cli_versions::{
        CLI_UPDATE_HOLD_TTL_MS, CliUpdateHold, begin_harness_update, clear_local_cli_update_holds,
        clear_stale_cli_update_holds, finish_harness_update, hold_is_active, is_cli_updating_at,
        write_cli_update_hold,
    };

    let dir = tempfile::tempdir().unwrap();
    let store_path = dir.path().join("orbist.redb");
    let mut store = Store::open(&store_path).unwrap();
    let ops = FakeCliHost::new("2.0.0", "2.1.0", CliInstallMethod::Direct, true);
    let now = 1_000_000_u64;
    let request = CliUpdateRequest {
        host: "laptop",
        harness: Harness::Claude,
        accounts: &[],
        active_sessions: 0,
        offline: false,
        now,
    };
    let _pending = begin_harness_update(&mut store, request, &ops)
        .unwrap()
        .expect("update allowed when idle");
    drop(store);
    let mut reopened = Store::open(&store_path).unwrap();
    assert!(
        load_cli_status(&reopened, "laptop", Harness::Claude)
            .unwrap()
            .is_some_and(|s| s.recheck_pending)
    );
    assert!(is_cli_updating_at(&reopened, "laptop", Harness::Claude, now + 10).unwrap());

    let blocked = update_harness_cli(
        &mut reopened,
        CliUpdateRequest {
            now: now + 20,
            ..request
        },
        &ops,
    )
    .unwrap();
    assert!(!blocked.updated);
    assert!(matches!(blocked.gate, UpdateGate::Busy { .. }));

    assert!(
        !is_cli_updating_at(
            &reopened,
            "laptop",
            Harness::Claude,
            now + CLI_UPDATE_HOLD_TTL_MS + 1
        )
        .unwrap()
    );
    assert_eq!(
        clear_stale_cli_update_holds(
            &mut reopened,
            "laptop",
            now + CLI_UPDATE_HOLD_TTL_MS + 1,
            false
        )
        .unwrap(),
        1
    );

    let dead_hold = CliUpdateHold {
        pid: u32::MAX,
        start_time: 1,
        deadline_ms: now + CLI_UPDATE_HOLD_TTL_MS,
        updater_pid: None,
        updater_start_time: None,
    };
    assert!(!hold_is_active(&dead_hold, now + 1, |_, _| false));
    assert!(!orbist_engine::execution::cli_versions::owner_matches_start(Some(999), 123));
    assert!(orbist_engine::execution::cli_versions::owner_matches_start(
        Some(123),
        123
    ));
    assert!(!orbist_engine::execution::cli_versions::owner_matches_start(None, 123));
    let live_updater_hold = CliUpdateHold {
        pid: u32::MAX,
        start_time: 1,
        deadline_ms: now,
        updater_pid: Some(42),
        updater_start_time: Some(77),
    };
    assert!(hold_is_active(
        &live_updater_hold,
        now + CLI_UPDATE_HOLD_TTL_MS + 10,
        |pid, start| pid == 42 && start == 77
    ));
    assert!(!hold_is_active(
        &live_updater_hold,
        now + 1,
        |pid, start| pid == 42 && start == 99
    ));
    assert_eq!(
        orbist_engine::execution::cli_versions::safe_cli_error(
            "Login check failed; Model check failed"
        ),
        "Check failed"
    );
    assert_eq!(
        orbist_engine::execution::cli_versions::safe_cli_error("Quota check failed"),
        "Check failed"
    );
    write_cli_update_hold(&mut reopened, "laptop", Harness::Claude, dead_hold).unwrap();
    assert!(!is_cli_updating_at(&reopened, "laptop", Harness::Claude, now + 1).unwrap());
    assert_eq!(
        clear_local_cli_update_holds(&mut reopened, "laptop").unwrap(),
        1
    );
    assert!(
        load_cli_status(&reopened, "laptop", Harness::Claude)
            .unwrap()
            .is_some_and(|s| s.recheck_pending)
    );

    reopened
        .record(&[Change::Put(Record {
            scope: Scope::Engine,
            key: "cli-updating/laptop/claude".into(),
            updated_at: 0,
            value: serde_json::json!(true),
        })])
        .unwrap();
    assert!(!is_cli_updating_at(&reopened, "laptop", Harness::Claude, now + 1).unwrap());

    let mut dirty = load_cli_status(&reopened, "laptop", Harness::Claude)
        .unwrap()
        .unwrap();
    dirty.last_error = Some("stderr: bearer sk-secret-token-value".into());
    orbist_engine::execution::cli_versions::save_cli_status(&mut reopened, &dirty).unwrap();
    let reloaded = load_cli_status(&reopened, "laptop", Harness::Claude)
        .unwrap()
        .unwrap();
    assert_eq!(reloaded.last_error.as_deref(), Some("CLI update failed"));
    assert!(!format!("{reloaded:?}").contains("sk-secret-token-value"));

    let pending2 = begin_harness_update(
        &mut reopened,
        CliUpdateRequest {
            now: now + 50,
            ..request
        },
        &ops,
    )
    .unwrap()
    .expect("allowed after stale hold cleared");
    let outcome = finish_harness_update(
        &mut reopened,
        request,
        pending2,
        Err("simulated crash".into()),
        &ops,
    )
    .unwrap();
    assert!(!outcome.updated);
    assert!(outcome.status.recheck_pending);
    assert!(!is_cli_updating_at(&reopened, "laptop", Harness::Claude, now + 60).unwrap());
}
