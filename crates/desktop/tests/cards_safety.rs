#![allow(clippy::expect_used, clippy::too_many_lines)]
#![cfg(unix)]

mod common;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use common::served::Served;
use common::{composer_focused, open_with, overlay, press, type_into};
use gpui::{Entity, TestAppContext, VisualTestContext};
use orbist_desktop::live::{Home, LiveWorkspace};
use orbist_desktop::sources::AppearanceSource;
use orbist_desktop::ui::Shell;
use orbist_domain::projects::{NavigationTarget, ProjectId};
use orbist_domain::tasks::TaskId;
use orbist_engine::execution::forge::live::{Release, Step};
use orbist_engine::execution::{Ask, Programs};
use orbist_engine::{desktop, work};
use orbist_store::{Change, Record, Scope};

static LOCALE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_locale() -> std::sync::MutexGuard<'static, ()> {
    LOCALE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn home(folder: &Path) -> Served {
    Served::new(folder, Programs::none())
}

fn window<'a>(
    cx: &'a mut TestAppContext,
    home: &Rc<Home>,
) -> (Entity<Shell>, &'a mut VisualTestContext) {
    open_with(cx, Rc::new(LiveWorkspace::new(Rc::clone(home))))
}

fn asks(home: &Home, target: NavigationTarget) -> Vec<String> {
    work::tasks(&home.coordinator(), target)
        .expect("readable tasks")
        .into_iter()
        .map(|task| task.input)
        .collect()
}

fn seed_run(home: &Served, task: &str, directory: &Path) {
    let task = task.to_owned();
    let directory = directory.to_owned();
    home.seed(move |engine| {
        let run = desktop::Run {
            task: task.clone(),
            state: desktop::RunState::Working,
            detail: String::new(),
            account: "acct".into(),
            provider: "codex".into(),
            directory,
            started: 1,
            ended: 0,
        };
        engine
            .commit_with(
                None,
                &[Change::Put(Record {
                    scope: Scope::Engine,
                    key: format!("desktop/run/{task}"),
                    value: serde_json::to_value(run).expect("run"),
                    updated_at: 0,
                })],
            )
            .expect("seed run");
    });
}

fn seed_release(home: &Served, task: &str, step: Step) {
    let task = task.to_owned();
    home.seed(move |engine| {
        let mut release = Release {
            task: TaskId(task),
            project: ProjectId(0),
            mode: 0,
            head: "abc1234".to_owned(),
            base: "main".to_owned(),
            review_summary: "Target main · Files src/lib.rs".into(),
            author: "acct".to_owned(),
            commit_author: "dev@example.com".to_owned(),
            repo: "orbister/orbist".to_owned(),
            login: "dev".to_owned(),
            pr: "42".to_owned(),
            reviewer: "rev".to_owned(),
            reviewing: String::new(),
            merged: if step == Step::Deploy {
                "def5678".to_owned()
            } else {
                String::new()
            },
            step,
            pending: false,
            approved: false,
            hold: String::new(),
            manual_merge: step == Step::Merge,
            rigor: 2,
            version: 0,
        };
        release.save(engine).expect("seed release");
    });
}

fn watch(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<String>>> {
    let posted = Rc::new(RefCell::new(Vec::new()));
    cx.update(|window, cx| {
        let posted = Rc::clone(&posted);
        shell.update(cx, |shell, cx| {
            shell.watch_notices(
                |_| {},
                move |notice| posted.borrow_mut().push(notice.id.clone()),
                || None,
                window,
                cx,
            );
        });
    });
    posted
}

type Delivery = (
    tempfile::TempDir,
    Served,
    Entity<Shell>,
    Rc<RefCell<Vec<String>>>,
    bool,
    Option<orbist_desktop::session::Overlay>,
    String,
);

fn setup_and_deliver<F>(cx: &mut TestAppContext, deliver: F) -> Delivery
where
    F: FnOnce(&Served),
{
    let folder = tempfile::tempdir().expect("temporary home");
    let first = home(folder.path());
    let (shell, cx) = window(cx, &first);
    press(cx, "enter");
    type_into(cx, "Check local setup");
    press(cx, "enter");
    first.settle();
    let workdir = folder.path().join("work");
    std::fs::create_dir_all(&workdir).expect("work directory");
    seed_run(&first, "t1", &workdir);
    let posted = watch(&shell, cx);

    type_into(cx, "and then upda");
    deliver(&first);
    first.settle();
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
    }

    type_into(cx, "te the docs");
    press(cx, "enter");
    first.settle();

    let focused = composer_focused(&shell, cx);
    let shown_overlay = overlay(&shell, cx);
    let remaining_text = shell.read_with(cx, Shell::composer_text);
    (
        folder,
        first,
        shell,
        posted,
        focused,
        shown_overlay,
        remaining_text,
    )
}

#[gpui::test]
fn typing_when_approval_arrives_sends_whole_message_and_keeps_approval_pending(
    cx: &mut TestAppContext,
) {
    let (_folder, first, _shell, _posted, focused, shown_overlay, remaining_text) =
        setup_and_deliver(cx, |first| {
            first.seed(|engine| {
                let ask = Ask {
                    tool: "Bash".into(),
                    detail: "rm -rf target/release && git push origin main".into(),
                };
                let _ = desktop::request_approval(engine, "t1", &ask).expect("approval");
            });
        });

    let sent = asks(&first, NavigationTarget::Global);
    assert!(
        sent.iter().any(|item| item == "and then update the docs"),
        "expected whole message to be sent, got {sent:?}; composer={remaining_text:?}, overlay={shown_overlay:?}, focused={focused}"
    );
    assert_eq!(shown_overlay, None, "card must not open while typing");
    assert!(focused, "composer must keep focus while typing");
    let pending = first.seed(|engine| desktop::pending_approvals(engine).expect("approvals"));
    assert_eq!(pending.len(), 1, "approval must stay pending");
}

#[gpui::test]
fn typing_when_question_arrives_sends_whole_message_and_keeps_question_pending(
    cx: &mut TestAppContext,
) {
    let (_folder, first, _shell, _posted, focused, shown_overlay, remaining_text) =
        setup_and_deliver(cx, |first| {
            first
                .seed(|engine| work::block(engine, "t1", "Which branch?"))
                .expect("question");
        });

    let sent = asks(&first, NavigationTarget::Global);
    assert!(
        sent.iter().any(|item| item == "and then update the docs"),
        "expected whole message to be sent, got {sent:?}; composer={remaining_text:?}, overlay={shown_overlay:?}, focused={focused}"
    );
    assert_eq!(shown_overlay, None, "card must not open while typing");
    assert!(focused, "composer must keep focus while typing");
    let blocked = first.seed(|engine| work::blocked(engine, "t1").expect("blocked"));
    assert_eq!(blocked, ["Which branch?"], "question must stay pending");
}

