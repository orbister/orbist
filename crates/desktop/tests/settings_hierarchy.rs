mod common;

use common::{
    MINIMUM_WINDOW, assert_seen, center_of, click, escaping, laid_out, open, open_settings,
    overlay, press, repeated_glyphs, seen,
};
use gpui::{Bounds, Modifiers, MouseButton, TestAppContext, point, px, size};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::pages::{Crumb, SettingsTab};
use orbist_desktop::session::Overlay;
use orbist_desktop::sources::AutomationSource;

fn depth(tab: SettingsTab) -> usize {
    match tab {
        SettingsTab::General
        | SettingsTab::Appearance
        | SettingsTab::Keyboard
        | SettingsTab::Panels
        | SettingsTab::Projects
        | SettingsTab::Intelligence
        | SettingsTab::Usage
        | SettingsTab::Runbooks
        | SettingsTab::Automation
        | SettingsTab::Integrations
        | SettingsTab::Secrets
        | SettingsTab::Devices
        | SettingsTab::Observe => 2,
        SettingsTab::ProjectPage(_)
        | SettingsTab::Models
        | SettingsTab::Routing
        | SettingsTab::Limits
        | SettingsTab::AutomationRule(_)
        | SettingsTab::PersonalCloud
        | SettingsTab::DeviceHealth(_)
        | SettingsTab::MachineSetup(_) => 3,
    }
}

fn every_tab() -> Vec<SettingsTab> {
    vec![
        SettingsTab::General,
        SettingsTab::Appearance,
        SettingsTab::Keyboard,
        SettingsTab::Panels,
        SettingsTab::Projects,
        SettingsTab::ProjectPage(0),
        SettingsTab::Intelligence,
        SettingsTab::Models,
        SettingsTab::Routing,
        SettingsTab::Limits,
        SettingsTab::Usage,
        SettingsTab::Runbooks,
        SettingsTab::Automation,
        SettingsTab::AutomationRule(0),
        SettingsTab::Integrations,
        SettingsTab::Secrets,
        SettingsTab::Devices,
        SettingsTab::PersonalCloud,
        SettingsTab::DeviceHealth(1),
        SettingsTab::DeviceHealth(4),
        SettingsTab::MachineSetup(1),
        SettingsTab::Observe,
    ]
}

#[test]
fn every_page_declares_a_path_of_two_or_three_levels() {
    for tab in every_tab() {
        let path = tab.path();
        assert_eq!(path.len(), depth(tab), "{tab:?}");
        assert_eq!(
            path.first().map(|(_, target)| *target),
            Some(SettingsTab::General)
        );
        assert_eq!(path.last().map(|(_, target)| *target), Some(tab));
        assert_eq!(path.get(1).map(|(_, target)| *target), Some(tab.group()));
        let parent = (depth(tab) == 3).then(|| tab.group());
        assert_eq!(tab.parent(), parent, "{tab:?}");
    }
}

#[test]
fn the_path_names_each_level() {
    let names = |tab: SettingsTab| {
        tab.path()
            .into_iter()
            .map(|(crumb, _)| match crumb {
                Crumb::Named(name) => name.to_owned(),
                Crumb::Detail => "detail".to_owned(),
            })
            .collect::<Vec<_>>()
            .join(" / ")
    };
    assert_eq!(
        names(SettingsTab::PersonalCloud),
        "Settings / Devices / Personal cloud"
    );
    assert_eq!(
        names(SettingsTab::DeviceHealth(1)),
        "Settings / Devices / detail"
    );
    assert_eq!(
        names(SettingsTab::Limits),
        "Settings / Intelligence / Limits & safeguards"
    );
    assert_eq!(names(SettingsTab::General), "Settings / General");
}

#[test]
fn fixed_children_sit_one_level_below_their_section() {
    for tab in every_tab() {
        for child in tab.children() {
            assert_eq!(child.parent(), Some(tab));
        }
    }
    assert_eq!(SettingsTab::Intelligence.children().len(), 3);
    assert_eq!(
        SettingsTab::Devices.children(),
        [SettingsTab::PersonalCloud]
    );
}

#[gpui::test]
fn the_header_shows_the_whole_path_with_links_above_the_page(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::DeviceHealth(1));
    assert_seen(
        cx,
        &[
            "Back: Settings",
            "Back: Devices",
            "Current page: studio-mac",
        ],
    );
    assert!(!seen(cx, "Back: studio-mac"));
    click(cx, "Back: Devices");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.settings_tab()),
        SettingsTab::Devices
    );
    assert_seen(cx, &["Current page: Devices"]);
    click(cx, "Back: Settings");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.settings_tab()),
        SettingsTab::General
    );
}

#[gpui::test]
fn escape_goes_up_exactly_one_level(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Limits);
    press(cx, "escape");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.settings_tab()),
        SettingsTab::Intelligence
    );
    assert_eq!(overlay(&shell, cx), Some(Overlay::Settings));
    press(cx, "escape");
    assert_eq!(overlay(&shell, cx), None);
}

