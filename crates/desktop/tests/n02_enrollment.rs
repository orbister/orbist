mod common;

use common::{assert_seen, assert_spoken, click, open_rows, open_settings, seen};
use gpui::TestAppContext;
use orbist_desktop::card::fact;
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::flows::{Enrollment, Pairing, Profile};
use orbist_desktop::pages::SettingsTab;

#[gpui::test]
fn guide_discovery(cx: &mut TestAppContext) {
    let mut enrollment = Enrollment::default();
    enrollment.authorize();
    assert_eq!(enrollment.state, Pairing::Discovered, "no implicit pairing");
    enrollment.request(Profile::Worker);
    enrollment.cancel();
    assert_eq!(
        (enrollment.state, enrollment.chosen),
        (Pairing::Discovered, None)
    );
    enrollment.request(Profile::Restricted);
    enrollment.authorize();
    assert_eq!(enrollment.state, Pairing::Paired);
    enrollment.revoke();
    assert_eq!(enrollment.state, Pairing::Revoked);
    let mut rows: Vec<_> = Profile::ALL
        .into_iter()
        .map(|profile| {
            let (name, text) = profile.explain();
            fact(name, text)
        })
        .collect();
    rows.push(fact("Pairing", "waiting for the other computer"));
    rows.push(fact("Code expires", "in 4m 30s"));
    rows.push(fact("Revoke", "any time in Devices"));
    let (_, cx) = open_rows(cx, "A computer nearby", rows.clone());
    assert_spoken(cx, &rows);
}

#[gpui::test]
fn enroll_a_computer_from_devices(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Devices);
    assert!(!seen(cx, "Worker: Runs crewmates for selected projects"));
    click(cx, "Add a computer: Discover");
    assert_seen(
        cx,
        &[
            "Personal: Full access to your projects",
            "Worker: Runs crewmates for selected projects",
            "Restricted: No secrets or network beyond the task",
        ],
    );
    click(cx, "Worker: Choose");
    assert_seen(cx, &["Pairing: waiting for the other computer"]);
    assert!(!seen(cx, "Code expires: in 4m 30s"));
    click(cx, "Pairing: Cancel");
    click(cx, "Restricted: Choose");
    click(cx, "Pairing: Authorize");
    assert_seen(cx, &["Confirm the fingerprint on the other computer."]);
    click(cx, "Address (for example 192.168.1.20)");
    common::type_into(cx, "192.168.1.50");
    click(cx, "Fingerprint from the other computer");
    common::type_into(cx, "8EFWkwRUSVi7RgBFS1yFCW4IYc7WecS4kVEHjiuVShA");
    click(cx, "Confirm manual entry");
    click(cx, "Pairing: Authorize");
    assert!(!seen(cx, "Pairing: paired as Restricted"));
    assert_seen(cx, &["Live pairing unavailable in fixture mode"]);
}