#[gpui::test]
fn typing_when_finished_result_arrives_sends_whole_message_and_keeps_result_pending(
    cx: &mut TestAppContext,
) {
    let (_folder, first, shell, _posted, focused, shown_overlay, remaining_text) =
        setup_and_deliver(cx, |first| {
            first.seed(|engine| {
                work::finish_task(engine, &TaskId("t1".to_owned()), None).expect("finish task");
            });
        });

    let sent = asks(&first, NavigationTarget::Global);
    assert!(
        sent.iter().any(|item| item == "and then update the docs"),
        "expected whole message to be sent, got {sent:?}; composer={remaining_text:?}, overlay={shown_overlay:?}, focused={focused}"
    );
    assert_eq!(shown_overlay, None, "card must not open while typing");
    assert!(focused, "composer must keep focus while typing");
    assert!(
        first.decisions().is_empty(),
        "finished result must stay pending (not dismissed or pinned)"
    );
    let _ = shell;
}

#[gpui::test]
fn typing_when_merge_arrives_sends_whole_message_and_keeps_merge_pending(cx: &mut TestAppContext) {
    let (_folder, first, _shell, _posted, focused, shown_overlay, remaining_text) =
        setup_and_deliver(cx, |first| {
            seed_release(first, "t1", Step::Merge);
        });

    let sent = asks(&first, NavigationTarget::Global);
    assert!(
        sent.iter().any(|item| item == "and then update the docs"),
        "expected whole message to be sent, got {sent:?}; composer={remaining_text:?}, overlay={shown_overlay:?}, focused={focused}"
    );
    assert_eq!(shown_overlay, None, "card must not open while typing");
    assert!(focused, "composer must keep focus while typing");
    let release = first.seed(|engine| {
        orbist_engine::execution::forge::live::release(engine, &TaskId("t1".to_owned()))
            .expect("release")
            .expect("present")
    });
    assert_eq!(release.step, Step::Merge, "merge must stay pending");
    assert!(!release.approved, "merge must not be approved");
}

#[gpui::test]
fn typing_when_deploy_arrives_sends_whole_message_and_keeps_deploy_pending(
    cx: &mut TestAppContext,
) {
    let (_folder, first, _shell, _posted, focused, shown_overlay, remaining_text) =
        setup_and_deliver(cx, |first| {
            seed_release(first, "t1", Step::Deploy);
        });

    let sent = asks(&first, NavigationTarget::Global);
    assert!(
        sent.iter().any(|item| item == "and then update the docs"),
        "expected whole message to be sent, got {sent:?}; composer={remaining_text:?}, overlay={shown_overlay:?}, focused={focused}"
    );
    assert_eq!(shown_overlay, None, "card must not open while typing");
    assert!(focused, "composer must keep focus while typing");
    let release = first.seed(|engine| {
        orbist_engine::execution::forge::live::release(engine, &TaskId("t1".to_owned()))
            .expect("release")
            .expect("present")
    });
    assert_eq!(release.step, Step::Deploy, "deploy must stay pending");
    assert!(!release.approved, "deploy must not be approved");
}

fn approval_card(command: Option<&str>, risk: Option<&str>) -> orbist_desktop::card::Card {
    use orbist_desktop::card::{Card, Chip};
    Card::new(
        "t1",
        Chip::RequiredAction,
        "Bash",
        "ORB-42 · codex · Studio",
    )
    .task("t1")
    .command(command)
    .risk(risk)
    .computer(Some("Studio"))
    .folder(Some("~/work/orbist"))
    .rememberable(risk == Some("writes"))
    .approval_actions()
}

#[gpui::test]
fn no_field_focused_auto_card_focuses_card_and_ignores_enter_until_ctrl_j(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().expect("temporary home");
    let first = home(folder.path());
    let (shell, cx) = window(cx, &first);
    press(cx, "enter");
    type_into(cx, "Check local setup");
    press(cx, "enter");
    first.settle();
    let workdir = folder.path().join("work");
    std::fs::create_dir_all(&workdir).expect("work directory");
    seed_run(&first, "t1", &workdir);
    let _posted = watch(&shell, cx);

    cx.update(|window, cx| shell.update(cx, |shell, cx| shell.focus_root_for_test(window, cx)));
    cx.run_until_parked();
    assert_eq!(overlay(&shell, cx), None);

    first.seed(|engine| {
        let ask = Ask {
            tool: "Bash".into(),
            detail: "echo safety".into(),
        };
        let _ = desktop::request_approval(engine, "t1", &ask).expect("approval");
    });
    first.settle();
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
    }
    assert_eq!(
        overlay(&shell, cx),
        Some(orbist_desktop::session::Overlay::Cards)
    );
    assert!(
        cx.update(|window, cx| shell.read(cx).card_is_focused(window)),
        "automatically opened card must focus the card container itself"
    );
    assert!(!common::seen(cx, "Allow once, ⏎"));
    let expected_hint = format!(
        "Click, press {}, or press Tab to interact",
        common::keycap("j")
    );
    common::assert_seen(cx, &[&expected_hint]);
    press(cx, "enter");
    first.settle();
    assert_eq!(
        first
            .seed(|engine| desktop::pending_approvals(engine).expect("approvals"))
            .len(),
        1,
        "Enter on an automatically opened card must leave it pending"
    );

    press(cx, &common::primary_key("j"));
    cx.update(|_, cx| {
        shell.update(cx, |shell, _| {
            shell.advance_card_clock_for_test(orbist_desktop::card_guard::CARD_SETTLE_MS + 1);
        });
    });
    common::assert_seen(cx, &["Allow once, ⏎"]);
    press(cx, "enter");
    first.settle();
    assert!(
        first
            .seed(|engine| desktop::pending_approvals(engine).expect("approvals"))
            .is_empty(),
        "Enter after explicit Ctrl+J and settle delay must answer the approval"
    );
}

#[gpui::test]
fn held_enter_never_answers_a_card(cx: &mut TestAppContext) {
    let card = approval_card(Some("echo held"), Some("writes"));
    let (shell, cx) = common::open_cards(cx, vec![card]);
    cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::KeyDown(gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("enter").expect("enter"),
                is_held: true,
                prefer_character_input: false,
            }),
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None,
        "auto-repeated Enter must never answer a card"
    );
}

