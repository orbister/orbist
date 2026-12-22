mod common;

use common::{assert_seen, click, open_settings, show_settings};
use gpui::TestAppContext;
use orbist_desktop::deck::CardSize;
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::model::Workspace;
use orbist_desktop::pages::SettingsTab;
use orbist_desktop::theme;
use orbist_desktop::themes;

#[gpui::test]
fn the_chosen_card_size_font_and_style_are_applied(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Appearance);
    assert_eq!(theme::sans(), "Space Grotesk");
    click(cx, "Default card size: Wide");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.deck().size()),
        CardSize::Wide
    );
    click(cx, "App font: Change");
    assert_eq!(theme::sans(), ".SystemUIFont");
    click(cx, "Reading font: Change");
    assert_eq!(theme::reading(), "Source Serif 4");
    click(cx, "Code font: Change");
    assert_eq!(theme::mono(), "Fira Code");
    let before = theme::void();
    click(cx, "Style: Change");
    assert_ne!(theme::void(), before);
    show_settings(&shell, cx, SettingsTab::Appearance);
    assert_eq!(theme::mono(), "Fira Code");
}

#[gpui::test]
fn undo_visual_change_keeps_unrelated_preferences(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Appearance);
    click(cx, "App font: Change");
    click(cx, "Reduce motion, off");
    common::tab_to(cx, "Undo appearance change");
    common::press(cx, "enter");
    let appearance = shell.read_with(cx, |shell, _| shell.sources().appearance());
    assert_eq!(appearance.app_font, 0);
    assert!(appearance.reduced_motion);
}

#[gpui::test]
fn restore_defaults_is_reversible_and_keeps_language_and_sound(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Appearance);
    click(cx, "Theme: Tokyo Night");
    click(cx, "Size: 125%");
    click(cx, "App font: Change");
    click(cx, "Volume: More");
    let before_reset = shell.read_with(cx, |shell, _| shell.sources().appearance());
    assert_eq!(before_reset.theme, 2);
    assert_eq!(before_reset.scale, 125);
    assert_eq!(before_reset.app_font, 1);

    click(cx, "Restore defaults");
    let reset = shell.read_with(cx, |shell, _| shell.sources().appearance());
    assert_eq!(reset.theme, 0);
    assert_eq!(reset.scale, 100);
    assert_eq!(reset.app_font, 0);
    assert_eq!(reset.language, before_reset.language);
    assert_eq!(reset.volume, before_reset.volume);

    click(cx, "Undo appearance change");
    let restored = shell.read_with(cx, |shell, _| shell.sources().appearance());
    assert_eq!(restored.theme, 2);
    assert_eq!(restored.scale, 125);
    assert_eq!(restored.app_font, 1);
    assert_eq!(restored.volume, before_reset.volume);
    theme::set_light(false);
}

#[gpui::test]
fn make_my_own_opens_builder_saves_reloads_and_warns_without_account(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().expect("tempdir");
    let dir = temp.path().to_path_buf();
    let workspace = FixtureWorkspace::sample();
    workspace.settings_data.clear_accounts();
    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Appearance);
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.set_themes_dir(dir.clone(), window, cx);
        });
    });

    click(cx, "Theme: Tokyo Night");
    click(cx, "Theme: Make my own");
    assert_seen(
        cx,
        &[
            "Create custom theme",
            "Live preview",
            "Save theme",
            "Ask a crewmate to edit this theme",
        ],
    );

    click(cx, "Ask a crewmate to edit this theme");
    assert_seen(
        cx,
        &["Connect an account in Intelligence → Accounts to ask a crewmate."],
    );

    click(cx, "Save theme");
    let saved_path = dir.join("my-theme.toml");
    assert!(saved_path.is_file(), "custom theme file should be written");
    let saved = shell.read_with(cx, |shell, _| shell.sources().appearance());
    assert_eq!(saved.custom_theme.as_deref(), Some("my-theme"));

    std::fs::write(&saved_path, "background = bad-toml").expect("corrupt theme file");
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.reload_themes(window, cx);
        });
        window.draw(cx).clear(cx);
    });
    assert_eq!(theme::active_palette(), themes::DARK_PALETTE);
    theme::set_light(false);
}

