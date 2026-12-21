use gpui::{
    AnyElement, AppContext, BoxShadow, Context, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, Role, SharedString, StatefulInteractiveElement, Styled, Window, div,
    point, prelude::FluentBuilder, px,
};
use gpui_component::StyledExt as _;

use super::super::Shell;
use super::super::common::{control, dot, heading, icon, mark, size_of};
use super::{Head, act, card, label, outline, row, section, titled};
use crate::cues::Cue;
use crate::pages::Intent;
use crate::sources::{PanelEntry, Visibility, default_panels};
use crate::theme;

const RAILS: [(&str, bool); 2] = [("Left rail", false), ("Right rail", true)];
const ZONES: [(&str, bool); 2] = [("Top", false), ("Bottom", true)];
const STACK_VIEWPORT_WIDTH: f32 = 1000.0;
const STACK_TEXT_SCALE: u16 = 130;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PanelLayoutSummary {
    pub left_visible: usize,
    pub right_visible: usize,
    pub hidden: usize,
    pub at_defaults: bool,
}

pub(crate) fn summarize_panel_layout(entries: &[PanelEntry]) -> PanelLayoutSummary {
    orbist_trace::skip!("Pure read-only summary of current local panel layout");
    let mut left_visible = 0;
    let mut right_visible = 0;

    let mut hidden = 0;
    for panel in entries {
        match panel.visibility {
            Visibility::Hidden => hidden += 1,
            _ if panel.right => right_visible += 1,
            _ => left_visible += 1,
        }
    }
    PanelLayoutSummary {
        left_visible,
        right_visible,
        hidden,
        at_defaults: entries == default_panels().as_slice(),
    }
}

pub(crate) fn stack_panel_rails(viewport_width_px: f32, scale_percent: u16) -> bool {
    orbist_trace::skip!("Pure responsive layout breakpoint for stacking panel rails");
    viewport_width_px < STACK_VIEWPORT_WIDTH || scale_percent >= STACK_TEXT_SCALE
}

pub(crate) fn next_panel_place(right: bool, bottom: bool) -> (bool, bool) {
    orbist_trace::skip!("Pure four-slot panel rail placement cycle");
    if bottom {
        (!right, false)
    } else {
        (right, true)
    }
}

struct Dragged(String);

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(theme::accent())
            .bg(theme::raised())
            .text_size(size_of(12.5))
            .text_color(theme::text())
            .child(self.0.clone())
    }
}

fn glyph(name: &str) -> &'static str {
    orbist_trace::skip!("Static panel icon mapping");
    match name {
        "Batches" => "batch",
        "Automation" => "automation",
        "Activity" => "activity",
        "Tasks" => "board",
        "Knowledge" => "knowledge",
        "Crew" => "crew",
        _ => "doc",
    }
}

fn next_place(panel: &PanelEntry) -> Intent {
    orbist_trace::skip!("Compute next rail slot intent from current panel placement");
    let (right, bottom) = next_panel_place(panel.right, panel.bottom);
    Intent::MovePanel(panel.name.clone(), right, bottom)
}

fn zone_box() -> gpui::Div {
    orbist_trace::skip!("Build dashed rail zone container");
    div()
        .flex()
        .flex_col()
        .rounded(px(12.0))
        .border_1()
        .border_dashed()
        .border_color(theme::hairline())
}

fn preview_rail(entries: &[PanelEntry], right: bool) -> gpui::Div {
    orbist_trace::skip!("Render visible local panels in the preview rail");
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .children(ZONES.map(|(_, bottom)| {
            zone_box()
                .h(px(84.0))
                .p(px(8.0))
                .gap(px(6.0))
                .overflow_hidden()
                .when(bottom, Styled::justify_end)
                .children(
                    entries
                        .iter()
                        .filter(|panel| panel.right == right && panel.bottom == bottom)
                        .filter(|panel| panel.visibility != Visibility::Hidden)
                        .map(|panel| {
                            let shown = panel.visibility == Visibility::Shown;
                            div()
                                .h(px(if shown { 28.0 } else { 16.0 }))
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(if shown {
                                    theme::accent()
                                } else {
                                    theme::hairline_strong()
                                })
                                .bg(if shown {
                                    theme::accent_fill()
                                } else {
                                    theme::raised()
                                })
                        }),
                )
        }))
}

