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

fn setup_and_deliver<F>(
    cx: &mut TestAppContext,
    deliver: F,
) -> (
    tempfile::TempDir,
    Served,
    Entity<Shell>,
    Rc<RefCell<Vec<String>>>,
    bool,
    Option<orbist_desktop::session::Overlay>,
    String,
)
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
    let remaining_text = shell.read_with(cx, |shell, cx| shell.composer_text(cx));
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
    use orbist_desktop::card::{Card, Chip, Hotkey, primary, secondary};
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
    .action(primary("Allow once"))
    .action(secondary("Always for this project", Hotkey::Primary("2")))
    .action(secondary("Deny", Hotkey::Primary("shift-d")))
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

    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            let _ = shell.composer_is_focused(window, cx);
            window.blur(cx);
        });
    });
    cx.update(|window, cx| {
        shell.update(cx, |shell, _| {
            let _ = shell.window_is_focused(window);
        });
        window.activate_window();
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.open_overlay_from(
                orbist_desktop::session::Overlay::Cards,
                orbist_desktop::card_guard::OpenSource::Automatic,
                window,
                cx,
            );
        });
    });
    cx.run_until_parked();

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
    common::assert_seen(cx, &["Press Ctrl+J or Tab to interact"]);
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
            let now = shell.card_now_ms();
            shell.set_card_clock_for_test(now + orbist_desktop::card_guard::CARD_SETTLE_MS + 1);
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
    let always = format!("Always for this project, {}", common::keycap("2"));
    common::assert_seen(
        cx,
        &[
            "Push to main?",
            command,
            "Deletes or overwrites files · Uses the network · Studio · ~/work/orbist",
            &deny,
            &always,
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
    let always_x = common::bounds_of(&items, &always).origin.x;
    let allow_x = common::bounds_of(&items, "Allow once, ⏎").origin.x;
    assert!(deny_x < always_x && always_x < allow_x);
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
    let (shell, cx) = common::open_cards(cx, vec![card]);
    press(cx, "end");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.approval_command_index()),
        199
    );
    common::assert_seen(cx, &["194 more lines", "Allow once, ⏎"]);
    let items = common::laid_out(cx);
    let allow = common::bounds_of(&items, "Allow once, ⏎");
    assert!(
        f32::from(allow.bottom()) <= 900.0,
        "Allow once button must remain visible inside the window"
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
    let _locale = lock_locale();
    struct ResetLocale;
    impl Drop for ResetLocale {
        fn drop(&mut self) {
            orbist_desktop::locale::choose("English");
        }
    }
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
            shell.set_card_clock_for_test(1_000);
            shell.open_overlay(orbist_desktop::session::Overlay::Cards, window, cx);
        });
    });
    cx.run_until_parked();
    press(cx, "enter");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None
    );

    cx.update(|_, cx| {
        shell.update(cx, |shell, _| shell.set_card_clock_for_test(1_499));
    });
    common::click(cx, "Allow once, ⏎");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None
    );

    cx.update(|_, cx| {
        shell.update(cx, |shell, _| shell.set_card_clock_for_test(1_500));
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
            "Always allow is disabled while risk is unknown.",
        ],
    );
    let always = format!("Always for this project, {}", common::keycap("2"));
    common::click(cx, &always);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().answer("t1")),
        None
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
        second_seq > first_seq,
        "expected a fresh announcement sequence for the second notice ({first_seq} -> {second_seq})"
    );
}

#[test]
fn no_route_calls_act_or_choose_bypassing_single_gate() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut stack = vec![root];
    let mut offenders = Vec::new();
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read src dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|s| s.to_str()) != Some("rs") {
                continue;
            }
            let rel = path
                .strip_prefix(env!("CARGO_MANIFEST_DIR"))
                .expect("relative")
                .display()
                .to_string();
            let text = std::fs::read_to_string(&path).expect("read source");
            if rel.ends_with("src/ui/mod.rs") {
                let choose_calls = text.matches("deck.choose(").count();
                let act_calls = text.matches("deck.act(").count();
                let reply_calls = text.matches("deck.reply(").count();
                let gate_calls = text.matches("decide_card_action(").count();
                let apply_calls = text.matches("apply_card_action(").count();
                if choose_calls != 1 {
                    offenders.push(format!(
                        "{rel}: expected 1 deck.choose( call, got {choose_calls}"
                    ));
                }
                if act_calls != 1 {
                    offenders.push(format!("{rel}: expected 1 deck.act( call, got {act_calls}"));
                }
                if reply_calls != 2 {
                    offenders.push(format!(
                        "{rel}: expected 2 deck.reply( calls (reply and action), got {reply_calls}"
                    ));
                }
                if gate_calls != 1 {
                    offenders.push(format!(
                        "{rel}: expected 1 decide_card_action( call in evaluate_card_gate, got {gate_calls}"
                    ));
                }
                if apply_calls != 2 {
                    offenders.push(format!("{rel}: expected 2 apply_card_action( occurrences (1 def, 1 call), got {apply_calls}"));
                }
            }
            for (line_no, line) in text.lines().enumerate() {
                let forbidden_ui = line.contains("shell.act(")
                    || line.contains("self.act(")
                    || line.contains("shell.choose(")
                    || line.contains("self.choose(")
                    || line.contains("open_selected_detail(");
                let forbidden_direct = (line.contains("apply_card_action(")
                    || line.contains("deck.act(")
                    || line.contains("deck.choose(")
                    || line.contains("deck.reply(")
                    || line.contains("decide_card_action("))
                    && !rel.ends_with("src/ui/mod.rs")
                    && !rel.ends_with("src/deck.rs")
                    && !rel.ends_with("src/card_guard.rs");
                if forbidden_ui || forbidden_direct {
                    offenders.push(format!("{rel}:{}: {}", line_no + 1, line.trim()));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "found routes bypassing the single card action gate:\n{}",
        offenders.join("\n")
    );
}
