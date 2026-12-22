#![allow(clippy::expect_used)]
mod common;

use common::{assert_seen, center_of, click, open_settings, seen};
use gpui::{Modifiers, TestAppContext, px, size};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::flows::Scale;
use orbist_desktop::pages::SettingsTab;
use orbist_desktop::session::{Panel, Stage};

use std::sync::{Mutex, MutexGuard};

static LOCALE: Mutex<()> = Mutex::new(());

struct LocaleGuard(#[allow(dead_code)] MutexGuard<'static, ()>);

impl LocaleGuard {
    fn lock(language: &str) -> Self {
        let guard = LOCALE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        orbist_desktop::locale::choose(language);
        Self(guard)
    }
}

impl Drop for LocaleGuard {
    fn drop(&mut self) {
        orbist_desktop::locale::choose("English");
    }
}

#[gpui::test]
fn panel_settings_drive_the_rails(cx: &mut TestAppContext) {
    let _locale = LocaleGuard::lock("English");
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
    let _locale = LocaleGuard::lock("English");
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
    let _locale = LocaleGuard::lock("English");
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
    let _locale = LocaleGuard::lock("English");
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
    let _locale = LocaleGuard::lock("English");
    let (shell, cx) = common::open(cx, FixtureWorkspace::sample());
    orbist_desktop::locale::choose("Deutsch");
    cx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(900.)));
    shell.update(cx, |shell, cx| shell.toggle_panel(Panel::Tasks, cx));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let sidebar = cx.debug_bounds("shell-sidebar").expect("sidebar");
    let prompt = cx
        .debug_bounds("Eigenen Bereich erstellen")
        .expect("new panel button");
    assert!(prompt.left() >= sidebar.left() && prompt.right() <= sidebar.right());
}

#[gpui::test]
fn preview_updates_immediately_and_restores_defaults(cx: &mut TestAppContext) {
    let _locale = LocaleGuard::lock("English");
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Panels);
    assert_seen(
        cx,
        &[
            "Window preview: 3 left, 3 right",
            "3 left · 3 right · 1 hidden",
            "Default layout · On this computer",
        ],
    );
    assert!(center_of(cx, "Window preview: 3 left, 3 right").y < center_of(cx, "Left Top").y);

    click(cx, "Activity: Collapsed");
    assert_seen(
        cx,
        &[
            "Window preview: 2 left, 3 right",
            "2 left · 3 right · 2 hidden",
            "Customized · On this computer",
        ],
    );

    click(cx, "Tasks: Move");
    click(cx, "Tasks: Move");
    assert_seen(
        cx,
        &[
            "Window preview: 1 left, 4 right",
            "1 left · 4 right · 2 hidden",
            "Tasks: right rail, Collapsed",
        ],
    );

    click(cx, "Reset to defaults: Reset");
    assert_seen(
        cx,
        &[
            "Window preview: 3 left, 3 right",
            "3 left · 3 right · 1 hidden",
            "Default layout · On this computer",
            "Tasks: left rail, Collapsed",
            "Activity: left rail, Collapsed",
        ],
    );
}

#[gpui::test]
fn panels_fit_narrow_window_and_long_locales_at_150_percent(cx: &mut TestAppContext) {
    let _locale = LocaleGuard::lock("English");
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Appearance);
    click(cx, "Size: 150%");
    common::show_settings(&shell, cx, SettingsTab::Panels);
    cx.simulate_resize(gpui::size(
        gpui::px(common::MINIMUM_WINDOW.0),
        gpui::px(9000.0),
    ));
    assert!(center_of(cx, "Left Top").y < center_of(cx, "Right Top").y);

    let mut problems = Vec::new();
    let mut locale = common::LocaleGuard::choose("English");
    for language in ["English", "Deutsch", "Tiếng Việt"] {
        locale.set(language);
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
    drop(locale);
    assert!(problems.is_empty(), "{problems:#?}");
}

