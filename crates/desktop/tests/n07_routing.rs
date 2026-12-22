mod common;

use common::{
    assert_seen, assert_spoken, bounds_of, click, laid_out, open, open_rows, open_settings,
};
use gpui::{TestAppContext, px};
use orbist_desktop::card::fact;
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::flows::{Constraint, Placement, Workload};
use orbist_desktop::pages::SettingsTab;
use orbist_desktop::theme;

#[gpui::test]
fn present_machine_presets(cx: &mut TestAppContext) {
    let mut placement = Placement {
        recommended: Workload::Balanced,
        chosen: None,
    };
    assert_eq!(placement.order().first(), Some(&Workload::Balanced));
    placement.choose(Workload::Background);
    placement.recommend(Workload::Dedicated);
    assert_eq!(
        placement.active(),
        Workload::Background,
        "the override stays"
    );
    let mut rows: Vec<_> = placement
        .order()
        .into_iter()
        .map(|workload| fact("Workload", workload.name()))
        .collect();
    rows.push(fact("Access profile", "Worker, set separately"));
    rows.push(fact("Advanced", "CPU, memory and crew slots"));
    let (_, cx) = open_rows(cx, "Studio", rows.clone());
    assert_spoken(cx, &rows);
}

#[gpui::test]
fn explain_blocked_placement(cx: &mut TestAppContext) {
    let rows: Vec<_> = Constraint::ALL
        .into_iter()
        .map(|constraint| {
            let (route, reason) = constraint.refusal();
            fact(route, reason)
        })
        .collect();
    let mut reasons: Vec<_> = rows.iter().map(|row| row.value.clone()).collect();
    reasons.dedup();
    assert_eq!(reasons.len(), 6);
    let (_, cx) = open_rows(cx, "Why it cannot run", rows.clone());
    assert_spoken(cx, &rows);
}

#[gpui::test]
fn warn_before_shortage(cx: &mut TestAppContext) {
    let rows = vec![
        fact("Affected", "FM3K-118 and FM3K-120"),
        fact("Shortfall", "Claude allowance, about 30 minutes early"),
        fact("Resets", "time unknown"),
        fact("Remedy", "move to Codex or wait"),
    ];
    let (_, cx) = open_rows(cx, "Running low", rows.clone());
    assert_spoken(cx, &rows);
}

#[gpui::test]
fn devices_offer_the_recommended_preset_first(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Devices);
    assert_seen(
        cx,
        &[
            "Workload: Balanced",
            "Workload: Dedicated",
            "Workload: Background",
            "Workload: Paused",
            "Access profile: Worker, set separately",
            "Advanced: CPU, memory and crew slots",
        ],
    );
    click(cx, "Workload: Background");
    let chosen = shell.read_with(cx, |shell, _| shell.sources().devices().placement.chosen);
    assert_eq!(chosen, Some(Workload::Background));
}

#[gpui::test]
fn devices_name_each_constraint(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::sample();
    workspace.settings_data.set_refusals(&Constraint::ALL);
    let (_, cx) = open_settings(cx, workspace, SettingsTab::Devices);
    for constraint in Constraint::ALL {
        let (route, reason) = constraint.refusal();
        assert_seen(cx, &[&format!("{route}: {reason}")]);
    }
}

#[gpui::test]
fn usage_warns_before_a_shortage(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Usage);
    assert_seen(
        cx,
        &[
            "Affected: FM3K-118 and FM3K-120",
            "Shortfall: Claude allowance, about 30 minutes early",
            "Resets: time unknown",
            "Remedy: move to Codex or wait",
        ],
    );
}

#[test]
fn composer_placement_vietnamese() -> std::io::Result<()> {
    orbist_trace::skip!("Isolate process-wide language for the placement layout test");
    let status = std::process::Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "composer_placement_buttons_show_visible_labels_and_sandbox_line",
        ])
        .env("ORBIST_TEST_PLACEMENT_VI", "1")
        .status()?;
    assert!(status.success());
    Ok(())
}

