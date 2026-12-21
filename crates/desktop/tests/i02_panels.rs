mod common;

use common::{assert_seen, center_of, click, open_settings, seen};
use gpui::TestAppContext;
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::pages::SettingsTab;
use orbist_desktop::session::Panel;

#[gpui::test]
fn panel_settings_drive_the_rails(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Panels);
    click(cx, "Activity: Collapsed");
    click(cx, "Activity: Hidden");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.session().panel()),
        Some(Panel::Activity)
    );
    click(cx, "Activity: Shown");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.session().panel()),
        None
    );
    click(cx, "Knowledge: Collapsed");
    click(cx, "Crew: Shown");
    click(cx, "Crew: Collapsed");
    click(cx, "Back to the workspace");
    assert!(seen(cx, "Activity"));
    assert!(!seen(cx, "Knowledge"));
    assert!(!seen(cx, "Working: 1") && !seen(cx, "Asking you: 1"));
}

#[gpui::test]
fn panels_can_be_moved_and_removed(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Panels);
    assert!(seen(cx, "Activity: left rail, Collapsed"));
    click(cx, "Activity: Move");
    click(cx, "Activity: Move");
    assert!(seen(cx, "Activity: right rail, Collapsed"));
    click(cx, "Knowledge: Remove");
    assert!(!seen(cx, "Knowledge: left rail, Collapsed"));
    click(cx, "Reset to defaults: Reset");
    assert!(seen(cx, "Knowledge: left rail, Collapsed"));
    assert!(seen(cx, "Activity: left rail, Collapsed"));
}

#[gpui::test]
fn batches_can_open_and_hide(cx: &mut TestAppContext) {
    orbist_trace::skip!("Verify the optional delivery panel from both rails and settings");
    let (shell, cx) = common::open(cx, FixtureWorkspace::sample());
    click(cx, "Batches");
    assert!(seen(cx, "Batches panel"));
    assert_eq!(
        shell.read_with(cx, |s, _| s.session().panel()),
        Some(Panel::Batches)
    );
    common::show_settings(&shell, cx, SettingsTab::Panels);
    click(cx, "Batches: Collapsed");
    click(cx, "Back to the workspace");
    assert!(!seen(cx, "Batches"));
    assert!(!seen(cx, "Batches panel"));
}

#[gpui::test]
fn preview_updates_immediately_and_restores_defaults(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Panels);
    assert_seen(
        cx,
        &[
            "Window preview: 3 panels left, 3 panels right",
            "3 left · 3 right · 1 hidden",
            "Default layout · On this computer",
        ],
    );
    assert!(
        center_of(cx, "Window preview: 3 panels left, 3 panels right").y
            < center_of(cx, "Left Top").y
    );

    click(cx, "Activity: Collapsed");
    assert_seen(
        cx,
        &[
            "Window preview: 2 panels left, 3 panels right",
            "2 left · 3 right · 2 hidden",
            "Customized · On this computer",
        ],
    );

    click(cx, "Tasks: Move");
    click(cx, "Tasks: Move");
    assert_seen(
        cx,
        &[
            "Window preview: 1 panels left, 4 panels right",
            "1 left · 4 right · 2 hidden",
            "Tasks: right rail, Collapsed",
        ],
    );

    click(cx, "Reset to defaults: Reset");
    assert_seen(
        cx,
        &[
            "Window preview: 3 panels left, 3 panels right",
            "3 left · 3 right · 1 hidden",
            "Default layout · On this computer",
            "Tasks: left rail, Collapsed",
            "Activity: left rail, Collapsed",
        ],
    );
}

#[gpui::test]
fn panels_fit_narrow_window_and_long_locales_at_150_percent(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Appearance);
    click(cx, "Size: 150%");
    common::show_settings(&shell, cx, SettingsTab::Panels);
    cx.simulate_resize(gpui::size(
        gpui::px(common::MINIMUM_WINDOW.0),
        gpui::px(9000.0),
    ));
    assert!(center_of(cx, "Left Top").y < center_of(cx, "Right Top").y);

    let mut problems = Vec::new();
    for language in ["English", "Deutsch", "Tiếng Việt"] {
        orbist_desktop::locale::choose(language);
        common::show_settings(&shell, cx, SettingsTab::Panels);
        cx.simulate_resize(gpui::size(
            gpui::px(common::MINIMUM_WINDOW.0),
            gpui::px(9000.0),
        ));
        problems.extend(common::containment_problems(
            cx,
            &format!("Panels, {language}, 150%, narrow"),
        ));
    }
    orbist_desktop::locale::choose("English");
    assert!(problems.is_empty(), "{problems:#?}");
}

#[gpui::test]
fn right_rail_remove_controls_fit_when_sidebar_appears(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::crowded(), SettingsTab::Panels);
    for width in [900.0, 999.0, 1000.0] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(4000.0)));
        let problems = common::containment_problems(cx, &format!("Panels at {width}"));
        assert!(problems.is_empty(), "{problems:#?}");
    }
}