#[gpui::test]
fn right_rail_remove_controls_fit_when_sidebar_appears(cx: &mut TestAppContext) {
    let _locale = LocaleGuard::lock("English");
    let (_, cx) = open_settings(cx, FixtureWorkspace::crowded(), SettingsTab::Panels);
    for width in [900.0, 999.0, 1000.0] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(4000.0)));
        let problems = common::containment_problems(cx, &format!("Panels at {width}"));
        assert!(problems.is_empty(), "{problems:#?}");
    }
}

#[gpui::test]
#[allow(clippy::too_many_lines)]
fn german_shell_at_150_percent_and_1000px_keeps_composer_and_settings(cx: &mut TestAppContext) {
    let _locale = LocaleGuard::lock("English");
    let (shell, cx) = common::open(cx, FixtureWorkspace::every_state());
    orbist_desktop::locale::choose("Deutsch");
    cx.simulate_resize(size(px(1000.0), px(700.0)));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.set_scale(Scale::Percent(150), window, cx);
        });
    });
    let settings_label = shell.read_with(cx, |shell, _| {
        shell
            .keymap()
            .label(orbist_desktop::keys::Command::Settings)
    });
    let mut failures = Vec::new();
    let mut rest_title_bar: Option<std::collections::BTreeMap<String, gpui::Bounds<gpui::Pixels>>> =
        None;
    let mut panel_title_bar: Option<
        std::collections::BTreeMap<String, gpui::Bounds<gpui::Pixels>>,
    > = None;
    for (name, open_panel, held) in [
        ("rest", false, Modifiers::none()),
        ("panel-open", true, Modifiers::none()),
        ("ctrl-held", false, Modifiers::control()),
        ("panel-open-ctrl-held", true, Modifiers::control()),
    ] {
        shell.update(cx, |shell, cx| {
            if (shell.session().panel() == Some(Panel::Tasks)) != open_panel {
                shell.toggle_panel(Panel::Tasks, cx);
            }
        });
        cx.simulate_modifiers_change(held);
        if held.modified() {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(320));
        }
        cx.run_until_parked();
        let items = common::laid_out(cx);
        let find = |selector: &str| {
            items
                .iter()
                .find(|(label, _)| label == selector)
                .map(|(_, bounds)| *bounds)
        };
        let settings = find(&settings_label);
        let composer = cx.debug_bounds("stage-composer");
        let input = find("composer-input");
        let dictation = find("In der Cloud aufzeichnen");
        if let Some(s) = settings {
            let bar_bottom = s.bottom() + px(8.0);
            let title_controls: std::collections::BTreeMap<String, gpui::Bounds<gpui::Pixels>> =
                items
                    .iter()
                    .filter(|(label, bounds)| {
                        bounds.top() < bar_bottom
                            && bounds.bottom() <= bar_bottom + px(8.0)
                            && !label.starts_with("badge:")
                            && label != "keycap"
                    })
                    .cloned()
                    .collect();
            let baseline = if open_panel {
                &mut panel_title_bar
            } else {
                &mut rest_title_bar
            };
            if let Some(expected) = baseline.as_ref() {
                if &title_controls != expected {
                    for (label, before) in expected {
                        match title_controls.get(label) {
                            Some(after) if after == before => {}
                            other => failures.push(format!(
                                "{name}: title bar control {label:?} moved: {before:?} -> {other:?}"
                            )),
                        }
                    }
                    for (label, after) in &title_controls {
                        if !expected.contains_key(label) {
                            failures.push(format!(
                                "{name}: unexpected title bar control {label:?}: {after:?}"
                            ));
                        }
                    }
                }
            } else {
                *baseline = Some(title_controls);
            }
        }
        eprintln!(
            "{name}: settings={settings:?} composer={composer:?} input={input:?} dictation={dictation:?}"
        );
        match settings {
            Some(s) if s.left() >= px(0.0) && s.right() <= px(1000.0) => {}
            other => failures.push(format!("{name}: Settings leaves window: {other:?}")),
        }
        match (composer, input, dictation) {
            (Some(c), Some(i), Some(d))
                if c.left() >= px(0.0)
                    && c.right() <= px(1000.0)
                    && i.left() >= c.left()
                    && i.right() <= c.right()
                    && i.top() >= c.top()
                    && i.bottom() <= c.bottom()
                    && i.size.width >= px(160.0)
                    && i.size.height >= px(24.0)
                    && d.left() >= c.left()
                    && d.right() <= c.right()
                    && d.bottom() <= c.bottom() => {}
            other => failures.push(format!("{name}: Composer/input/dictation bad: {other:?}")),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[gpui::test]
fn narrow_sidebar_toggle_reflects_shown_state_without_changing_saved_choice(
    cx: &mut TestAppContext,
) {
    let _locale = LocaleGuard::lock("English");
    let (_shell, cx) = common::open(cx, FixtureWorkspace::every_state());
    cx.simulate_resize(size(px(1440.0), px(900.0)));
    assert!(seen(cx, "rail-name:activity"));
    assert_seen(cx, &["Collapse sidebar"]);

    cx.simulate_resize(size(px(1000.0), px(700.0)));
    assert!(!seen(cx, "rail-name:activity"));
    assert!(seen(cx, "Expand sidebar · Unavailable"));
    assert!(!seen(cx, "Expand sidebar"));
    assert!(!seen(cx, "Collapse sidebar"));
    click(cx, "Expand sidebar · Unavailable");
    assert!(!seen(cx, "rail-name:activity"));
    assert!(seen(cx, "Expand sidebar · Unavailable"));

    cx.simulate_resize(size(px(1440.0), px(900.0)));
    assert!(seen(cx, "rail-name:activity"));
    assert!(seen(cx, "Collapse sidebar"));

    click(cx, "Collapse sidebar");
    assert!(!seen(cx, "rail-name:activity"));
    assert!(seen(cx, "Expand sidebar"));
    cx.simulate_resize(size(px(1000.0), px(700.0)));
    assert!(seen(cx, "Expand sidebar · Unavailable"));
    click(cx, "Expand sidebar · Unavailable");
    cx.simulate_resize(size(px(1440.0), px(900.0)));
    assert!(!seen(cx, "rail-name:activity"));
    assert!(seen(cx, "Expand sidebar"));
}

#[gpui::test]
#[allow(clippy::too_many_lines)]
fn german_open_panels_scale_and_contain_text_at_150_percent(cx: &mut TestAppContext) {
    let _locale = LocaleGuard::lock("English");
    let (shell, cx) = common::open(cx, FixtureWorkspace::every_state());
    orbist_desktop::locale::choose("Deutsch");
    cx.simulate_resize(size(px(1440.0), px(900.0)));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.set_scale(Scale::Percent(100), window, cx);
        });
    });
    shell.update(cx, |shell, cx| shell.toggle_panel(Panel::Tasks, cx));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let width_100 = cx
        .debug_bounds("panel-column")
        .expect("column 100")
        .size
        .width;

    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.set_scale(Scale::Percent(150), window, cx);
        });
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let width_150 = cx
        .debug_bounds("panel-column")
        .expect("column 150")
        .size
        .width;
    assert!(
        width_150 > width_100,
        "panel column must scale with text: 100%={width_100:?}, 150%={width_150:?}"
    );

    let mut failures = Vec::new();
    for language in ["Deutsch", "English"] {
        orbist_desktop::locale::choose(language);
        for percent in [80, 150] {
            cx.update(|window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.set_scale(Scale::Percent(percent), window, cx);
                });
            });
            for (win_w, win_h) in [(1440.0, 900.0), (1000.0, 700.0), (960.0, 640.0)] {
                cx.simulate_resize(size(px(win_w), px(win_h)));
                for (panel, title_key, name_key) in [
                    (Panel::Tasks, "Tasks panel", "Tasks"),
                    (Panel::Activity, "Activity panel", "Activity"),
                    (Panel::Knowledge, "Project knowledge", "Knowledge"),
                ] {
                    shell.update(cx, |shell, cx| {
                        if shell.session().panel() != Some(panel) {
                            shell.toggle_panel(panel, cx);
                        }
                    });
                    cx.run_until_parked();
                    let col = cx.debug_bounds("panel-column").expect("panel column");
                    let items = common::laid_out(cx);
                    let title_label = orbist_desktop::locale::shown(title_key);
                    let collapse_label = orbist_desktop::locale::fill(
                        orbist_desktop::locale::shown("Collapse {title}"),
                        &[("title", &orbist_desktop::locale::shown(name_key))],
                    );
                    if col.left() < px(0.0) || col.right() > px(win_w) || col.bottom() > px(win_h) {
                        failures.push(format!(
                            "{panel:?} {language} {percent}%@{win_w}: column outside window {col:?}"
                        ));
                    }
                    for label in [title_label, collapse_label.as_str()] {
                        let found = items
                            .iter()
                            .find(|(name, _)| name == label)
                            .map(|(_, bounds)| *bounds);
                        match found {
                            Some(bounds)
                                if bounds.left() >= col.left()
                                    && bounds.right() <= col.right()
                                    && bounds.top() >= col.top()
                                    && bounds.bottom() <= col.bottom() => {}
                            other => failures.push(format!(
                                "{panel:?} {language} {percent}%@{win_w}: {label} outside {col:?}: {other:?}"
                            )),
                        }
                    }
                    let mut checked_rows = 0usize;
                    for (label, bounds) in &items {
                        let in_y = bounds.top() >= col.top() - px(1.0)
                            && bounds.bottom() <= col.bottom() + px(1.0);
                        let starts_in_col = bounds.left() >= col.left() - px(1.0)
                            && bounds.left() < col.right() - px(1.0);
                        if !in_y || !starts_in_col || label == "panel-column" {
                            continue;
                        }
                        if label.starts_with("badge:") || label == "keycap" {
                            continue;
                        }
                        checked_rows += 1;
                        if bounds.right() > col.right() + px(1.0)
                            || bounds.left() < col.left() - px(1.0)
                            || bounds.bottom() > col.bottom() + px(1.0)
                        {
                            failures.push(format!(
                                "{panel:?} {language} {percent}%@{win_w}: {label:?} overflows {col:?}: {bounds:?}"
                            ));
                        }
                    }
                    if checked_rows < 3 {
                        failures.push(format!(
                            "{panel:?} {language} {percent}%@{win_w}: only checked {checked_rows} items in {col:?}"
                        ));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[gpui::test]
fn knowledge_rail_entry_and_panel_link_open_knowledge_stage(cx: &mut TestAppContext) {
    let _locale = LocaleGuard::lock("English");
    let (shell, cx) = common::open(cx, FixtureWorkspace::every_state());
    click(cx, "Knowledge");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.session().panel()),
        Some(Panel::Knowledge)
    );
    let col = cx.debug_bounds("panel-column").expect("panel column");
    let link = common::laid_out(cx)
        .into_iter()
        .find(|(label, bounds)| {
            label == "Knowledge"
                && bounds.left() >= col.left()
                && bounds.right() <= col.right()
                && bounds.top() >= col.top()
                && bounds.bottom() <= col.bottom()
        })
        .expect("Knowledge link inside panel column")
        .1;
    cx.simulate_click(link.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.session().stage().clone()),
        Stage::Knowledge
    );
    assert_seen(cx, &["Project knowledge"]);
}

#[gpui::test]
fn composer_regains_focus_after_closing_panel_from_rail(cx: &mut TestAppContext) {
    let _locale = LocaleGuard::lock("English");
    let (shell, cx) = common::open(cx, FixtureWorkspace::every_state());
    assert!(common::composer_focused(&shell, cx));
    click(cx, "Tasks");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.session().panel()),
        Some(Panel::Tasks)
    );
    click(cx, "Tasks");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.session().panel()),
        None
    );
    assert!(common::composer_focused(&shell, cx));
}
