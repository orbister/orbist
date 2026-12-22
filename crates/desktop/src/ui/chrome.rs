use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Role,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::TitleBar;
use gpui_component::status_bar::StatusBar;

use super::Shell;
use super::boards::{act, floating, item};
use super::common::mark;
use super::common::{button, control, dot, icon, keycap, mono, size_of};
use super::stage::{self, state_color};
use super::top_bar::Menu;
use super::views;
use crate::cues::Cue;
use crate::keys::{Command, labelled};
use crate::model::{CrewState, Crewmate, Provider, pinned};
use crate::pages::Intent;
use crate::pages::SettingsTab;
use crate::session::{Overlay, Panel, Stage};
use crate::sources::Visibility;
use crate::theme;

fn tabs(shell: &Shell, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    orbist_trace::skip!("Render tab appearance from the current project snapshot");
    let switch = Command::SwitchFirstMate;
    shell
        .workspace
        .first_mates()
        .iter()
        .map(|mate| {
            let id = mate.id.clone();
            let active = shell.session.active() == mate.id;
            let (glyph, tint) = match mate.appearance {
                Some(pair) => super::common::project_mark(pair),
                None if active => ("pin", theme::accent()),
                None => ("pin", theme::quiet()),
            };
            button(
                gpui::SharedString::from(format!("tab-{}", mate.id)),
                labelled(
                    &tr!("{a0} first mate", a0 = mate.name),
                    &shell.keymap.keycap(switch),
                ),
            )
            .role(Role::Tab)
            .aria_selected(active)
            .flex_none()
            .whitespace_nowrap()
            .h(size_of(26.0))
            .px(px(10.0))
            .text_size(size_of(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if mate.appearance.is_some() {
                tint
            } else if active {
                theme::text()
            } else {
                theme::quiet()
            })
            .bg(if active {
                theme::raised()
            } else {
                theme::clear()
            })
            .child(icon(glyph, 14.0, tint))
            .child(mate.name.clone())
            .on_click(cx.listener(move |shell, _, window, cx| shell.activate(&id, window, cx)))
            .into_any_element()
        })
        .collect()
}

fn open(
    overlay: Overlay,
    cx: &mut Context<Shell>,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static {
    cx.listener(move |shell: &mut Shell, _: &gpui::ClickEvent, window, cx| {
        shell.open_overlay(overlay.clone(), window, cx);
    })
}

fn workspace_badge(shell: &Shell, cx: &mut Context<Shell>) -> Option<gpui::Stateful<Div>> {
    orbist_trace::skip!("Render the workspace switch only when there are several workspaces");
    let sources = shell.workspace.sources();
    let workspaces = sources.workspaces();
    let active_workspace = sources.active_workspace();
    (workspaces.len() > 1).then(|| {
        button(
            "workspace-badge",
            tr!("Workspace: {a0}", a0 = active_workspace),
        )
        .h(px(28.0))
        .px(px(8.0))
        .text_size(size_of(12.0))
        .text_color(theme::muted())
        .border_1()
        .border_color(theme::hairline())
        .rounded(px(6.0))
        .child(active_workspace)
        .on_click(cx.listener(|shell, _, window, cx| {
            shell.open_overlay(Overlay::Settings, window, cx);
            shell.run_setting(&Intent::Open(SettingsTab::Projects), window, cx);
        }))
    })
}

#[allow(clippy::too_many_lines)]
pub fn title_bar(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders workspace badge, mate tabs, and toolbar buttons");
    let tool = |id: &'static str, label: String, glyph: &str| {
        button(id, label.clone())
            .relative()
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            .h(size_of(28.0))
            .min_w(size_of(28.0))
            .child(icon(glyph, 15.0, theme::muted()))
    };
    let tool_row = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.0))
        .child(shell.notification_bell(cx))
        .child(shell.toolbar.button(Menu::Motion, cx))
        .child(shell.toolbar.button(Menu::Keys, cx))
        .child(
            tool("search", shell.keymap.label(Command::Search), "search")
                .px(px(6.0))
                .child(keycap(shell.keymap.keycap(Command::Search)))
                .on_click(open(Overlay::Search, cx)),
        )
        .child(
            tool(
                "board",
                labelled(Command::Board.name(), &shell.keymap.keycap(Command::Board)),
                "board",
            )
            .px(px(6.0))
            .child(keycap(shell.keymap.keycap(Command::Board)))
            .on_click(cx.listener(|shell, _, window, cx| {
                shell.show_stage(Stage::Board, window, cx);
            })),
        )
        .child({
            let count = shell.cards().len();
            tool("cards", shell.keymap.label(Command::Cards), "doc")
                .px(px(6.0))
                .children((count > 0).then(|| {
                    control(
                        "cards-count",
                        Role::Label,
                        tr!("{a0} cards", a0 = count).to_owned(),
                    )
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(999.0))
                    .bg(theme::accent().opacity(0.18))
                    .child(mono(count.to_string(), 10.5).text_color(theme::accent()))
                }))
                .child(keycap(shell.keymap.keycap(Command::Cards)))
                .on_click(open(Overlay::Cards, cx))
        })
        .child(
            tool("settings", shell.keymap.label(Command::Settings), "sliders")
                .px(px(6.0))
                .child(keycap(shell.keymap.keycap(Command::Settings)))
                .on_click(open(Overlay::Settings, cx)),
        );
    TitleBar::new()
        .h(size_of(34.0))
        .pl(px(14.0))
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(8.0))
                .child(icon("brand", 20.0, theme::accent()))
                .children(workspace_badge(shell, cx))
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .flex_shrink(1.0)
                        .overflow_hidden()
                        .items_center()
                        .gap(px(4.0))
                        .children(tabs(shell, cx)),
                )
                .child(shell.toolbar.button(Menu::Mates, cx))
                .child(
                    tool("add-project", tr!("Add project").to_owned(), "plus")
                        .flex_none()
                        .on_click(
                            cx.listener(|shell, _, window, cx| shell.add_project(window, cx)),
                        ),
                )
                .child(
                    control(
                        "switch-hint",
                        Role::Group,
                        shell.keymap.label(Command::SwitchFirstMate),
                    )
                    .relative()
                    .flex_none()
                    .child(keycap(shell.keymap.keycap(Command::SwitchFirstMate))),
                ),
        )
        .child(tool_row.pr(px(8.0)))
        .into_any_element()
}

