mod common;

use common::{assert_seen, click, open_cards, open_settings, open_with, press};
use gpui::TestAppContext;
use orbist_desktop::card::{Card, Chip, Hotkey, fact, primary, secondary};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::model::{StoreRecovery, StoreRecoveryKind};
use orbist_desktop::pages::SettingsTab;

#[gpui::test]
fn accessible_reset_scope(cx: &mut TestAppContext) {
    let card = Card::new(
        "reset",
        Chip::Attention,
        "Delete all local data?",
        "Settings",
    )
    .lead("This removes tasks, settings and history on this computer. It cannot be undone.")
    .rows(
        "Scope",
        vec![
            fact("Deleted", "tasks, settings, history"),
            fact("Kept", "your project folders"),
            fact("Migration", "failed on the settings file"),
            fact("Secret", "vault TOKEN=abc123"),
        ],
    )
    .action(primary("Retry migration"))
    .action(secondary("Cancel", Hotkey::Escape));
    let (shell, cx) = open_cards(cx, vec![card]);
    assert_seen(
        cx,
        &[
            "Deleted: tasks, settings, history",
            "Secret: vault TOKEN=••••",
            "Retry migration, ⏎",
            "Cancel, Esc",
        ],
    );
    press(cx, "escape");
    assert!(shell.read_with(cx, |shell, _| shell.session().overlay().is_none()));
}

#[gpui::test]
fn secrets_list_names_and_end_access_only(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Secrets);
    assert_seen(
        cx,
        &[
            "Keyring: system keyring · unlocked",
            "STRIPE_TEST_KEY: codex may use it for FM3K-112",
            "DEPLOY_SSH_KEY: not in use",
        ],
    );
    click(cx, "STRIPE_TEST_KEY: End access");
    assert_seen(
        cx,
        &["End access for STRIPE_TEST_KEY? Affected use: codex may use it for FM3K-112"],
    );
    click(cx, "STRIPE_TEST_KEY: Cancel ending access");
    assert_seen(cx, &["STRIPE_TEST_KEY: codex may use it for FM3K-112"]);
    click(cx, "STRIPE_TEST_KEY: End access");
    click(cx, "STRIPE_TEST_KEY: Confirm ending access");
    assert_seen(cx, &["STRIPE_TEST_KEY: not in use"]);
}

#[gpui::test]
fn failed_secret_revocation_shows_an_error_and_keeps_access(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::sample();
    *workspace.settings_data.end_access_error.borrow_mut() =
        Some("Keyring locked. Unlock it and retry.".into());
    let (_, cx) = open_settings(cx, workspace, SettingsTab::Secrets);
    click(cx, "STRIPE_TEST_KEY: End access");
    click(cx, "STRIPE_TEST_KEY: Confirm ending access");
    assert_seen(
        cx,
        &[
            "Keyring locked. Unlock it and retry.",
            "STRIPE_TEST_KEY: codex may use it for FM3K-112",
        ],
    );
}

#[gpui::test]
fn general_start_over_shows_confirmation_and_cancel_changes_nothing(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::General);
    click(cx, "Delete all local data: Delete");
    assert_seen(
        cx,
        &[
            "Delete all local data?",
            "Scope: engine, attempts, requests, approvals, effects, checkpoints",
            "Kept: your project folders",
            "Confirm delete",
            "Cancel",
        ],
    );
    click(cx, "Cancel");
    click(cx, "Purge task data: Purge");
    assert_seen(
        cx,
        &[
            "Purge task data?",
            "Scope: attempts",
            "Kept: your project folders",
            "Confirm purge",
            "Cancel",
        ],
    );
    click(cx, "Cancel");
}