#[cfg(unix)]
#[gpui::test]
fn custom_theme_survives_restart(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().expect("tempdir");
    let themes_dir = temp.path().join("themes");
    let expected_palette = {
        let served =
            common::served::Served::new(temp.path(), orbist_engine::execution::Programs::none());
        let (shell, cx) = common::open_with(
            cx,
            std::rc::Rc::new(orbist_desktop::live::LiveWorkspace::new(
                std::rc::Rc::clone(&served),
            )),
        );
        common::press(cx, "enter");
        show_settings(&shell, cx, SettingsTab::Appearance);
        cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2400.0)));
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.set_themes_dir(themes_dir.clone(), window, cx);
            });
        });

        click(cx, "Theme: Tokyo Night");
        click(cx, "Theme: Make my own");
        click(cx, "Save theme");
        assert!(themes_dir.join("my-theme.toml").is_file());

        let saved = shell.read_with(cx, |shell, _| shell.sources().appearance());
        assert_eq!(saved.custom_theme.as_deref(), Some("my-theme"));
        let palette = theme::active_palette();
        assert_ne!(palette, themes::DARK_PALETTE);
        served.settle();
        drop(shell);
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
        palette
    };
    cx.run_until_parked();

    theme::set_light(false);
    assert_eq!(theme::active_palette(), themes::DARK_PALETTE);

    let reopened =
        common::served::Served::new(temp.path(), orbist_engine::execution::Programs::none());
    let (shell, cx) = common::open_with(
        cx,
        std::rc::Rc::new(orbist_desktop::live::LiveWorkspace::new(
            std::rc::Rc::clone(&reopened),
        )),
    );
    show_settings(&shell, cx, SettingsTab::Appearance);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2400.0)));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.set_themes_dir(themes_dir, window, cx);
        });
        window.draw(cx).clear(cx);
    });
    let loaded = shell.read_with(cx, |shell, _| shell.sources().appearance());
    assert_eq!(loaded.custom_theme.as_deref(), Some("my-theme"));
    assert_eq!(theme::active_palette(), expected_palette);
    assert_seen(cx, &["Theme: My Theme"]);
    theme::set_light(false);
}

#[track_caller]
fn assert_text_seen(cx: &mut gpui::VisualTestContext, lines: &[&str]) {
    let items = common::laid_out(cx);
    for line in lines {
        let key = format!("text:{line}");
        assert!(
            items.iter().any(|(label, _)| label == &key),
            "missing rendered text {line:?}"
        );
    }
}

const START_OVER_HINTS: [&str; 4] = [
    "Erases saved task attempts. Keeps settings, other service data, history and project folders.",
    "Erases engine state, attempts, requests, approvals, effects and checkpoints. Keeps desktop settings, devices, credentials, history and project folders.",
    "Erases local data, settings, traces, checkout leases, Orbist credentials and autostart, then quits. Keeps projects, checkouts and provider logins.",
    "Erases local data, settings, traces, checkout leases, Orbist credentials, autostart, app, launcher and icons, then quits. Keeps projects, checkouts and provider logins.",
];

#[gpui::test]
fn general_shows_confirmation_preference_and_groups_local_settings(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::General);
    assert_seen(
        cx,
        &[
            "Everyday",
            "Working files",
            "Confirmations",
            "Ask before restarting while work runs, on",
            "On this computer",
            "Dictation",
            "Updates",
            "Start over",
        ],
    );
    assert_text_seen(cx, &START_OVER_HINTS);
    let confirmations = cx
        .debug_bounds("Confirmations")
        .or_else(|| cx.debug_bounds("section-Confirmations"))
        .expect("Confirmations heading");
    let local_group = cx
        .debug_bounds("On this computer")
        .expect("On this computer heading");
    let dictation = cx
        .debug_bounds("Dictation")
        .or_else(|| cx.debug_bounds("section-Dictation"))
        .expect("Dictation heading");
    assert!(confirmations.origin.y < local_group.origin.y);
    assert!(local_group.origin.y < dictation.origin.y);

    click(cx, "Ask before restarting while work runs, on");
    assert_seen(cx, &["Ask before restarting while work runs, off"]);
    assert!(!shell.read_with(cx, |shell, _| {
        shell.sources().general().confirm_before_retry
    }));
}

