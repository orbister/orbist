use gpui::{
    AnyElement, BoxShadow, Context, Div, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, point, px, rgb, rgba,
};

use super::super::Shell;
use super::super::common::{button, icon, size_of};
use super::super::settings_figures::steps;
use super::{
    Head, act, divided, field, label, link, outline, row, section, segmented, switch, titled,
};
use crate::pages::{Flag, Intent};
use crate::sources::{
    APP_FONTS, Appearance, CARD_SIZES, CODE_FONTS, READING_FONTS, SIZES, STYLES, THEMES,
};
use crate::theme;
use crate::themes::{self, ContrastReport, Palette, ThemeSeed};

#[derive(Clone, Debug)]
pub(in crate::ui) struct ThemeBuilder {
    pub editing_slug: Option<String>,
    pub draft: ThemeSeed,
    pub error: Option<String>,
}

fn value(name: &str, value: &str) -> AnyElement {
    label(format!("{name}: {value}"))
        .font_family(theme::mono())
        .text_size(size_of(12.5))
        .text_color(theme::muted())
        .child(value.to_owned())
        .into_any_element()
}

fn leading(glyph: &str) -> AnyElement {
    orbist_trace::skip!("Builds a row icon element");
    crate::ui::common::glyph(glyph, 16.0, theme::quiet())
}

fn line(glyph: &str, name: &str, hint: &str, controls: Vec<AnyElement>) -> AnyElement {
    row(tr!("Setting {name}", name = name))
        .child(leading(glyph))
        .child(titled(name.to_owned(), hint.to_owned()))
        .children(controls)
        .into_any_element()
}

fn flag(glyph: &str, name: &str, on: bool, which: Flag, cx: &mut Context<Shell>) -> AnyElement {
    line(
        glyph,
        name,
        "",
        vec![switch(name, on, Intent::Toggle(which), cx)],
    )
}

fn level(
    glyph: &str,
    name: &str,
    amount: u8,
    step: fn(i8) -> Intent,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let less = outline(tr!("{name}: Less", name = name), "–", step(-10), cx).into_any_element();
    let more = outline(tr!("{name}: More", name = name), "+", step(10), cx).into_any_element();
    line(
        glyph,
        name,
        "",
        vec![
            value(name, &format!("{amount}%")),
            less,
            steps(amount).into_any_element(),
            more,
        ],
    )
}