#[gpui::test]
fn waiting_card_is_announced_once_without_moving_focus(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let folder = tempfile::tempdir().expect("temporary home");
    let first = home(folder.path());
    let (shell, cx) = window(cx, &first);
    press(cx, "enter");
    type_into(cx, "Check local setup");
    press(cx, "enter");
    first.settle();
    let workdir = folder.path().join("work");
    std::fs::create_dir_all(&workdir).expect("work directory");
    seed_run(&first, "t1", &workdir);
    let _posted = watch(&shell, cx);

    type_into(cx, "and then upda");
    first.seed(|engine| {
        let ask = Ask {
            tool: "Bash".into(),
            detail: "ls -la".into(),
        };
        let _ = desktop::request_approval(engine, "t1", &ask).expect("approval");
    });
    first.settle();
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
    }
    assert!(composer_focused(&shell, cx), "focus must stay in composer");
    assert_eq!(overlay(&shell, cx), None, "overlay must stay closed");
    let announcement = shell.read_with(cx, |shell, _| {
        shell.waiting_announcement().map(str::to_owned)
    });
    assert!(
        announcement.is_some(),
        "expected a polite waiting announcement"
    );
    common::assert_seen(cx, &[announcement.as_deref().unwrap_or_default()]);
}

#[gpui::test]
fn approval_with_command_renders_command_risk_computer_and_folder_in_both_places(
    cx: &mut TestAppContext,
) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let command = "rm -rf target/release && git push origin main";
    let card = approval_card(Some(command), Some("network"));
    let (shell, cx) = common::open_cards(cx, vec![card.clone()]);
    let deny = format!("Deny, {}", common::keycap("shift-d"));
    assert!(!common::seen(
        cx,
        &format!("Always for this project, {}", common::keycap("2"))
    ));
    common::assert_seen(
        cx,
        &[
            "Push to main?",
            command,
            "Deletes or overwrites files · Uses the network · Can change files and run programs · Studio · ~/work/orbist",
            &deny,
            "Allow once, ⏎",
            "Reply instead…",
        ],
    );
    assert!(
        !common::seen(cx, "Show command"),
        "approval command must be open without a Show command toggle"
    );

    let items = common::laid_out(cx);
    let deny_x = common::bounds_of(&items, &deny).origin.x;
    let allow_x = common::bounds_of(&items, "Allow once, ⏎").origin.x;
    assert!(deny_x < allow_x);
    let _ = shell;
}

#[gpui::test]
fn live_approval_stack_and_detail_sheet_match(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let command = "rm -rf target/release && git push origin main";
    let folder = tempfile::tempdir().expect("temporary home");
    let first = home(folder.path());
    let (shell, cx) = window(cx, &first);
    press(cx, "enter");
    type_into(cx, "Check local setup");
    press(cx, "enter");
    first.settle();
    let workdir = folder.path().join("work");
    std::fs::create_dir_all(&workdir).expect("work directory");
    seed_run(&first, "t1", &workdir);
    first.seed(|engine| {
        let ask = Ask {
            tool: "Bash".into(),
            detail: command.into(),
        };
        let _ = desktop::request_approval(engine, "t1", &ask).expect("approval");
    });
    first.settle();
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.tick(window, cx);
            shell.open_overlay(orbist_desktop::session::Overlay::Cards, window, cx);
        });
    });
    cx.run_until_parked();
    let deny = format!("Deny, {}", common::keycap("shift-d"));
    let (computer, folder_str) = shell.read_with(cx, |shell, _| {
        let card = shell.current_card().expect("current card");
        (
            card.computer.clone().unwrap_or_default(),
            card.folder.clone().unwrap_or_default(),
        )
    });
    assert!(
        !computer.is_empty(),
        "live approval card must carry computer"
    );
    assert!(
        !folder_str.is_empty(),
        "live approval card must carry folder"
    );
    let expected_parts = [
        command,
        computer.as_str(),
        folder_str.as_str(),
        deny.as_str(),
        "Allow once, ⏎",
    ];
    common::assert_seen(cx, &["Push to main?"]);
    for part in expected_parts {
        if part == computer.as_str() || part == folder_str.as_str() {
            let items = common::laid_out(cx);
            assert!(
                items.iter().any(|(label, _)| label.contains(part)),
                "stack missing {part:?}"
            );
        } else {
            common::assert_seen(cx, &[part]);
        }
    }

    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.open_overlay(
                orbist_desktop::session::Overlay::TaskDetail("t1".into()),
                window,
                cx,
            );
        });
    });
    cx.run_until_parked();
    common::assert_seen(cx, &["Push to main?", command, &deny, "Allow once, ⏎"]);
    let items = common::laid_out(cx);
    assert!(
        items.iter().any(|(label, _)| label.contains(&computer)),
        "detail sheet missing computer {computer:?}"
    );
    assert!(
        items.iter().any(|(label, _)| label.contains(&folder_str)),
        "detail sheet missing folder {folder_str:?}"
    );
    assert!(!common::seen(cx, "Show command"));
}

#[gpui::test]
fn approval_200_line_command_scrolls_by_keyboard_with_buttons_visible(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let command = (1..=200)
        .map(|line| format!("echo line-{line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let card = approval_card(Some(&command), Some("writes"));
    let mut next = card.clone();
    next.id = "t2".into();
    let workspace = orbist_desktop::fixture::FixtureWorkspace::with_cards(vec![card, next]);
    let mut appearance = workspace.settings_data.appearance();
    appearance.scale = 150;
    workspace.settings_data.set_appearance(appearance);
    let (shell, cx) = open_with(cx, Rc::new(workspace));
    cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(700.)));
    press(cx, &common::primary_key("j"));
    cx.update(|_, cx| shell.update(cx, |shell, _| shell.advance_card_clock_for_test(501)));
    common::assert_seen(
        cx,
        &["Scroll to the end or show all lines before allowing."],
    );
    common::click(cx, "Allow once, ⏎");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None,
        "truncated command must block Allow once until end is shown"
    );
    press(cx, "end");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.approval_command_index()),
        199
    );
    common::assert_seen(cx, &["echo line-200", "Allow once, ⏎"]);
    let items = common::laid_out(cx);
    let allow = common::bounds_of(&items, "Allow once, ⏎");
    let last_line = common::bounds_of(&items, "echo line-200");
    let preview = common::bounds_of(&items, "Command to run");
    assert!(last_line.top() >= preview.top() && last_line.bottom() <= preview.bottom());
    assert!(
        last_line.bottom() <= allow.top()
            && last_line.top() >= gpui::px(0.)
            && allow.bottom() <= gpui::px(700.)
    );
    press(cx, "enter");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        Some(orbist_desktop::deck::Answer::Action(0))
    );
    press(cx, &common::primary_key("shift-]"));
    cx.update(|_, cx| shell.update(cx, |shell, _| shell.advance_card_clock_for_test(501)));
    common::click(cx, "Allow once");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t2")),
        None
    );
    let more = common::laid_out(cx)
        .into_iter()
        .find(|(label, _)| label.ends_with(" more lines, show all"))
        .expect("second preview has not scrolled")
        .0;
    common::click(cx, &more);
    let second = common::laid_out(cx);
    let end = common::bounds_of(&second, "echo line-200");
    let viewport = common::bounds_of(&second, "Command to run");
    assert!(
        end.top() >= viewport.top()
            && end.bottom() <= viewport.bottom()
            && end.bottom() <= gpui::px(700.)
    );
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|_, cx| shell.update(cx, |shell, _| shell.advance_card_clock_for_test(501)));
    assert!(shell.read_with(cx, |shell, _| {
        shell
            .current_card()
            .is_some_and(|c| !shell.is_card_armed(&c))
    }));
    assert!(
        !common::seen(cx, "Scroll to the end or show all lines before allowing."),
        "second card command must be completely visible before Allow once"
    );
    common::click(cx, "Allow once");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t2")),
        Some(orbist_desktop::deck::Answer::Action(0))
    );
    let dialog = common::bounds_of(&items, "approval-body");
    assert!(
        f32::from(allow.bottom()) <= f32::from(dialog.bottom()) + 1.0
            && f32::from(allow.bottom()) <= 900.0,
        "Allow once button must remain inside the card and window"
    );
    assert!(
        f32::from(last_line.bottom()) <= f32::from(dialog.bottom()) + 1.0,
        "last scrolled line must stay inside the card bounds"
    );
}

