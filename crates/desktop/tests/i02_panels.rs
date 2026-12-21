#![allow(clippy::expect_used)]
mod common;

use common::{click, open_settings, seen};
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
fn independent_rails_follow_window_size_and_keep_the_conversation(cx: &mut TestAppContext) {
    use gpui::{px, size};
    use orbist_desktop::flows::Scale;
    let (shell, cx) = common::open(cx, FixtureWorkspace::every_state());
    for percent in [80, 100, 150] {
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.set_scale(Scale::Percent(percent), window, cx);
            });
        });
        for (width, height) in [(1440., 900.), (960., 640.)] {
            cx.simulate_resize(size(px(width), px(height)));
            assert!(seen(cx, "Activity"));
            let composer = cx.debug_bounds("stage-composer").expect("composer");
            let input = cx.debug_bounds("composer-input").expect("input");
            assert!(
                composer.left() >= px(0.)
                    && composer.right() <= px(width)
                    && composer.bottom() <= px(height),
                "{composer:?}"
            );
            assert!(
                input.left() >= composer.left()
                    && input.right() <= composer.right()
                    && input.bottom() <= composer.bottom()
                    && input.size.width >= px(112.),
                "{input:?} inside {composer:?}"
            );
            let names = width >= 20. * f32::from(percent) / 100. * 57.;
            for (name, selector) in [
                ("Activity", "rail-name:activity"),
                ("Tasks", "rail-name:crew"),
                ("Knowledge", "rail-name:knowledge"),
            ] {
                let bounds = cx.debug_bounds(name).expect("rail entry");
                assert!(
                    bounds.left() >= px(0.)
                        && bounds.right() <= px(width)
                        && bounds.bottom() <= px(height),
                    "{name}: {bounds:?}"
                );
                let label = cx.debug_bounds(selector);
                assert_eq!(label.is_some(), names, "{name} {width} {percent}");
                if let Some(text) = label {
                    assert!(
                        text.left() >= bounds.left()
                            && text.right() <= bounds.right()
                            && text.top() >= bounds.top()
                            && text.bottom() <= bounds.bottom(),
                        "{name}: {text:?} outside {bounds:?}"
                    );
                }
            }
        }
    }
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.set_scale(Scale::Percent(100), window, cx);
        });
    });
    assert!(seen(cx, "rail-name:activity"));
    click(cx, "Collapse sidebar");
    assert!(!seen(cx, "rail-name:activity"));
    assert!(seen(cx, "Working: 1"));
    click(cx, "Activity");
    assert!(seen(cx, "Activity panel") && !seen(cx, "Tasks panel") && seen(cx, "Working: 1"));
    click(cx, "Tasks");
    assert!(seen(cx, "Tasks panel") && !seen(cx, "Activity panel") && seen(cx, "Working: 1"));
    click(cx, "Collapse crew");
    assert!(seen(cx, "Expand crew") && seen(cx, "Tasks panel"));
    click(cx, "Tasks");
    assert!(!seen(cx, "Tasks panel") && !seen(cx, "Working: 1"));
    click(cx, "Expand sidebar");
    assert!(seen(cx, "rail-name:activity") && seen(cx, "Expand crew"));
}

#[gpui::test]
fn german_create_panel_prompt_stays_in_sidebar(cx: &mut TestAppContext) {
    let (shell, cx) = common::open(cx, FixtureWorkspace::sample());
    cx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(900.)));
    orbist_desktop::locale::choose("Deutsch");
    shell.update(cx, |shell, cx| shell.toggle_panel(Panel::Tasks, cx));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let sidebar = cx.debug_bounds("shell-sidebar").expect("sidebar");
    let prompt = cx
        .debug_bounds("Eigenen Bereich erstellen")
        .expect("new panel button");
    orbist_desktop::locale::choose("English");
    assert!(prompt.left() >= sidebar.left() && prompt.right() <= sidebar.right());
}
