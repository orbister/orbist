mod common;

use common::{assert_seen, bounds_of, click, laid_out, open, open_settings, press};
use gpui::{TestAppContext, px};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::locale::{LOCALES, choose, shown};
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
        for key in ["Device", "Cloud · Claude", "Cloud · Codex"] {
            let label = shown(key);
            let text = bounds_of(&items, &format!("text:{label}"));
            assert!(
                text.size.width > px(0.0) && text.size.height > px(0.0),
                "expected visible placement label {label:?} in {language}"
            );
            assert!(
                text.top() >= waiting.bottom(),
                "placement label {label:?} ({text:?}) overlapped waiting badge ({waiting:?}) in {language}"
            );
            assert!(
                text.bottom() <= talk.top(),
                "placement label {label:?} ({text:?}) overlapped composer ({talk:?}) in {language}"
            );
        }
        let checkout = bounds_of(
            &items,
            &format!("text:{}", shown("Uses configured GitHub checkout")),
        );
        assert!(
            checkout.bottom() <= talk.top(),
            "cloud details overlap composer in {language}"
        );
    }
    choose("English");
}