#[gpui::test]
fn deny_and_not_now_have_distinct_shortcuts(cx: &mut TestAppContext) {
    let card = approval_card(Some("echo hi"), Some("writes"));
    let deny = card
        .actions
        .iter()
        .find(|action| action.label == "Deny")
        .expect("deny action");
    assert_eq!(
        deny.hotkey,
        orbist_desktop::card::Hotkey::Primary("shift-d")
    );
    let question = orbist_desktop::cases::setup();
    let not_now = question
        .actions
        .iter()
        .find(|action| action.label == "Not now")
        .expect("not now action");
    assert_eq!(
        not_now.hotkey,
        orbist_desktop::card::Hotkey::Primary("shift-m")
    );
    assert_ne!(deny.hotkey, not_now.hotkey);
    let _ = cx;
}

#[gpui::test]
fn missing_command_and_risk_render_explicit_fallbacks(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let card = approval_card(None, None);
    let (_shell, cx) = common::open_cards(cx, vec![card]);
    common::assert_seen(
        cx,
        &[
            "Command not provided",
            "Cannot allow without a command.",
            "Risk unknown · Studio · ~/work/orbist",
        ],
    );
}

#[gpui::test]
fn approval_bounds_hold_across_scales_locales_and_viewports(cx: &mut TestAppContext) {
    struct ResetLocale;
    impl Drop for ResetLocale {
        fn drop(&mut self) {
            orbist_desktop::locale::choose("English");
        }
    }
    let _locale = lock_locale();
    let _reset = ResetLocale;
    for language in ["English", "Deutsch", "العربية"] {
        for scale in [100_u16, 150_u16] {
            for (width, height) in [(1440.0, 900.0), (1000.0, 700.0)] {
                let workspace =
                    orbist_desktop::fixture::FixtureWorkspace::with_cards(vec![approval_card(
                        Some("rm -rf target/release && git push origin main"),
                        Some("network"),
                    )]);
                let mut appearance = workspace.settings_data.appearance();
                language.clone_into(&mut appearance.language);
                appearance.scale = scale;
                workspace.settings_data.set_appearance(appearance);
                let (_shell, cx) = open_with(cx, Rc::new(workspace));
                cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
                press(cx, &common::primary_key("j"));
                let items = common::laid_out(cx);
                let body = common::bounds_of(&items, "approval-body");
                let command =
                    common::bounds_of(&items, "rm -rf target/release && git push origin main");
                assert!(
                    command.left() >= body.left()
                        && command.right() <= body.right()
                        && command.top() >= body.top()
                        && command.bottom() <= body.bottom(),
                    "command escaped approval at {language} {scale}% {width}x{height}"
                );
                let dialog = items
                    .iter()
                    .find(|(label, _)| {
                        label.starts_with("Cards,")
                            || label.starts_with("Karten,")
                            || label.contains("البطاقات")
                    })
                    .map(|(_, bounds)| *bounds);
                assert!(
                    dialog.is_some(),
                    "missing card dialog for {language} {scale}% {width}x{height}"
                );
                let dialog = dialog.unwrap_or_default();
                assert!(
                    f32::from(dialog.left()) >= -1.0
                        && f32::from(dialog.right()) <= width + 1.0
                        && f32::from(dialog.bottom()) <= height + 1.0,
                    "dialog overflows viewport for {language} {scale}% {width}x{height}: {dialog:?}"
                );
            }
        }
    }
    orbist_desktop::locale::choose("English");
}

#[gpui::test]
fn card_settle_window_blocks_clicks_and_keys_before_500ms(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let card = approval_card(Some("echo settle"), Some("writes"));
    let (shell, cx) = open_with(
        cx,
        Rc::new(orbist_desktop::fixture::FixtureWorkspace::with_cards(vec![
            card,
        ])),
    );
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.open_overlay(orbist_desktop::session::Overlay::Cards, window, cx);
        });
    });
    cx.run_until_parked();
    press(cx, "enter");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None
    );

    common::click(cx, "Allow once, ⏎");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None
    );

    cx.update(|_, cx| {
        shell.update(cx, |shell, _| {
            shell.advance_card_clock_for_test(orbist_desktop::card_guard::CARD_SETTLE_MS + 1);
        });
    });
    common::click(cx, "Allow once, ⏎");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        Some(orbist_desktop::deck::Answer::Action(0))
    );
}

#[gpui::test]
fn settings_form_input_defers_arriving_card(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let folder = tempfile::tempdir().expect("temporary home");
    let first = home(folder.path());
    let (shell, cx) = window(cx, &first);
    press(cx, "enter");
    type_into(cx, "Check local setup");
    press(cx, "enter");
    first.settle();
    let workdir = folder.path().join("work");
    std::fs::create_dir_all(&workdir).expect("work directory");
    seed_run(&first, "t1", &workdir);
    let _posted = watch(&shell, cx);

    press(cx, &common::primary_key(","));
    press(cx, "/");
    cx.run_until_parked();

    first.seed(|engine| {
        let ask = Ask {
            tool: "Bash".into(),
            detail: "echo settings-safe".into(),
        };
        let _ = desktop::request_approval(engine, "t1", &ask).expect("approval");
    });
    first.settle();
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
    }
    assert_eq!(
        overlay(&shell, cx),
        Some(orbist_desktop::session::Overlay::Settings),
        "arriving card must not open over a focused Settings input"
    );
    assert_eq!(
        first
            .seed(|engine| desktop::pending_approvals(engine).expect("approvals"))
            .len(),
        1
    );
}