fn side_toggle(shell: &Shell, right: bool, wide: bool, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Toggle rendering reads only local rail preferences");
    let index = usize::from(right);
    let saved = shell.collapsed_sides[index];
    let collapsed = saved || (!right && !wide);
    let interactive = right || wide;
    let label = match (right, collapsed) {
        (false, false) => tr!("Collapse sidebar"),
        (false, true) => tr!("Expand sidebar"),
        (true, false) => tr!("Collapse crew"),
        (true, true) => tr!("Expand crew"),
    };
    let glyph = if collapsed == right {
        "chevron-left"
    } else {
        "chevron"
    };
    let accessible_label = if interactive {
        label.to_owned()
    } else {
        format!("{label} · {}", tr!("Unavailable"))
    };
    let mut toggle = control(("toggle-side", index), Role::Button, accessible_label)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .rounded(px(6.0))
        .size(size_of(28.0))
        .child(icon(glyph, 14.0, theme::muted()))
        .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(label).build(window, cx));
    if interactive {
        toggle = toggle
            .cursor_pointer()
            .hover(|style| style.bg(theme::hover()))
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.collapsed_sides[index] = !saved;
                shell.workspace.save_collapsed_sides(shell.collapsed_sides);
                orbist_trace::event!("desktop.rail_toggled","right":right,"collapsed":!saved);
                shell.sync_focus(window, cx);
                cx.notify();
            }));
    } else {
        toggle = toggle.opacity(0.45);
    }
    toggle.into_any_element()
}

fn show_names(width: f32, rem: f32, collapsed: bool) -> bool {
    orbist_trace::skip!("Narrow windows only suppress names during layout");
    orbist_policy::desktop::show_names(width, rem, collapsed)
}

fn left_rail(shell: &Shell, names: bool, wide: bool, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render panel names in saved order");
    let current = shell.session.panel();
    let entries = shell.sources().panel_entries();
    let buttons = |bottom: bool, cx: &mut Context<Shell>| {
        entries
            .iter()
            .filter(|panel| {
                !panel.right && panel.bottom == bottom && panel.visibility != Visibility::Hidden
            })
            .filter_map(|panel| rail_button(&panel.name, current, names, cx))
            .collect::<Vec<_>>()
    };
    let mut rail = div()
        .debug_selector(|| "shell-sidebar".to_owned())
        .w(size_of(if names { 152.0 } else { 40.0 }))
        .h_full()
        .flex_none()
        .border_r_1()
        .border_color(theme::hairline())
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.0))
        .py(px(12.0))
        .child(
            div()
                .w_full()
                .flex()
                .justify_end()
                .pr(size_of(6.0))
                .child(side_toggle(shell, false, wide, cx)),
        )
        .children(buttons(false, cx))
        .child(div().flex_1())
        .children(buttons(true, cx));
    if names && !shell.views.no_panel_slot && current.is_some() {
        rail = rail.child(create_panel_slot(cx));
    }
    rail.into_any_element()
}