#[gpui::test]
fn start_over_rows_match_their_erased_scopes(cx: &mut TestAppContext) {
    assert_eq!(
        orbist_desktop::pages::RESET_SCOPES_TEXT,
        orbist_desktop::pages::RESET_SCOPES.join(", ")
    );
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::General);
    assert_text_seen(cx, &START_OVER_HINTS);
    click(cx, "Delete all local data: Delete");
    let expected_scope = format!("Scope: {}", orbist_desktop::pages::RESET_SCOPES.join(", "));
    assert_seen(
        cx,
        &[
            "Delete all local data?",
            "Removes engine state, attempts, requests, approvals, effects and checkpoints on this computer. Desktop settings, devices, credentials, history and project folders are kept.",
            &expected_scope,
        ],
    );
    for scope in orbist_desktop::pages::RESET_SCOPES {
        assert!(
            expected_scope.contains(scope),
            "confirmation scope missing {scope}: {expected_scope}"
        );
    }
    assert!(
        !orbist_desktop::pages::RESET_SCOPES.contains(&"log")
            && !orbist_desktop::pages::RESET_SCOPES.contains(&"devices")
            && !orbist_desktop::pages::RESET_SCOPES.contains(&"credentials"),
        "kept scopes must not be erased by Reset"
    );
    click(cx, "Cancel");
}

struct PausingService {
    inner: FixtureWorkspace,
    retries: std::cell::Cell<usize>,
}

impl Workspace for PausingService {
    fn first_mates(&self) -> &[orbist_desktop::model::FirstMate] {
        self.inner.first_mates()
    }
    fn quotas(&self) -> &[orbist_desktop::model::Quota] {
        self.inner.quotas()
    }
    fn computer(&self) -> &str {
        self.inner.computer()
    }
    fn needs_first_run(&self) -> bool {
        self.inner.needs_first_run()
    }
    fn sources(&self) -> &dyn orbist_desktop::sources::SettingsSources {
        self.inner.sources()
    }
    fn service(&self) -> Option<orbist_desktop::model::ServiceNotice> {
        Some(orbist_desktop::model::ServiceNotice {
            text: "Service needs a restart.".to_owned(),
            retry: true,
            reconnect: false,
            pauses: vec!["Fix CI".to_owned()],
        })
    }
    fn retry_service(&self) {
        self.retries.set(self.retries.get() + 1);
    }
}

#[gpui::test]
fn confirm_before_retry_controls_restart_prompt(cx: &mut TestAppContext) {
    let workspace = std::rc::Rc::new(PausingService {
        inner: FixtureWorkspace::sample(),
        retries: std::cell::Cell::new(0),
    });
    let (shell, cx) = common::open_with(cx, workspace.clone());
    show_settings(&shell, cx, SettingsTab::General);

    cx.update(|_, cx| shell.update(cx, orbist_desktop::ui::Shell::retry_service));
    cx.run_until_parked();
    assert_eq!(workspace.retries.get(), 0);
    assert_seen(cx, &["Pause and retry", "Keep running"]);
    click(cx, "Keep running");

    click(cx, "Ask before restarting while work runs, on");
    assert!(!shell.read_with(cx, |shell, _| {
        shell.sources().general().confirm_before_retry
    }));
    cx.update(|_, cx| shell.update(cx, orbist_desktop::ui::Shell::retry_service));
    cx.run_until_parked();
    assert_eq!(workspace.retries.get(), 1);
    assert!(!common::seen(cx, "Pause and retry"));
}