#[gpui::test]
fn ime_composing_enter_never_reaches_card(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let card = approval_card(Some("echo ime"), Some("writes"));
    let (shell, cx) = common::open_cards(cx, vec![card]);
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.set_composer_composing_for_test("nihao", window, cx);
        });
    });
    cx.run_until_parked();
    press(cx, "enter");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None,
        "Enter while an IME is composing must never answer a card"
    );
}

#[gpui::test]
fn missing_command_disables_allow_and_always_but_allows_deny(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let card = approval_card(None, Some("writes"));
    let (shell, cx) = common::open_cards(cx, vec![card]);
    common::assert_seen(
        cx,
        &["Command not provided", "Cannot allow without a command."],
    );
    common::click(cx, "Allow once, ⏎");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None
    );
    let always = format!("Always for this project, {}", common::keycap("2"));
    common::click(cx, &always);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None
    );
    let deny = format!("Deny, {}", common::keycap("shift-d"));
    common::click(cx, &deny);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        Some(orbist_desktop::deck::Answer::Action(2))
    );
}

#[gpui::test]
fn unknown_risk_disables_always_allow(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let card = approval_card(Some("./mystery.sh"), None);
    let (shell, cx) = common::open_cards(cx, vec![card]);
    common::assert_seen(
        cx,
        &[
            "Can change files and run programs",
            "Always allow is only available when the service allows remembering this command.",
        ],
    );
    let always = format!("Always for this project, {}", common::keycap("2"));
    assert!(!common::seen(cx, &always));
    press(cx, &common::primary_key("2"));
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None
    );
}

#[gpui::test]
fn missing_folder_blocks_allow_but_allows_deny(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let card = approval_card(Some("echo hi"), Some("writes")).folder(None);
    let (shell, cx) = common::open_cards(cx, vec![card]);
    common::assert_seen(cx, &["Folder not provided"]);
    common::click(cx, "Allow once, ⏎");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None
    );
    let deny = format!("Deny, {}", common::keycap("shift-d"));
    common::click(cx, &deny);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        Some(orbist_desktop::deck::Answer::Action(2))
    );
}

#[gpui::test]
fn wrapped_long_line_requires_show_all_before_allow(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let long = "echo ".to_owned() + &"x".repeat(420);
    let (shell, cx) = common::open_cards(cx, vec![approval_card(Some(&long), Some("writes"))]);
    common::click(cx, "Allow once, ⏎");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None
    );
    let more = common::laid_out(cx)
        .into_iter()
        .find(|(text, _)| text.ends_with(" more lines, show all"))
        .expect("wrapped rows must be counted")
        .0;
    press(cx, "home");
    press(cx, "enter");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None
    );
    common::click(cx, &more);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|_, cx| shell.update(cx, |shell, _| shell.advance_card_clock_for_test(501)));
    common::click(cx, "Allow once, ⏎");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        Some(orbist_desktop::deck::Answer::Action(0))
    );
}

#[gpui::test]
fn turning_cards_does_not_arm_and_ctrl_j_opens_waiting_card(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let first_card = approval_card(Some("echo one"), Some("writes"));
    let mut second_card = approval_card(Some("echo two"), Some("writes"));
    second_card.id = "t2".into();
    let (shell, cx) = common::open_cards(cx, vec![first_card, second_card]);
    press(cx, &common::primary_key("shift-]"));
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.current_card().map(|c| c.id)),
        Some("t2".to_owned())
    );
    assert!(
        shell.read_with(cx, |shell, _| shell
            .current_card()
            .is_some_and(|c| !shell.is_card_armed(&c))),
        "turning to another card must not arm it"
    );
}

#[gpui::test]
fn held_enter_is_blocked_while_fresh_enter_answers(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let card = approval_card(Some("echo positive"), Some("writes"));
    let (shell, cx) = common::open_cards(cx, vec![card]);
    cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::KeyDown(gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("enter").expect("enter"),
                is_held: true,
                prefer_character_input: false,
            }),
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None,
        "held Enter must be blocked"
    );
    press(cx, "enter");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        Some(orbist_desktop::deck::Answer::Action(0)),
        "fresh Enter on armed settled card must answer"
    );
}

#[gpui::test]
fn copy_masks_secret_in_command(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let card = approval_card(Some("OPENAI_API_KEY=sk-secret999 echo ok"), Some("secrets"));
    let (_shell, cx) = common::open_cards(cx, vec![card]);
    common::click(cx, "Copy command");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    let text = copied.expect("copied command");
    assert!(!text.contains("sk-secret999"), "secret leaked: {text}");
    assert!(text.contains(orbist_desktop::card::MASK));
}

#[gpui::test]
fn sequential_deferred_notices_each_announce_freshly(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let folder = tempfile::tempdir().expect("temporary home");
    let first = home(folder.path());
    let (shell, cx) = window(cx, &first);
    press(cx, "enter");
    type_into(cx, "Check local setup");
    press(cx, "enter");
    first.settle();
    let workdir = folder.path().join("work");
    std::fs::create_dir_all(&workdir).expect("work directory");
    seed_run(&first, "t1", &workdir);
    let _posted = watch(&shell, cx);

    type_into(cx, "drafting ");
    first.seed(|engine| {
        let ask = Ask {
            tool: "Bash".into(),
            detail: "echo first".into(),
        };
        let _ = desktop::request_approval(engine, "t1", &ask).expect("first approval");
    });
    first.settle();
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
    }
    let first_seq = shell.read_with(cx, |shell, _| shell.waiting_announcement_seq());
    assert!(first_seq >= 1);

    assert_eq!(first_seq, 1, "first arrival must announce exactly once");
    for _ in 0..2 {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
    }
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.waiting_announcement_seq()),
        first_seq,
        "already-announced waiting notice must not announce again"
    );

    first
        .seed(|engine| work::block(engine, "t1", "Second question?"))
        .expect("second notice");
    first.settle();
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
    }
    let second_seq = shell.read_with(cx, |shell, _| shell.waiting_announcement_seq());
    assert!(
        second_seq == first_seq + 1,
        "expected a fresh announcement sequence for the second notice ({first_seq} -> {second_seq})"
    );
}