#[gpui::test]
fn escape_leaves_a_project_page_for_the_list(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(
        cx,
        FixtureWorkspace::every_state(),
        SettingsTab::ProjectPage(1),
    );
    press(cx, "escape");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.settings_tab()),
        SettingsTab::Projects
    );
}

#[gpui::test]
fn the_sidebar_lists_children_and_the_open_detail(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Models);
    assert_seen(
        cx,
        &[
            "Accounts",
            "Routing",
            "Token optimization",
            "Usage & costs",
            "Limits & safeguards",
        ],
    );
    assert!(!seen(cx, "Devices: Personal cloud"));
    common::show_settings(&shell, cx, SettingsTab::Devices);
    assert_seen(cx, &["Devices: Personal cloud"]);
    assert!(!seen(cx, "Devices: studio-mac"));
    common::show_settings(&shell, cx, SettingsTab::DeviceHealth(1));
    assert_seen(cx, &["Devices: Personal cloud", "Devices: studio-mac"]);
    common::show_settings(&shell, cx, SettingsTab::Appearance);
    assert!(!seen(cx, "Devices: Personal cloud"));
}

#[gpui::test]
fn sidebar_pages_open_by_keyboard(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::General);
    common::tab_to(cx, "Routing");
    press(cx, "enter");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.settings_tab()),
        SettingsTab::Routing
    );
    common::tab_to(cx, "Limits & safeguards");
    press(cx, "enter");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.settings_tab()),
        SettingsTab::Limits
    );
}

#[gpui::test]
fn settings_search_finds_pages_and_old_names(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::General);
    cx.simulate_resize(size(px(MINIMUM_WINDOW.0), px(900.0)));
    assert_seen(cx, &["Routing", "Token optimization"]);
    press(cx, "/");
    common::type_into(cx, "models");
    assert_seen(cx, &["Routing", "Token optimization"]);
    assert!(!seen(cx, "Panels"));
    click(cx, "Token optimization");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.settings_tab()),
        SettingsTab::Models
    );
}

#[gpui::test]
fn unsupported_device_settings_offer_keyboard_retry(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::sample();
    workspace.settings_data.set_device_config_supported(false);
    let (_, cx) = open_settings(cx, workspace, SettingsTab::Routing);
    assert_seen(cx, &["unsupported", "Retry"]);
    common::tab_to(cx, "Retry");
    press(cx, "enter");
    assert_seen(cx, &["unsupported", "Retry", "Simulate a task"]);
}

#[gpui::test]
fn a_computer_row_opens_by_click_and_enter_and_the_menu_stays_apart(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Devices);
    let tab =
        |cx: &mut gpui::VisualTestContext| shell.read_with(cx, |shell, _| shell.settings_tab());
    click(cx, "studio-mac: More");
    assert_eq!(tab(cx), SettingsTab::Devices);
    assert_seen(cx, &["studio-mac: Restart Orbist"]);
    click(cx, "studio-mac: More");
    assert_eq!(tab(cx), SettingsTab::Devices);

    click(cx, "studio-mac: Health and history");
    assert_eq!(tab(cx), SettingsTab::DeviceHealth(1));

    common::show_settings(&shell, cx, SettingsTab::Devices);
    let at = center_of(cx, "home-server: Health and history");
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(
        point(px(5.0), px(5.0)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.run_until_parked();
    assert_eq!(tab(cx), SettingsTab::Devices);
    press(cx, "enter");
    assert_eq!(tab(cx), SettingsTab::DeviceHealth(2));
}

#[gpui::test]
fn a_phone_row_opens_its_own_detail_page(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Devices);
    assert!(!seen(cx, "iPhone: Health and history"));
    click(cx, "iPhone: Phone details");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.settings_tab()),
        SettingsTab::DeviceHealth(4)
    );
    assert_seen(
        cx,
        &[
            "Current page: iPhone",
            "Status · Up to date",
            "Last contact · Unknown",
            "Device approval and revocation",
            "iPhone: Allow device approval and revocation",
            "iPhone: Disable device approval and revocation",
            "iPhone: Remove",
        ],
    );
    press(cx, "escape");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.settings_tab()),
        SettingsTab::Devices
    );
}

#[gpui::test]
fn escape_leaves_a_computer_page_after_a_control_was_used(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Devices);
    click(cx, "studio-mac: Health and history");
    click(cx, "Drain");
    press(cx, "escape");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.settings_tab()),
        SettingsTab::Devices
    );
}