#[gpui::test]
fn recovery_screen_shows_per_cause_titles_actions_and_details(cx: &mut TestAppContext) {
    let newer = std::rc::Rc::new(FixtureWorkspace::sample().with_store_recovery(StoreRecovery {
            current_modified: Some(1_766_086_400),
        kind: StoreRecoveryKind::Newer,
        detail: "store schema 2 is newer than the supported schema 1. Open with a compatible Orbist version".into(),
        preserved: "/tmp/orbist.redb".into(),
        data_dir: "/tmp".into(),
        schema_found: Some(2),
        schema_supported: 1,
        backups: Vec::new(),
        readable_records: 0,
        folder_writable: true,
        disk_full: false,
    }));
    let (_, cx) = open_with(cx, newer.clone());
    assert_seen(
        cx,
        &[
            "Update Orbist to open this data",
            "Update Orbist to open this data. Your files are unchanged. No tasks will start until this is fixed. This data uses format 2. This Orbist supports up to 1.",
            "This data uses format 2. This Orbist supports up to 1.",
            "Check for updates",
            "Open data folder",
            "Details",
        ],
    );
    assert!(!common::seen(cx, "Restore a backup…"));
    assert!(!common::seen(cx, "Original data: /tmp/orbist.redb"));
    click(cx, "Open data folder");
    assert!(newer.recovery_opened_folder.get());
    click(cx, "Details");
    assert_seen(cx, &["Original data: /tmp/orbist.redb", "Copy"]);
    click(cx, "Copy");
    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default();
    assert!(copied.contains("/tmp/orbist.redb"));
    assert!(copied.contains("schema 2"));
}

#[gpui::test]
fn recovery_screen_migration_and_damaged_backup_confirmation(cx: &mut TestAppContext) {
    let migration = std::rc::Rc::new(FixtureWorkspace::sample().with_store_recovery(
        StoreRecovery {
            current_modified: Some(1_766_086_400),
            kind: StoreRecoveryKind::Migration,
            detail: "migration from schema 1 to 2 failed and can be retried: interrupted".into(),
            preserved: "/tmp/orbist.redb".into(),
            data_dir: "/tmp".into(),
            schema_found: Some(1),
            schema_supported: 2,
            backups: Vec::new(),
            readable_records: 5,
            folder_writable: true,
            disk_full: false,
        },
    ));
    let (_, visual) = open_with(cx, migration.clone());
    assert_seen(
        visual,
        &[
            "Orbist did not finish updating saved data",
            "Try again",
            "Open data folder",
            "Export readable data",
        ],
    );
    assert!(!common::seen(visual, "Restore a backup…"));
    click(visual, "Try again");
    assert!(migration.recovery_retried.get());
    click(visual, "Export readable data");
    assert!(migration.recovery_exported.get());

    let no_backup = std::rc::Rc::new(FixtureWorkspace::sample().with_store_recovery(
        StoreRecovery {
            current_modified: Some(1_766_086_400),
            kind: StoreRecoveryKind::Damaged,
            detail: "the store is damaged: corrupt header".into(),
            preserved: "/tmp/orbist.redb".into(),
            data_dir: "/tmp".into(),
            schema_found: None,
            schema_supported: 1,
            backups: Vec::new(),
            readable_records: 0,
            folder_writable: true,
            disk_full: false,
        },
    ));
    let (_, visual) = open_with(cx, no_backup);
    assert_seen(
        visual,
        &["Orbist can't read its saved data", "Open data folder"],
    );
    assert!(!common::seen(visual, "Restore a backup…"));
    assert!(!common::seen(visual, "Export readable data"));

    let with_backup = std::rc::Rc::new(FixtureWorkspace::sample().with_store_recovery(
        StoreRecovery {
            current_modified: Some(1_766_086_400),
            kind: StoreRecoveryKind::Damaged,
            detail: "the store is damaged: corrupt header".into(),
            preserved: "/tmp/orbist.redb".into(),
            data_dir: "/tmp".into(),
            schema_found: None,
            schema_supported: 1,
            backups: vec![orbist_desktop::model::RecoveryBackup {
                digest: [0; 32],
                path: "/tmp/backups/orbist-v1-1.redb".into(),
                name: "orbist-v1-1.redb".into(),
                schema: 1,
                record_count: 12,
                modified_unix_secs: 1_766_000_000,
                byte_len: 4096,
            }],
            readable_records: 0,
            folder_writable: true,
            disk_full: false,
        },
    ));
    let (_, cx) = open_with(cx, with_backup.clone());
    assert_seen(
        cx,
        &[
            "Orbist can't read its saved data",
            "Restore a backup…",
            "Open data folder",
        ],
    );
    click(cx, "Restore a backup…");
    assert!(with_backup.recovery_restored_backup.borrow().is_none());
    click(cx, "orbist-v1-1.redb · 12 records · 4 KB");
    assert_seen(cx, &["Restore this backup?", "Confirm restore", "Cancel"]);
    assert!(with_backup.recovery_restored_backup.borrow().is_none());
    click(cx, "Cancel");
    assert!(with_backup.recovery_restored_backup.borrow().is_none());
    click(cx, "orbist-v1-1.redb · 12 records · 4 KB");
    click(cx, "Confirm restore");
    assert_eq!(
        with_backup.recovery_restored_backup.borrow().as_deref(),
        Some("/tmp/backups/orbist-v1-1.redb")
    );
}

