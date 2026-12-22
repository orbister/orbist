mod common;

use common::{a11y_tree, center_of, open, press, seen};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::flows::Event;
use orbist_desktop::model::ServiceNotice;

const INCIDENT: &str = "Payment is failing for every customer";

fn labelled(cx: &mut VisualTestContext, part: &str) -> Vec<String> {
    let tree = a11y_tree(cx);
    tree["nodes"].as_object().map_or_else(Vec::new, |nodes| {
        nodes
            .values()
            .filter_map(|n| n["aria"]["label"].as_str())
            .filter(|l| l.contains(part))
            .map(str::to_owned)
            .collect()
    })
}

fn closer(cx: &mut VisualTestContext, part: &str) -> Option<String> {
    labelled(cx, part)
        .into_iter()
        .find(|l| l.starts_with("Close notification"))
}

#[gpui::test]
fn arrivals_wait_behind_the_count_while_the_pointer_rests_on_a_button(cx: &mut TestAppContext) {
    let service = ServiceNotice {
        text: "Service stopped".into(),
        retry: true,
        reconnect: false,
        pauses: Vec::new(),
    };
    let (shell, cx) = open(cx, FixtureWorkspace::sample().with_service(service));
    cx.simulate_accessibility_activation();
    let retry = center_of(cx, "Retry");
    cx.simulate_mouse_move(retry, None, Modifiers::default());
    let first_frame = cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.receive(Event::Incident(INCIDENT.to_owned()), cx);
            shell.set_notice(Some("Saved".into()), cx);
        });
        window.draw(cx).clear(cx);
        window.debug_a11y_tree_json().expect("accessibility tree")
    });
    cx.run_until_parked();
    assert_eq!(center_of(cx, "Retry"), retry, "the button never moves");
    assert!(!seen(cx, "Close notification: Saved"));
    assert!(
        closer(cx, INCIDENT).is_none(),
        "the urgent notice is not drawn yet"
    );
    assert!(
        first_frame.contains(INCIDENT) && first_frame.to_lowercase().contains("alert"),
        "the urgent notice is still announced at once: {first_frame}"
    );
    cx.simulate_mouse_move(point(px(4.), px(300.)), None, Modifiers::default());
    cx.run_until_parked();
    let _ = seen(cx, "");
    assert!(seen(cx, "Close notification: Saved"));
    assert!(seen(cx, "2 more"));
    press(cx, "alt-t");
    let urgent = closer(cx, INCIDENT).expect("urgent notice drawn after release");
    let order: Vec<f32> = [
        "Close notification: Service stopped",
        urgent.as_str(),
        "Close notification: Saved",
    ]
    .iter()
    .map(|l| f32::from(center_of(cx, l).y))
    .collect();
    assert!(order.windows(2).all(|p| p[0] < p[1]), "{order:?}");
}