#[gpui::test]
fn add_a_phone_opens_a_dialog_that_closes_by_button_and_escape(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Devices);
    let focused = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| shell.read(cx).window_is_focused(window))
    };
    assert!(!seen(cx, "Add a phone: dialog"));
    click(cx, "Add a phone");
    assert_seen(
        cx,
        &[
            "Add a phone: dialog",
            "Add a phone: Copy link",
            "Add a phone: New code",
            "Add a phone: Revoke",
            "Close",
        ],
    );
    click(cx, "Add a phone: New code");
    assert_seen(cx, &["Add a phone: dialog"]);
    click(cx, "Close");
    assert!(!seen(cx, "Add a phone: dialog"));
    assert!(focused(cx));

    click(cx, "Add a phone");
    assert_seen(cx, &["Add a phone: dialog"]);
    press(cx, "escape");
    assert!(!seen(cx, "Add a phone: dialog"));
    assert_eq!(overlay(&shell, cx), Some(Overlay::Settings));
    assert!(focused(cx));

    click(cx, "Add a phone");
    click(cx, "Add a phone: Revoke");
    assert!(!seen(cx, "Add a phone: dialog"));
}

#[gpui::test]
fn first_mates_say_what_to_do_when_there_are_none(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(
        cx,
        FixtureWorkspace::sample().without_first_mates(),
        SettingsTab::Devices,
    );
    assert_seen(cx, &["No first mates yet", "Add a project"]);
    click(cx, "Add a project");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.settings_tab()),
        SettingsTab::Projects
    );
}

#[gpui::test]
fn first_mates_keep_their_actions_when_the_board_has_them(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Devices);
    assert_seen(cx, &["Home first mate: Take over"]);
    assert!(!seen(cx, "No first mates yet"));
}

