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
    let (_, cx) = open_with(cx, std::rc::Rc::clone(&newer) as _);
    assert_seen(
        cx,
        &[
            "Update Orbist to open this data",
            "Your files are unchanged. No tasks will start until this is fixed.",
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
    let migration =
        std::rc::Rc::new(FixtureWorkspace::sample().with_store_recovery(StoreRecovery {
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
        }));
    let (_, cx) = open_with(cx, std::rc::Rc::clone(&migration) as _);
    assert_seen(
        cx,
        &[
            "Orbist did not finish updating saved data",
            "Try again",
            "Open data folder",
            "Export readable data",
        ],
    );
    assert!(!common::seen(cx, "Restore a backup…"));
    click(cx, "Try again");
    assert!(migration.recovery_retried.get());
    click(cx, "Export readable data");
    assert!(migration.recovery_exported.get());

    let no_backup =
        std::rc::Rc::new(FixtureWorkspace::sample().with_store_recovery(StoreRecovery {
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
        }));
    let (_, cx) = open_with(cx, std::rc::Rc::clone(&no_backup) as _);
    assert_seen(cx, &["Orbist can't read its saved data", "Open data folder"]);
    assert!(!common::seen(cx, "Restore a backup…"));
    assert!(!common::seen(cx, "Export readable data"));

    let with_backup =
        std::rc::Rc::new(FixtureWorkspace::sample().with_store_recovery(StoreRecovery {
            kind: StoreRecoveryKind::Damaged,
            detail: "the store is damaged: corrupt header".into(),
            preserved: "/tmp/orbist.redb".into(),
            data_dir: "/tmp".into(),
            schema_found: None,
            schema_supported: 1,
            backups: vec![orbist_desktop::model::RecoveryBackup {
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
        }));
    let (_, cx) = open_with(cx, std::rc::Rc::clone(&with_backup) as _);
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
    use orbist_desktop::pages::Intent;
    use orbist_desktop::sources::SettingsSources as _;

    for (width, height) in [(1440.0_f32, 900.0_f32), (1000.0_f32, 700.0_f32)] {
        for language in ["English", "Deutsch", "العربية"] {
            for scale in [100u16, 150u16] {
                for (kind, with_backup) in [
                    (StoreRecoveryKind::Newer, false),
                    (StoreRecoveryKind::Migration, true),
                    (StoreRecoveryKind::Damaged, true),
                    (StoreRecoveryKind::Damaged, false),
                ] {
                    let backups = if with_backup {
                        vec![orbist_desktop::model::RecoveryBackup {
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
                    sources.set_appearance(appearance);

                    let window = cx.add_window(size(px(width), px(height)), |window, cx| {
                        orbist_desktop::ui::Shell::new(
                            std::rc::Rc::new(workspace),
                            orbist_desktop::ui::Motion::Frozen(0.35),
                            window,
                            cx,
                        )
                    });
                    let visual = gpui::VisualTestContext::from_window(window.into(), cx);
                    visual.update(|window, cx| {
                        window.update_root(|shell, window, cx| {
                            shell.run_setting(&Intent::Size(scale), window, cx);
                        });
                    });
                    visual.run_until_parked();
                    let mut visual_copy = visual.clone();
                    let items = common::laid_out(&mut visual_copy);
                    let card = items
                        .iter()
                        .find(|(label, _)| !label.is_empty())
                        .map(|(_, b)| *b);
                    assert!(card.is_some(), "empty recovery render");
                    for (label, bounds) in &items {
                        assert!(
                            bounds.right() <= px(width) + px(2.0),
                            "{label:?} overflows right at {width}x{height} {language} {scale}%: {bounds:?}"
                        );
                        assert!(
                            bounds.left() >= px(-2.0),
                            "{label:?} overflows left at {width}x{height} {language} {scale}%: {bounds:?}"
                        );
                    }
                    let button_bounds: Vec<_> = items
                        .iter()
                        .filter(|(label, _)| {
                            !label.starts_with("text:")
                                && label.len() > 2
                                && (label.contains("Orbist")
                                    || label.contains("folder")
                                    || label.contains("backup")
                                    || label.contains("Ordner")
                                    || label.contains("Sicherung")
                                    || label.contains("مجلد")
                                    || label.contains("نسخة"))
                        })
                        .collect();
                    for i in 0..button_bounds.len() {
                        for j in (i + 1)..button_bounds.len() {
                            let (a_label, a) = button_bounds[i];
                            let (b_label, b) = button_bounds[j];
                            if a.contains(&b.origin) || b.contains(&a.origin) {
                                continue;
                            }
                            let overlap = a.intersect(b);
                            assert!(
                                overlap.size.width <= px(1.0) || overlap.size.height <= px(1.0),
                                "{a_label:?} overlaps {b_label:?} at {width}x{height} {language} {scale}%: {overlap:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(unix)]
#[gpui::test]
#[allow(clippy::expect_used)]
fn live_newer_store_shows_recovery_and_holds_work(cx: &mut TestAppContext) {
    use std::path::Path;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use orbist_desktop::live::{Home, LiveWorkspace, service};
    use orbist_desktop::model::Workspace;
    use orbist_store::{Migration, Record, Store};

    #[allow(clippy::unnecessary_wraps)]
    fn future_schema(rows: Vec<Record>) -> Result<Vec<Record>, String> {
        Ok(rows)
    }
    const FUTURE: &[Migration] = &[future_schema];

    let dir = tempfile::tempdir().expect("temp dir");
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).expect("data dir");
    let store_path = data.join("orbist.redb");
    drop(Store::open_with(&store_path, FUTURE).expect("newer store"));
    let before = std::fs::read(&store_path).expect("original bytes");

    let folder = data.clone();
    let home = Home::supervised(
        &data,
        Box::new(move || {
            let launched = service::launch(
                Path::new(env!("CARGO_BIN_EXE_orbist")),
                &["--headless", "coordinator"],
                &folder,
                &service::nodes(false, false),
                &[],
            )?;
            Ok(service::Found {
                directory: folder.clone(),
                fallback: launched.fallback,
                kind: service::ServiceKind::External,
            })
        }),
    )
    .expect("desktop home");

    let live = Rc::new(LiveWorkspace::new(Rc::clone(&home)));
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
            "Your files are unchanged. No tasks will start until this is fixed.",
            "Check for updates",
            "Open data folder",
        ],
    );
    assert!(!live.ask("global", "start work"));
    assert_eq!(std::fs::read(&store_path).expect("unchanged bytes"), before);
}

#[cfg(unix)]
#[gpui::test]
#[allow(clippy::expect_used)]
fn live_unfinished_upgrade_and_damaged_restore_end_to_end(cx: &mut TestAppContext) {
    use std::path::Path;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use orbist_desktop::live::{Home, LiveWorkspace, service};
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
            key: "task/keep".into(),
            updated_at: 1,
            value: serde_json::json!({"title": "kept"}),
        })])
        .expect("seed record");
    drop(store);
    let backup = recovery::create_backup(&store_path, 1).expect("verified backup");
    std::fs::create_dir(data.join("orbist.redb.migrating")).expect("block staging");
    let original = std::fs::read(&store_path).expect("original bytes");

    let folder = data.clone();
    let home = Home::supervised(
        &data,
        Box::new(move || {
            let launched = service::launch(
                Path::new(env!("CARGO_BIN_EXE_orbist")),
                &["--headless", "coordinator"],
                &folder,
                &service::nodes(false, false),
                &[],
            )?;
            Ok(service::Found {
                directory: folder.clone(),
                fallback: launched.fallback,
                kind: service::ServiceKind::External,
            })
        }),
    )
    .expect("desktop home");
    let live = Rc::new(LiveWorkspace::new(Rc::clone(&home)));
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
    assert_eq!(std::fs::read(&store_path).expect("unchanged bytes"), original);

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
    let size_kb = (backup.byte_len.saturating_add(1023)) / 1024;
    let backup_label = format!("{} · 1 records · {size_kb} KB", backup.name);
    click(cx, &backup_label);
    assert_eq!(std::fs::read(&store_path).expect("still corrupt"), corrupt);
    click(cx, "Confirm restore");
    let preserved = std::fs::read_dir(data.join("backups"))
        .expect("backups dir")
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().contains("before-restore"))
        .expect("preserved copy");
    assert_eq!(std::fs::read(preserved.path()).expect("preserved bytes"), corrupt);
    assert_eq!(std::fs::read(&store_path).expect("restored bytes"), original);
}
