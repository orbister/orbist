use std::cell::Cell;

use gpui::{Hsla, rgb, rgba};

use crate::sources::THEMES;
use crate::themes::{DARK_PALETTE, LIGHT_PALETTE, Palette, built_in_palette, resolve_built_in};

thread_local! {
    static ACTIVE: Cell<Palette> = const { Cell::new(DARK_PALETTE) };
    static LOOK: Cell<Look> = const { Cell::new(Look { app: 0, reading: 0, code: 0, style: 0 }) };
}

#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub app: usize,
    pub reading: usize,
    pub code: usize,
    pub style: usize,
}

pub fn set_look(look: Look) {
    orbist_trace::skip!("Updates thread-local look tokens");
    LOOK.set(look);
}

#[must_use]
pub fn sans() -> &'static str {
    orbist_trace::skip!("Reads selected app font family");
    match LOOK.get().app {
        0 => "Space Grotesk",
        _ => ".SystemUIFont",
    }
}

#[must_use]
pub fn reading() -> &'static str {
    orbist_trace::skip!("Reads selected reading font family");
    match LOOK.get().reading {
        1 => "Source Serif 4",
        2 => ".SystemUIFont",
        _ => sans(),
    }
}

#[must_use]
pub fn mono() -> &'static str {
    orbist_trace::skip!("Reads selected code font family");
    match LOOK.get().code {
        0 => "JetBrains Mono",
        1 => "Fira Code",
        _ => "monospace",
    }
}

fn shift_rgb(color: u32, delta: i8) -> u32 {
    orbist_trace::skip!("Pure subtle brightness shift for ambient window style");
    let [_, r, g, b] = color.to_be_bytes();
    u32::from_be_bytes([
        0,
        r.saturating_add_signed(delta),
        g.saturating_add_signed(delta),
        b.saturating_add_signed(delta),
    ])
}

#[must_use]
pub fn void() -> Hsla {
    orbist_trace::skip!("Reads active theme background token with ambient style tint");
    let palette = ACTIVE.get();
    if palette.light {
        return rgb(palette.void).into();
    }
    let tint = match (palette.void == DARK_PALETTE.void, LOOK.get().style) {
        (true, 1) => 0x0002_0308,
        (true, 2) => 0x0007_0d16,
        (false, 1) => shift_rgb(palette.void, -4),
        (false, 2) => shift_rgb(palette.void, 5),
        _ => palette.void,
    };
    rgb(tint).into()
}

pub const SYSTEM: usize = THEMES.len() - 1;

pub fn set_palette(palette: Palette) {
    orbist_trace::skip!("Applies full color palette to thread-local theme state");
    ACTIVE.set(palette);
}

#[must_use]
pub fn active_palette() -> Palette {
    orbist_trace::skip!("Reads currently applied color palette");
    ACTIVE.get()
}

pub fn set_theme(theme: usize, system_light: bool) {
    orbist_trace::skip!("Selects built-in palette by index");
    ACTIVE.set(resolve_built_in(theme, system_light));
}

pub fn set_light(light: bool) {
    orbist_trace::skip!("Switches between built-in Dark and Light palettes");
    ACTIVE.set(if light { LIGHT_PALETTE } else { DARK_PALETTE });
}

#[must_use]
pub fn is_light() -> bool {
    orbist_trace::skip!("Reads light flag of active palette");
    ACTIVE.get().light
}

#[must_use]
pub fn light_for(theme: usize, system_light: bool) -> bool {
    orbist_trace::skip!("Resolves light flag for a built-in theme index");
    resolve_built_in(theme, system_light).light
}

#[must_use]
pub fn swatches(index: usize) -> Option<(u32, u32)> {
    orbist_trace::skip!("Reads tile swatch colors straight from the palette table");
    built_in_palette(index).map(|palette| (palette.void, palette.accent))
}

macro_rules! tokens {
    ($($name:ident),* $(,)?) => {
        $(
            #[must_use]
            pub fn $name() -> Hsla {
                orbist_trace::skip!("Reads active RGB theme token");
                rgb(ACTIVE.get().$name).into()
            }
        )*
    };
}

macro_rules! veils {
    ($($name:ident),* $(,)?) => {
        $(
            #[must_use]
            pub fn $name() -> Hsla {
                orbist_trace::skip!("Reads active RGBA veil theme token");
                rgba(ACTIVE.get().$name).into()
            }
        )*
    };
}

tokens! {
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
}

veils! {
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
    clear,
}