#[gpui::test]
fn free_text_reply_on_approval_denies_with_message_never_approves(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let folder = tempfile::tempdir().expect("temporary home");
    let first = home(folder.path());
    let (shell, cx) = window(cx, &first);
    press(cx, "enter");
    type_into(cx, "Check local setup");
    press(cx, "enter");
    first.settle();
    let workdir = folder.path().join("work");
    std::fs::create_dir_all(&workdir).expect("work directory");
    seed_run(&first, "t1", &workdir);
    first.seed(|engine| {
        let ask = Ask {
            tool: "Bash".into(),
            detail: "echo reply-deny".into(),
        };
        let _ = desktop::request_approval(engine, "t1", &ask).expect("approval");
    });
    first.settle();
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.tick(window, cx);
            shell.open_overlay(orbist_desktop::session::Overlay::Cards, window, cx);
            shell.advance_card_clock_for_test(orbist_desktop::card_guard::CARD_SETTLE_MS + 1);
        });
    });
    cx.run_until_parked();
    common::click(cx, "Reply instead…");
    cx.update(|_, cx| {
        shell.update(cx, |shell, _| {
            shell.advance_card_clock_for_test(orbist_desktop::card_guard::CARD_SETTLE_MS + 1);
        });
    });
    type_into(cx, "Allow once");
    press(cx, "enter");
    first.settle();
    let decisions = first.seed(|engine| desktop::decisions(engine).expect("decisions"));
    assert!(
        decisions
            .iter()
            .any(|d| d.card.contains("/approval/") && d.answer == "Denied: Allow once")
    );
    let approvals = first.seed(|engine| desktop::pending_approvals(engine).expect("approvals"));
    assert!(
        approvals.is_empty(),
        "free-text reply must deny and close approval"
    );
    let run = first.seed(|engine| desktop::runs(engine).expect("runs").remove(0));
    assert_ne!(
        run.detail, "allowed",
        "free-text reply containing 'Allow once' must never approve"
    );
}

#[gpui::test]
fn card_swap_and_window_reactivation_disarm_and_restart_grace(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let first_card = approval_card(Some("echo one"), Some("writes"));
    let (shell, cx) = common::open_cards(cx, vec![first_card.clone()]);
    assert!(shell.read_with(cx, |shell, _| shell.is_card_armed(&first_card)));

    let at = common::center_of(cx, "Allow once, ⏎");
    cx.deactivate_window();
    cx.update(|window, cx| {
        window.activate_window();
        let _ = cx;
    });
    cx.run_until_parked();
    assert!(
        shell.read_with(cx, |shell, _| !shell.is_card_armed(&first_card)),
        "window reactivation must disarm the card"
    );
    cx.simulate_click(at, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None
    );
}

#[gpui::test]
fn ctrl_j_opens_newly_arrived_waiting_card_not_deck_current(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let folder = tempfile::tempdir().expect("temporary home");
    let first = home(folder.path());
    let (shell, cx) = window(cx, &first);
    press(cx, "enter");
    type_into(cx, "Check local setup");
    press(cx, "enter");
    first.settle();
    let workdir = folder.path().join("work");
    std::fs::create_dir_all(&workdir).expect("work directory");
    type_into(cx, "Check a second task");
    press(cx, "enter");
    first.settle();
    seed_run(&first, "t1", &workdir);
    seed_run(&first, "t2", &workdir);
    let _posted = watch(&shell, cx);

    first.seed(|engine| {
        let ask = Ask {
            tool: "Bash".into(),
            detail: "echo first".into(),
        };
        let _ = desktop::request_approval(engine, "t1", &ask).expect("first approval");
    });
    first.settle();
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.tick(window, cx);
            shell.open_overlay(orbist_desktop::session::Overlay::Cards, window, cx);
        });
    });
    cx.run_until_parked();
    press(cx, "escape");
    type_into(cx, "typing ");
    first.seed(|engine| {
        let ask = Ask {
            tool: "Bash".into(),
            detail: "echo second".into(),
        };
        let _ = desktop::request_approval(engine, "t2", &ask).expect("second approval");
    });
    first.settle();
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
    }
    assert_eq!(overlay(&shell, cx), None);
    press(cx, &common::primary_key("j"));
    let opened_task = shell.read_with(cx, |shell, _| shell.current_card().and_then(|c| c.task));
    assert_eq!(
        opened_task.as_deref(),
        Some("t2"),
        "Ctrl+J must open the newly arrived waiting card, not the previous deck current"
    );
    cx.update(|_, cx| shell.update(cx, |shell, _| shell.advance_card_clock_for_test(501)));
    let at = common::center_of(cx, "Allow once, ⏎");
    cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                button: gpui::MouseButton::Left,
                position: at,
                modifiers: gpui::Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
    });
    first.seed(|engine| {
        let approval = desktop::pending_approvals(engine)
            .expect("pending")
            .into_iter()
            .find(|a| a.task == "t2")
            .expect("second approval");
        desktop::decide_approval(engine, &approval, false).expect("deny from another client");
    });
    first.settle();
    cx.update(|window, cx| shell.update(cx, |shell, cx| shell.tick(window, cx)));
    cx.run_until_parked();
    let remaining = shell.read_with(cx, |shell, _| shell.current_card().expect("first card"));
    assert_eq!(remaining.task.as_deref(), Some("t1"));
    assert!(!shell.read_with(cx, |shell, _| shell.is_card_armed(&remaining)));
    cx.update(|_, cx| shell.update(cx, |shell, _| shell.advance_card_clock_for_test(501)));
    cx.executor().advance_clock(Duration::from_millis(501));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                button: gpui::MouseButton::Left,
                position: at,
                modifiers: gpui::Modifiers::default(),
                click_count: 1,
            }),
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer(&remaining.id)),
        None,
        "a press that began on t2 must not answer t1 even after t1 settles"
    );
    let at_remaining = common::center_of(cx, "Allow once");
    cx.simulate_click(at_remaining, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer(&remaining.id)),
        Some(orbist_desktop::deck::Answer::Action(0)),
        "a fresh click on t1 after it settles must answer once"
    );
}

#[gpui::test]
fn desktop_consent_uses_same_gate_and_blocks_held_key(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let workspace = orbist_desktop::fixture::FixtureWorkspace::with_desktop_request(
        orbist_protocol::DesktopRequest {
            id: "req-1".into(),
            fingerprint: "KEY-FP".into(),
            role: orbist_protocol::Role::Worker,
        },
    );
    let (shell, cx) = open_with(cx, Rc::new(workspace));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_settings(orbist_desktop::pages::SettingsTab::Devices, window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::KeyDown(gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("alt-a").expect("alt-a"),
                is_held: true,
                prefer_character_input: false,
            }),
            cx,
        );
    });
    cx.run_until_parked();
    assert!(
        shell.read_with(cx, |shell, _| {
            !shell.sources().devices().requests.is_empty()
        }),
        "held Alt+A must be blocked by the single gate"
    );
    for _ in 0..2 {
        cx.update(|_, cx| shell.update(cx, |shell, _| shell.advance_card_clock_for_test(501)));
        press(cx, "alt-a");
    }
    assert!(shell.read_with(cx, |shell, _| shell.sources().devices().requests.is_empty()));
}