fn rail_button(
    name: &str,
    current: Option<Panel>,
    names: bool,
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    orbist_trace::skip!("Panel changes recorded at toggle_panel");
    let (id, label, panel) = match name {
        "Batches" => ("batch", tr!("Batches"), Panel::Batches),
        "Activity" => ("activity", tr!("Activity"), Panel::Activity),
        "Tasks" => ("crew", tr!("Tasks"), Panel::Tasks),
        "Knowledge" => ("knowledge", tr!("Knowledge"), Panel::Knowledge),
        _ => return None,
    };
    let chosen = current == Some(panel);
    let mut item = button(id, label)
        .aria_selected(chosen)
        .min_h(size_of(32.0))
        .w(size_of(32.0))
        .bg(if chosen {
            theme::raised()
        } else {
            theme::clear()
        })
        .child(icon(
            id,
            16.0,
            if chosen {
                theme::accent()
            } else {
                theme::muted()
            },
        ))
        .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(label).build(window, cx))
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.toggle_panel(panel, cx);
            if shell.session.panel().is_none() {
                shell.sync_focus(window, cx);
            }
        }));
    if names {
        item = item
            .w(size_of(144.0))
            .justify_start()
            .px(size_of(8.0))
            .gap(size_of(8.0))
            .text_size(size_of(13.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .debug_selector(move || format!("rail-name:{id}"))
                    .child(label),
            );
    }
    Some(item.into_any_element())
}

pub(super) const RAIL_WIDTH: f32 = 44.0;

fn rail_group(
    state: CrewState,
    label: &str,
    members: Vec<&Crewmate>,
    cx: &mut Context<Shell>,
) -> gpui::Div {
    orbist_trace::skip!("Pure right rail rendering of one crew state");
    let color = if state == CrewState::Landed {
        theme::muted()
    } else {
        state_color(state)
    };
    let count = members.len();
    let marks = members.into_iter().map(|member| {
        let key = member.key.clone();
        button(
            gpui::SharedString::from(format!("rail-{}", member.key)),
            format!("{label}: {}", member.accessible_label()),
        )
        .size(px(28.0))
        .child(
            gpui::svg()
                .path(member.provider.mark_path())
                .size(px(16.0))
                .text_color(color),
        )
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.session.focus_crew(&key);
            shell.sync_focus(window, cx);
        }))
    });
    div()
        .w(px(36.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(7.0))
        .pb(px(14.0))
        .border_b_1()
        .border_color(theme::hairline_faint())
        .child(
            control(
                gpui::SharedString::from(format!("count-{label}")),
                Role::Label,
                format!("{label}: {count}"),
            )
            .child(mark(Cue::crew(state), color, 8.0)),
        )
        .children(marks)
}

fn right_rail(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Pure right rail rendering of crew grouped by state");
    let crew = shell
        .workspace
        .first_mate(shell.session.active())
        .map_or_else(Vec::new, |mate| mate.crew.clone());
    let groups = [
        (CrewState::Asking, tr!("Asking you")),
        (CrewState::Failed, tr!("Failed")),
        (CrewState::Working, tr!("Working")),
        (CrewState::Queued, tr!("Queued")),
        (CrewState::Blocked, tr!("Blocked")),
        (CrewState::Landed, tr!("Landed")),
    ];
    super::probe::note("crew-rail");
    let mut rail = div()
        .id("crew-rail")
        .debug_selector(|| "crew-rail".to_owned())
        .w(size_of(RAIL_WIDTH))
        .h_full()
        .flex_none()
        .border_l_1()
        .border_color(theme::hairline())
        .flex()
        .flex_col()
        .items_center()
        .gap(px(14.0))
        .pt(px(12.0))
        .child(side_toggle(shell, true, true, cx));
    let offered =
        !shell.collapsed_sides[1] && shell.sources().panel_visibility("Crew") != Visibility::Hidden;
    for (state, label) in groups.into_iter().filter(|_| offered) {
        let members: Vec<_> = crew.iter().filter(|crew| crew.state == state).collect();
        if members.is_empty() {
            continue;
        }
        rail = rail.child(rail_group(state, label, members, cx));
    }
    for entry in shell.sources().panel_entries().iter().filter(|entry| {
        entry.right && entry.visibility != Visibility::Hidden && entry.name != "Crew"
    }) {
        if entry.bottom {
            rail = rail.child(div().flex_1());
        }
        if entry.name == "Automation" {
            rail = rail.child(
                button("open-automation", tr!("Automation"))
                    .size(size_of(32.0))
                    .child(icon("automation", 16.0, theme::muted()))
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new(tr!("Automation")).build(window, cx)
                    })
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.show_settings(SettingsTab::Automation, window, cx);
                    })),
            );
        } else {
            rail = rail.children(rail_button(&entry.name, shell.session.panel(), false, cx));
        }
    }
    rail.into_any_element()
}

