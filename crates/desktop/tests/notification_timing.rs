mod common;

use std::rc::Rc;
use std::time::Duration;

use common::{assert_seen, center_of, composer_focused, open, open_with, press, seen, type_into};
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::model::{Notice, ServiceNotice};

const CLOSE: &str = "Close notification: Saved";

fn wait(cx: &mut VisualTestContext, seconds: u64) {
    cx.executor().advance_clock(Duration::from_secs(seconds));
    cx.run_until_parked();
}

#[gpui::test]
fn hovering_a_toast_pauses_its_time_and_leaving_resumes_the_rest(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    cx.update(|_, cx| shell.update(cx, |shell, cx| shell.set_notice(Some("Saved".into()), cx)));
    assert_seen(cx, &[CLOSE]);
    wait(cx, 5);
    assert_seen(cx, &[CLOSE]);
    let over = center_of(cx, CLOSE);
    cx.simulate_mouse_move(over, None, Modifiers::default());
    wait(cx, 60);
    assert_seen(cx, &[CLOSE]);
    cx.simulate_mouse_move(point(px(4.), px(300.)), None, Modifiers::default());
    assert_seen(cx, &[CLOSE]);
    wait(cx, 2);
    assert_seen(cx, &[CLOSE]);
    wait(cx, 2);
    assert!(
        !seen(cx, CLOSE),
        "only the three remaining seconds were left"
    );
}

#[gpui::test]
fn alt_t_focus_pauses_a_toast_and_escape_returns_to_typing(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    type_into(cx, "draft");
    cx.update(|_, cx| shell.update(cx, |shell, cx| shell.set_notice(Some("Saved".into()), cx)));
    assert_seen(cx, &[CLOSE]);
    assert!(composer_focused(&shell, cx), "arrival never steals focus");
    wait(cx, 3);
    press(cx, "alt-t");
    wait(cx, 60);
    assert_seen(cx, &[CLOSE]);
    press(cx, "escape");
    assert!(composer_focused(&shell, cx));
    assert_eq!(
        shell.read_with(cx, orbist_desktop::ui::Shell::composer_text),
        "draft"
    );
    wait(cx, 4);
    assert_seen(cx, &[CLOSE]);
    wait(cx, 2);
    assert!(
        !seen(cx, CLOSE),
        "the five seconds left after focus ran out"
    );
}

#[gpui::test]
fn swiping_dismisses_only_far_drags_and_never_runs_the_action(cx: &mut TestAppContext) {
    let service = ServiceNotice {
        text: "Service stopped".into(),
        retry: true,
        reconnect: false,
        pauses: vec!["Deploy".into()],
    };
    let confirmation =
        "Retrying restarts the service and pauses this work until it is back: Deploy";
    let (_, cx) = open(cx, FixtureWorkspace::sample().with_service(service));
    assert_seen(
        cx,
        &["Service stopped", "Close notification: Service stopped"],
    );
    let body = center_of(cx, "Service stopped");
    let drag = |cx: &mut VisualTestContext, by: f32| {
        cx.simulate_mouse_down(body, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(
            point(body.x + px(by), body.y),
            MouseButton::Left,
            Modifiers::default(),
        );
    };
    drag(cx, 20.);
    assert_seen(cx, &["Service stopped"]);
    drag(cx, -120.);
    assert!(
        !seen(cx, "Service stopped"),
        "a far swipe closes only this toast"
    );
    assert!(!seen(cx, confirmation), "a swipe never starts the retry");
}

fn two_toasts() -> FixtureWorkspace {
    let service = ServiceNotice {
        text: "Service stopped".into(),
        retry: false,
        reconnect: false,
        pauses: Vec::new(),
    };
    FixtureWorkspace::sample().with_service(service)
}

#[gpui::test]
fn the_stack_closes_after_more_is_clicked_and_the_pointer_leaves(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, two_toasts());
    cx.update(|_, cx| shell.update(cx, |shell, cx| shell.set_notice(Some("Saved".into()), cx)));
    assert_seen(cx, &["1 more"]);
    let more = center_of(cx, "1 more");
    cx.simulate_click(more, Modifiers::default());
    cx.simulate_mouse_move(more, None, Modifiers::default());
    assert_seen(cx, &[CLOSE, "Service stopped"]);
    cx.run_until_parked();
    cx.simulate_mouse_move(point(px(4.), px(300.)), None, Modifiers::default());
    wait(cx, 60);
    assert!(!seen(cx, CLOSE), "nothing keeps the toasts alive");
    assert!(!seen(cx, "Service stopped"));
}