#[gpui::test]
fn every_page_title_equals_the_last_breadcrumb_item(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::General);
    let mut problems = Vec::new();
    for tab in every_tab() {
        common::show_settings(&shell, cx, tab);
        let labels: Vec<String> = laid_out(cx).into_iter().map(|(label, _)| label).collect();
        let titles: Vec<&str> = labels
            .iter()
            .filter_map(|label| label.strip_prefix("title:"))
            .collect();
        match titles.as_slice() {
            [title] => {
                if !labels.contains(&format!("Current page: {title}")) {
                    problems.push(format!("{tab:?}: title {title:?} is not the last crumb"));
                }
            }
            other => problems.push(format!("{tab:?}: titles {other:?}")),
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[gpui::test]
fn every_settings_card_gives_every_setting_its_own_icon(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Limits);
    let mut problems = Vec::new();
    for tab in every_tab() {
        common::show_settings(&shell, cx, tab);
        let items = laid_out(cx);
        let glyphs = items
            .iter()
            .filter(|(label, _)| label.starts_with("glyph:"))
            .count();
        if tab == SettingsTab::Limits {
            assert!(glyphs >= 13, "{tab:?}: {glyphs} row icons");
        }
        problems.extend(
            orbist_desktop::ui::probe::missing_icons()
                .into_iter()
                .map(|name| format!("{tab:?}: no embedded icon {name}")),
        );
        problems.extend(
            repeated_glyphs(&items)
                .into_iter()
                .map(|repeat| format!("{tab:?}: {repeat}")),
        );
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[gpui::test]
fn long_content_stays_inside_its_card_and_the_column(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::crowded(), SettingsTab::General);
    let mut problems = Vec::new();
    for tab in every_tab() {
        common::show_settings(&shell, cx, tab);
        for (width, height) in [
            (1440.0, 6000.0),
            (900.0, 9000.0),
            (MINIMUM_WINDOW.0, 9000.0),
        ] {
            cx.simulate_resize(size(px(width), px(height)));
            problems.extend(common::containment_problems(
                cx,
                &format!("{tab:?} at {width}x{height}"),
            ));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[gpui::test]
fn scaled_settings_content_stays_inside_cards(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::crowded(), SettingsTab::Appearance);
    click(cx, "Size: 150%");
    let mut problems = Vec::new();
    for tab in every_tab() {
        common::show_settings(&shell, cx, tab);
        for width in [900.0, MINIMUM_WINDOW.0] {
            cx.simulate_resize(size(px(width), px(9000.0)));
            problems.extend(common::containment_problems(
                cx,
                &format!("{tab:?} at {width}, 150%"),
            ));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn the_containment_check_reports_text_outside_its_card() {
    let bounds =
        |x: f32, y: f32, w: f32, h: f32| Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    let column = bounds(100.0, 50.0, 760.0, 900.0);
    let fine = vec![
        ("card-1".to_owned(), bounds(100.0, 100.0, 760.0, 100.0)),
        ("text:fine".to_owned(), bounds(120.0, 120.0, 300.0, 20.0)),
    ];
    assert_eq!(escaping(&fine, column), Vec::<String>::new());
    let mut broken = fine;
    broken.push(("text:long".to_owned(), bounds(120.0, 150.0, 900.0, 20.0)));
    let problems = escaping(&broken, column);
    assert_eq!(problems.len(), 2, "{problems:?}");
    broken.pop();
    broken.push(("card-2".to_owned(), bounds(100.0, 300.0, 300.0, 100.0)));
    broken.push(("text:wide".to_owned(), bounds(110.0, 320.0, 500.0, 20.0)));
    assert_eq!(escaping(&broken, column).len(), 1);
}

#[gpui::test]
fn the_schedule_preview_stays_inside_its_card(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(
        cx,
        FixtureWorkspace::crowded(),
        SettingsTab::AutomationRule(0),
    );
    let mut problems = Vec::new();
    let mut _locale = common::LocaleGuard::choose("English");
    for (language, preview_button, preview_prefix, next_prefix) in [
        ("English", "Preview", "Preview: ", "Next: "),
        ("Deutsch", "Vorschau", "Vorschau: ", "Als Nächstes: "),
    ] {
        _locale.set(language);
        common::show_settings(&shell, cx, SettingsTab::AutomationRule(0));
        click(cx, preview_button);
        cx.run_until_parked();
        let items = laid_out(cx);
        assert!(
            items
                .iter()
                .any(|(label, _)| label.starts_with(preview_prefix) && label.contains(next_prefix)),
            "missing preview line for {language} ({preview_prefix:?} containing {next_prefix:?}); found: {:?}",
            items
                .iter()
                .map(|(label, _)| label.as_str())
                .filter(|label| label.starts_with(preview_prefix))
                .collect::<Vec<_>>()
        );
        for width in [1440.0, MINIMUM_WINDOW.0] {
            cx.simulate_resize(size(px(width), px(9000.0)));
            problems.extend(common::containment_problems(
                cx,
                &format!("schedule preview, {language} at {width}"),
            ));
        }
    }
    drop(_locale);
    assert!(problems.is_empty(), "{problems:#?}");
}

#[gpui::test]
fn automation_draft_and_simulation_fit_scaled_and_translated_cards(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::crowded(), SettingsTab::Appearance);
    click(cx, "Size: 150%");
    let mut problems = Vec::new();
    for (language, create, pin, simulate) in [
        (
            "English",
            "New automation",
            "Auto (let Orbist decide), on",
            "Simulate",
        ),
        (
            "Deutsch",
            "Neue Automatisierung",
            "Automatisch (Orbist entscheidet), ein",
            "Simulieren",
        ),
    ] {
        orbist_desktop::locale::choose(language);
        common::show_settings(&shell, cx, SettingsTab::Automation);
        cx.simulate_resize(size(px(1440.0), px(9000.0)));
        click(cx, create);
        click(cx, pin);
        click(cx, simulate);
        for width in [1440.0, MINIMUM_WINDOW.0] {
            cx.simulate_resize(size(px(width), px(9000.0)));
            problems.extend(common::containment_problems(
                cx,
                &format!("Automation draft, {language} at {width}, 150%"),
            ));
        }
    }
    orbist_desktop::locale::choose("English");
    assert!(problems.is_empty(), "{problems:#?}");
}

#[gpui::test]
fn automation_default_branch_stays_inline_and_contained(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(
        cx,
        FixtureWorkspace::every_state(),
        SettingsTab::AutomationRule(4),
    );
    let mut problems = Vec::new();
    for (scale_label, scaled) in [("100%", false), ("150%", true)] {
        if scaled {
            common::show_settings(&shell, cx, SettingsTab::Appearance);
            click(cx, "Size: 150%");
            common::show_settings(&shell, cx, SettingsTab::AutomationRule(4));
        }
        cx.simulate_resize(size(px(1280.0), px(2200.0)));
        cx.run_until_parked();
        problems.extend(common::containment_problems(
            cx,
            &format!("Automation rule default branch at {scale_label}"),
        ));
        let items = laid_out(cx);
        let branch_label = cx
            .debug_bounds("automation-default-branch")
            .expect("Default branch label");
        let branch_value = items
            .iter()
            .find(|(label, _)| label == "text:main")
            .map(|(_, bounds)| *bounds)
            .expect("main branch value");
        let label_cy = f32::from(branch_label.origin.y + branch_label.size.height / 2.0);
        let value_cy = f32::from(branch_value.origin.y + branch_value.size.height / 2.0);
        assert!(
            (label_cy - value_cy).abs() <= 6.0,
            "Default branch and main wrapped onto different lines at {scale_label}: label={branch_label:?}, value={branch_value:?}"
        );
        assert!(
            branch_value.origin.x >= branch_label.origin.x + branch_label.size.width,
            "main overlaps Default branch at {scale_label}: label={branch_label:?}, value={branch_value:?}"
        );
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[gpui::test]
fn automation_minutes_between_runs_stays_inline_and_contained(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(
        cx,
        FixtureWorkspace::every_state(),
        SettingsTab::AutomationRule(4),
    );
    common::show_settings(&shell, cx, SettingsTab::Appearance);
    click(cx, "Size: 150%");
    let mut problems = Vec::new();
    for (label_text, lang) in [("150% English", "English"), ("150% Deutsch", "Deutsch")] {
        orbist_desktop::locale::choose(lang);
        common::show_settings(&shell, cx, SettingsTab::AutomationRule(4));
        cx.simulate_resize(size(px(1280.0), px(2200.0)));
        cx.run_until_parked();
        problems.extend(common::containment_problems(
            cx,
            &format!("Automation rule minutes between runs at {label_text}"),
        ));
        let items = laid_out(cx);
        let expected_label = if lang == "Deutsch" {
            "Minuten zwischen den Läufen"
        } else {
            "Minutes between runs"
        };
        let minutes_label = cx
            .debug_bounds("automation-minutes-between-runs")
            .expect("minutes between runs label");
        let minutes_field = items
            .iter()
            .find(|(label, _)| label == expected_label)
            .map(|(_, bounds)| *bounds)
            .expect("minutes between runs field");
        let label_cy = f32::from(minutes_label.origin.y + minutes_label.size.height / 2.0);
        let field_cy = f32::from(minutes_field.origin.y + minutes_field.size.height / 2.0);
        assert!(
            (label_cy - field_cy).abs() <= 6.0,
            "Minutes between runs label and field wrapped onto different lines ({label_text}): label={minutes_label:?}, field={minutes_field:?}"
        );
        assert!(
            minutes_field.origin.x >= minutes_label.origin.x + minutes_label.size.width,
            "Minutes between runs field overlaps label ({label_text}): label={minutes_label:?}, field={minutes_field:?}"
        );
    }
    orbist_desktop::locale::choose("English");
    assert!(problems.is_empty(), "{problems:#?}");
}

#[gpui::test]
fn german_integration_summary_keeps_the_count_and_target_readable(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::crowded(), SettingsTab::Appearance);
    click(cx, "Size: 150%");
    orbist_desktop::locale::choose("Deutsch");
    common::show_settings(&shell, cx, SettingsTab::Integrations);
    cx.simulate_resize(size(px(1000.0), px(4000.0)));
    let items = laid_out(cx);
    let problems = common::containment_problems(cx, "German integrations");
    let right = cx.debug_bounds("settings-column").unwrap().right();
    for name in ["mcp-files", "Google", "Team search"] {
        let action = items
            .iter()
            .find(|(label, _)| label == &format!("{name}: Aktionen"))
            .unwrap()
            .1;
        assert!(
            right - action.right() < px(48.0),
            "{name} {action:?} {right:?}"
        );
    }
    orbist_desktop::locale::choose("English");
    assert_eq!(problems, Vec::<String>::new());
    assert!(
        items
            .iter()
            .any(|(text, bounds)| text == "text:3 von 5" && bounds.size.height < px(40.0))
    );
    assert!(
        items
            .iter()
            .any(|(text, bounds)| text.contains("home-server")
                && text.starts_with("text:")
                && bounds.size.width >= px(320.0))
    );
}

#[gpui::test]
fn german_keyboard_help_and_search_fit_at_large_scale(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Appearance);
    click(cx, "Size: 150%");
    let _locale = common::LocaleGuard::choose("Deutsch");
    common::show_settings(&shell, cx, SettingsTab::Keyboard);
    cx.simulate_resize(size(px(1540.0), px(1500.0)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let help = cx.debug_bounds("talk-shortcut-help");
    let column = cx.debug_bounds("settings-column");
    let search = cx.debug_bounds("Eine Einstellung finden");
    drop(_locale);
    assert!(
        help.zip(column).is_some_and(
            |(text, area)| text.right() <= area.right() && text.bottom() <= area.bottom()
        )
    );
    assert!(search.is_some_and(|bounds| bounds.size.width >= px(270.0)));
}

#[gpui::test]
fn removal_from_each_device_menu_and_detail_requires_review(cx: &mut TestAppContext) {
    for (name, detail, confirm) in [
        ("studio-mac", "Health and history", "Confirm retirement"),
        ("iPhone", "Phone details", "Confirm"),
    ] {
        for entry in ["More", detail] {
            let (_shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Devices);
            click(cx, &format!("{name}: {entry}"));
            click(cx, &format!("{name}: Remove"));
            assert_seen(cx, &["Review removal"]);
            let button = format!("{name}: {confirm}");
            assert_seen(cx, &[&button]);
            click(cx, &format!("{name}: Cancel"));
            assert_seen(cx, &[&format!("{name}: Remove")]);
            click(cx, &format!("{name}: Remove"));
            click(cx, &button);
            assert!(!seen(cx, &format!("{name}: More")));
        }
    }
}

#[gpui::test]
fn blocked_retirement_disables_confirm_and_says_what_is_kept(cx: &mut TestAppContext) {
    use orbist_protocol::fleet::{Action, Proposal};
    let workspace = FixtureWorkspace::sample();
    workspace
        .settings_data
        .fleet
        .borrow_mut()
        .proposals
        .push(Proposal {
            id: "studio-mac".into(),
            title: "studio-mac".into(),
            detail: "1 run is still going.".into(),
            blocked: true,
            action: Action::Retire {
                worker: orbist_protocol::NodeKey("studio-mac".into()),
            },
        });
    let (_shell, cx) = open_settings(cx, workspace, SettingsTab::Devices);
    click(cx, "studio-mac: More");
    click(cx, "studio-mac: Remove");
    assert_seen(cx, &["studio-mac: Confirm retirement, Disabled"]);
    assert!(!seen(cx, "studio-mac: Confirm retirement"));
    let reason = "text:Revokes this computer and stops placing work on it. Its files, sign-ins and past runs are kept; nothing on it is wiped. 1 run is still going.";
    assert!(
        laid_out(cx).iter().any(|(label, _)| label == reason),
        "the review says what is kept and why Confirm is disabled"
    );
}

#[gpui::test]
fn health_actions_follow_confirmed_drain_and_connectivity(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::DeviceHealth(1));
    assert!(!seen(cx, "Resume"));
    click(cx, "Drain");
    click(cx, "Confirm");
    assert!(!seen(cx, "Drain"));
    click(cx, "Resume");
    click(cx, "Confirm");
    assert!(seen(cx, "Drain"));
    click(cx, "Test connectivity");
    assert!(seen(cx, "studio-mac · Connected"));
}

fn german_workspace() -> FixtureWorkspace {
    let workspace = FixtureWorkspace::sample();
    let mut appearance =
        orbist_desktop::sources::AppearanceSource::appearance(&workspace.settings_data);
    "Deutsch".clone_into(&mut appearance.language);
    orbist_desktop::sources::AppearanceSource::set_appearance(&workspace.settings_data, appearance);
    workspace
}

#[gpui::test]
fn failing_phone_removal_translates_known_reason_in_german(cx: &mut TestAppContext) {
    let _locale = common::LocaleGuard::choose("Deutsch");
    let workspace = german_workspace();
    *workspace.settings_data.remove_phone_error.borrow_mut() =
        Some(orbist_protocol::Refusal::StorageUnavailable.to_string());
    let (_shell, cx) = open_settings(cx, workspace, SettingsTab::Devices);
    click(cx, "iPhone: Telefondetails");
    click(cx, "iPhone: Entfernen");
    assert_seen(cx, &["Entfernung prüfen", "iPhone: Bestätigen"]);
    click(cx, "iPhone: Bestätigen");
    assert_seen(
        cx,
        &[
            "Entfernung prüfen",
            "iPhone: Bestätigen",
            "Die Zentrale konnte das Entfernen dieses Telefons nicht speichern.",
        ],
    );
    assert!(!seen(cx, "the home could not record the change"));
}

#[gpui::test]
fn failing_phone_removal_translates_unknown_reason_in_german(cx: &mut TestAppContext) {
    let _locale = common::LocaleGuard::choose("Deutsch");
    let workspace = german_workspace();
    *workspace.settings_data.remove_phone_error.borrow_mut() = Some("disk exploded".to_owned());
    let (_shell, cx) = open_settings(cx, workspace, SettingsTab::Devices);
    click(cx, "iPhone: Telefondetails");
    click(cx, "iPhone: Entfernen");
    click(cx, "iPhone: Bestätigen");
    assert_seen(
        cx,
        &[
            "Entfernung prüfen",
            "iPhone: Bestätigen",
            "Dieses Telefon konnte nicht entfernt werden. Erneut versuchen.",
        ],
    );
    assert!(!seen(cx, "disk exploded"));
}

#[gpui::test]
fn removing_already_gone_phone_reports_it_in_german(cx: &mut TestAppContext) {
    let _locale = common::LocaleGuard::choose("Deutsch");
    let workspace = german_workspace();
    *workspace.settings_data.remove_phone_error.borrow_mut() = Some("unknown phone".to_owned());
    let (_shell, cx) = open_settings(cx, workspace, SettingsTab::Devices);
    click(cx, "iPhone: Telefondetails");
    click(cx, "iPhone: Entfernen");
    click(cx, "iPhone: Bestätigen");
    assert_seen(cx, &["Dieses Telefon wurde bereits entfernt."]);
}

#[gpui::test]
fn settings_search_shows_icon_hint_and_focuses_on_slash(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::General);
    assert_seen(cx, &["Find a setting"]);
    let items = laid_out(cx);
    assert!(
        items
            .iter()
            .any(|(label, _)| label.starts_with("glyph:search")),
        "settings search should show the search icon"
    );
    common::tab_to(cx, "General");
    common::press(cx, "/");
    cx.simulate_keystrokes("dev");
    cx.run_until_parked();
    assert_seen(cx, &["Devices"]);
    assert!(!seen(cx, "Appearance"));
}

#[gpui::test]
fn slash_in_text_fields_stays_character(cx: &mut TestAppContext) {
    let _locale = common::LocaleGuard::choose("English");
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    cx.simulate_keystrokes("/");
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |shell, cx| shell.composer_text(cx)),
        "/",
        "composer should receive '/' as text"
    );

    common::show_settings(&shell, cx, SettingsTab::General);
    click(cx, "Find a setting");
    cx.simulate_keystrokes("/");
    cx.run_until_parked();
    assert!(
        laid_out(cx)
            .iter()
            .any(|(label, _)| label == "text:No matching pages. Try another search."),
        "typing '/' in settings search should insert '/' and show no matching pages"
    );

    common::show_settings(&shell, cx, SettingsTab::Keyboard);
    click(cx, "Search keys");
    cx.simulate_keystrokes("/");
    cx.run_until_parked();
    assert!(
        laid_out(cx)
            .iter()
            .any(|(label, _)| label == "text:No matching shortcuts. Try another search."),
        "typing '/' in Search keys should insert '/' and show no matching shortcuts"
    );
}

#[gpui::test]
fn automation_n_ignores_text_fields_and_acts_on_button_focus(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::sample();
    let initial_rules = workspace.settings_data.rules().len();
    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Automation);
    click(cx, "Search automations");
    cx.simulate_keystrokes("n");
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().rules().len()),
        initial_rules,
        "typing 'n' inside a text field must not create a rule"
    );

    assert!(!seen(cx, "Save draft"), "typing 'n' must not open a draft");

    common::tab_to(cx, "Automation");
    common::press(cx, "n");
    cx.run_until_parked();
    assert!(seen(cx, "Save draft"), "'n' on a button opens a draft");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().rules().len()),
        initial_rules,
        "an unsaved draft is not a rule yet"
    );
}