const fn system_login(provider: Provider) -> Option<&'static str> {
    match provider {
        Provider::Claude => Some("system-claude"),
        Provider::Codex => Some("system-codex"),
        _ => None,
    }
}

fn account_menu(shell: &Shell, provider: Provider, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let name = format!("meter-{}", provider.name());
    if shell.pages.menu.as_deref() != Some(name.as_str()) {
        return None;
    }
    let mode = shell.workspace.login_mode(shell.session.active());
    let choice = |label: &str, text: String, chosen: String, account, cx: &mut Context<Shell>| {
        let glyph = if chosen == mode { "check" } else { "dots" };
        let intent = Intent::Login {
            mode: chosen,
            account,
        };
        item(label.to_owned(), glyph, text, intent, cx).into_any_element()
    };
    let auto = tr!("Auto");
    let mut choices = vec![choice(auto, auto.to_owned(), "Auto".to_owned(), None, cx)];
    for account in shell.sources().intelligence().accounts {
        if account.provider == provider.name() {
            choices.push(choice(
                &tr!("Use {account}", account = account.id()),
                account.name.clone(),
                pinned(&account.name),
                Some(account.id()),
                cx,
            ));
        }
    }
    if let Some(system) = system_login(provider) {
        choices.push(choice(
            tr!("Use the system login"),
            tr!("System login").to_owned(),
            pinned(system),
            None,
            cx,
        ));
    }
    Some(floating(true, choices))
}

pub fn status_bar(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Pure status bar rendering of already-recorded state");
    let branch = shell
        .workspace
        .first_mate(shell.session.active())
        .and_then(|mate| mate.branch.clone());
    let meter = |provider: Provider, used: Option<u8>, cx: &mut Context<Shell>| {
        let label = match used {
            Some(used) => tr!("{a0} quota {used}% used", a0 = provider.name(), used = used),
            None => tr!("{a0} quota unknown", a0 = provider.name()),
        };
        let used = used.unwrap_or_default();
        let color = if used >= 80 {
            theme::ember()
        } else {
            theme::accent()
        };
        let button = act(
            label,
            Intent::Menu(format!("meter-{}", provider.name())),
            cx,
        )
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(
            gpui::svg()
                .path(provider.mark_path())
                .size(px(12.0))
                .text_color(theme::muted()),
        )
        .child(
            div()
                .w(px(40.0))
                .h(px(3.0))
                .rounded(px(2.0))
                .bg(theme::hover())
                .child(
                    div()
                        .h(px(3.0))
                        .rounded(px(2.0))
                        .w(px(0.4 * f32::from(used)))
                        .bg(color),
                ),
        );
        div()
            .relative()
            .flex_none()
            .child(button)
            .children(account_menu(shell, provider, cx))
    };
    let mut left = div().flex().items_center().gap(px(16.0));
    if let Some(branch) = branch {
        left = left.child(
            control(
                "branch",
                Role::Label,
                tr!("Branch {branch}", branch = branch),
            )
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(icon("branch", 12.0, theme::quiet()))
            .child(mono(branch, 11.0)),
        );
    }
    left = left.child(
        control(
            "computer",
            Role::Label,
            tr!(
                "Computer {a0}",
                a0 = super::notifications::device_label(shell.workspace.computer())
            ),
        )
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(dot(theme::accent(), 6.0))
        .child(mono(
            super::notifications::device_label(shell.workspace.computer()),
            11.0,
        )),
    );
    let right = div().flex().items_center().gap(px(16.0)).children(
        shell
            .workspace
            .quotas()
            .iter()
            .map(|quota| meter(quota.provider, quota.used_percent, cx))
            .collect::<Vec<_>>(),
    );
    StatusBar::new()
        .left(left)
        .right(right)
        .h(px(28.0))
        .px(px(14.0))
        .bg(theme::void())
        .border_color(theme::hairline())
        .text_color(theme::quiet())
        .into_any_element()
}

