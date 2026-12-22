mod common;

use std::time::Duration;

use common::{assert_seen, center_of, composer_focused, open, press, seen, type_into};
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::model::ServiceNotice;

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
    cx.simulate_mouse_move(more, None, Modifiers::default());
    cx.simulate_click(more, Modifiers::default());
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
    let over = center_of(cx, CLOSE);
    cx.simulate_mouse_move(over, None, Modifiers::default());
    cx.simulate_mouse_move(point(px(4.), px(300.)), None, Modifiers::default());
    press(cx, "escape");
    assert!(
        seen(cx, CLOSE),
        "escape left the toast alone and reached the composer"
    );
    assert!(composer_focused(&shell, cx));
}