#[allow(clippy::expect_used)]
fn assert_dictation_rows_fit(
    cx: &mut gpui::VisualTestContext,
    general_column: gpui::Bounds<gpui::Pixels>,
    font_scale: f32,
) {
    let single_line_dictation = gpui::px(14.0 * font_scale * 1.8);
    let mut input_row_height = gpui::px(0.0);
    for index in 0..3 {
        let row_sel: &'static str = Box::leak(format!("dictation-row-{index}").into_boxed_str());
        let label_sel: &'static str =
            Box::leak(format!("dictation-label-{index}").into_boxed_str());
        let input_sel: &'static str =
            Box::leak(format!("dictation-input-{index}").into_boxed_str());
        let row = cx.debug_bounds(row_sel).expect(row_sel);
        let label = cx.debug_bounds(label_sel).expect(label_sel);
        let input = cx.debug_bounds(input_sel).expect(input_sel);
        input_row_height = input_row_height.max(row.size.height);
        assert!(
            row.left() >= general_column.left() && row.right() <= general_column.right(),
            "{row_sel} overflows settings column: row={row:?} column={general_column:?}"
        );
        assert!(
            label.top() >= row.top()
                && label.bottom() <= row.bottom()
                && input.top() >= row.top()
                && input.bottom() <= row.bottom(),
            "{row_sel} fails to contain label/input: row={row:?} label={label:?} input={input:?}"
        );
        assert!(
            label.left() >= general_column.left() && input.right() <= general_column.right(),
            "{label_sel}/{input_sel} overflows settings column: label={label:?} input={input:?} column={general_column:?}"
        );
        assert!(
            label.size.height <= single_line_dictation,
            "{label_sel} wrapped onto multiple lines at 150% German: {label:?} (max {single_line_dictation:?})"
        );
        assert!(
            label.right() <= input.left() + gpui::px(1.0),
            "{label_sel} overlaps {input_sel}: label={label:?} input={input:?}"
        );
    }
    let verify_row = cx
        .debug_bounds("dictation-verify-row")
        .expect("dictation-verify-row");
    assert!(
        verify_row.size.height > gpui::px(0.0)
            && verify_row.size.height <= input_row_height
            && verify_row.left() >= general_column.left()
            && verify_row.right() <= general_column.right(),
        "dictation-verify-row should follow shared row style and fit column: {verify_row:?} input_row_height={input_row_height:?} column={general_column:?}"
    );
}

#[gpui::test]
fn appearance_and_general_fit_long_locale_and_150_scale(cx: &mut TestAppContext) {
    let _locale = common::LocaleGuard::choose("Deutsch");
    let workspace = FixtureWorkspace::crowded();
    let mut appearance = workspace.sources().appearance();
    "Deutsch".clone_into(&mut appearance.language);
    workspace.sources().set_appearance(appearance);

    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Appearance);
    click(cx, "Größe: 150%");
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert_seen(
        cx,
        &[
            "Darstellung: Dunkel",
            "Darstellung: Hell",
            "Standardgröße der Karten: Üblich",
        ],
    );
    let column = cx.debug_bounds("settings-column").expect("settings column");
    let undo = cx
        .debug_bounds("undo-appearance")
        .expect("undo-appearance button should show after changing size");
    assert!(
        undo.left() >= column.left() && undo.right() <= column.right(),
        "undo button overflows settings column: undo={undo:?} column={column:?}"
    );
    let font_scale = cx.update(|window, _| f32::from(window.rem_size()) / 16.0);
    let single_line_button = gpui::px(12.5 * font_scale * 1.8 + 10.0);
    assert!(
        undo.size.height <= single_line_button,
        "undo button wrapped onto multiple lines at 150% German: {undo:?} (max {single_line_button:?})"
    );

    show_settings(&shell, cx, SettingsTab::General);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let general_column = cx.debug_bounds("settings-column").expect("general column");
    assert!(general_column.size.width > gpui::px(0.0));
    assert_dictation_rows_fit(cx, general_column, font_scale);

    let duration_label = cx
        .debug_bounds("working-files-duration-label")
        .expect("working-files-duration-label");
    let segmented = cx
        .debug_bounds("working-files-duration-segmented")
        .expect("working-files-duration-segmented");
    let single_line_duration = gpui::px(14.0 * font_scale * 1.8);
    assert!(
        duration_label.left() >= general_column.left()
            && duration_label.right() <= general_column.right()
            && segmented.right() <= general_column.right(),
        "working files duration row overflows column: label={duration_label:?} segmented={segmented:?} column={general_column:?}"
    );
    assert!(
        duration_label.size.height <= single_line_duration,
        "working-files-duration-label wrapped onto multiple lines at 150% German: {duration_label:?} (max {single_line_duration:?})"
    );
    assert!(
        cx.debug_bounds("working-files-duration-value").is_none(),
        "redundant retention value should not render beside the segmented control"
    );

    drop(_locale);
    theme::set_light(false);
}