#[gpui::test]
fn composer_placement_buttons_show_visible_labels_and_sandbox_line(cx: &mut TestAppContext) {
    orbist_trace::skip!("Verify visible placement labels and cloud details in native layout");
    let (shell, cx) = open(cx, FixtureWorkspace::every_state());
    let vi = std::env::var_os("ORBIST_TEST_PLACEMENT_VI").is_some();
    let _locale = vi.then(|| common::LocaleGuard::choose("Tiếng Việt"));
    let labels = if vi {
        ["Thiết bị", "Đám mây · Claude", "Đám mây · Codex"]
    } else {
        ["Device", "Cloud · Claude", "Cloud · Codex"]
    };
    let items = laid_out(cx);
    let strip = bounds_of(&items, "composer-placement");
    let advice = bounds_of(&items, "placement-advice");
    let group = bounds_of(&items, "placement-choices");
    assert_eq!(strip.intersect(&group), group);
    assert!(advice.size.height > px(0.) && advice.bottom() <= group.top());
    let buttons = labels.map(|label| {
        let button = bounds_of(&items, label);
        let text = bounds_of(&items, &format!("text:{label}"));
        assert!(
            text.size.width > px(0.) && text.size.height > px(0.),
            "{label}"
        );
        assert_eq!(button.intersect(&text), text, "{label}");
        assert_eq!(group.intersect(&button), button, "{label}");
        button
    });
    for pair in buttons.windows(2) {
        assert_eq!(pair[0].top(), pair[1].top());
        assert_eq!(pair[1].left() - pair[0].right(), px(10.));
    }
    let hint = if vi {
        "Nhờ thuyền phó…"
    } else {
        "Ask your first mate…"
    };
    let hint_bounds = bounds_of(&items, &format!("text:{hint}"));
    let input_bounds = bounds_of(&items, "composer-input");
    assert!(hint_bounds.size.width > px(0.) && hint_bounds.size.height > px(0.));
    assert_eq!(input_bounds.intersect(&hint_bounds), hint_bounds);
    let rail_label = if vi {
        "Đang hỏi bạn: 1"
    } else {
        "Asking you: 1"
    };
    let rail_bounds = bounds_of(&items, rail_label);
    assert!(rail_bounds.size.width > px(0.) && rail_bounds.size.height > px(0.));
    shell.read_with(cx, |shell, _| {
        assert_eq!(shell.selected_cloud_provider(), None);
        assert_eq!(shell.placement_choice_color(None), theme::accent());
        assert_eq!(shell.placement_choice_color(Some("Claude")), theme::text());
        assert_eq!(shell.placement_choice_color(Some("Codex")), theme::text());
    });

    click(cx, labels[2]);
    shell.read_with(cx, |shell, _| {
        assert_eq!(shell.selected_cloud_provider(), Some("Codex"));
        assert_eq!(shell.placement_choice_color(Some("Codex")), theme::accent());
        assert_eq!(shell.placement_choice_color(None), theme::text());
        assert_eq!(shell.placement_choice_color(Some("Claude")), theme::text());
    });
    let items = laid_out(cx);
    let lines = if vi {
        [
            "Đám mây Codex · xác minh trên thiết bị",
            "Môi trường cô lập của nhà cung cấp · không có hook Orbist",
            "Dùng bản checkout GitHub đã cấu hình",
        ]
    } else {
        [
            "Codex cloud · device verification",
            "provider sandbox · no Orbist hooks",
            "Uses configured GitHub checkout",
        ]
    };
    let strip = bounds_of(&items, "composer-placement");
    let mut bottom = bounds_of(&items, "placement-choices").bottom();
    for line in lines {
        let text = bounds_of(&items, &format!("text:{line}"));
        assert!(text.size.width > px(0.) && text.top() >= bottom, "{line}");
        assert_eq!(text.size.height, advice.size.height, "{line}");
        assert_eq!(strip.intersect(&text), text, "{line}");
        bottom = text.bottom();
    }
    let talk = bounds_of(
        &items,
        &orbist_desktop::keys::labelled(
            if vi { "Nói" } else { "Talk" },
            &orbist_desktop::keys::keycap_for("alt-m"),
        ),
    );
    assert!(bottom <= talk.top());

    click(cx, labels[0]);
    shell.read_with(cx, |shell, _| {
        assert_eq!(shell.selected_cloud_provider(), None);
        assert_eq!(shell.placement_choice_color(None), theme::accent());
    });
}
