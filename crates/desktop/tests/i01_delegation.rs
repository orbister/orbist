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
fn failed_card_and_task_view_offer_confirmed_session_cleanup(cx: &mut TestAppContext) {
    use orbist_desktop::cases;
    use orbist_desktop::ui::CleanupOption;

    let (shell, cx) = open_cards(cx, vec![cases::turn_failed()]);
    assert_seen(cx, &["Retry, ⏎", "Clean up session…"]);

    // Clicking "Clean up session…" (action index 1) opens the confirmation dialog
    shell.update_in(cx, |shell, window, cx| shell.act(1, window, cx));
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.cleanup_dialog_open()));
    assert_seen(
        cx,
        &[
            "Stop leftover process",
            "Forget resumable session",
            "Remove from stage and lists",
            "Delete transcript and history",
        ],
    );

    // Enabling delete history without second confirmation refuses inline
    shell.update_in(cx, |shell, window, cx| {
        shell.toggle_cleanup_option(CleanupOption::DeleteHistory, cx);
        shell.confirm_cleanup_dialog(window, cx);
    });
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.cleanup_dialog_open()));
    assert!(shell
        .read_with(cx, |shell, _| shell.cleanup_dialog_error())
        .is_some());

    // Confirming second checkbox succeeds and closes the dialog
    shell.update_in(cx, |shell, window, cx| {
        shell.toggle_cleanup_option(CleanupOption::ConfirmDeleteHistory, cx);
        shell.confirm_cleanup_dialog(window, cx);
    });
    cx.run_until_parked();
    assert!(!shell.read_with(cx, |shell, _| shell.cleanup_dialog_open()));

    // Opening from the task view (open_cleanup_dialog) uses the same dialog
    shell.update_in(cx, |shell, _, cx| {
        shell.open_cleanup_dialog("FM3K-118".to_owned(), cx);
    });
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.cleanup_dialog_open()));
}