#[gpui::test]
#[allow(clippy::expect_used)]
fn recovery_screen_bounds_at_100_and_150_in_en_de_ar(cx: &mut TestAppContext) {
    use gpui::{px, size};
    use orbist_desktop::model::Workspace as _;

    for (width, height) in [(1440.0_f32, 900.0_f32), (1000.0_f32, 700.0_f32)] {
        for language in ["English", "Deutsch", "العربية"] {
            for scale in [100u16, 150u16] {
                for (kind, with_backup) in [
                    (StoreRecoveryKind::Locked, false),
                    (StoreRecoveryKind::Permission, false),
                    (StoreRecoveryKind::MissingFolder, false),
                    (StoreRecoveryKind::Retry, false),
                    (StoreRecoveryKind::Full, false),
                    (StoreRecoveryKind::Newer, false),
                    (StoreRecoveryKind::Migration, true),
                    (StoreRecoveryKind::Damaged, true),
                    (StoreRecoveryKind::Damaged, false),
                ] {
                    let backups = if with_backup {
                        vec![orbist_desktop::model::RecoveryBackup {
                digest: [0;32],
                            path: "/home/user/.local/state/orbist/coordinator/backups/orbist-v1-1766000000000.redb".into(),
                            name: "orbist-v1-1766000000000.redb".into(),
                            schema: 1,
                            record_count: 42,
                            modified_unix_secs: 1_766_000_000,
                            byte_len: 131_072,
                        }]
                    } else {
                        Vec::new()
                    };
                    let workspace = FixtureWorkspace::sample().with_store_recovery(StoreRecovery {
                        current_modified: Some(1_766_086_400),
                        kind,
                        detail: "the store is damaged: invalid database header".into(),
                        preserved: "/home/user/.local/state/orbist/coordinator/orbist.redb".into(),
                        data_dir: "/home/user/.local/state/orbist/coordinator".into(),
                        schema_found: (kind == StoreRecoveryKind::Newer).then_some(2),
                        schema_supported: 1,
                        backups,
                        readable_records: usize::from(with_backup) * 18,
                        folder_writable: true,
                        disk_full: false,
                    });
                    let sources = workspace.sources();
                    let mut appearance = sources.appearance();
                    language.clone_into(&mut appearance.language);
                    appearance.scale = scale;
                    sources.set_appearance(appearance);
                    let (shell, visual) = common::open(cx, workspace);
                    visual.simulate_resize(size(px(width), px(height)));
                    visual.run_until_parked();
                    let items = common::laid_out(visual);
                    let card = visual
                        .debug_bounds("store-recovery-card")
                        .expect("recovery card");
                    assert!(
                        card.left() >= px(0.)
                            && card.right() <= px(width)
                            && card.top() >= px(0.)
                            && card.bottom() <= px(height),
                        "{language} {scale}% {card:?}"
                    );
                    assert!(
                        visual
                            .update(|window, cx| shell.read(cx).recovery_title_is_focused(window))
                    );
                    assert!(items.len() >= 4, "missing controls: {items:?}");
                    let words: Vec<_> = [
                        "right-to-left-0",
                        "right-to-left-1",
                        "right-to-left-2",
                        "right-to-left-3",
                        "right-to-left-4",
                    ]
                    .into_iter()
                    .filter_map(|word| visual.debug_bounds(word))
                    .collect();
                    assert_eq!(!words.is_empty(), language == "العربية");
                    for word in words {
                        assert!(
                            word.left() >= card.left() && word.right() <= card.right(),
                            "{language} {scale}% {word:?} outside {card:?}"
                        );
                    }
                    for (index, (label, bounds)) in items.iter().enumerate() {
                        assert!(
                            bounds.left() >= card.left()
                                && bounds.right() <= card.right()
                                && bounds.top() >= card.top()
                                && bounds.bottom() <= card.bottom(),
                            "{language} {scale}% {label}: {bounds:?} outside {card:?}"
                        );
                        for (other, sibling) in &items[index + 1..] {
                            let overlap = bounds.intersect(sibling);
                            assert!(
                                overlap.size.width <= px(1.) || overlap.size.height <= px(1.),
                                "{language} {scale}% {label} overlaps {other}: {overlap:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(unix)]
#[allow(clippy::expect_used)]
fn check_update_feed_in_child() -> bool {
    if std::env::var_os("ORBIST_RECOVERY_FEED_CHILD").is_some() {
        return false;
    }
    let server = std::net::TcpListener::bind("127.0.0.1:0").expect("local update feed");
    let url = format!(
        "http://{}/update-manifest.json",
        server.local_addr().expect("feed address")
    );
    let responder = std::thread::spawn(move || {
        use std::io::{BufRead as _, BufReader, Write as _};
        let (mut socket, _) = server.accept().expect("update request");
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .expect("read timeout");
        let mut request = BufReader::new(&socket).lines();
        let first = request.next().expect("request").expect("request line");
        assert!(first.starts_with("GET /update-manifest.json "), "{first}");
        for line in request {
            if line.expect("request header").is_empty() {
                break;
            }
        }
        let manifest = serde_json::json!({
            "schemaVersion": 1, "version": "v99.8.7", "channel": "stable",
            "minSupportedVersion": "v0.0.0",
            "releaseNotesUrl": "https://orbister.github.io/orbist/docs/whats-new/",
            "artifacts": [], "changes": []
        });
        let body = manifest.to_string();
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .expect("feed reply");
    });
    let child = std::process::Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", "live_newer_store_shows_recovery_and_holds_work"])
        .env("ORBIST_RECOVERY_FEED_CHILD", "1")
        .env("ORBIST_UPDATE_KEY", "")
        .env("ORBIST_MANIFEST_URL", url)
        .output()
        .expect("recovery client");
    assert!(child.status.success(), "{child:?}");
    responder.join().expect("update feed was used");
    true
}

#[cfg(unix)]
#[gpui::test]
#[allow(clippy::expect_used)]
fn live_newer_store_shows_recovery_and_holds_work(cx: &mut TestAppContext) {
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use orbist_desktop::model::Workspace;
    use orbist_store::{Migration, Record, Store};

    #[allow(clippy::unnecessary_wraps)]
    fn future_schema(rows: Vec<Record>) -> Result<Vec<Record>, String> {
        Ok(rows)
    }
    const FUTURE: &[Migration] = &[future_schema];
    if check_update_feed_in_child() {
        return;
    }

    let dir = tempfile::tempdir().expect("temp dir");
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).expect("data dir");
    let store_path = data.join("orbist.redb");
    drop(Store::open_with(&store_path, FUTURE).expect("newer store"));
    let before = std::fs::read(&store_path).expect("original bytes");

    let (live, _service) = supervised_recovery(&data);
    let (shell, cx) = open_with(cx, Rc::clone(&live) as Rc<dyn Workspace>);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        cx.update(|window, cx| shell.update(cx, |shell, cx| shell.tick(window, cx)));
        cx.run_until_parked();
        if common::seen(cx, "Update Orbist to open this data") {
            break;
        }
        assert!(Instant::now() < deadline, "recovery screen never appeared");
        std::thread::sleep(Duration::from_millis(20));
    }

    assert_seen(
        cx,
        &[
            "Update Orbist to open this data",
            "Update Orbist to open this data. Your files are unchanged. No tasks will start until this is fixed. This data uses format 2. This Orbist supports up to 1.",
            "Check for updates",
            "Open data folder",
        ],
    );
    assert!(!live.ask("global", "start work"));
    click(cx, "Check for updates");
    cx.run_until_parked();
    assert_seen(
        cx,
        &[
            "Update available: v99.8.7. Download and install it, then reopen Orbist.",
            "Open releases",
        ],
    );
    assert_eq!(std::fs::read(&store_path).expect("unchanged bytes"), before);
}

#[cfg(unix)]
#[gpui::test]
#[allow(clippy::expect_used)]
fn live_unfinished_upgrade_and_damaged_restore_end_to_end(cx: &mut TestAppContext) {
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use orbist_desktop::model::Workspace;
    use orbist_store::{Change, Record, Scope, Store, recovery};

    let dir = tempfile::tempdir().expect("temp dir");
    let data = dir.path().join("data-upgrade");
    std::fs::create_dir_all(&data).expect("data dir");
    let store_path = data.join("orbist.redb");
    let store = Store::open(&store_path).expect("seed store");
    store
        .apply(&[Change::Put(Record {
            scope: Scope::Engine,
            key: "recovery-test/keep".into(),
            updated_at: 1,
            value: serde_json::json!({"title": "kept"}),
        })])
        .expect("seed record");
    drop(store);
    let backup = recovery::create_backup(&store_path, 1).expect("verified backup");
    std::fs::create_dir(data.join("orbist.redb.migrating")).expect("block staging");
    let original = std::fs::read(&store_path).expect("original bytes");

    let (live, _service) = supervised_recovery(&data);
    let (shell, cx) = open_with(cx, Rc::clone(&live) as Rc<dyn Workspace>);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        cx.update(|window, cx| shell.update(cx, |shell, cx| shell.tick(window, cx)));
        cx.run_until_parked();
        if common::seen(cx, "Orbist did not finish updating saved data") {
            break;
        }
        assert!(Instant::now() < deadline, "upgrade recovery never appeared");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_seen(cx, &["Try again", "Open data folder"]);
    assert!(!live.ask("global", "start work"));
    assert_eq!(
        std::fs::read(&store_path).expect("unchanged bytes"),
        original
    );

    assert_live_export(cx, &data);
    std::fs::remove_dir(data.join("orbist.redb.migrating")).expect("unblock staging");
    let corrupt = b"corrupted bytes from disk failure";
    std::fs::write(&store_path, corrupt).expect("corrupt store");
    click(cx, "Try again");
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        cx.update(|window, cx| shell.update(cx, |shell, cx| shell.tick(window, cx)));
        cx.run_until_parked();
        if common::seen(cx, "Orbist can't read its saved data") {
            break;
        }
        assert!(Instant::now() < deadline, "damaged recovery never appeared");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_seen(cx, &["Restore a backup…", "Open data folder"]);
    click(cx, "Restore a backup…");
    let size_kb = backup.byte_len.div_ceil(1024);
    let backup_label = format!("{} · 1 records · {size_kb} KB", backup.name);
    click(cx, &backup_label);
    assert_restore_consequences(cx, &data);
    assert_eq!(std::fs::read(&store_path).expect("still corrupt"), corrupt);
    click(cx, "Confirm restore");
    let preserved = std::fs::read_dir(data.join("backups"))
        .expect("backups dir")
        .flatten()
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .contains("before-restore")
        })
        .expect("preserved copy");
    assert_eq!(
        std::fs::read(preserved.path()).expect("preserved bytes"),
        corrupt
    );
    assert_eq!(
        std::fs::read(&backup.path).expect("selected backup"),
        original
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    while !live.connected() {
        cx.update(|window, cx| shell.update(cx, |shell, cx| shell.tick(window, cx)));
        cx.run_until_parked();
        assert!(
            Instant::now() < deadline,
            "restored service did not reconnect"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(live.store_recovery().is_none());
}

#[cfg(unix)]
struct RecoveryService(std::sync::Arc<std::sync::atomic::AtomicU32>);

#[cfg(unix)]
impl Drop for RecoveryService {
    fn drop(&mut self) {
        let pid = self.0.load(std::sync::atomic::Ordering::SeqCst);
        if pid != 0 {
            std::process::Command::new("kill")
                .arg(pid.to_string())
                .status()
                .ok();
        }
    }
}

#[cfg(unix)]
#[allow(clippy::expect_used)]
fn supervised_recovery(
    data: &std::path::Path,
) -> (
    std::rc::Rc<orbist_desktop::live::LiveWorkspace>,
    RecoveryService,
) {
    use orbist_desktop::live::{Home, LiveWorkspace, service};
    use std::{path::Path, rc::Rc, sync::Arc};
    let service_pid = RecoveryService(Arc::default());
    let pid = Arc::clone(&service_pid.0);
    let folder = data.to_owned();
    let home = Home::supervised(
        data,
        Box::new(move || {
            let launched = service::launch(
                Path::new(env!("CARGO_BIN_EXE_orbist")),
                &["--headless", "coordinator"],
                &folder,
                &service::nodes(false, false),
                &[],
            )?;
            if let Some(id) = launched.started {
                pid.store(id, std::sync::atomic::Ordering::SeqCst);
            }
            Ok(service::Found {
                directory: folder.clone(),
                fallback: launched.fallback,
                kind: service::ServiceKind::External,
            })
        }),
    )
    .expect("desktop home");

    let live = Rc::new(LiveWorkspace::new(home));
    (live, service_pid)
}

#[cfg(target_os = "linux")]
#[gpui::test]
#[allow(clippy::expect_used)]
fn live_damage_without_a_copy_opens_the_data_folder(cx: &mut TestAppContext) {
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        time::{Duration, Instant},
    };
    let root = tempfile::tempdir().expect("data folder");
    if std::env::var_os("ORBIST_FOLDER_CHILD").is_none() {
        let opener = root.path().join("xdg-open");
        fs::write(
            &opener,
            r#"#!/bin/sh
printf '%s' "$1" > "$1/opened"
"#,
        )
        .expect("write test opener");
        fs::set_permissions(&opener, fs::Permissions::from_mode(0o700)).expect("executable");
        let child = std::process::Command::new(std::env::current_exe().expect("test executable"))
            .args([
                "--exact",
                "live_damage_without_a_copy_opens_the_data_folder",
            ])
            .env("ORBIST_FOLDER_CHILD", "1")
            .env("PATH", root.path())
            .output()
            .expect("recovery client");
        assert!(child.status.success(), "{child:?}");
        return;
    }
    let data = root.path();
    fs::write(data.join("orbist.redb"), b"broken").expect("invalid store");
    let lock = data.join("orbist.redb.lock");
    fs::write(&lock, b"").expect("lock");
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o400)).expect("deny writes");
    let denied = fs::OpenOptions::new().write(true).open(&lock).is_err();
    let (live, _service) = supervised_recovery(data);
    let (shell, cx) = open_with(cx, live);
    let deadline = Instant::now() + Duration::from_secs(60);
    if denied {
        while !common::seen(cx, "Orbist needs permission to open your data") {
            cx.update(|window, cx| shell.update(cx, |shell, cx| shell.tick(window, cx)));
            cx.run_until_parked();
            assert!(Instant::now() < deadline, "missing permission guidance");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!common::seen(cx, "Restore a backup…"));
        click(cx, "Open data folder");
        assert_eq!(
            fs::read_to_string(data.join("opened")).expect("permission opener"),
            data.to_string_lossy()
        );
        fs::remove_file(data.join("opened")).expect("reset receipt");
        fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).expect("allow writes");
        click(cx, "Try again");
    }
    while !common::seen(cx, "Orbist can't read its saved data") {
        cx.update(|window, cx| shell.update(cx, |shell, cx| shell.tick(window, cx)));
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "missing damaged data screen");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!common::seen(cx, "Restore a backup…"));
    click(cx, "Open data folder");
    assert_eq!(
        fs::read_to_string(data.join("opened")).expect("opener receipt"),
        data.to_string_lossy()
    );
}

#[cfg(unix)]
#[allow(clippy::expect_used)]
fn assert_live_export(cx: &mut gpui::VisualTestContext, data: &std::path::Path) {
    click(cx, "Export readable data");
    let export = std::fs::read_dir(data)
        .expect("exports")
        .flatten()
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("orbist-export-")
        })
        .expect("live export");
    let records: serde_json::Value =
        serde_json::from_slice(&std::fs::read(export.path()).expect("export file")).expect("JSON");
    assert_eq!(records["records"][0]["key"], "recovery-test/keep");
}