#[gpui::test]
fn tab_scrolls_import_checkbox_into_view(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::sample();
    *workspace.settings_data.import_preview.borrow_mut() = Some(serde_json::json!({
        "warning": "Review carefully.",
        "files": ["a.md", "b.md", "c.md", "d.md", "e.md", "f.md", "g.md"],
        "profiles": ["default"],
        "tools": {"codex": "1.0"},
        "omitted": 1
    }));
    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Projects);
    click(cx, "Import agent-home: Mixed local installation");
    click(cx, "Preview");
    cx.simulate_resize(size(px(1000.0), px(700.0)));
    cx.run_until_parked();
    common::tab_to(cx, "I understand the privacy risks");
    let (_, bounds) = focused_bounds(cx).expect("import checkbox bounds");
    let (_, viewport) = shell.read_with(cx, |shell, _| shell.settings_scroll_state());
    assert!(
        bounds.top() >= viewport.top() - px(1.0) && bounds.bottom() <= viewport.bottom() + px(1.0),
        "import checkbox {bounds:?} should be inside viewport {viewport:?}"
    );
}

#[gpui::test]
fn tab_scrolls_appearance_with_theme_builder_open(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Appearance);
    click(cx, "Theme: Make my own");
    cx.simulate_resize(size(px(1000.0), px(700.0)));
    cx.run_until_parked();
    common::tab_to(cx, "Ask a crewmate to edit this theme");
    let (_, bounds) = focused_bounds(cx).expect("theme builder button bounds");
    let (_, viewport) = shell.read_with(cx, |shell, _| shell.settings_scroll_state());
    assert!(
        bounds.top() >= viewport.top() - px(1.0) && bounds.bottom() <= viewport.bottom() + px(1.0),
        "theme builder action {bounds:?} should be inside viewport {viewport:?}"
    );
}

