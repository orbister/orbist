mod common;

use std::rc::Rc;

use common::{click, open_with, press, seen};
use gpui::{TestAppContext, VisualTestContext};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::model::{ServiceNotice, Unsent};

const SERVICE_CLOSE: &str = "Close notification: Service stopped";
const UNSENT_CLOSE: &str = "Close notification: Not sent: ship the release";
const QUESTION: &str = "Discard this unsent message? Your draft will be lost.";
const CONFIRM: &str = "Retrying restarts the service and pauses this work until it is back: Deploy";

fn service() -> ServiceNotice {
    ServiceNotice {
        text: "Service stopped".into(),
        retry: true,
        reconnect: false,
        pauses: vec!["Deploy".into()],
    }
}

fn unsent() -> Unsent {
    Unsent {
        key: "k1".into(),
        words: "ship the release".into(),
    }
}

fn log(workspace: &FixtureWorkspace) -> Vec<String> {
    workspace.log.borrow().clone()
}

fn reopen_from_the_bell(cx: &mut VisualTestContext, closer: &str) {
    click(cx, closer);
    assert!(!seen(cx, closer), "the toast is closed");
    press(cx, "alt-t");
}

#[gpui::test]
fn a_closed_service_failure_is_retried_from_the_bell_with_its_confirmation(
    cx: &mut TestAppContext,
) {
    let workspace = Rc::new(FixtureWorkspace::sample().with_service(service()));
    let (_, cx) = open_with(cx, workspace.clone());
    reopen_from_the_bell(cx, SERVICE_CLOSE);
    assert!(seen(cx, "Retry"), "an unresolved failure keeps its Retry");
    click(cx, "Retry");
    assert!(seen(cx, CONFIRM), "the confirmation names the paused work");
    assert!(log(&workspace).is_empty(), "nothing restarted yet");
    click(cx, "Pause and retry");
    assert_eq!(log(&workspace), ["retry"]);
    assert!(!seen(cx, SERVICE_CLOSE), "the resolved failure is gone");
    press(cx, "alt-t");
    assert!(!seen(cx, "Retry"), "a resolved failure has no controls");
}

#[gpui::test]
fn a_closed_unsent_message_is_resent_from_the_bell(cx: &mut TestAppContext) {
    let workspace = Rc::new(FixtureWorkspace::sample().with_unsent(unsent()));
    let (_, cx) = open_with(cx, workspace.clone());
    reopen_from_the_bell(cx, UNSENT_CLOSE);
    assert!(seen(cx, "Retry"));
    click(cx, "Retry");
    assert_eq!(log(&workspace), ["resend k1"]);
    assert!(!seen(cx, UNSENT_CLOSE));
}

#[gpui::test]
fn discarding_an_unsent_message_from_the_bell_asks_first(cx: &mut TestAppContext) {
    let workspace = Rc::new(FixtureWorkspace::sample().with_unsent(unsent()));
    let (_, cx) = open_with(cx, workspace.clone());
    reopen_from_the_bell(cx, UNSENT_CLOSE);
    click(cx, "Discard");
    assert!(seen(cx, QUESTION), "Discard asks before it removes");
    assert_eq!(log(&workspace).len(), 0);
    click(cx, "Cancel");
    assert!(!seen(cx, QUESTION));
    assert!(log(&workspace).is_empty(), "Cancel keeps the draft");
    press(cx, "alt-t");
    click(cx, "Discard");
    assert!(seen(cx, QUESTION));
    click(cx, "Discard");
    assert_eq!(log(&workspace), ["discard k1"]);
    assert!(!seen(cx, QUESTION));
    assert!(!seen(cx, UNSENT_CLOSE), "the discarded message is gone");
}
