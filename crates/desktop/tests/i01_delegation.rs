mod common;

use std::cell::Cell;
use std::rc::Rc;

use common::{assert_seen, composer_focused, open_cards, open_with, press};
use gpui::TestAppContext;
use orbist_desktop::card::{Card, Chip, fact, primary};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::flows::Capture;
use orbist_desktop::model::{FirstMate, Quota, Workspace};

struct LegacyProbe {
    inner: FixtureWorkspace,
    reads: Rc<Cell<u32>>,
}

impl Workspace for LegacyProbe {
    fn first_mates(&self) -> &[FirstMate] {
        self.inner.first_mates()
    }
    fn quotas(&self) -> &[Quota] {
        self.inner.quotas()
    }
    fn computer(&self) -> &str {
        self.inner.computer()
    }
    fn needs_first_run(&self) -> bool {
        true
    }
    fn sources(&self) -> &dyn orbist_desktop::sources::SettingsSources {
        self.inner.sources()
    }
    fn legacy_installs(&self) -> Vec<String> {
        self.reads.set(self.reads.get() + 1);
        vec!["~/.legacy-install".to_owned()]
    }
}

#[gpui::test]
fn fresh_without_import(cx: &mut TestAppContext) {
    let reads = Rc::new(Cell::new(0));
    let probe = LegacyProbe {
        inner: FixtureWorkspace::first_run(),
        reads: Rc::clone(&reads),
    };
    let (shell, cx) = open_with(cx, Rc::new(probe));
    assert_seen(
        cx,
        &[
            "Continue with GitHub",
            "Continue with Google",
            "Skip and work locally",
            "Start with defaults or preview an import. Replace the paths before running. Local files may contain secrets or private instructions. Review before sharing.",
            "Copy local preview",
            "Copy Git preview",
        ],
    );
    press(cx, "right left enter");
    assert!(!shell.read_with(cx, |shell, _| shell.session().in_first_run()));
    assert!(composer_focused(&shell, cx));
    assert_eq!(reads.get(), 0);
}

fn capture_card(capture: Capture) -> Card {
    Card::new("mic", Chip::Setup, "Dictation", "this computer")
        .rows("Microphone", vec![fact("Status", capture.status())])
        .action(primary("Allow microphone"))
}

#[gpui::test]
fn accessible_capture(cx: &mut TestAppContext) {
    let mut capture = Capture::default();
    capture.start(false);
    assert_eq!(capture.status(), "Microphone access denied");
    assert!(!capture.accept());
    capture.start(true);
    assert_eq!(capture, Capture::Recording);
    let recording = capture_card(capture);
    capture.abandon();
    assert!(!capture.accept(), "abandoned audio creates no task");
    capture.start(true);
    assert!(capture.accept());
    let (_, cx) = open_cards(cx, vec![recording]);
    assert_seen(cx, &["Status: Recording", "Allow microphone, ⏎"]);
}

#[gpui::test]
fn failed_card_requires_separate_session_cleanup_confirmation(cx: &mut TestAppContext) {
    use common::click;
    let (shell, cx) = open_cards(cx, vec![orbist_desktop::cases::turn_failed()]);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(900.0)));
    assert_seen(cx, &["Retry, ⏎", "Clean up session…"]);
    click(cx, "Clean up session…");
    assert_seen(
        cx,
        &[
            "Stop leftover process",
            "Forget resumable session",
            "Remove from stage and lists",
            "Delete transcript and history",
        ],
    );
    click(cx, "Delete transcript and history");
    let confirm = "Confirm permanent deletion of transcript and history";
    click(cx, confirm);
    click(cx, "Delete transcript and history");
    click(cx, "Delete transcript and history");
    click(cx, "Delete and clean up");
    assert!(shell.read_with(cx, |shell, _| shell.cleanup_dialog_open()));
    click(cx, confirm);
    click(cx, "Delete and clean up");
    assert!(shell.read_with(cx, |shell, _| !shell.cleanup_dialog_open()
        && shell.landed_left("FM3K-118")
        && shell.notice() == Some("Session cleaned up and history deleted")));
}

struct CleanupProbe {
    reason: Cell<&'static str>,
    inner: FixtureWorkspace,
    submitted: Cell<Option<orbist_protocol::SessionCleanupOptions>>,
}

impl Workspace for CleanupProbe {
    fn first_mates(&self) -> &[FirstMate] {
        self.inner.first_mates()
    }
    fn quotas(&self) -> &[Quota] {
        self.inner.quotas()
    }
    fn computer(&self) -> &str {
        self.inner.computer()
    }
    fn needs_first_run(&self) -> bool {
        false
    }
    fn sources(&self) -> &dyn orbist_desktop::sources::SettingsSources {
        self.inner.sources()
    }

