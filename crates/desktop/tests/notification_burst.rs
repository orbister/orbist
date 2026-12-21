//! #306: a burst of ten notices in German, in a small window, stays ordered,
//! closable one by one and fully reachable through the history. It owns its
//! test binary because it switches the process-wide locale.
mod common;

use common::{assert_seen, composer_focused, open, press, seen, type_into};
use gpui::TestAppContext;
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::flows::Event;
use orbist_desktop::locale::shown;

fn german_notice(number: usize) -> String {
    format!(
        "Benachrichtigung {number}: Die Synchronisierung der Arbeitsumgebung wurde \
         unterbrochen und wird automatisch wiederholt, sobald die Verbindung wieder besteht."
    )
}

fn close_label(text: &str) -> String {
    orbist_desktop::locale::fill(
        &shown("Close notification: {message}"),
        &[("message", &text)],
    )
}

fn top_of(cx: &mut gpui::VisualTestContext, label: &str) -> f32 {
    common::center_of(cx, label).y.into()
}

#[gpui::test]
fn surface_urgent_events_and_review_a_resized_burst(cx: &mut TestAppContext) {
    use std::collections::HashSet;
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    orbist_desktop::locale::choose("Deutsch");
    cx.simulate_accessibility_activation();
    cx.simulate_resize(gpui::size(gpui::px(640.), gpui::px(480.)));
    type_into(cx, "private draft");
    let notify = |cx: &mut gpui::VisualTestContext, number: usize| {
        cx.update(|_, cx| {
            shell.update(cx, |shell, cx| {
                shell.set_notice(Some(german_notice(number)), cx)
            });
        });
        let _ = seen(cx, "");
    };
    (0..4).for_each(|n| notify(cx, n));
    let incident = "Die Zahlung schlägt für alle Kunden fehl, bitte die Karte öffnen";
    cx.update(|_, cx| {
        shell.update(cx, |shell, cx| {
            shell.receive(Event::Incident(incident.to_owned()), cx);
        });
    });
    let _ = seen(cx, "");
    (4..9).for_each(|n| notify(cx, n));
    let more =
        |count: usize| orbist_desktop::locale::fill(&shown("{count} more"), &[("count", &count)]);
    // Nine messages, one urgent failure and the inbox summary: the newest shows, ten wait.
    assert_seen(cx, &[&close_label(&german_notice(8)), &more(10)]);
    assert!(!seen(cx, &close_label(&german_notice(7))));
    assert!(composer_focused(&shell, cx));

    press(cx, "alt-t");
    assert_seen(cx, &[&shown("View all"), &close_label(&german_notice(6))]);
    let order: Vec<f32> = (6..9)
        .map(|n| top_of(cx, &close_label(&german_notice(n))))
        .collect();
    assert!(
        order.windows(2).all(|pair| pair[0] < pair[1]),
        "oldest first: {order:?}"
    );
    // Closing one notice promotes the next older one and touches nothing else.
    common::click(cx, &close_label(&german_notice(8)));
    assert_seen(
        cx,
        &[
            &close_label(&german_notice(5)),
            &close_label(&german_notice(7)),
        ],
    );
    assert!(!seen(cx, &close_label(&german_notice(8))));

    common::click(cx, &shown("View all"));
    let notification = format!("{} · {}", shown("Information"), shown("Notification"));
    let failure = format!("{} · {}", shown("Error"), shown("Inbox"));
    assert_eq!(
        common::count_labelled(cx, &notification),
        9,
        "nine messages, closed or not"
    );
    assert_eq!(
        common::count_labelled(cx, &failure),
        1,
        "the urgent failure"
    );
    let rows = common::count_labelled(cx, &shown("Mark read"));
    assert!(rows >= 10, "all ten notices are listed, got {rows}");
    let mut reached = HashSet::new();
    for _ in 0..rows * 6 {
        press(cx, "tab");
        if let Some((id, label)) = common::focused_node(cx)
            && label == shown("Mark read")
        {
            reached.insert(id);
        }
    }
    assert_eq!(
        reached.len(),
        rows,
        "every history row is reachable by keyboard"
    );
    common::click(cx, &shown("Mark all read"));
    assert_seen(cx, &[&shown("Mark unread")]);
    assert_eq!(common::count_labelled(cx, &shown("Mark read")), 0);
    press(cx, "escape");
    assert!(composer_focused(&shell, cx));
    assert_eq!(
        shell.read_with(cx, orbist_desktop::ui::Shell::composer_text),
        "private draft"
    );
    orbist_desktop::locale::choose("English");
}