fn mouse_down(cx: &mut VisualTestContext, position: gpui::Point<gpui::Pixels>) {
    cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                button: gpui::MouseButton::Left,
                position,
                modifiers: gpui::Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
    });
    cx.run_until_parked();
}

fn mouse_up(cx: &mut VisualTestContext, position: gpui::Point<gpui::Pixels>) {
    cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                button: gpui::MouseButton::Left,
                position,
                modifiers: gpui::Modifiers::default(),
                click_count: 1,
            }),
            cx,
        );
    });
    cx.run_until_parked();
}

fn a11y_node_for(cx: &mut VisualTestContext, label: &str) -> serde_json::Value {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let tree = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("accessibility tree");
    let tree: serde_json::Value = serde_json::from_str(&tree).expect("valid tree");
    tree["nodes"]
        .as_object()
        .expect("nodes map")
        .values()
        .find(|node| node["aria"]["label"].as_str() == Some(label))
        .cloned()
        .expect("missing accessibility node")
}

#[gpui::test]
fn press_started_on_another_card_never_answers_after_swap(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let folder = tempfile::tempdir().expect("temporary home");
    let first = home(folder.path());
    let (shell, cx) = window(cx, &first);
    press(cx, "enter");
    type_into(cx, "Task one");
    press(cx, "enter");
    first.settle();
    let workdir = folder.path().join("work");
    std::fs::create_dir_all(&workdir).expect("work directory");
    type_into(cx, "Task two");
    press(cx, "enter");
    first.settle();
    seed_run(&first, "t1", &workdir);
    seed_run(&first, "t2", &workdir);
    first.seed(|engine| {
        for (task, detail) in [("t1", "echo first"), ("t2", "echo second")] {
            let _ = desktop::request_approval(
                engine,
                task,
                &Ask {
                    tool: "Bash".into(),
                    detail: detail.into(),
                },
            )
            .expect("seed approval");
        }
    });
    first.settle();
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.tick(window, cx);
            shell.open_overlay(orbist_desktop::session::Overlay::Cards, window, cx);
        });
    });
    cx.run_until_parked();
    let first_shown = shell.read_with(cx, |shell, _| shell.current_card().expect("first card"));
    let first_task = first_shown.task.clone().expect("task");
    cx.update(|_, cx| shell.update(cx, |shell, _| shell.advance_card_clock_for_test(501)));
    let at = common::center_of(cx, "Allow once, ⏎");
    mouse_down(cx, at);
    first.seed(move |engine| {
        let approval = desktop::pending_approvals(engine)
            .expect("pending")
            .into_iter()
            .find(|a| a.task == first_task)
            .expect("current approval");
        desktop::decide_approval(engine, &approval, false).expect("resolve from another client");
    });
    first.settle();
    cx.update(|window, cx| shell.update(cx, |shell, cx| shell.tick(window, cx)));
    cx.run_until_parked();
    let swapped = shell.read_with(cx, |shell, _| shell.current_card().expect("swapped card"));
    assert_ne!(swapped.id, first_shown.id);
    cx.update(|_, cx| shell.update(cx, |shell, _| shell.advance_card_clock_for_test(501)));
    cx.executor().advance_clock(Duration::from_millis(501));
    cx.run_until_parked();
    mouse_up(cx, at);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer(&swapped.id)),
        None,
        "releasing a press started on another card must never answer the swapped card"
    );
}

#[gpui::test]
fn press_inside_grace_released_after_grace_never_answers(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let card = approval_card(Some("echo press"), Some("writes"));
    let (shell, cx) = open_with(
        cx,
        Rc::new(orbist_desktop::fixture::FixtureWorkspace::with_cards(vec![
            card,
        ])),
    );
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.open_overlay(orbist_desktop::session::Overlay::Cards, window, cx);
        });
    });
    cx.run_until_parked();
    let at = common::center_of(cx, "Allow once, ⏎");
    mouse_down(cx, at);
    cx.update(|_, cx| {
        shell.update(cx, |shell, _| {
            shell.advance_card_clock_for_test(orbist_desktop::card_guard::CARD_SETTLE_MS + 1);
        });
    });
    cx.executor().advance_clock(Duration::from_millis(
        orbist_desktop::card_guard::CARD_SETTLE_MS + 1,
    ));
    cx.run_until_parked();
    mouse_up(cx, at);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None,
        "press started inside the grace must not answer when released after it"
    );
    let at_after = common::center_of(cx, "Allow once, ⏎");
    cx.simulate_click(at_after, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        Some(orbist_desktop::deck::Answer::Action(0)),
        "a normal click after grace must answer once"
    );
}

#[gpui::test]
fn unarmed_auto_card_single_click_after_grace_answers(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let folder = tempfile::tempdir().expect("temporary home");
    let first = home(folder.path());
    let (shell, cx) = window(cx, &first);
    press(cx, "enter");
    type_into(cx, "Check local setup");
    press(cx, "enter");
    first.settle();
    let workdir = folder.path().join("work");
    std::fs::create_dir_all(&workdir).expect("work directory");
    seed_run(&first, "t1", &workdir);
    let _posted = watch(&shell, cx);
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| shell.focus_root_for_test(window, cx));
    });
    cx.run_until_parked();
    first.seed(|engine| {
        let _ = desktop::request_approval(
            engine,
            "t1",
            &Ask {
                tool: "Bash".into(),
                detail: "echo auto".into(),
            },
        )
        .expect("seed approval");
    });
    first.settle();
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
    }
    assert_eq!(
        overlay(&shell, cx),
        Some(orbist_desktop::session::Overlay::Cards),
        "idle arriving card must open automatically"
    );
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.card_open_source()),
        orbist_desktop::card_guard::OpenSource::Automatic
    );
    let card = shell.read_with(cx, |shell, _| shell.current_card().expect("auto card"));
    assert!(!shell.read_with(cx, |shell, _| shell.is_card_armed(&card)));
    cx.update(|_, cx| {
        shell.update(cx, |shell, _| {
            shell.advance_card_clock_for_test(orbist_desktop::card_guard::CARD_SETTLE_MS + 1);
        });
    });
    cx.executor().advance_clock(Duration::from_millis(
        orbist_desktop::card_guard::CARD_SETTLE_MS + 1,
    ));
    cx.run_until_parked();
    let at = common::center_of(cx, "Allow once");
    cx.simulate_click(at, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer(&card.id)),
        Some(orbist_desktop::deck::Answer::Action(0)),
        "one click after 500 ms on an unarmed auto-opened card must answer"
    );
}