fn focused_bounds(
    cx: &mut gpui::VisualTestContext,
) -> Option<(String, gpui::Bounds<gpui::Pixels>)> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let tree = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("accessibility tree");
    let tree: serde_json::Value = serde_json::from_str(&tree).expect("valid tree");
    let id = tree["gpui_focus"].as_str()?;
    let label = tree["nodes"][id]["aria"]["label"].as_str()?;
    let selector: &'static str = Box::leak(label.to_owned().into_boxed_str());
    cx.debug_bounds(selector)
        .map(|bounds| (label.to_owned(), bounds))
}

#[gpui::test]
fn tab_scrolls_focused_control_into_view_on_devices_and_appearance(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Devices);
    cx.simulate_resize(size(px(1440.0), px(900.0)));
    common::tab_to(cx, "Advanced");
    common::press(cx, "enter");
    cx.run_until_parked();
    for (width, height) in [(1440.0, 900.0), (1000.0, 700.0)] {
        for scale in [100, 150] {
            common::show_settings(&shell, cx, SettingsTab::Appearance);
            cx.simulate_resize(size(px(1440.0), px(2400.0)));
            click(cx, &format!("Size: {scale}%"));
            for tab in [SettingsTab::Devices, SettingsTab::Appearance] {
                common::show_settings(&shell, cx, tab);
                cx.simulate_resize(size(px(width), px(height)));
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));

                let mut saw_scroll_down = false;
                let mut saw_unchanged_when_visible = false;
                for _ in 0..80 {
                    let (before_offset, viewport) =
                        shell.read_with(cx, |shell, _| shell.settings_scroll_state());
                    common::press(cx, "tab");
                    let Some((label, bounds)) = focused_bounds(cx) else {
                        continue;
                    };
                    let (after_offset, _) =
                        shell.read_with(cx, |shell, _| shell.settings_scroll_state());
                    let in_viewport = bounds.top() >= viewport.top() - px(1.0)
                        && bounds.bottom() <= viewport.bottom() + px(1.0);
                    if bounds.top() >= viewport.top()
                        && bounds.bottom() <= viewport.bottom()
                        && before_offset == after_offset
                    {
                        saw_unchanged_when_visible = true;
                    }
                    if after_offset.y < before_offset.y {
                        saw_scroll_down = true;
                        assert!(
                            in_viewport,
                            "{tab:?} {width}x{height} {scale}%: Tab to {label:?} scrolled to {bounds:?} outside {viewport:?}"
                        );
                    }
                }
                assert!(
                    saw_unchanged_when_visible,
                    "{tab:?} {width}x{height} {scale}%: expected visible focus not to move scroll"
                );
                assert!(
                    saw_scroll_down,
                    "{tab:?} {width}x{height} {scale}%: expected Tab to scroll down"
                );

                let mut saw_scroll_up = false;
                for _ in 0..80 {
                    let (before_offset, viewport) =
                        shell.read_with(cx, |shell, _| shell.settings_scroll_state());
                    common::press(cx, "shift-tab");
                    let Some((label, bounds)) = focused_bounds(cx) else {
                        continue;
                    };
                    let (after_offset, _) =
                        shell.read_with(cx, |shell, _| shell.settings_scroll_state());
                    if after_offset.y > before_offset.y {
                        saw_scroll_up = true;
                        assert!(
                            bounds.top() >= viewport.top() - px(1.0)
                                && bounds.bottom() <= viewport.bottom() + px(1.0),
                            "{tab:?} {width}x{height} {scale}%: Shift+Tab to {label:?} left bounds {bounds:?} outside {viewport:?}"
                        );
                    }
                }
                assert!(
                    saw_scroll_up,
                    "{tab:?} {width}x{height} {scale}%: expected Shift+Tab to scroll back up"
                );
            }
        }
    }
}