fn mini_window(palette: Palette) -> AnyElement {
    orbist_trace::skip!("Draws a theme tile preview directly from its palette tokens");
    let bar = |width: f32| {
        div()
            .w(px(width))
            .h(px(5.0))
            .rounded_full()
            .bg(rgb(palette.muted))
    };
    div()
        .w_full()
        .h(px(78.0))
        .flex()
        .gap(px(8.0))
        .p(px(8.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(rgba(palette.hairline))
        .bg(rgb(palette.void))
        .child(
            div()
                .w(px(22.0))
                .h_full()
                .rounded(px(4.0))
                .bg(rgb(palette.surface)),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .justify_center()
                .child(bar(110.0))
                .child(bar(72.0))
                .child(
                    div()
                        .w(px(44.0))
                        .h(px(8.0))
                        .rounded_full()
                        .bg(rgb(palette.accent)),
                ),
        )
        .into_any_element()
}

fn theme_tile(
    id: impl Into<gpui::SharedString>,
    name: String,
    palette: Palette,
    current: bool,
    intent: Intent,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders one built-in or custom theme tile from its applied palette");
    let spoken = tr!("Theme: {name}", name = name);
    let tile = button(id.into(), spoken)
        .flex_col()
        .items_start()
        .gap(px(8.0))
        .w(px(220.0))
        .min_w_0()
        .p(px(8.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(if current {
            theme::accent()
        } else {
            theme::hairline()
        })
        .bg(theme::surface())
        .child(mini_window(palette))
        .child(
            div()
                .w_full()
                .flex()
                .justify_between()
                .items_center()
                .gap(px(6.0))
                .text_size(size_of(13.0))
                .text_color(theme::text())
                .child(div().min_w_0().truncate().child(name))
                .children(current.then(|| icon("check", 14.0, theme::accent()))),
        )
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.run_setting(&intent, window, cx);
        }));
    if current {
        tile.shadow(vec![BoxShadow {
            color: theme::accent().opacity(0.35),
            offset: point(px(0.0), px(0.0)),
            blur_radius: px(16.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .into_any_element()
    } else {
        tile.into_any_element()
    }
}

fn color_row(
    label_text: &'static str,
    input: &gpui::Entity<gpui_component::input::InputState>,
    raw: &str,
) -> AnyElement {
    orbist_trace::skip!("Renders one theme builder color input and live swatch");
    let swatch_color = themes::parse_hex_rgba(raw).ok();
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .min_w(px(200.0))
        .flex_1()
        .child(
            div()
                .size(px(22.0))
                .flex_none()
                .rounded(px(6.0))
                .border_1()
                .border_color(theme::hairline_strong())
                .bg(swatch_color.map_or_else(theme::hover, |c| {
                    if raw.trim().len() == 9 {
                        rgba(c).into()
                    } else {
                        rgb(c >> 8).into()
                    }
                })),
        )
        .child(
            div()
                .w(px(96.0))
                .flex_none()
                .text_size(size_of(12.5))
                .text_color(theme::muted())
                .child(label_text),
        )
        .child(field(label_text, input).flex_1().min_w(px(96.0)))
        .into_any_element()
}

fn preview_bar(palette: Palette, label: &'static str, detail: &'static str) -> AnyElement {
    orbist_trace::skip!("Draws a compact row inside the theme builder live preview");
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(rgba(palette.hairline))
        .bg(rgb(palette.surface))
        .child(
            div()
                .text_size(size_of(12.0))
                .text_color(rgb(palette.text))
                .child(label),
        )
        .child(
            div()
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(rgba(palette.danger_edge))
                .text_size(size_of(11.5))
                .text_color(rgb(palette.lava))
                .child(detail),
        )
        .into_any_element()
}

fn builder_preview(palette: Palette) -> AnyElement {
    orbist_trace::skip!("Draws a live stage, card, composer and Settings row in the draft palette");
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .p(px(14.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(rgba(palette.hairline_strong))
        .bg(rgb(palette.void))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    label(tr!("Live preview"))
                        .text_size(size_of(13.0))
                        .text_color(rgb(palette.text))
                        .child(tr!("Live preview")),
                )
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .bg(rgba(palette.accent_fill))
                        .text_size(size_of(11.5))
                        .text_color(rgb(palette.accent))
                        .child(tr!("Ready")),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(12.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(rgba(palette.hairline))
                .bg(rgb(palette.raised))
                .child(
                    div()
                        .text_size(size_of(13.5))
                        .text_color(rgb(palette.text))
                        .child(tr!("Review is ready")),
                )
                .child(
                    div()
                        .text_size(size_of(12.0))
                        .text_color(rgb(palette.muted))
                        .child("ORB-123 · 2m"),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(rgba(palette.hairline))
                .bg(rgb(palette.surface))
                .child(
                    div()
                        .text_size(size_of(12.0))
                        .text_color(rgb(palette.quiet))
                        .child(tr!("Ask your first mate…")),
                )
                .child(div().size(px(10.0)).rounded_full().bg(rgb(palette.accent))),
        )
        .child(preview_bar(palette, tr!("Settings row"), tr!("Danger")))
        .into_any_element()
}

fn builder_actions(
    builder: &ThemeBuilder,
    save_enabled: bool,
    cx: &mut Context<Shell>,
) -> Vec<AnyElement> {
    orbist_trace::skip!("Builds action buttons for the inline custom theme builder");
    let save_button = if save_enabled {
        outline(
            tr!("Save theme"),
            tr!("Save theme"),
            Intent::SaveCustomTheme,
            cx,
        )
        .border_color(theme::accent())
        .bg(theme::accent_fill())
        .text_color(theme::text())
        .into_any_element()
    } else {
        div()
            .flex_none()
            .h(px(30.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .rounded(px(10.0))
            .border_1()
            .border_color(theme::hairline())
            .text_size(size_of(12.5))
            .text_color(theme::quiet())
            .child(tr!("Save theme"))
            .into_any_element()
    };
    let mut actions = vec![
        save_button,
        outline(
            tr!("Cancel theme editor"),
            tr!("Cancel"),
            Intent::CloseThemeBuilder,
            cx,
        )
        .into_any_element(),
        outline(
            tr!("Ask a crewmate to edit this theme"),
            tr!("Ask a crewmate to edit this theme"),
            Intent::AskEditTheme,
            cx,
        )
        .into_any_element(),
    ];
    if let Some(slug) = &builder.editing_slug {
        actions.push(
            outline(
                tr!("Duplicate theme"),
                tr!("Duplicate"),
                Intent::DuplicateCustomTheme(slug.clone()),
                cx,
            )
            .into_any_element(),
        );
        actions.push(
            outline(
                tr!("Delete theme"),
                tr!("Delete"),
                Intent::DeleteCustomTheme(slug.clone()),
                cx,
            )
            .border_color(theme::danger_edge())
            .text_color(theme::lava())
            .into_any_element(),
        );
    }
    actions
}

fn builder_color_grid(shell: &Shell, draft: &ThemeSeed) -> gpui::Div {
    orbist_trace::skip!("Renders the 8 base color inputs for the custom theme builder");
    div()
        .flex()
        .flex_wrap()
        .gap(px(10.0))
        .child(color_row(
            tr!("Background"),
            &shell.forms.theme_bg,
            &draft.background,
        ))
        .child(color_row(
            tr!("Surface"),
            &shell.forms.theme_surface,
            &draft.surface,
        ))
        .child(color_row(
            tr!("Raised"),
            &shell.forms.theme_raised,
            &draft.raised,
        ))
        .child(color_row(tr!("Text"), &shell.forms.theme_text, &draft.text))
        .child(color_row(
            tr!("Muted"),
            &shell.forms.theme_muted,
            &draft.muted,
        ))
        .child(color_row(
            tr!("Accent"),
            &shell.forms.theme_accent,
            &draft.accent,
        ))
        .child(color_row(
            tr!("Danger"),
            &shell.forms.theme_danger,
            &draft.danger,
        ))
        .child(color_row(
            tr!("Hairline"),
            &shell.forms.theme_hairline,
            &draft.hairline,
        ))
}

fn theme_builder_panel(
    shell: &Shell,
    builder: &ThemeBuilder,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders the inline custom theme builder with live WCAG AA checks");
    let preview_palette = themes::derive_palette(&builder.draft);
    let contrast = themes::contrast_report(&builder.draft);
    let contrast_ok = contrast.as_ref().is_ok_and(|report| report.ok());
    let contrast_line = match &contrast {
        Ok(ContrastReport {
            text_on_bg,
            focus_on_bg,
        }) => tr!(
            "Contrast · Text {text}:1 (min 4.5:1) · Focus {focus}:1 (min 3.0:1)",
            text = format!("{text_on_bg:.1}"),
            focus = format!("{focus_on_bg:.1}")
        ),
        Err(reason) => reason.clone(),
    };
    let title = if builder.editing_slug.is_some() {
        tr!("Edit custom theme")
    } else {
        tr!("Create custom theme")
    };
    let actions = builder_actions(builder, contrast_ok && preview_palette.is_ok(), cx);
    let base_label = if builder.draft.light {
        tr!("Light base")
    } else {
        tr!("Dark base")
    };

    super::card()
        .p(px(16.0))
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    label(title)
                        .text_size(size_of(15.0))
                        .text_color(theme::text())
                        .child(title),
                )
                .child(outline(
                    tr!("Toggle light or dark base"),
                    base_label,
                    Intent::ToggleThemeBase,
                    cx,
                )),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(120.0))
                        .text_size(size_of(12.5))
                        .text_color(theme::muted())
                        .child(tr!("Theme name")),
                )
                .child(
                    field(tr!("Theme name"), &shell.forms.theme_name)
                        .flex_1()
                        .min_w(px(180.0)),
                ),
        )
        .child(builder_color_grid(shell, &builder.draft))
        .child(
            div()
                .text_size(size_of(12.5))
                .text_color(if contrast_ok {
                    theme::muted()
                } else {
                    theme::lava()
                })
                .child(contrast_line),
        )
        .children(builder.error.as_ref().map(|err| {
            label(err.clone())
                .text_size(size_of(12.5))
                .text_color(theme::lava())
                .child(err.clone())
        }))
        .children(preview_palette.ok().map(builder_preview))
        .child(div().flex().flex_wrap().gap(px(8.0)).children(actions))
        .into_any_element()
}

fn custom_theme_rows(shell: &Shell, now: &Appearance, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    orbist_trace::skip!("Renders system follow, folder and selected custom theme rows");
    let custom_active = now.custom_theme.as_deref();
    let follow = custom_active.is_none() && now.theme == theme::SYSTEM;
    let mut rows = vec![
        line(
            "monitor",
            tr!("Follow the system theme"),
            "",
            vec![switch(
                &tr!("Theme: {name}", name = tr!("System")),
                follow,
                Intent::Theme(if follow { 0 } else { theme::SYSTEM }),
                cx,
            )],
        ),
        line(
            "folder",
            tr!("Themes folder"),
            &shell.themes_dir().display().to_string(),
            vec![
                outline(
                    tr!("Open themes folder"),
                    tr!("Open themes folder"),
                    Intent::OpenThemesFolder,
                    cx,
                )
                .into_any_element(),
            ],
        ),
    ];
    if let Some(custom) = custom_active.and_then(|slug| shell.themes_catalog.find(slug)) {
        let slug = custom.slug.clone();
        rows.push(
            row(tr!("Custom theme actions"))
                .child(leading("appearance"))
                .child(titled(
                    custom.name.clone(),
                    custom.path.display().to_string(),
                ))
                .child(outline(
                    tr!("Edit theme"),
                    tr!("Edit"),
                    Intent::OpenThemeBuilder(Some(slug.clone())),
                    cx,
                ))
                .child(outline(
                    tr!("Duplicate theme"),
                    tr!("Duplicate"),
                    Intent::DuplicateCustomTheme(slug.clone()),
                    cx,
                ))
                .child(
                    outline(
                        tr!("Delete theme"),
                        tr!("Delete"),
                        Intent::DeleteCustomTheme(slug),
                        cx,
                    )
                    .border_color(theme::danger_edge())
                    .text_color(theme::lava()),
                )
                .into_any_element(),
        );
    }
    rows
}

fn error_banner(message: String) -> AnyElement {
    orbist_trace::skip!("Renders an inline theme validation error banner");
    label(message.clone())
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(theme::danger_edge())
        .text_size(size_of(12.5))
        .text_color(theme::lava())
        .child(message)
        .into_any_element()
}

fn themes_section(shell: &Shell, now: &Appearance, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders built-in and custom theme tiles from the unified palette table");
    let custom_active = now.custom_theme.as_deref();
    let mut tiles: Vec<AnyElement> = THEMES
        .iter()
        .take(theme::SYSTEM)
        .enumerate()
        .filter_map(|(index, name)| {
            let palette = themes::built_in_palette(index)?;
            let current = custom_active.is_none() && index == now.theme;
            Some(theme_tile(
                format!("theme-{index}"),
                crate::locale::shown(name).to_owned(),
                palette,
                current,
                Intent::Theme(index),
                cx,
            ))
        })
        .collect();
    for custom in &shell.themes_catalog.custom {
        tiles.push(theme_tile(
            format!("custom-theme-{}", custom.slug),
            custom.name.clone(),
            custom.palette,
            custom_active == Some(custom.slug.as_str()),
            Intent::CustomTheme(custom.slug.clone()),
            cx,
        ));
    }
    tiles.push(
        act(
            tr!("Theme: Make my own"),
            Intent::OpenThemeBuilder(None),
            cx,
        )
        .flex_col()
        .w(px(220.0))
        .h(px(122.0))
        .rounded(px(12.0))
        .border_1()
        .border_dashed()
        .border_color(theme::hairline_strong())
        .text_size(size_of(13.0))
        .text_color(theme::quiet())
        .child(icon("plus", 18.0, theme::quiet()))
        .child(tr!("Make my own"))
        .into_any_element(),
    );

    let mut wrapper = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(div().flex().flex_wrap().gap(px(8.0)).children(tiles));
    if let Some(notice) = &shell.theme_notice {
        wrapper = wrapper.child(error_banner(notice.clone()));
    }
    for err in &shell.themes_catalog.errors {
        wrapper = wrapper.child(error_banner(tr!(
            "Invalid theme '{name}': {reason} (using Dark fallback)",
            name = err.slug,
            reason = err.reason
        )));
    }
    if let Some(builder) = &shell.theme_builder {
        wrapper = wrapper.child(theme_builder_panel(shell, builder, cx));
    }
    wrapper
        .child(divided(custom_theme_rows(shell, now, cx)))
        .into_any_element()
}

fn font(glyph: &str, name: &str, chosen: &str, slot: usize, cx: &mut Context<Shell>) -> AnyElement {
    let change = link(
        tr!("{name}: Change", name = name),
        tr!("Change"),
        Intent::NextFont(slot),
        cx,
    );
    line(
        glyph,
        name,
        "",
        vec![value(name, chosen), change.into_any_element()],
    )
}

fn pick(names: &[&'static str], index: usize) -> &'static str {
    names.get(index).copied().unwrap_or("")
}

fn language(now: &Appearance, cx: &mut Context<Shell>) -> Div {
    let change = link(
        tr!("Language: Change"),
        tr!("Change"),
        Intent::NextLanguage,
        cx,
    )
    .into_any_element();
    divided([line(
        "globe",
        tr!("Language"),
        "",
        vec![value(tr!("Language"), &now.language), change],
    )])
}

fn looks(now: &Appearance, cx: &mut Context<Shell>) -> Div {
    orbist_trace::skip!("Builds appearance controls from saved preferences");
    let mut choices = SIZES.to_vec();
    let selected = choices.binary_search(&now.scale).unwrap_or_else(|at| {
        choices.insert(at, now.scale);
        at
    });
    let sizes = choices
        .iter()
        .map(|size| (format!("{size}%"), Intent::Size(*size)))
        .collect();
    let size = segmented(tr!("Size"), sizes, selected, cx);
    let cards = CARD_SIZES
        .iter()
        .enumerate()
        .map(|(index, name)| {
            (
                crate::locale::shown(name).to_owned(),
                Intent::CardSize(index),
            )
        })
        .collect();
    let card_size = segmented(tr!("Default card size"), cards, now.card_size, cx);
    divided([
        line("type", tr!("Size"), "", vec![size]),
        row(tr!(
            "Default card size, {a0} chosen",
            a0 = crate::locale::shown(pick(&CARD_SIZES, now.card_size))
        ))
        .child(leading("cards"))
        .child(titled(tr!("Default card size"), ""))
        .child(card_size)
        .into_any_element(),
        flag(
            "max",
            tr!("Keep cards maximized"),
            now.keep_maximized,
            Flag::KeepMaximized,
            cx,
        ),
        flag(
            "cols",
            tr!("Show views side by side on wide windows"),
            now.side_by_side,
            Flag::SideBySide,
            cx,
        ),
        flag(
            "cpu",
            tr!("Crew model names"),
            now.crew_model_names,
            Flag::CrewModelNames,
            cx,
        ),
        flag(
            "folder",
            tr!("Group crew animation by project"),
            now.group_crew,
            Flag::GroupCrew,
            cx,
        ),
        level("drop", tr!("Window wash"), now.wash, Intent::Wash, cx),
        flag(
            "pulse",
            tr!("Reduce motion"),
            now.reduced_motion,
            Flag::ReducedMotion,
            cx,
        ),
    ])
}

fn fonts(now: &Appearance, cx: &mut Context<Shell>) -> Div {
    orbist_trace::skip!("Renders font picker rows from current appearance state");
    divided([
        font(
            "type",
            tr!("App font"),
            pick(&APP_FONTS, now.app_font),
            0,
            cx,
        ),
        font(
            "book",
            tr!("Reading font"),
            crate::locale::shown(pick(&READING_FONTS, now.reading_font)),
            1,
            cx,
        ),
        font(
            "code",
            tr!("Code font"),
            pick(&CODE_FONTS, now.code_font),
            2,
            cx,
        ),
    ])
}

fn music(now: &Appearance, cx: &mut Context<Shell>) -> Div {
    let style = pick(&STYLES, now.style);
    let next_style =
        link(tr!("Style: Change"), tr!("Change"), Intent::NextStyle, cx).into_any_element();
    let show = link(
        tr!("Yours: Show"),
        tr!("Show"),
        Intent::Ask(tr!("Show my music styles").to_owned()),
        cx,
    )
    .into_any_element();
    let describe = outline(
        tr!("Your own music: Describe your own"),
        tr!("Describe your own"),
        Intent::Ask(tr!("Make ambient music that sounds like ").to_owned()),
        cx,
    )
    .into_any_element();
    divided([
        line(
            "music",
            tr!("Style"),
            "",
            vec![value(tr!("Style"), style), next_style],
        ),
        line(
            "spark",
            tr!("Yours"),
            "",
            vec![value(tr!("Yours"), tr!("2 styles")), show],
        ),
        line("doc", tr!("Your own music"), "", vec![describe]),
        level("vol", tr!("Volume"), now.volume, Intent::Volume, cx),
        flag(
            "pause",
            tr!("Pause when you're away"),
            now.pause_when_away,
            Flag::PauseWhenAway,
            cx,
        ),
    ])
}

fn preview_sample_row() -> AnyElement {
    orbist_trace::skip!("Renders a sample readable row inside the Appearance preview card");
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::raised())
        .child(
            div()
                .text_size(size_of(13.0))
                .font_family(theme::reading())
                .text_color(theme::text())
                .child(tr!("Readable body text and focused controls stay visible.")),
        )
        .child(
            div()
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme::hairline_strong())
                .text_size(size_of(12.0))
                .text_color(theme::muted())
                .child(tr!("Sample control")),
        )
        .into_any_element()
}

fn preview_actions(shell: &Shell, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    orbist_trace::skip!("Renders Preview header Undo and Restore defaults buttons");
    let mut actions: Vec<AnyElement> = vec![
        act(tr!("Restore defaults"), Intent::ResetAppearance, cx)
            .min_w_0()
            .max_w_full()
            .min_h(px(30.0))
            .px(px(12.0))
            .py(px(4.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(theme::hairline_strong())
            .text_size(size_of(12.5))
            .child(div().min_w_0().child(tr!("Restore defaults")))
            .into_any_element(),
    ];
    if shell.appearance_undo.is_some() {
        actions.insert(
            0,
            div()
                .min_w_0()
                .max_w_full()
                .debug_selector(|| "undo-appearance".to_owned())
                .child(
                    button("undo-appearance", tr!("Undo appearance change"))
                        .min_w_0()
                        .max_w_full()
                        .min_h(px(30.0))
                        .px(px(12.0))
                        .py(px(4.0))
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(theme::hairline_strong())
                        .text_size(size_of(12.5))
                        .text_color(theme::text())
                        .child(div().min_w_0().child(tr!("Undo appearance change")))
                        .focusable()
                        .tab_stop(true)
                        .focus(|style| style.border_2().border_color(theme::accent()))
                        .on_action(cx.listener(|shell, _: &super::super::Open, window, cx| {
                            shell.undo_appearance(window, cx);
                            cx.stop_propagation();
                        }))
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.undo_appearance(window, cx);
                        })),
                )
                .into_any_element(),
        );
    }
    actions
}

fn appearance_preview(shell: &Shell, now: &Appearance, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render representative controls using the current appearance");
    let theme_label = now
        .custom_theme
        .as_deref()
        .and_then(|slug| shell.themes_catalog.find(slug).map(|c| c.name.as_str()))
        .or_else(|| THEMES.get(now.theme).map(|name| crate::locale::shown(name)))
        .unwrap_or_else(|| crate::locale::shown(THEMES[0]));
    let actions = preview_actions(shell, cx);
    section(
        tr!("Preview"),
        super::card()
            .p(px(16.0))
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(220.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(size_of(16.0))
                                    .text_color(theme::text())
                                    .child(tr!("Review is ready")),
                            )
                            .child(super::quiet(tr!(
                                "Sample task · Your changes appear here as you adjust appearance."
                            ))),
                    )
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .max_w_full()
                            .flex_wrap()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            .children(actions),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .bg(theme::accent_fill())
                            .border_1()
                            .border_color(theme::accent())
                            .text_size(size_of(12.5))
                            .text_color(theme::accent())
                            .child(tr!("Ready")),
                    )
                    .child(
                        div()
                            .font_family(theme::mono())
                            .text_size(size_of(12.5))
                            .text_color(theme::muted())
                            .child(format!(
                                "{} · {theme_label} · {}% · {}",
                                tr!("ORB-123 · 2m"),
                                now.scale,
                                crate::locale::shown(pick(&CARD_SIZES, now.card_size))
                            )),
                    ),
            )
            .child(preview_sample_row()),
    )
}

pub fn view(shell: &Shell, cx: &mut Context<Shell>) -> (Head, Vec<AnyElement>) {
    let now = shell.sources().appearance();
    orbist_trace::skip!("Display the local download status and retry control");
    let voice = shell.model_status();
    let mut model = vec![value(tr!("Voice model"), &voice.notice())];
    let action = match &voice.download {
        crate::flows::Download::Missing => Some(tr!("Download")),
        crate::flows::Download::Failed { .. } => Some(tr!("Retry")),
        _ => None,
    };
    if let Some(action) = action {
        model.push(
            button(
                "download-model",
                tr!("{action} voice model", action = action),
            )
            .child(action)
            .on_click(cx.listener(|shell, _, _, cx| shell.download_model(cx)))
            .into_any_element(),
        );
    }
    let language = language(&now, cx);
    let looks = looks(&now, cx);
    let fonts = fonts(&now, cx);
    let music = music(&now, cx);
    let sounds = divided([
        line("mic", tr!("Voice model"), "", model),
        flag("vol", tr!("Mute"), voice.muted, Flag::Mute, cx),
        flag("music", tr!("Music"), voice.music, Flag::Music, cx),
        flag(
            "bell",
            tr!("Notice sound"),
            now.notice_sound,
            Flag::NoticeSound,
            cx,
        ),
    ]);

    (
        Head::new(tr!("Appearance"), tr!("Size, color, fonts and sound.")),
        vec![
            appearance_preview(shell, &now, cx),
            section(tr!("Language"), language),
            section(tr!("Appearance"), looks),
            section(tr!("Theme"), themes_section(shell, &now, cx)),
            section(tr!("Fonts"), fonts),
            section(tr!("Ambient music"), music),
            section(tr!("Voice and notices"), sounds),
        ],
    )
}
