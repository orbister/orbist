mod common;

use common::{MINIMUM_WINDOW, bounds_of, laid_out, open, press, show_settings, tab_to};
use gpui::{Bounds, Pixels, TestAppContext, VisualTestContext, px, size};
use orbist_desktop::card::{Card, Chip, primary};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::flows::Scale;
use orbist_desktop::model::ServiceNotice;
use orbist_desktop::pages::SettingsTab;
use orbist_desktop::session::Overlay;

fn owned(label: &str) -> bool {
    label.starts_with("Close notification")
        || label.contains("Service stopped")
        || label == "Retry"
        || label.ends_with(" more")
        || label.starts_with("Error ·")
        || label.starts_with("Notifications (Alt+T)")
        || label == "View all"
}

fn covered_controls(cx: &mut VisualTestContext, what: &str) -> Vec<String> {
    for _ in 0..3 {
        let _ = laid_out(cx);
    }
    let items: Vec<(String, Bounds<Pixels>)> = laid_out(cx);
    let Some(panel) = cx.debug_bounds("notifications") else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|(label, b)| {
            label != "notifications"
                && !owned(label)
                && b.intersects(&panel)
                && b.union(&panel) != *b
        })
        .map(|(label, b)| format!("{what}: {label:?} {b:?} lies under the stack {panel:?}"))
        .collect()
}

#[gpui::test]
fn every_covering_surface_keeps_the_stack_off_its_controls(cx: &mut TestAppContext) {
    let card = Card::new("c1", Chip::Note, "Ship it", "fixture")
        .rows("Ship it", Vec::new())
        .action(primary("Got it"));
    let workspace = FixtureWorkspace::with_cards(vec![card]).with_service(ServiceNotice {
        text: "Service stopped while the release was running on the studio computer".into(),
        retry: true,
        reconnect: false,
        pauses: Vec::new(),
    });
    let (shell, cx) = open(cx, workspace);
    cx.simulate_resize(size(px(MINIMUM_WINDOW.0), px(MINIMUM_WINDOW.1)));
    let _ = laid_out(cx);
    assert!(cx.debug_bounds("notifications").is_some());
    let mut found = Vec::new();
    for percent in [100, 150] {
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.set_scale(Scale::Percent(percent), window, cx);
            });
        });
        cx.run_until_parked();
        for (what, overlay) in [
            ("cards", Overlay::Cards),
            ("task detail", Overlay::TaskDetail("c1".into())),
        ] {
            cx.update(|window, cx| shell.update(cx, |s, cx| s.open_overlay(overlay, window, cx)));
            cx.run_until_parked();
            let name = format!("{what} at {percent}%");
            found.extend(covered_controls(cx, &name));
            let items = laid_out(cx);
            if what == "cards" {
                let _ = bounds_of(&items, "Got it, ⏎");
            }
            cx.update(|window, cx| shell.update(cx, |s, cx| s.dismiss(window, cx)));
            cx.run_until_parked();
        }
        show_settings(&shell, cx, SettingsTab::Devices);
        found.extend(covered_controls(cx, &format!("settings at {percent}%")));
        tab_to(cx, "Add a phone");
        press(cx, "enter");
        found.extend(covered_controls(cx, &format!("dialog at {percent}%")));
        let items = laid_out(cx);
        let _ = bounds_of(&items, "Add a phone: Copy link");
        cx.update(|window, cx| shell.update(cx, |s, cx| s.dismiss(window, cx)));
        cx.update(|window, cx| shell.update(cx, |s, cx| s.dismiss(window, cx)));
        cx.run_until_parked();
    }
    assert!(found.is_empty(), "{found:#?}");
}
