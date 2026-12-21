use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::sources::THEMES;

pub const MIN_TEXT_CONTRAST: f32 = 4.5;
pub const MIN_FOCUS_CONTRAST: f32 = 3.0;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeSeed {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub light: bool,
    pub background: String,
    pub surface: String,
    pub raised: String,
    pub text: String,
    pub muted: String,
    pub accent: String,
    pub danger: String,
    pub hairline: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ember: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub violet: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub light: bool,
    pub void: u32,
    pub surface: u32,
    pub raised: u32,
    pub hover: u32,
    pub text: u32,
    pub muted: u32,
    pub quiet: u32,
    pub idle: u32,
    pub track: u32,
    pub accent: u32,
    pub core: u32,
    pub ember: u32,
    pub lava: u32,
    pub violet: u32,
    pub hairline: u32,
    pub hairline_strong: u32,
    pub hairline_faint: u32,
    pub ring_front: u32,
    pub accent_wash: u32,
    pub accent_fill: u32,
    pub accent_glow: u32,
    pub accent_halo: u32,
    pub ember_glow: u32,
    pub composer: u32,
    pub scrim: u32,
    pub danger_edge: u32,
    pub edge: u32,
    pub queued: u32,
    pub clear: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContrastReport {
    pub text_on_bg: f32,
    pub focus_on_bg: f32,
}

impl ContrastReport {
    #[must_use]
    pub fn ok(self) -> bool {
        orbist_trace::skip!("Pure WCAG AA threshold check");
        self.text_on_bg >= MIN_TEXT_CONTRAST && self.focus_on_bg >= MIN_FOCUS_CONTRAST
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltInTheme {
    pub id: &'static str,
    pub name: &'static str,
    pub palette: Palette,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomTheme {
    pub slug: String,
    pub name: String,
    pub path: PathBuf,
    pub seed: ThemeSeed,
    pub palette: Palette,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeFileError {
    pub slug: String,
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemeCatalog {
    pub custom: Vec<CustomTheme>,
    pub errors: Vec<ThemeFileError>,
    pub signature: u64,
}

impl ThemeCatalog {
    #[must_use]
    pub fn find(&self, slug: &str) -> Option<&CustomTheme> {
        orbist_trace::skip!("Pure custom theme lookup by slug");
        self.custom.iter().find(|theme| theme.slug == slug)
    }

    #[must_use]
    pub fn error_for(&self, slug: &str) -> Option<&ThemeFileError> {
        orbist_trace::skip!("Pure custom theme error lookup by slug");
        self.errors.iter().find(|err| err.slug == slug)
    }
}

fn channels(rgb: u32) -> (u8, u8, u8) {
    orbist_trace::skip!("Pure RGB channel extraction");
    (
        ((rgb >> 16) & 0xff) as u8,
        ((rgb >> 8) & 0xff) as u8,
        (rgb & 0xff) as u8,
    )
}

fn pack_rgb(r: u8, g: u8, b: u8) -> u32 {
    orbist_trace::skip!("Pure RGB channel packing");
    (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
}

fn with_alpha(rgb: u32, alpha: u8) -> u32 {
    orbist_trace::skip!("Pure RGBA packing helper");
    ((rgb & 0x00ff_ffff) << 8) | u32::from(alpha)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn mix_rgb(a: u32, b: u32, t: f32) -> u32 {
    orbist_trace::skip!("Pure linear interpolation between two RGB colors");
    let t = t.clamp(0.0, 1.0);
    let (ar, ag, ab) = channels(a);
    let (br, bg, bb) = channels(b);
    let lerp = |x: u8, y: u8| -> u8 { (f32::from(x) * (1.0 - t) + f32::from(y) * t).round() as u8 };
    pack_rgb(lerp(ar, br), lerp(ag, bg), lerp(ab, bb))
}

#[must_use]
pub fn format_hex_rgb(rgb: u32) -> String {
    orbist_trace::skip!("Pure hex RGB formatting");
    format!("#{:06x}", rgb & 0x00ff_ffff)
}

#[must_use]
pub fn format_hex_rgba(rgba: u32) -> String {
    orbist_trace::skip!("Pure hex RGBA formatting");
    format!("#{rgba:08x}")
}

pub fn parse_hex_rgb(raw: &str) -> Result<u32, String> {
    orbist_trace::skip!("Pure strict #rrggbb parser");
    let s = raw.trim();
    let hex = s
        .strip_prefix('#')
        .ok_or_else(|| format!("Expected #rrggbb, got '{s}'"))?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("Expected 6 hex digits after #, got '{s}'"));
    }
    u32::from_str_radix(hex, 16).map_err(|err| format!("Invalid hex color '{s}': {err}"))
}

pub fn parse_hex_rgba(raw: &str) -> Result<u32, String> {
    orbist_trace::skip!("Pure strict #rrggbb or #rrggbbaa parser");
    let s = raw.trim();
    let hex = s
        .strip_prefix('#')
        .ok_or_else(|| format!("Expected #rrggbb or #rrggbbaa, got '{s}'"))?;
    if (hex.len() != 6 && hex.len() != 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("Expected 6 or 8 hex digits after #, got '{s}'"));
    }
    let val =
        u32::from_str_radix(hex, 16).map_err(|err| format!("Invalid hex color '{s}': {err}"))?;
    if hex.len() == 6 {
        Ok(with_alpha(val, 0x3d))
    } else {
        Ok(val)
    }
}

#[must_use]
pub fn luminance(rgb: u32) -> f32 {
    orbist_trace::skip!("Pure WCAG 2.1 relative luminance calculation");
    let (r, g, b) = channels(rgb);
    let lin = |c: u8| {
        let s = f32::from(c) / 255.0;
        if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

#[must_use]
pub fn contrast_ratio(one: u32, other: u32) -> f32 {
    orbist_trace::skip!("Pure WCAG 2.1 contrast ratio calculation");
    let (a, b) = (luminance(one), luminance(other));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn ensure_contrast(fg: u32, ground: u32, target: f32, toward: u32) -> u32 {
    orbist_trace::skip!("Pure lightness-preserving contrast nudge helper");
    if contrast_ratio(fg, ground) >= target {
        return fg;
    }
    for step in 1u8..=20 {
        let candidate = mix_rgb(fg, toward, f32::from(step) / 20.0);
        if contrast_ratio(candidate, ground) >= target {
            return candidate;
        }
    }
    toward
}

pub fn contrast_report(seed: &ThemeSeed) -> Result<ContrastReport, String> {
    orbist_trace::skip!("Pure contrast check for theme seed base colors");
    let bg = parse_hex_rgb(&seed.background)?;
    let text = parse_hex_rgb(&seed.text)?;
    let accent = parse_hex_rgb(&seed.accent)?;
    Ok(ContrastReport {
        text_on_bg: contrast_ratio(text, bg),
        focus_on_bg: contrast_ratio(accent, bg),
    })
}

struct DerivedTokens {
    hover: u32,
    quiet: u32,
    idle: u32,
    track: u32,
    core: u32,
    ember: u32,
    violet: u32,
}

fn derive_optional_tokens(
    seed: &ThemeSeed,
    void: u32,
    surface: u32,
    raised: u32,
    text: u32,
    muted: u32,
    accent: u32,
) -> Result<DerivedTokens, String> {
    orbist_trace::skip!("Derives optional contrast-safe tokens from theme seed base colors");
    let light = seed.light;
    let toward_text = if light { 0x0000_0000 } else { 0x00ff_ffff };
    let hover = if let Some(raw) = seed.hover.as_deref() {
        parse_hex_rgb(raw)?
    } else {
        mix_rgb(raised, text, if light { 0.08 } else { 0.07 })
    };
    let quiet = if let Some(raw) = seed.quiet.as_deref() {
        parse_hex_rgb(raw)?
    } else {
        let base = mix_rgb(muted, surface, if light { 0.12 } else { 0.18 });
        let a = ensure_contrast(base, void, 4.5, toward_text);
        let b = ensure_contrast(a, surface, 4.5, toward_text);
        ensure_contrast(b, raised, 4.5, toward_text)
    };
    let idle = if let Some(raw) = seed.idle.as_deref() {
        parse_hex_rgb(raw)?
    } else {
        let target = if light { 4.5 } else { 3.0 };
        let base = mix_rgb(quiet, surface, if light { 0.08 } else { 0.25 });
        let a = ensure_contrast(base, void, target, toward_text);
        let b = ensure_contrast(a, surface, target, toward_text);
        ensure_contrast(b, raised, target, toward_text)
    };
    let track = if let Some(raw) = seed.track.as_deref() {
        parse_hex_rgb(raw)?
    } else if light {
        ensure_contrast(mix_rgb(surface, text, 0.45), raised, 3.0, toward_text)
    } else {
        hover
    };
    let core = if let Some(raw) = seed.core.as_deref() {
        parse_hex_rgb(raw)?
    } else {
        mix_rgb(accent, text, if light { 0.45 } else { 0.72 })
    };
    let ember = if let Some(raw) = seed.ember.as_deref() {
        parse_hex_rgb(raw)?
    } else {
        let base = if light { 0x00a8_5410 } else { 0x00ff_a257 };
        let a = ensure_contrast(base, void, 3.0, toward_text);
        let b = ensure_contrast(a, surface, 3.0, toward_text);
        ensure_contrast(b, raised, 3.0, toward_text)
    };
    let violet = if let Some(raw) = seed.violet.as_deref() {
        parse_hex_rgb(raw)?
    } else {
        let base = if light { 0x006a_4cc0 } else { 0x00b9_9cff };
        mix_rgb(base, accent, 0.15)
    };
    Ok(DerivedTokens {
        hover,
        quiet,
        idle,
        track,
        core,
        ember,
        violet,
    })
}

pub fn derive_palette(seed: &ThemeSeed) -> Result<Palette, String> {
    orbist_trace::skip!("Derives a full Orbist palette from base theme seed colors");
    let void = parse_hex_rgb(&seed.background)?;
    let surface = parse_hex_rgb(&seed.surface)?;
    let raised = parse_hex_rgb(&seed.raised)?;
    let text = parse_hex_rgb(&seed.text)?;
    let muted = parse_hex_rgb(&seed.muted)?;
    let accent = parse_hex_rgb(&seed.accent)?;
    let lava = parse_hex_rgb(&seed.danger)?;
    let hairline = parse_hex_rgba(&seed.hairline)?;
    let hairline_rgb = hairline >> 8;
    let hairline_alpha = (hairline & 0xff) as u8;
    let light = seed.light;
    let DerivedTokens {
        hover,
        quiet,
        idle,
        track,
        core,
        ember,
        violet,
    } = derive_optional_tokens(seed, void, surface, raised, text, muted, accent)?;

    let hairline_strong = with_alpha(hairline_rgb, hairline_alpha.saturating_add(0x22).min(0xc0));
    let hairline_faint = with_alpha(hairline_rgb, hairline_alpha.saturating_sub(0x0a).max(0x14));
    let ring_front = with_alpha(hairline_rgb, hairline_alpha.saturating_add(0x12).min(0xa0));
    let accent_wash = with_alpha(accent, if light { 0x1a } else { 0x12 });
    let accent_fill = with_alpha(accent, if light { 0x2e } else { 0x1f });
    let accent_glow = with_alpha(accent, if light { 0x66 } else { 0x59 });
    let accent_halo = with_alpha(accent, if light { 0x12 } else { 0x0b });
    let ember_glow = with_alpha(ember, 0x42);
    let composer = with_alpha(
        if light { raised } else { surface },
        if light { 0xcc } else { 0xb3 },
    );
    let scrim = with_alpha(
        if light { hover } else { void },
        if light { 0xcc } else { 0xc4 },
    );
    let danger_edge = with_alpha(lava, 0x66);
    let edge = if light {
        with_alpha(track, 0xff)
    } else {
        hairline_strong
    };
    let queued = if light {
        with_alpha(core, 0xff)
    } else {
        with_alpha(accent, 0x80)
    };

    Ok(Palette {
        light,
        void,
        surface,
        raised,
        hover,
        text,
        muted,
        quiet,
        idle,
        track,
        accent,
        core,
        ember,
        lava,
        violet,
        hairline,
        hairline_strong,
        hairline_faint,
        ring_front,
        accent_wash,
        accent_fill,
        accent_glow,
        accent_halo,
        ember_glow,
        composer,
        scrim,
        danger_edge,
        edge,
        queued,
        clear: 0x0000_0000,
    })
}

pub const DARK_PALETTE: Palette = Palette {
    light: false,
    void: 0x0005_070d,
    surface: 0x000a_0e18,
    raised: 0x000f_1424,
    hover: 0x0016_1c30,
    text: 0x00e9_eef8,
    muted: 0x0098_a4bd,
    quiet: 0x007a_86a0,
    idle: 0x005d_6884,
    track: 0x0016_1c30,
    accent: 0x007f_dcff,
    core: 0x00e9_f8ff,
    ember: 0x00ff_a257,
    lava: 0x00ff_6b52,
    violet: 0x00b9_9cff,
    hairline: 0x96b4_ff1f,
    hairline_strong: 0x96b4_ff3d,
    hairline_faint: 0x96b4_ff1a,
    ring_front: 0x96b4_ff38,
    accent_wash: 0x7fdc_ff12,
    accent_fill: 0x7fdc_ff1f,
    accent_glow: 0x7fdc_ff59,
    accent_halo: 0x7fdc_ff0b,
    ember_glow: 0xff94_4242,
    composer: 0x0a0e_18b3,
    scrim: 0x0507_0dc4,
    danger_edge: 0xff6b_5266,
    edge: 0x96b4_ff3d,
    queued: 0x7fdc_ff80,
    clear: 0x0000_0000,
};

pub const LIGHT_PALETTE: Palette = Palette {
    light: true,
    void: 0x00f2_f5fb,
    surface: 0x00e9_eef8,
    raised: 0x00ff_ffff,
    hover: 0x00e1_e8f4,
    text: 0x0014_1b2d,
    muted: 0x003a_4560,
    quiet: 0x0055_617c,
    idle: 0x005f_6b85,
    track: 0x0076_829c,
    accent: 0x001a_6f95,
    core: 0x000b_4f73,
    ember: 0x00a8_5410,
    lava: 0x00bd_3620,
    violet: 0x006a_4cc0,
    hairline: 0x3c50_804d,
    hairline_strong: 0x3c50_8073,
    hairline_faint: 0x3c50_8029,
    ring_front: 0x3c50_8052,
    accent_wash: 0x2b8f_c01a,
    accent_fill: 0x2b8f_c02e,
    accent_glow: 0x2b8f_c066,
    accent_halo: 0x2b8f_c012,
    ember_glow: 0xa854_1042,
    composer: 0xffff_ffcc,
    scrim: 0xe1e8_f4cc,
    danger_edge: 0xbd36_2066,
    edge: 0x7682_9cff,
    queued: 0x0b4f_73ff,
    clear: 0x0000_0000,
};

pub const TOKYO_NIGHT_PALETTE: Palette = Palette {
    light: false,
    void: 0x001a_1b26,
    surface: 0x0024_283b,
    raised: 0x0029_2e42,
    hover: 0x0034_3b58,
    text: 0x00c0_caf5,
    muted: 0x009a_a5ce,
    quiet: 0x008b_96be,
    idle: 0x006f_7b9e,
    track: 0x0034_3b58,
    accent: 0x007a_a2f7,
    core: 0x00dc_e6ff,
    ember: 0x00ff_9e64,
    lava: 0x00f7_768e,
    violet: 0x00bb_9af7,
    hairline: 0x7aa2_f733,
    hairline_strong: 0x7aa2_f755,
    hairline_faint: 0x7aa2_f721,
    ring_front: 0x7aa2_f747,
    accent_wash: 0x7aa2_f714,
    accent_fill: 0x7aa2_f724,
    accent_glow: 0x7aa2_f75c,
    accent_halo: 0x7aa2_f70d,
    ember_glow: 0xff9e_6442,
    composer: 0x2428_3bb8,
    scrim: 0x1a1b_26c4,
    danger_edge: 0xf776_8e66,
    edge: 0x7aa2_f755,
    queued: 0x7aa2_f780,
    clear: 0x0000_0000,
};

pub const DRACULA_PALETTE: Palette = Palette {
    light: false,
    void: 0x0028_2a36,
    surface: 0x0030_3341,
    raised: 0x0038_3b4c,
    hover: 0x0044_475a,
    text: 0x00f8_f8f2,
    muted: 0x00be_c3d8,
    quiet: 0x00a4_abc8,
    idle: 0x0080_88a8,
    track: 0x0044_475a,
    accent: 0x00bd_93f9,
    core: 0x00f2_e9ff,
    ember: 0x00ff_b86c,
    lava: 0x00ff_6e6e,
    violet: 0x00ff_79c6,
    hairline: 0xbd93_f933,
    hairline_strong: 0xbd93_f955,
    hairline_faint: 0xbd93_f921,
    ring_front: 0xbd93_f947,
    accent_wash: 0xbd93_f914,
    accent_fill: 0xbd93_f924,
    accent_glow: 0xbd93_f95c,
    accent_halo: 0xbd93_f90d,
    ember_glow: 0xffb8_6c42,
    composer: 0x3033_41b8,
    scrim: 0x282a_36c4,
    danger_edge: 0xff6e_6e66,
    edge: 0xbd93_f955,
    queued: 0xbd93_f980,
    clear: 0x0000_0000,
};

pub const CATPPUCCIN_MOCHA_PALETTE: Palette = Palette {
    light: false,
    void: 0x001e_1e2e,
    surface: 0x0026_2637,
    raised: 0x0031_3244,
    hover: 0x003b_3d52,
    text: 0x00cd_d6f4,
    muted: 0x00a6_adc8,
    quiet: 0x0096_9cb5,
    idle: 0x007f_849c,
    track: 0x003b_3d52,
    accent: 0x0089_b4fa,
    core: 0x00e0_ecff,
    ember: 0x00fa_b387,
    lava: 0x00f3_8ba8,
    violet: 0x00cb_a6f7,
    hairline: 0x89b4_fa33,
    hairline_strong: 0x89b4_fa55,
    hairline_faint: 0x89b4_fa21,
    ring_front: 0x89b4_fa47,
    accent_wash: 0x89b4_fa14,
    accent_fill: 0x89b4_fa24,
    accent_glow: 0x89b4_fa5c,
    accent_halo: 0x89b4_fa0d,
    ember_glow: 0xfab3_8742,
    composer: 0x2626_37b8,
    scrim: 0x1e1e_2ec4,
    danger_edge: 0xf38b_a866,
    edge: 0x89b4_fa55,
    queued: 0x89b4_fa80,
    clear: 0x0000_0000,
};

pub const BUILT_IN: [BuiltInTheme; 5] = [
    BuiltInTheme {
        id: "dark",
        name: THEMES[0],
        palette: DARK_PALETTE,
    },
    BuiltInTheme {
        id: "light",
        name: THEMES[1],
        palette: LIGHT_PALETTE,
    },
    BuiltInTheme {
        id: "tokyo-night",
        name: THEMES[2],
        palette: TOKYO_NIGHT_PALETTE,
    },
    BuiltInTheme {
        id: "dracula",
        name: THEMES[3],
        palette: DRACULA_PALETTE,
    },
    BuiltInTheme {
        id: "catppuccin-mocha",
        name: THEMES[4],
        palette: CATPPUCCIN_MOCHA_PALETTE,
    },
];

#[must_use]
pub fn built_in_palette(index: usize) -> Option<Palette> {
    orbist_trace::skip!("Pure built-in palette table lookup");
    BUILT_IN.get(index).map(|entry| entry.palette)
}

#[must_use]
pub fn resolve_built_in(theme_index: usize, system_light: bool) -> Palette {
    orbist_trace::skip!("Resolves built-in theme index including System fallback");
    if theme_index == crate::theme::SYSTEM {
        if system_light {
            LIGHT_PALETTE
        } else {
            DARK_PALETTE
        }
    } else {
        built_in_palette(theme_index).unwrap_or(DARK_PALETTE)
    }
}

#[must_use]
pub fn seed_from_palette(name: &str, palette: Palette) -> ThemeSeed {
    orbist_trace::skip!("Converts an active palette into an editable ThemeSeed");
    ThemeSeed {
        name: name.to_owned(),
        light: palette.light,
        background: format_hex_rgb(palette.void),
        surface: format_hex_rgb(palette.surface),
        raised: format_hex_rgb(palette.raised),
        text: format_hex_rgb(palette.text),
        muted: format_hex_rgb(palette.muted),
        accent: format_hex_rgb(palette.accent),
        danger: format_hex_rgb(palette.lava),
        hairline: format_hex_rgba(palette.hairline),
        hover: None,
        quiet: None,
        idle: None,
        track: None,
        core: None,
        ember: None,
        violet: None,
    }
}

/// Computer-scoped directory (`~/Orbist/themes`) holding local custom theme TOML files.
/// Not synced across computers under ADR 0019.
#[must_use]
pub fn themes_dir() -> PathBuf {
    orbist_trace::skip!("Derives the default user themes folder");
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join("Orbist").join("themes")
}

pub fn sanitize_slug(name: &str) -> Result<String, String> {
    orbist_trace::skip!("Validates and normalizes a custom theme filename slug");
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in name.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            slug.push(lower);
            last_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !slug.is_empty() && !last_dash {
            slug.push('-');
            last_dash = true;
        } else if ch == '/' || ch == '\\' || ch == '.' {
            return Err("Theme name cannot contain path separators or dots.".to_owned());
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        return Err("Enter a theme name with letters or numbers.".to_owned());
    }
    if slug.len() > 48 {
        slug.truncate(48);
        while slug.ends_with('-') {
            slug.pop();
        }
    }
    if BUILT_IN.iter().any(|entry| entry.id == slug) || slug == "system" {
        return Err(format!("'{slug}' is reserved for a built-in theme."));
    }
    Ok(slug)
}

pub fn dir_signature(dir: &Path) -> u64 {
    orbist_trace::skip!("Computes a cheap directory signature for theme live reload");
    let mut hasher = DefaultHasher::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("toml"))
        .collect();
    paths.sort();
    for path in paths {
        path.hash(&mut hasher);
        if let Ok(meta) = fs::metadata(&path) {
            meta.len().hash(&mut hasher);
            if let Ok(modified) = meta.modified() {
                modified.hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

pub fn parse_theme_toml(slug: &str, raw: &str) -> Result<(String, ThemeSeed, Palette), String> {
    orbist_trace::skip!("Parses and validates one TOML theme file");
    let mut seed: ThemeSeed =
        toml::from_str(raw).map_err(|err| format!("Invalid TOML: {}", err.message()))?;
    let name = if seed.name.trim().is_empty() {
        slug.replace('-', " ")
    } else {
        seed.name.trim().to_owned()
    };
    seed.name.clone_from(&name);
    let palette = derive_palette(&seed)?;
    Ok((name, seed, palette))
}

#[must_use]
pub fn load_dir(dir: &Path) -> ThemeCatalog {
    orbist_trace::skip!("Loads all TOML theme files from the configured folder");
    let signature = dir_signature(dir);
    let Ok(entries) = fs::read_dir(dir) else {
        return ThemeCatalog {
            custom: Vec::new(),
            errors: Vec::new(),
            signature,
        };
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("toml"))
        .collect();
    paths.sort();

    let mut custom = Vec::new();
    let mut errors = Vec::new();
    for path in paths {
        let slug = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("unknown")
            .to_owned();
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) => {
                errors.push(ThemeFileError {
                    slug,
                    path,
                    reason: format!("Could not read file: {err}"),
                });
                continue;
            }
        };
        match parse_theme_toml(&slug, &raw) {
            Ok((name, seed, palette)) => {
                custom.push(CustomTheme {
                    slug,
                    name,
                    path,
                    seed,
                    palette,
                });
            }
            Err(reason) => {
                errors.push(ThemeFileError { slug, path, reason });
            }
        }
    }
    ThemeCatalog {
        custom,
        errors,
        signature,
    }
}

pub fn save_theme(dir: &Path, name: &str, seed: &ThemeSeed) -> Result<(String, PathBuf), String> {
    orbist_trace::event!("desktop.theme_save");
    let slug = sanitize_slug(name)?;
    let report = contrast_report(seed)?;
    if !report.ok() {
        return Err(format!(
            "Contrast too low (text {:.1}:1, focus {:.1}:1; need 4.5:1 and 3.0:1).",
            report.text_on_bg, report.focus_on_bg
        ));
    }
    let mut saved = seed.clone();
    name.trim().clone_into(&mut saved.name);
    let _palette = derive_palette(&saved)?;
    let serialized = toml::to_string_pretty(&saved).map_err(|err| err.to_string())?;
    fs::create_dir_all(dir).map_err(|err| format!("Could not create themes folder: {err}"))?;
    let path = dir.join(format!("{slug}.toml"));
    let temp = dir.join(format!(".{slug}.toml.tmp"));
    fs::write(&temp, serialized).map_err(|err| format!("Could not write theme: {err}"))?;
    fs::rename(&temp, &path).map_err(|err| format!("Could not save theme: {err}"))?;
    Ok((slug, path))
}

pub fn duplicate_theme(dir: &Path, slug: &str) -> Result<String, String> {
    orbist_trace::event!("desktop.theme_duplicate");
    let source = dir.join(format!("{slug}.toml"));
    let raw = fs::read_to_string(&source).map_err(|err| format!("Could not read theme: {err}"))?;
    let (name, mut seed, _) = parse_theme_toml(slug, &raw)?;
    let copy_name = format!("{name} Copy");
    let mut candidate_slug = sanitize_slug(&copy_name)?;
    let mut counter = 2usize;
    while dir.join(format!("{candidate_slug}.toml")).exists() {
        let next = format!("{name} Copy {counter}");
        candidate_slug = sanitize_slug(&next)?;
        seed.name = next;
        counter += 1;
    }
    if seed.name == name {
        seed.name = copy_name;
    }
    let (saved_slug, _) = save_theme(dir, &seed.name, &seed)?;
    Ok(saved_slug)
}

pub fn rename_theme(dir: &Path, old_slug: &str, new_name: &str) -> Result<String, String> {
    orbist_trace::event!("desktop.theme_rename");
    let new_slug = sanitize_slug(new_name)?;
    let source = dir.join(format!("{old_slug}.toml"));
    let raw = fs::read_to_string(&source).map_err(|err| format!("Could not read theme: {err}"))?;
    let (_, mut seed, _) = parse_theme_toml(old_slug, &raw)?;
    new_name.trim().clone_into(&mut seed.name);
    let (saved_slug, _) = save_theme(dir, new_name, &seed)?;
    if saved_slug != old_slug
        && new_slug != old_slug
        && let Err(err) = fs::remove_file(&source)
    {
        orbist_trace::err!("Could not remove renamed theme file: {err}");
    }
    Ok(saved_slug)
}

pub fn delete_theme(dir: &Path, slug: &str) -> Result<(), String> {
    orbist_trace::event!("desktop.theme_delete");
    let safe = sanitize_slug(slug)?;
    let path = dir.join(format!("{safe}.toml"));
    if path.exists() {
        fs::remove_file(&path).map_err(|err| format!("Could not delete theme: {err}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_theme_has_a_palette_and_distinct_colors() {
        assert_eq!(BUILT_IN.len(), THEMES.len() - 1);
        let dark = built_in_palette(0).expect("Dark palette");
        for (idx, name) in THEMES.iter().take(THEMES.len() - 1).enumerate() {
            assert_eq!(BUILT_IN[idx].name, *name);
            let palette = built_in_palette(idx).expect("palette exists");
            if idx > 0 {
                assert_ne!(palette.void, dark.void, "{name} void matches Dark");
                assert_ne!(palette.surface, dark.surface, "{name} surface matches Dark");
                assert_ne!(palette.accent, dark.accent, "{name} accent matches Dark");
                assert_ne!(
                    palette.hairline, dark.hairline,
                    "{name} hairline matches Dark"
                );
            }
        }
    }

    #[test]
    fn built_in_themes_meet_wcag_aa_on_all_grounds() {
        for entry in &BUILT_IN {
            let p = entry.palette;
            for ground in [p.void, p.surface, p.raised] {
                assert!(
                    contrast_ratio(p.text, ground) >= 7.0,
                    "{} text contrast {:.2}",
                    entry.name,
                    contrast_ratio(p.text, ground)
                );
                assert!(
                    contrast_ratio(p.muted, ground) >= 4.5,
                    "{} muted contrast {:.2}",
                    entry.name,
                    contrast_ratio(p.muted, ground)
                );
                assert!(
                    contrast_ratio(p.quiet, ground) >= 4.5,
                    "{} quiet contrast {:.2}",
                    entry.name,
                    contrast_ratio(p.quiet, ground)
                );
                let idle_floor = if p.light { 4.5 } else { 3.0 };
                assert!(
                    contrast_ratio(p.idle, ground) >= idle_floor,
                    "{} idle contrast {:.2}",
                    entry.name,
                    contrast_ratio(p.idle, ground)
                );
                assert!(
                    contrast_ratio(p.accent, ground) >= 3.0,
                    "{} accent contrast {:.2}",
                    entry.name,
                    contrast_ratio(p.accent, ground)
                );
                assert!(
                    contrast_ratio(p.ember, ground) >= 3.0,
                    "{} ember contrast {:.2}",
                    entry.name,
                    contrast_ratio(p.ember, ground)
                );
                assert!(
                    contrast_ratio(p.lava, ground) >= 3.0,
                    "{} lava contrast {:.2}",
                    entry.name,
                    contrast_ratio(p.lava, ground)
                );
            }
        }
    }

    #[test]
    fn save_reload_rename_duplicate_delete_and_invalid_fallback() {
        let temp = tempfile::tempdir().expect("tempdir");
        let dir = temp.path();

        let mut seed = seed_from_palette("Ocean Night", TOKYO_NIGHT_PALETTE);
        seed.accent = "#38bdf8".to_owned();
        let (slug, path) = save_theme(dir, "Ocean Night", &seed).expect("save valid theme");
        assert_eq!(slug, "ocean-night");
        assert!(path.is_file());

        let catalog = load_dir(dir);
        assert_eq!(catalog.custom.len(), 1);
        assert_eq!(catalog.errors, []);
        assert_eq!(catalog.custom[0].palette.accent, 0x0038_bdf8);

        let mut bad_seed = seed.clone();
        bad_seed.text = "#1e2230".to_owned();
        bad_seed.background = "#1a1b26".to_owned();
        assert!(save_theme(dir, "Low Contrast", &bad_seed).is_err());

        let copy_slug = duplicate_theme(dir, &slug).expect("duplicate");
        assert_eq!(copy_slug, "ocean-night-copy");

        let renamed_slug = rename_theme(dir, &copy_slug, "Deep Reef").expect("rename");
        assert_eq!(renamed_slug, "deep-reef");
        assert!(!dir.join("ocean-night-copy.toml").exists());

        fs::write(dir.join("broken.toml"), "background = not-valid").expect("write broken");
        let reloaded = load_dir(dir);
        assert_eq!(reloaded.custom.len(), 2);
        assert_eq!(reloaded.errors.len(), 1);
        assert_eq!(reloaded.errors[0].slug, "broken");

        delete_theme(dir, &renamed_slug).expect("delete");
        assert!(!dir.join("deep-reef.toml").exists());
    }

    #[test]
    fn slug_rejects_traversal_and_reserved_names() {
        assert!(sanitize_slug("../evil").is_err());
        assert!(sanitize_slug("a/b").is_err());
        assert!(sanitize_slug("dark").is_err());
        assert!(sanitize_slug("system").is_err());
        assert!(sanitize_slug("   ").is_err());
        assert_eq!(sanitize_slug("My Theme!").expect("slug"), "my-theme");
    }

    #[test]
    fn missing_optional_tokens_derive_cleanly() {
        let raw = r##"
light = false
background = "#111827"
surface = "#1f2937"
raised = "#374151"
text = "#f9fafb"
muted = "#d1d5db"
accent = "#60a5fa"
danger = "#f87171"
hairline = "#60a5fa33"
"##;
        let (name, _seed, palette) = parse_theme_toml("slate-night", raw).expect("parse");
        assert_eq!(name, "slate night");
        assert_eq!(palette.void, 0x0011_1827);
        assert!(contrast_ratio(palette.quiet, palette.void) >= 4.5);
        assert!(contrast_ratio(palette.idle, palette.raised) >= 3.0);
    }
}