fn miniature(entries: &[PanelEntry], summary: PanelLayoutSummary) -> AnyElement {
    orbist_trace::skip!("Render the current panel layout without changing it");
    let spoken = SharedString::from(tr!(
        "Window preview: {a0} panels left, {a1} panels right",
        a0 = summary.left_visible,
        a1 = summary.right_visible
    ));
    let counts = tr!(
        "{a0} left · {a1} right · {a2} hidden",
        a0 = summary.left_visible,
        a1 = summary.right_visible,
        a2 = summary.hidden
    );
    let scope_note = if summary.at_defaults {
        tr!("Default layout · On this computer")
    } else {
        tr!("Customized · On this computer")
    };
    let stage = zone_box()
        .flex_1()
        .min_w_0()
        .justify_center()
        .px(px(10.0))
        .child(
            div()
                .h(px(64.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(theme::hairline_strong())
                .bg(theme::accent_fill())
                .shadow(vec![BoxShadow {
                    color: theme::accent().opacity(0.2),
                    offset: point(px(0.0), px(0.0)),
                    blur_radius: px(18.0),
                    spread_radius: px(0.0),
                    inset: false,
                }]),
        );
    section(
        tr!("Current layout"),
        card()
            .p(px(18.0))
            .gap(px(14.0))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        label(counts.clone())
                            .min_w_0()
                            .font_family(theme::mono())
                            .text_size(size_of(12.0))
                            .text_color(theme::muted())
                            .child(counts),
                    )
                    .child(
                        label(scope_note)
                            .min_w_0()
                            .text_size(size_of(12.0))
                            .text_color(if summary.at_defaults {
                                theme::quiet()
                            } else {
                                theme::accent()
                            })
                            .child(scope_note),
                    ),
            )
            .child(
                control("window-preview", Role::Image, spoken)
                    .flex()
                    .gap(px(16.0))
                    .h(px(180.0))
                    .child(preview_rail(entries, false))
                    .child(stage)
                    .child(preview_rail(entries, true)),
            ),
    )
}

fn grip() -> gpui::Div {
    orbist_trace::skip!("Render decorative drag handle dots");
    div()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .children((0..3).map(|_| {
            div()
                .flex()
                .gap(px(3.0))
                .children((0..2).map(|_| dot(theme::quiet(), 2.5)))
        }))
}

fn display_name(panel: &PanelEntry) -> &str {
    orbist_trace::skip!("Translate built-in panel names without changing stored identifiers");
    match panel.name.as_str() {
        "Activity" => tr!("Activity"),
        "Tasks" => tr!("Tasks"),
        "Knowledge" => tr!("Knowledge"),
        "Batches" => tr!("Batches"),
        "Automation" => tr!("Automation"),
        "Crew" => tr!("Crew"),
        "Standup notes" => tr!("Standup notes"),
        name => name,
    }
}

fn display_note(note: &str) -> &str {
    orbist_trace::skip!("Translate known built-in panel empty notes");
    match note {
        "Shows once there is knowledge" => tr!("Shows once there is knowledge"),
        "Nothing to show right now" => tr!("Nothing to show right now"),
        other => other,
    }
}

fn display_only(only: &str) -> &str {
    orbist_trace::skip!("Translate known built-in panel scope notes");
    match only {
        "2 projects" => tr!("2 projects"),
        other => other,
    }
}

fn pill(panel: &PanelEntry, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Read-only rendering of one panel choice");
    let state = panel.visibility;
    let state_label = crate::locale::shown(state.name());
    let (text, edge, cue, tint) = match state {
        Visibility::Shown => (theme::text(), theme::accent(), Cue::Solid, theme::accent()),
        Visibility::Collapsed => (
            theme::muted(),
            theme::hairline_strong(),
            Cue::Solid,
            theme::quiet(),
        ),
        Visibility::Hidden => (
            theme::quiet(),
            theme::hairline_strong(),
            Cue::Ring,
            theme::quiet(),
        ),
    };
    act(
        format!("{}: {state_label}", display_name(panel)),
        Intent::CyclePanel(panel.name.clone()),
        cx,
    )
    .flex_none()
    .h(px(24.0))
    .px(px(10.0))
    .gap(px(6.0))
    .rounded_full()
    .border_1()
    .border_color(edge)
    .text_size(size_of(11.5))
    .text_color(text)
    .child(mark(cue, tint, 6.0))
    .child(state_label)
    .into_any_element()
}

