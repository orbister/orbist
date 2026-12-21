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
use orbist_desktop::ui::Shell;
use orbist_domain::projects::{NavigationTarget, ProjectId};
use orbist_domain::tasks::TaskId;
use orbist_engine::execution::forge::live::{Release, Step};
use orbist_engine::execution::{Ask, Programs};
use orbist_engine::{desktop, work};
use orbist_store::{Change, Record, Scope};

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

fn setup_and_deliver<F>(cx: &mut TestAppContext, deliver: F) -> (tempfile::TempDir, Served, Entity<Shell>, Rc<RefCell<Vec<String>>>, bool, Option<orbist_desktop::session::Overlay>, String)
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
    (folder, first, shell, posted, focused, shown_overlay, remaining_text)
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