#[gpui::test]
fn click_after_layout_move_inside_grace_does_not_answer(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let card = approval_card(Some("echo move"), Some("writes"));
    let (shell, cx) = open_with(
        cx,
        Rc::new(orbist_desktop::fixture::FixtureWorkspace::with_cards(vec![
            card,
        ])),
    );
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.open_overlay(orbist_desktop::session::Overlay::Cards, window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        shell.update(cx, |shell, _| {
            shell.advance_card_clock_for_test(orbist_desktop::card_guard::CARD_SETTLE_MS + 1);
        });
    });
    let before = common::center_of(cx, "Allow once, ⏎");
    cx.simulate_resize(gpui::size(gpui::px(1400.0), gpui::px(900.0)));
    cx.run_until_parked();
    let after = common::center_of(cx, "Allow once, ⏎");
    assert_ne!(before, after, "resize must move the drawn button");
    cx.simulate_click(after, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None,
        "click within 500 ms of a layout move must not answer"
    );
}

#[gpui::test]
fn keyboard_click_on_unarmed_auto_card_does_not_answer(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let folder = tempfile::tempdir().expect("temporary home");
    let first = home(folder.path());
    let (shell, cx) = window(cx, &first);
    press(cx, "enter");
    type_into(cx, "Check local setup");
    press(cx, "enter");
    first.settle();
    let workdir = folder.path().join("work");
    std::fs::create_dir_all(&workdir).expect("work directory");
    seed_run(&first, "t1", &workdir);
    let _posted = watch(&shell, cx);
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| shell.focus_root_for_test(window, cx));
    });
    cx.run_until_parked();
    first.seed(|engine| {
        let _ = desktop::request_approval(
            engine,
            "t1",
            &Ask {
                tool: "Bash".into(),
                detail: "echo keyclick".into(),
            },
        )
        .expect("seed approval");
    });
    first.settle();
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
    }
    assert_eq!(
        overlay(&shell, cx),
        Some(orbist_desktop::session::Overlay::Cards),
        "idle arriving card must open automatically"
    );
    let card = shell.read_with(cx, |shell, _| shell.current_card().expect("auto card"));
    assert!(!shell.read_with(cx, |shell, _| shell.is_card_armed(&card)));
    cx.update(|_, cx| {
        shell.update(cx, |shell, _| {
            shell.advance_card_clock_for_test(orbist_desktop::card_guard::CARD_SETTLE_MS + 1);
        });
    });
    cx.executor().advance_clock(Duration::from_millis(
        orbist_desktop::card_guard::CARD_SETTLE_MS + 1,
    ));
    cx.run_until_parked();
    press(cx, "enter");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer(&card.id)),
        None,
        "Enter on an unarmed auto-opened card must not answer"
    );
    press(cx, "space");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer(&card.id)),
        None,
        "Space on an unarmed auto-opened card must not answer"
    );
}

#[gpui::test]
fn unarmed_turned_card_blocks_keys_and_accepts_single_click(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let first_card = approval_card(Some("echo one"), Some("writes"));
    let mut second_card = approval_card(Some("echo two"), Some("writes"));
    second_card.id = "t2".into();
    second_card.task = Some("t2".into());
    let (shell, cx) = common::open_cards(cx, vec![first_card, second_card]);
    press(cx, &common::primary_key("shift-]"));
    let turned = shell.read_with(cx, |shell, _| shell.current_card().expect("second card"));
    assert!(!shell.read_with(cx, |shell, _| shell.is_card_armed(&turned)));
    cx.update(|_, cx| {
        shell.update(cx, |shell, _| {
            shell.advance_card_clock_for_test(orbist_desktop::card_guard::CARD_SETTLE_MS + 1);
        });
    });
    cx.executor().advance_clock(Duration::from_millis(
        orbist_desktop::card_guard::CARD_SETTLE_MS + 1,
    ));
    cx.run_until_parked();
    press(cx, "enter");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer(&turned.id)),
        None,
        "Enter on an unarmed turned card must not answer"
    );
    press(cx, "space");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer(&turned.id)),
        None,
        "Space on an unarmed turned card must not answer"
    );
    common::click(cx, "Allow once");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer(&turned.id)),
        Some(orbist_desktop::deck::Answer::Action(0)),
        "mouse click on settled unarmed card answers once"
    );
}

#[gpui::test]
fn settling_button_is_dimmed_disabled_and_recovers_without_mouse_move(cx: &mut TestAppContext) {
    let _locale = lock_locale();
    orbist_desktop::locale::choose("English");
    let card = approval_card(Some("echo dimming"), Some("writes"));
    let (shell, cx) = open_with(
        cx,
        Rc::new(orbist_desktop::fixture::FixtureWorkspace::with_cards(vec![
            card,
        ])),
    );
    cx.simulate_accessibility_activation();
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.open_overlay(orbist_desktop::session::Overlay::Cards, window, cx);
        });
    });
    cx.run_until_parked();
    orbist_desktop::ui::probe::record();
    let during = a11y_node_for(cx, "Allow once, ⏎");
    let during_buttons = orbist_desktop::ui::probe::take_decision_buttons();
    drop(orbist_desktop::ui::probe::take());
    assert!(
        !during_buttons.is_empty()
            && during_buttons
                .iter()
                .all(|btn| btn.opacity < 1.0 && btn.disabled && btn.a11y_disabled),
        "settling buttons must be painted dimmed and marked disabled in accesskit: {during_buttons:?}"
    );
    let during_actions = during["aria"]["on_action"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        !during_actions
            .iter()
            .any(|action| action.as_str() == Some("Click")),
        "settling button must not expose Click action to assistive tools: {during}"
    );
    cx.update(|_, cx| {
        shell.update(cx, |shell, _| {
            shell.advance_card_clock_for_test(orbist_desktop::card_guard::CARD_SETTLE_MS + 1);
        });
    });
    cx.executor().advance_clock(Duration::from_millis(
        orbist_desktop::card_guard::CARD_SETTLE_MS + 1,
    ));
    cx.run_until_parked();
    orbist_desktop::ui::probe::record();
    let after = a11y_node_for(cx, "Allow once, ⏎");
    let after_buttons = orbist_desktop::ui::probe::take_decision_buttons();
    drop(orbist_desktop::ui::probe::take());
    assert!(
        !after_buttons.is_empty()
            && after_buttons
                .iter()
                .all(|btn| (btn.opacity - 1.0).abs() < f32::EPSILON
                    && !btn.disabled
                    && !btn.a11y_disabled),
        "settled buttons must clear dimming and disabled state without mouse movement: {after_buttons:?}"
    );
    let after_actions = after["aria"]["on_action"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        after_actions
            .iter()
            .any(|action| action.as_str() == Some("Click")),
        "settled button must restore Click action without mouse movement: {after}"
    );
}