fn center(shell: &Shell, avail_width: f32, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Window presentation only, shortcut and layout preferences stay local");
    if let Some(stage) = views::stage(shell, cx) {
        return div()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(stage)
            .into_any_element();
    }
    if shell.quiet() {
        views::greeting(shell, cx)
    } else {
        stage::view_in(shell, avail_width, cx)
    }
}

fn column() -> Div {
    orbist_trace::skip!("Window presentation only, shortcut and layout preferences stay local");
    div()
        .debug_selector(|| "panel-column".to_owned())
        .w(size_of(240.0))
        .max_w(gpui::relative(0.38))
        .flex_none()
        .h_full()
        .p(size_of(8.0))
        .flex()
        .flex_col()
        .justify_end()
        .gap(size_of(8.0))
        .border_color(theme::hairline())
}

fn create_panel_slot(cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render the optional panel creation prompt");
    let ask = button("create-panel", tr!("Create your own panel"))
        .w_full()
        .justify_start()
        .gap(px(8.0))
        .child(icon("plus", 14.0, theme::accent()))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .text_size(size_of(13.0))
                .child(tr!("Create your own panel")),
        )
        .on_click(cx.listener(|shell, _, window, cx| {
            shell.start_with(tr!("Create a panel that shows "), window, cx);
        }));
    let hide = button("hide-create-panel", tr!("Hide the new panel slot"))
        .text_size(size_of(12.0))
        .text_color(theme::quiet())
        .child(tr!("Hide"))
        .on_click(cx.listener(|shell, _, _, cx| {
            shell.views.no_panel_slot = true;
            cx.notify();
        }));
    div()
        .w_full()
        .min_w_0()
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .rounded(px(14.0))
        .border_1()
        .border_dashed()
        .border_color(theme::hairline_strong())
        .child(ask)
        .child(hide)
        .child(
            div()
                .text_size(size_of(12.0))
                .text_color(theme::quiet())
                .child(tr!("Tell your first mate what this should show")),
        )
        .into_any_element()
}

pub fn main_view(shell: &Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("The main view only renders current workspace and release state");
    let width: f32 = window.viewport_size().width.into();
    let rem: f32 = window.rem_size().into();
    let wide = width >= rem * 57.0;
    let names = show_names(width, rem, shell.collapsed_sides[0]);
    let scale = rem / 16.0;
    let left_w = scale * if names { 152.0 } else { 40.0 };
    let panel_w = if shell.session.panel().is_some() {
        (scale * 240.0).min(width * 0.38)
    } else {
        0.0
    };
    let right_w = scale * 44.0;
    let center_w = (width - left_w - panel_w - right_w).max(0.0);
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(title_bar(shell, cx))
        .children(shell.update_banner(cx))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(left_rail(shell, names, wide, cx))
                .children(
                    shell
                        .session
                        .panel()
                        .map(|panel| column().border_r_1().child(views::panel(shell, panel, cx))),
                )
                .child(center(shell, center_w, cx))
                .child(right_rail(shell, cx)),
        )
        .child(status_bar(shell, cx))
        .into_any_element()
}

#[cfg(test)]
mod project_tests {
    use super::*;
    #[gpui::test]
    fn project_tab_and_center_share_the_selected_mark(cx: &mut gpui::TestAppContext) {
        use crate::{
            fixture::FixtureWorkspace,
            ui::{self, Motion},
        };
        cx.update(ui::init);
        let (shell, cx) = cx.add_window_view(|window, cx| {
            Shell::new(
                std::rc::Rc::new(FixtureWorkspace::managed()),
                Motion::Frozen(0.),
                window,
                cx,
            )
        });
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                for (id, glyph) in [("orbist", "folder"), ("fieldnotes", "bolt")] {
                    shell.activate(id, window, cx);
                    let mate = shell.workspace.first_mate(shell.session.active()).unwrap();
                    let (icon, tint) = ui::common::project_mark(mate.appearance.unwrap());
                    assert_eq!(icon, glyph);
                    assert_ne!(tint, theme::quiet());
                    assert_eq!(tabs(shell, cx).len(), shell.workspace.first_mates().len());
                    drop(stage::view(shell, cx));
                }
            });
        });
    }
}