#[gpui::test]
fn the_stack_closes_after_alt_t_and_a_click_into_the_composer(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    cx.update(|_, cx| shell.update(cx, |shell, cx| shell.set_notice(Some("Saved".into()), cx)));
    press(cx, "alt-t");
    let composer = center_of(cx, "composer");
    cx.simulate_click(composer, Modifiers::default());
    cx.simulate_mouse_move(point(px(4.), px(300.)), None, Modifiers::default());
    wait(cx, 60);
    assert!(!seen(cx, CLOSE));
}

#[gpui::test]
fn the_first_escape_in_the_composer_is_not_swallowed(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    cx.update(|_, cx| shell.update(cx, |shell, cx| shell.set_notice(Some("Saved".into()), cx)));
    cx.update(|_, cx| {
        shell.update(cx, |s, cx| {
            s.toggle_panel(orbist_desktop::session::Panel::Activity, cx);
        });
    });
    assert_seen(cx, &[CLOSE]);
    press(cx, "alt-t");
    common::click(cx, "composer");
    assert!(composer_focused(&shell, cx));
    assert!(shell.read_with(cx, |s, _| s.session().panel().is_some()));
    press(cx, "escape");
    assert!(shell.read_with(cx, |s, _| s.session().panel().is_none()));
    assert!(
        seen(cx, CLOSE),
        "escape left the toast alone and reached the composer"
    );
    assert!(composer_focused(&shell, cx));
}

#[gpui::test]
fn a_far_swipe_released_over_a_card_link_never_opens_the_card(cx: &mut TestAppContext) {
    let text = "Review the checkout rewrite that finished on the studio computer just now";
    let notice = Notice {
        id: "t1".into(),
        text: text.into(),
    };
    let workspace = Rc::new(FixtureWorkspace::sample().with_notices(vec![notice]));
    let (_, cx) = open_with(cx, workspace.clone());
    assert_seen(cx, &[text]);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let label: &'static str = Box::leak(text.to_owned().into_boxed_str());
    let link = cx.debug_bounds(label).expect("link bounds");
    let close: &'static str = Box::leak(format!("Close notification: {text}").into_boxed_str());
    let closer = cx.debug_bounds(close).expect("close bounds");
    assert!(
        link.size.width > closer.size.width * 4.0,
        "the link is wide enough to swipe across"
    );
    let y = link.center().y;
    cx.simulate_mouse_down(
        point(link.left() + px(8.), y),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(
        point(link.right() - px(8.), y),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.run_until_parked();
    assert!(!seen(cx, text), "the swipe closed the toast");
    assert!(
        workspace.log.borrow().is_empty(),
        "the link was not opened: {:?}",
        workspace.log.borrow()
    );
}

#[gpui::test]
fn enter_held_down_on_the_stack_closes_one_toast(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    for text in ["One", "Two", "Three"] {
        cx.update(|_, cx| shell.update(cx, |s, cx| s.set_notice(Some(text.into()), cx)));
        let _ = seen(cx, "");
    }
    press(cx, "alt-t");
    press(cx, "enter");
    for _ in 0..4 {
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: gpui::Keystroke::parse("enter").expect("key"),
            is_held: true,
            prefer_character_input: false,
        });
    }
    cx.run_until_parked();
    assert!(
        !seen(cx, "Close notification: Three"),
        "the first press closes the newest"
    );
    assert_seen(cx, &["Close notification: Two", "Close notification: One"]);
}
