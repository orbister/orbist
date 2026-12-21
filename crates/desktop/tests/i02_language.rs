mod common;

use common::{assert_seen, bounds_of, click, laid_out, open, open_settings, press};
use gpui::{TestAppContext, px};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::locale::{LOCALES, choose, fill, shown};
use orbist_desktop::pages::SettingsTab;

#[gpui::test]
fn changing_the_language_translates_the_screen_and_comes_back(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Appearance);
    assert_seen(cx, &["Back to the workspace", "Language: English"]);
    common::tab_to(cx, "Language: Change");
    press(cx, "enter");
    for &(name, code) in LOCALES.iter().skip(1) {
        assert_eq!(&*rust_i18n::locale(), code);
        assert_seen(cx, &[shown("Back to the workspace")]);
        assert_seen(cx, &[&format!("{}: {name}", shown("Language"))]);
        click(cx, shown("Language: Change"));
    }
    assert_eq!(&*rust_i18n::locale(), "en");
    assert_seen(cx, &["Back to the workspace", "Language: English"]);
    click(cx, "Size: 150%");
    let mut problems = Vec::new();
    for language in ["Deutsch", "العربية"] {
        orbist_desktop::locale::choose(language);
        for tab in [
            SettingsTab::Intelligence,
            SettingsTab::Routing,
            SettingsTab::Models,
            SettingsTab::Usage,
            SettingsTab::Limits,
            SettingsTab::General,
            SettingsTab::Appearance,
            SettingsTab::Keyboard,
            SettingsTab::Panels,
            SettingsTab::Projects,
            SettingsTab::ProjectPage(0),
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
        ] {
            common::show_settings(&shell, cx, tab);
            cx.simulate_resize(gpui::size(
                gpui::px(common::MINIMUM_WINDOW.0),
                gpui::px(9000.0),
            ));
            problems.extend(common::containment_problems(
                cx,
                &format!("{tab:?}, {language}, 150%"),
            ));
        }
    }
    orbist_desktop::locale::choose("English");
    assert!(problems.is_empty(), "{problems:#?}");

    let (_shell, cx) = open(cx, FixtureWorkspace::every_state());
    click(cx, "Cloud · Codex");
    for &(language, _) in LOCALES {
        choose(language);
        let items = laid_out(cx);
        let talk = bounds_of(&items, shown("Talk, Alt+M"));
        let waiting = bounds_of(&items, shown("Needs you"));
        let strip = bounds_of(&items, "composer-placement");
        let advice = bounds_of(&items, "placement-advice");
        let group = bounds_of(&items, "placement-choices");
        assert_eq!(
            strip.intersect(&group),
            group,
            "placement choices overflow strip in {language}"
        );
        assert!(
            advice.size.height > px(0.0) && advice.bottom() <= group.top(),
            "placement advice ({advice:?}) overlaps choices ({group:?}) in {language}"
        );
        assert!(
            advice.top() >= waiting.bottom(),
            "placement advice ({advice:?}) overlapped waiting badge ({waiting:?}) in {language}"
        );
        let buttons = ["Device", "Cloud · Claude", "Cloud · Codex"].map(|key| {
            let label = shown(key);
            let button = bounds_of(&items, label);
            let text = bounds_of(&items, &format!("text:{label}"));
            assert!(
                text.size.width > px(0.0) && text.size.height > px(0.0),
                "expected visible placement label {label:?} in {language}"
            );
            assert_eq!(
                button.intersect(&text),
                text,
                "placement text {label:?} overflows button in {language}"
            );
            assert_eq!(
                group.intersect(&button),
                button,
                "placement button {label:?} overflows choice group in {language}"
            );
            assert!(
                text.top() >= waiting.bottom(),
                "placement label {label:?} ({text:?}) overlapped waiting badge ({waiting:?}) in {language}"
            );
            assert!(
                text.bottom() <= talk.top(),
                "placement label {label:?} ({text:?}) overlapped composer ({talk:?}) in {language}"
            );
            button
        });
        for pair in buttons.windows(2) {
            assert_eq!(
                pair[0].top(),
                pair[1].top(),
                "placement buttons wrapped across rows in {language}"
            );
            assert_eq!(
                pair[1].left() - pair[0].right(),
                px(10.0),
                "placement buttons spacing mismatch or overlap in {language}"
            );
        }
        let title = fill(shown("{provider} cloud"), &[("provider", &"Codex")]);
        let verification = fill(shown("{title} · device verification"), &[("title", &title)]);
        let lines = [
            verification,
            shown("provider sandbox · no Orbist hooks").to_owned(),
            shown("Uses configured GitHub checkout").to_owned(),
        ];
        let mut bottom = group.bottom();
        for line in lines {
            let text = bounds_of(&items, &format!("text:{line}"));
            assert!(
                text.size.width > px(0.0) && text.top() >= bottom,
                "cloud detail {line:?} ({text:?}) overlaps previous row in {language}"
            );
            assert!(
                text.size.height < advice.size.height * 1.5,
                "cloud detail {line:?} ({text:?}) wrapped in {language}"
            );
            assert_eq!(
                strip.intersect(&text),
                text,
                "cloud detail {line:?} ({text:?}) overflows strip ({strip:?}) in {language}"
            );
            bottom = text.bottom();
        }
        assert!(
            bottom <= talk.top(),
            "cloud details overlap composer in {language}"
        );
        let hint = shown("Ask your first mate…");
        let hint_bounds = bounds_of(&items, &format!("text:{hint}"));
        let input_bounds = bounds_of(&items, "composer-input");
        assert!(
            hint_bounds.size.width > px(0.0) && hint_bounds.size.height > px(0.0),
            "composer hint missing in {language}"
        );
        assert_eq!(
            input_bounds.intersect(&hint_bounds),
            hint_bounds,
            "composer hint overflows input in {language}"
        );
        let rail_label = format!("{}: 1", shown("Asking you"));
        let rail_bounds = bounds_of(&items, &rail_label);
        assert!(
            rail_bounds.size.width > px(0.0) && rail_bounds.size.height > px(0.0),
            "right rail missing asking group in {language}"
        );
    }
    choose("English");
}