    fn preview_clean_session(
        &self,
        task: &str,
    ) -> Result<orbist_desktop::model::SessionCleanupPreview, String> {
        let mut preview = self.inner.preview_clean_session(task)?;
        match self.reason.get() {
            "error" => return Err("Preview unavailable".to_owned()),
            "running" => preview.running = true,
            "pinned" => preview.pinned = true,
            "dependent" => preview.has_dependents = true,
            _ => {}
        }
        Ok(preview)
    }

    fn clean_session(
        &self,
        task: &str,
        options: orbist_protocol::SessionCleanupOptions,
    ) -> Result<orbist_desktop::model::SessionCleanupResult, String> {
        assert_eq!(task, "ORB-25");
        self.submitted.set(Some(options));
        let mut result = self.inner.clean_session(task, options)?;
        if options.stop_process {
            result.unresolved_pids.push(54321);
        }
        Ok(result)
    }
}

#[gpui::test]
fn task_record_session_cleanup_keeps_open_tasks_and_reports_unresolved_stops(
    cx: &mut TestAppContext,
) {
    use common::click;
    use orbist_desktop::session::Stage;
    let workspace = Rc::new(CleanupProbe {
        inner: FixtureWorkspace::every_state(),
        submitted: Cell::new(None),
        reason: Cell::new(""),
    });
    let (shell, cx) = open_with(cx, workspace.clone());
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(900.0)));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_stage(Stage::Record("ORB-25".to_owned()), window, cx);
        });
    });
    click(cx, "Clean up session…");
    click(cx, "Remove from stage and lists");
    click(cx, "Clean up session");
    assert_eq!(
        workspace.submitted.get(),
        Some(orbist_protocol::SessionCleanupOptions {
            stop_process: true,
            forget_session: true,
            close_task: false,
            delete_history: false,
            delete_history_confirmed: false,
        })
    );
    assert!(shell.read_with(cx, |shell, _| {
        !shell.landed_left("ORB-25")
            && shell
                .notice()
                .is_some_and(|message| message.contains("54321"))
    }));
    click(cx, "Clean up session…");
    click(cx, "Clean up session");
    assert_eq!(
        workspace.submitted.get(),
        Some(orbist_protocol::SessionCleanupOptions::default())
    );
    assert!(shell.read_with(cx, |shell, _| shell.landed_left("ORB-25")));
}

#[gpui::test]
fn session_cleanup_blocks_failed_previews_and_ineligible_tasks(cx: &mut TestAppContext) {
    use common::click;
    let workspace = Rc::new(CleanupProbe {
        inner: FixtureWorkspace::every_state(),
        submitted: Cell::new(None),
        reason: Cell::new("error"),
    });
    let (shell, cx) = open_with(cx, workspace.clone());
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(900.0)));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_stage(
                orbist_desktop::session::Stage::Record("ORB-25".to_owned()),
                window,
                cx,
            );
        });
    });
    click(cx, "Clean up session…");
    assert!(shell.read_with(cx, |shell, _| !shell.cleanup_dialog_open()
        && shell.notice() == Some("Preview unavailable")));
    for (reason, message) in [
        (
            "running",
            "Task is still running. Stop it in Settings → Devices before cleaning up its session.",
        ),
        (
            "pinned",
            "Task is pinned. Unpin it before deleting its transcript and history.",
        ),
        (
            "dependent",
            "Other tasks depend on this task. Resolve those dependencies before deleting its history.",
        ),
    ] {
        workspace.reason.set(reason);
        click(cx, "Clean up session…");
        if reason == "running" {
            click(cx, "Clean up session");
        } else {
            click(cx, "Delete transcript and history");
            click(cx, "Confirm permanent deletion of transcript and history");
            click(cx, "Delete and clean up");
        }
        assert_seen(cx, &[message]);
        assert_eq!(workspace.submitted.get(), None);
        if reason == "running" {
            click(cx, "Open Devices");
            assert!(shell.read_with(cx, |shell, _| !shell.cleanup_dialog_open()
                && shell.settings_tab() == orbist_desktop::pages::SettingsTab::Devices));
            continue;
        }
        click(cx, "Cancel");
    }
}

#[gpui::test]
fn session_cleanup_never_targets_a_card_identifier(cx: &mut TestAppContext) {
    let mut card = orbist_desktop::cases::turn_failed();
    card.task = None;
    let (shell, cx) = open_cards(cx, vec![card]);
    common::click(cx, "Clean up session…");
    assert!(!shell.read_with(cx, |shell, _| shell.cleanup_dialog_open()));
}