#[cfg(unix)]
#[gpui::test]
#[allow(clippy::expect_used)]
fn held_coordinator_lease_never_offers_destructive_recovery(cx: &mut TestAppContext) {
    use orbist_store::{Store, recovery};
    use std::time::{Duration, Instant};
    let root = tempfile::tempdir().expect("data folder");
    let path = root.path().join("orbist.redb");
    drop(Store::open(&path).expect("store"));
    recovery::create_backup(&path, 1).expect("verified copy");
    let _owner = Store::open(&path).expect("first service");
    let (live, _service) = supervised_recovery(root.path());
    let (shell, cx) = open_with(cx, live);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !common::seen(cx, "Orbist is already running with this data") {
        cx.update(|window, cx| shell.update(cx, |shell, cx| shell.tick(window, cx)));
        cx.run_until_parked();
        assert!(!common::seen(cx, "Orbist can't read its saved data"));
        assert!(Instant::now() < deadline, "missing locked state");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_seen(cx, &["Try again"]);
    assert!(!common::seen(cx, "Restore a backup…"));
    assert!(!common::seen(cx, "Export readable data"));
}

#[cfg(unix)]
fn assert_restore_consequences(cx: &mut gpui::VisualTestContext, data: &std::path::Path) {
    let labels = common::laid_out(cx);
    for (prefix, count) in [("Current file", 0), ("Backup", 1)] {
        assert!(
            labels.iter().any(|(label, _)| label.starts_with(prefix)
                && label.contains("min ago")
                && label.ends_with(&format!("{count} readable records"))),
            "{labels:?}"
        );
    }
    assert!(
        labels
            .iter()
            .any(|(label, _)| label.contains("Work, answers and settings")
                && label.contains("Pair devices again")
                && label.contains(&data.join("backups").display().to_string()))
    );
}

#[test]
#[allow(clippy::expect_used)]
fn second_window_can_signal_the_lease_holder() {
    use orbist_desktop::live::{self, Home};
    let root = tempfile::tempdir().expect("data");
    let folder = root.path();
    let first =
        Home::supervised(folder, Box::new(|| anyhow::bail!("offline"))).expect("first window");
    let listener = first.window_listener().expect("activation listener");
    let error = Home::open(folder).err().expect("held desktop store");
    assert!(matches!(
        error.downcast_ref::<orbist_store::StoreError>(),
        Some(orbist_store::StoreError::Locked)
    ));
    live::show_running_window(folder).expect("activate");
    assert!(first.take_window_request());
    assert!(!first.take_window_request());
    drop(listener);
    assert!(!live::running_window_available(folder));
}

#[gpui::test]
#[allow(clippy::expect_used)]
fn missing_folder_action_creates_private_data_directory(cx: &mut TestAppContext) {
    use orbist_desktop::live::{Home, LiveWorkspace};
    let root = tempfile::tempdir().expect("root");
    let data = root.path().join("data");
    let home = Home::supervised(
        &data,
        Box::new(|| Err(StoreRecoveryKind::MissingFolder.into())),
    )
    .expect("home");
    let live = std::rc::Rc::new(LiveWorkspace::new(home));
    #[cfg(unix)]
    std::fs::rename(&data, root.path().join("moved")).expect("folder moved");
    let (shell, cx) = open_with(cx, live);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !common::seen(cx, "Create data folder") {
        cx.update(|window, cx| shell.update(cx, |shell, cx| shell.tick(window, cx)));
        cx.run_until_parked();
        assert!(std::time::Instant::now() < deadline);
    }
    assert!(!common::seen(cx, "Open data folder"));
    click(cx, "Create data folder");
    assert!(data.is_dir());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            data.metadata().expect("created").permissions().mode() & 0o077,
            0
        );
    }
}