fn panel_row(panel: &PanelEntry, stacked: bool, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render panel controls using stable stored identifiers");
    let name = display_name(panel).to_owned();
    let state_label = crate::locale::shown(panel.visibility.name());
    let side = if panel.right {
        tr!("right rail")
    } else {
        tr!("left rail")
    };
    let note = panel
        .empty_note
        .as_deref()
        .map_or("", display_note)
        .to_owned();
    let only = panel.only.as_deref().map(|only| {
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(5.0))
            .text_size(size_of(11.0))
            .text_color(theme::muted())
            .child(icon("folder", 11.0, theme::quiet()))
            .child(div().min_w_0().child(display_only(only).to_owned()))
    });
    let handle = act(tr!("{name}: Move", name = name), next_place(panel), cx)
        .flex_none()
        .size(px(16.0))
        .cursor_grab()
        .child(grip())
        .on_drag(panel.name.clone(), |name, _, _, cx| {
            cx.new(|_| Dragged(name.clone()))
        });
    let controls = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(pill(panel, cx))
        .child(
            act(
                tr!("{name}: Remove", name = name),
                Intent::RemovePanel(panel.name.clone()),
                cx,
            )
            .flex_none()
            .size(px(22.0))
            .child(icon("x", 11.0, theme::quiet())),
        );
    row(format!("{name}: {side}, {state_label}"))
        .when(!stacked, Styled::flex_nowrap)
        .gap(px(10.0))
        .px(px(12.0))
        .child(handle)
        .child(icon(glyph(&panel.name), 15.0, theme::muted()))
        .child(
            div()
                .flex_1()
                .min_w(px(120.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .min_w_0()
                        .text_size(size_of(14.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(name.clone()),
                )
                .children((!note.is_empty()).then(|| {
                    div()
                        .min_w_0()
                        .text_size(size_of(11.0))
                        .text_color(theme::quiet())
                        .child(note)
                }))
                .children(only),
        )
        .child(controls)
        .into_any_element()
}

fn drop_zone(
    title: &str,
    right: bool,
    bottom: bool,
    stacked: bool,
    entries: &[PanelEntry],
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Render one panel drop zone and dispatch MovePanel on drop");
    let rows: Vec<_> = entries
        .iter()
        .filter(|panel| panel.right == right && panel.bottom == bottom)
        .enumerate()
        .map(|(index, panel)| {
            div()
                .when(index > 0, |row| {
                    row.border_t_1().border_color(theme::hairline_faint())
                })
                .child(panel_row(panel, stacked, cx))
        })
        .collect();
    let empty = rows.is_empty().then(|| {
        div()
            .px(px(14.0))
            .py(px(8.0))
            .text_size(size_of(12.0))
            .text_color(theme::quiet())
            .child(tr!("Drag a panel here"))
    });
    let spoken = format!("{} {title}", if right { tr!("Right") } else { tr!("Left") });
    label(spoken)
        .flex()
        .flex_col()
        .min_h(px(84.0))
        .rounded(px(16.0))
        .border_1()
        .border_dashed()
        .border_color(theme::hairline_strong())
        .bg(theme::surface())
        .child(div().px(px(14.0)).pt(px(10.0)).child(heading(title)))
        .children(rows)
        .children(empty)
        .drag_over::<String>(|style, _, _, _| style.border_color(theme::accent()))
        .on_drop(cx.listener(move |shell, name: &String, window, cx| {
            let moved = Intent::MovePanel(name.clone(), right, bottom);
            shell.run_setting(&moved, window, cx);
        }))
        .into_any_element()
}

pub fn view(
    shell: &Shell,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> (Head, Vec<AnyElement>) {
    orbist_trace::skip!("Render local Panels settings page from current preferences");
    let entries = shell.sources().panel_entries();
    let summary = summarize_panel_layout(&entries);
    let stacked = stack_panel_rails(
        f32::from(window.viewport_size().width),
        shell.sources().appearance().scale,
    );
    let rails: Vec<_> = RAILS
        .into_iter()
        .map(|(title, right)| {
            let title = crate::locale::shown(title);
            let zones: Vec<_> = ZONES
                .into_iter()
                .map(|(zone, bottom)| {
                    drop_zone(
                        crate::locale::shown(zone),
                        right,
                        bottom,
                        stacked,
                        &entries,
                        cx,
                    )
                })
                .collect();
            div()
                .when(stacked, Styled::w_full)
                .when(!stacked, |col| col.flex_1().min_w_0())
                .child(section(title, div().v_flex().gap(px(12.0)).children(zones)))
        })
        .collect();
    let reset_note = if summary.at_defaults {
        tr!("All panels are in their default positions on this computer")
    } else {
        tr!("Every panel goes back to where it started")
    };
    let reset = card().child(
        row(tr!("Reset to defaults"))
            .child(icon("reset", 16.0, theme::lava()))
            .child(titled(tr!("Reset to defaults"), reset_note).text_color(theme::lava()))
            .child(
                outline(
                    tr!("Reset to defaults: Reset"),
                    tr!("Reset"),
                    Intent::ResetPanels,
                    cx,
                )
                .border_color(theme::danger_edge())
                .text_color(theme::lava()),
            ),
    );
    let rail_layout = div()
        .flex()
        .when(stacked, |layout| layout.flex_col().gap(px(20.0)))
        .when(!stacked, |layout| layout.items_start().gap(px(28.0)))
        .children(rails)
        .into_any_element();
    (
        Head::new(
            tr!("Panels"),
            tr!("Drag a panel to move it. Click its state to show, collapse or hide it."),
        ),
        vec![
            miniature(&entries, summary),
            rail_layout,
            section(tr!("Start over"), reset),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::{cycle_panel, move_panel};

    #[test]
    fn panel_notes_preserve_custom_content() {
        assert_eq!(display_note("custom"), "custom");
        assert_eq!(display_note(""), "");
    }

    #[test]
    fn summary_reflects_defaults_and_mutations() {
        let mut panels = default_panels();
        let initial = summarize_panel_layout(&panels);
        assert!(initial.at_defaults);
        assert_eq!(initial.left_visible, 3);
        assert_eq!(initial.right_visible, 3);
        assert_eq!(initial.hidden, 1);

        cycle_panel(&mut panels, "Activity");
        move_panel(&mut panels, "Tasks", true, true);
        let updated = summarize_panel_layout(&panels);
        assert!(!updated.at_defaults);
        assert_eq!(updated.left_visible, 1);
        assert_eq!(updated.right_visible, 4);
        assert_eq!(updated.hidden, 2);
        assert_eq!(
            updated.left_visible + updated.right_visible + updated.hidden,
            panels.len()
        );
    }

    #[test]
    fn rails_stack_on_narrow_windows_and_large_scales() {
        assert!(stack_panel_rails(640.0, 100));
        assert!(stack_panel_rails(899.0, 100));
        assert!(stack_panel_rails(900.0, 100));
        assert!(stack_panel_rails(999.0, 100));
        assert!(!stack_panel_rails(1000.0, 100));
        assert!(!stack_panel_rails(1280.0, 100));
        assert!(stack_panel_rails(1280.0, 150));
        assert!(stack_panel_rails(1280.0, 130));
    }

    #[test]
    fn next_panel_place_cycles_all_four_slots() {
        let mut slot = (false, false);
        let mut visited = Vec::new();
        for _ in 0..4 {
            visited.push(slot);
            slot = next_panel_place(slot.0, slot.1);
        }
        assert_eq!(slot, (false, false));
        assert_eq!(
            visited,
            vec![(false, false), (false, true), (true, false), (true, true)]
        );
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    fn verify_next_panel_place_cycles_all_four_slots() {
        orbist_trace::skip!("Bounded panel layout proof uses synthetic state");
        let start = (kani::any::<bool>(), kani::any::<bool>());
        let s1 = next_panel_place(start.0, start.1);
        let s2 = next_panel_place(s1.0, s1.1);
        let s3 = next_panel_place(s2.0, s2.1);
        let s4 = next_panel_place(s3.0, s3.1);
        assert_ne!(start, s1);
        assert_ne!(start, s2);
        assert_ne!(start, s3);
        assert_ne!(s1, s2);
        assert_ne!(s1, s3);
        assert_ne!(s2, s3);
        assert_eq!(s4, start);
    }

    #[kani::proof]
    fn verify_visibility_cycle_returns_after_three_steps() {
        orbist_trace::skip!("Bounded panel layout proof uses synthetic state");
        let idx: u8 = kani::any();
        kani::assume(idx < 3);
        let start = match idx {
            0 => Visibility::Shown,
            1 => Visibility::Collapsed,
            _ => Visibility::Hidden,
        };
        let v1 = start.next();
        let v2 = v1.next();
        let v3 = v2.next();
        assert_ne!(start, v1);
        assert_ne!(start, v2);
        assert_ne!(v1, v2);
        assert_eq!(v3, start);
    }

    #[kani::proof]
    fn verify_stack_panel_rails_bounds() {
        orbist_trace::skip!("Bounded panel layout proof uses synthetic state");
        let width: f32 = kani::any();
        let scale: u16 = kani::any();
        kani::assume(width.is_finite() && width >= 0.0 && width <= 4096.0);
        kani::assume(scale >= 50 && scale <= 300);
        let stacked = stack_panel_rails(width, scale);
        if width < STACK_VIEWPORT_WIDTH || scale >= STACK_TEXT_SCALE {
            assert!(stacked);
        } else {
            assert!(!stacked);
        }
    }

    #[kani::proof]
    fn verify_panel_layout_summary_counts_conserve_total() {
        orbist_trace::skip!("Bounded panel layout proof uses synthetic state");
        let len: usize = kani::any();
        kani::assume(len <= 4);
        let mut entries = Vec::with_capacity(len);
        for _ in 0..len {
            let v: u8 = kani::any();
            kani::assume(v < 3);
            let visibility = match v {
                0 => Visibility::Shown,
                1 => Visibility::Collapsed,
                _ => Visibility::Hidden,
            };
            entries.push(PanelEntry {
                name: String::new(),
                right: kani::any(),
                bottom: kani::any(),
                only: None,
                visibility,
                empty_note: None,
            });
        }
        let summary = summarize_panel_layout(&entries);
        assert_eq!(
            summary.left_visible + summary.right_visible + summary.hidden,
            len
        );
    }
}
