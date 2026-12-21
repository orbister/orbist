mod common;

use common::{assert_seen, click, open_settings};
use gpui::TestAppContext;
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::pages::SettingsTab;
use orbist_desktop::sources::THEMES;
use orbist_desktop::theme;
use orbist_desktop::themes;

fn luminance(color: gpui::Hsla) -> f32 {
    let rgba = color.to_rgb();
    let linear = |part: f32| {
        if part <= 0.040_45 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgba.r) + 0.7152 * linear(rgba.g) + 0.0722 * linear(rgba.b)
}

fn contrast(one: gpui::Hsla, other: gpui::Hsla) -> f32 {
    let (a, b) = (luminance(one), luminance(other));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn both_palettes_keep_text_readable() {
    for (index, name) in THEMES.iter().take(theme::SYSTEM).enumerate() {
        let palette = themes::built_in_palette(index).expect("every listed theme has a palette");
        theme::set_palette(palette);
        for ground in [theme::void(), theme::raised(), theme::surface()] {
            assert!(
                contrast(theme::text(), ground) >= 7.0,
                "text, theme {name}"
            );
            assert!(
                contrast(theme::muted(), ground) >= 4.5,
                "muted, theme {name}"
            );
            assert!(
                contrast(theme::accent(), ground) >= 3.0,
                "accent, theme {name}"
            );
            assert!(
                contrast(theme::ember(), ground) >= 3.0,
                "ember, theme {name}"
            );
            assert!(
                contrast(theme::lava(), ground) >= 3.0,
                "lava, theme {name}"
            );
        }
    }
    theme::set_light(false);
}

#[test]
fn every_listed_theme_has_a_palette_and_matching_swatches() {
    for (index, name) in THEMES.iter().take(theme::SYSTEM).enumerate() {
        let palette = themes::built_in_palette(index)
            .unwrap_or_else(|| panic!("missing palette for theme {name}"));
        assert_eq!(
            theme::swatches(index),
            Some((palette.void, palette.accent)),
            "swatch mismatch for {name}"
        );
    }
}

#[test]
fn system_follows_the_window() {
    assert!(!theme::light_for(0, true));
    assert!(theme::light_for(1, false));
    assert!(theme::light_for(theme::SYSTEM, true));
    assert!(!theme::light_for(theme::SYSTEM, false));
}

#[gpui::test]
fn choosing_a_theme_repaints(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Appearance);
    assert!(!theme::is_light());
    click(cx, "Theme: Light");
    assert!(theme::is_light());
    assert_seen(cx, &["Theme: System, off"]);
    click(cx, "Theme: Dark");
    assert!(!theme::is_light());
}

#[gpui::test]
fn choosing_each_built_in_theme_applies_a_distinct_palette(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Appearance);
    click(cx, "Theme: Dark");
    let dark = theme::active_palette();
    let mut seen_voids = vec![dark.void];
    let mut seen_accents = vec![dark.accent];
    for (index, name) in THEMES.iter().take(theme::SYSTEM).enumerate().skip(1) {
        click(cx, &format!("Theme: {name}"));
        let applied = theme::active_palette();
        assert_eq!(
            applied,
            themes::built_in_palette(index).expect("palette exists"),
            "{name} did not apply its palette"
        );
        assert_ne!(applied.void, dark.void, "{name} void matches Dark");
        assert_ne!(applied.surface, dark.surface, "{name} surface matches Dark");
        assert_ne!(applied.text, dark.text, "{name} text matches Dark");
        assert_ne!(applied.accent, dark.accent, "{name} accent matches Dark");
        assert_ne!(
            applied.hairline, dark.hairline,
            "{name} hairline matches Dark"
        );
        assert!(
            !seen_voids.contains(&applied.void),
            "{name} shares void color"
        );
        assert!(
            !seen_accents.contains(&applied.accent),
            "{name} shares accent color"
        );
        seen_voids.push(applied.void);
        seen_accents.push(applied.accent);
        let saved = shell.read_with(cx, |shell, _| shell.sources().appearance());
        assert_eq!(saved.theme, index, "{name} saved index mismatch");
        assert_eq!(saved.custom_theme, None, "{name} cleared custom_theme");
    }
    theme::set_light(false);
}

#[test]
fn saved_theme_index_keeps_selecting_the_same_theme_after_upgrade() {
    let raw = r#"{"theme":3,"language":"English","scale":100,"reduced_motion":false,"wash":40,"volume":60,"crew_model_names":true,"side_by_side":true,"keep_maximized":false,"pause_when_away":true,"notice_sound":true,"card_size":0,"group_crew":true,"app_font":0,"reading_font":0,"code_font":0,"style":0}"#;
    let parsed: orbist_desktop::sources::Appearance =
        serde_json::from_str(raw).expect("old appearance JSON parses");
    assert_eq!(parsed.theme, 3);
    assert_eq!(parsed.custom_theme, None);
    let palette = themes::resolve_built_in(parsed.theme, false);
    assert_eq!(palette, themes::DRACULA_PALETTE);
}

fn over(color: gpui::Hsla, ground: gpui::Hsla) -> gpui::Hsla {
    let (top, below) = (color.to_rgb(), ground.to_rgb());
    let mix = |one: f32, other: f32| one * top.a + other * (1.0 - top.a);
    gpui::Rgba {
        r: mix(top.r, below.r),
        g: mix(top.g, below.g),
        b: mix(top.b, below.b),
        a: 1.0,
    }
    .into()
}

#[test]
fn labels_and_marks_meet_wcag_aa_on_every_ground() {
    for (index, name) in THEMES.iter().take(theme::SYSTEM).enumerate() {
        let palette = themes::built_in_palette(index).expect("palette exists");
        theme::set_palette(palette);
        for ground in [theme::void(), theme::raised(), theme::surface()] {
            assert!(
                contrast(theme::quiet(), ground) >= 4.5,
                "labels, theme {name}"
            );
            assert!(
                contrast(theme::idle(), ground) >= if palette.light { 4.5 } else { 3.0 },
                "dim rows, theme {name}"
            );
            if palette.light {
                for (mark_name, mark) in [
                    ("empty bar segments", theme::track()),
                    ("off toggles", theme::edge()),
                    ("queued pods", theme::queued()),
                ] {
                    assert!(
                        contrast(over(mark, ground), ground) >= 3.0,
                        "{mark_name}, theme {name}"
                    );
                }
            }
        }
    }
    theme::set_light(false);
}
