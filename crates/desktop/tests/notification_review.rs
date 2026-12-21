//! #307 and #309: the review list names the local computer in the user's
//! language and lists "Unresolved" once, as the filter. It owns its test
//! binary because it switches the process-wide locale.
mod common;

use common::{assert_seen, count_labelled, open};
use gpui::TestAppContext;
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::locale::shown;
use orbist_desktop::model::ServiceNotice;

#[gpui::test]
fn review_names_the_local_computer_in_german_and_lists_unresolved_once(cx: &mut TestAppContext) {
    let service = ServiceNotice {
        text: "Dienst gestoppt".into(),
        retry: true,
        reconnect: false,
        pauses: Vec::new(),
    };
    let (_, cx) = open(cx, FixtureWorkspace::sample().with_service(service));
    orbist_desktop::locale::choose("Deutsch");
    cx.simulate_accessibility_activation();
    let title = format!(
        "{} · {} · {}",
        shown("Error"),
        shown("Service"),
        shown("This computer")
    );
    assert_ne!(shown("This computer"), "This computer");
    assert_seen(cx, &[&title]);
    assert!(!common::seen(cx, "Error · Service · this computer"));
    common::press(cx, "alt-t");
    common::press(cx, "alt-t");
    assert_eq!(
        count_labelled(cx, &title),
        1,
        "one review row names the computer"
    );
    assert_eq!(
        count_labelled(cx, &shown("Unresolved")),
        1,
        "the only Unresolved control is the filter"
    );
    orbist_desktop::locale::choose("English");
}