#[gpui::test]
fn local_connections_show_no_device_error(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::crowded(), SettingsTab::Integrations);
    for tab in [SettingsTab::Integrations, SettingsTab::Secrets] {
        common::show_settings(&shell, cx, tab);
        assert!(!seen(cx, "Retry"));
        assert!(
            !laid_out(cx)
                .iter()
                .any(|(label, _)| label.contains("unsupported"))
        );
    }
    assert_seen(cx, &["Credential reference: Automatic"]);
}

#[gpui::test]
fn german_connection_metadata_uses_local_labels(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::crowded(), SettingsTab::Secrets);
    orbist_desktop::locale::choose("Deutsch");
    common::show_settings(&shell, cx, SettingsTab::Secrets);
    assert_seen(
        cx,
        &[
            "NPM_TOKEN: codex darf es für FM3K-121 verwenden",
            "OPENAI_API_KEY: nicht verwendet",
        ],
    );
    assert_seen(cx, &["Schlüsselbund: Systemschlüsselbund · entsperrt"]);
    click(cx, "NPM_TOKEN: Zugriff beenden");
    assert_seen(
        cx,
        &[
            "Zugriff für NPM_TOKEN beenden? Betroffene Verwendung: codex darf es für FM3K-121 verwenden",
        ],
    );
    click(cx, "NPM_TOKEN: Beenden des Zugriffs abbrechen");
    click(cx, "NPM_TOKEN: Ersetzen");
    assert_seen(
        cx,
        &["NPM_TOKEN ersetzen? Betroffene Nutzung: codex darf es für FM3K-121 verwenden"],
    );
    common::show_settings(&shell, cx, SettingsTab::Integrations);
    click(cx, "GitHub: Aktionen");
    assert_seen(cx, &["Repositorys lesen: immer erlaubt"]);
    click(cx, "mcp-files: Aktionen");
    assert_seen(cx, &["List files: immer erlaubt"]);
    orbist_desktop::locale::choose("English");
}

#[gpui::test]
fn unlocked_secret_form_follows_status_card(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::crowded(), SettingsTab::Secrets);
    let status = cx
        .debug_bounds("Keyring: system keyring · unlocked")
        .unwrap();
    let add = cx.debug_bounds("Add secret").unwrap();
    assert!(add.top() - status.bottom() < px(48.0), "{status:?} {add:?}");
}
