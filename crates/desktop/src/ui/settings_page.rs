use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Role,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use gpui_component::TitleBar;

use super::Shell;
use super::boards::{self, Head};
use super::common::{button, control, dot, glyph, heading, icon, keycap, mono, size_of};
use crate::keys::Command;
use crate::keys::labelled;
use crate::pages::{Crumb, Intent, SettingsTab};
use crate::settings::{Control, SettingsRow};
use crate::theme;

const GROUPS: [(&str, &[(&str, &str)]); 4] = [
    (
        "Intelligence",
        &[
            ("Accounts", "intelligence"),
            ("Routing", "pulse"),
            ("Token optimization", "pulse"),
            ("Usage & costs", "usage"),
            ("Limits & safeguards", "shield"),
        ],
    ),
    (
        "Personal",
        &[
            ("General", "general"),
            ("Appearance", "appearance"),
            ("Keyboard", "keyboard"),
            ("Panels", "panels"),
        ],
    ),
    (
        "Workspace",
        &[
            ("Projects", "projects"),
            ("Skills", "runbooks"),
            ("Automation", "automation"),
        ],
    ),
    (
        "Connections",
        &[
            ("Devices", "devices"),
            ("Integrations", "integrations"),
            ("Secrets", "secrets"),
        ],
    ),
];

const PLAIN_TABS: [(&str, SettingsTab); 16] = [
    ("Accounts", SettingsTab::Intelligence),
    ("Routing", SettingsTab::Routing),
    ("Token optimization", SettingsTab::Models),
    ("Usage & costs", SettingsTab::Usage),
    ("Limits & safeguards", SettingsTab::Limits),
    ("General", SettingsTab::General),
    ("Appearance", SettingsTab::Appearance),
    ("Keyboard", SettingsTab::Keyboard),
    ("Panels", SettingsTab::Panels),
    ("Projects", SettingsTab::Projects),
    ("Skills", SettingsTab::Runbooks),
    ("Automation", SettingsTab::Automation),
    ("Devices", SettingsTab::Devices),
    ("Integrations", SettingsTab::Integrations),
    ("Secrets", SettingsTab::Secrets),
    ("Observe", SettingsTab::Observe),
];

#[cfg(any(debug_assertions, feature = "alpha"))]
fn developer_group(
    shell: &Shell,
) -> Option<(&'static str, &'static [(&'static str, &'static str)])> {
    orbist_trace::skip!("Pure settings tab visibility check for developer builds");
    crate::pages::observe_shown(shell.sources()).then(|| {
        let tabs: &'static [(&str, &str)] = &[("Observe", "flask")];
        ("Developer", tabs)
    })
}

#[cfg(not(any(debug_assertions, feature = "alpha")))]
fn developer_group(_: &Shell) -> Option<(&'static str, &'static [(&'static str, &'static str)])> {
    orbist_trace::skip!("Developer group is excluded from normal release builds");
    None
}

fn child_entry(
    section: SettingsTab,
    child: SettingsTab,
    name: &str,
    current: bool,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders one child page below its open section");
    let parent = crate::locale::shown(match section.crumb() {
        Crumb::Named(parent) => parent,
        Crumb::Detail => "Settings",
    });
    let id = gpui::SharedString::from(format!("child-{name}"));
    super::settings_scroll::reveal_tab_stop(
        button(
            id.clone(),
            tr!("{section}: {name}", section = parent, name = name),
        )
        .role(Role::Tab)
        .aria_selected(current)
        .justify_start()
        .min_h(px(30.0))
        .py(px(2.0))
        .pl(px(35.0))
        .pr(px(10.0))
        .rounded(px(8.0))
        .text_size(size_of(13.0))
        .text_color(if current {
            theme::text()
        } else {
            theme::quiet()
        })
        .bg(if current {
            theme::raised()
        } else {
            theme::clear()
        })
        .children(current.then(|| dot(theme::accent(), 5.0)))
        .child(div().min_w_0().child(name.to_owned()))
        .on_action(cx.listener(move |shell, _: &super::Open, window, cx| {
            shell.run_setting(&Intent::Open(child), window, cx);
            cx.stop_propagation();
        }))
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.run_setting(&Intent::Open(child), window, cx);
        })),
        id,
        cx,
    )
    .into_any_element()
}

fn navigation_entries(
    tab: &'static str,
    glyph: &str,
    open: SettingsTab,
    title: &str,
    cx: &mut Context<Shell>,
) -> Vec<AnyElement> {
    orbist_trace::skip!("Render one settings tab and its children");
    let target = PLAIN_TABS
        .iter()
        .find(|(label, _)| *label == tab)
        .map_or(SettingsTab::General, |(_, target)| *target);
    let current = target == open;
    let inside = target == open.group();
    let entry = super::settings_scroll::reveal_tab_stop(
        button(tab, crate::locale::shown(tab))
            .role(Role::Tab)
            .aria_selected(current)
            .justify_start()
            .min_h(px(34.0))
            .py(px(2.0))
            .px(px(10.0))
            .rounded(px(8.0))
            .text_size(size_of(13.5))
            .text_color(if inside {
                theme::text()
            } else {
                theme::quiet()
            })
            .bg(if current {
                theme::raised()
            } else {
                theme::clear()
            })
            .child(icon(
                glyph,
                15.0,
                if current {
                    theme::accent()
                } else {
                    theme::quiet()
                },
            ))
            .child(div().min_w_0().child(crate::locale::shown(tab)))
            .children((tab == "Devices").then(|| dot(theme::ember(), 6.0)))
            .on_action(cx.listener(move |shell, _: &super::Open, window, cx| {
                shell.run_setting(&Intent::Open(target), window, cx);
                cx.stop_propagation();
            }))
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.run_setting(&Intent::Open(target), window, cx);
            })),
        tab,
        cx,
    )
    .into_any_element();
    let mut entries = vec![entry];
    if inside && target != SettingsTab::Intelligence {
        for child in target.children() {
            let label = match child.crumb() {
                Crumb::Named(label) => crate::locale::shown(label).to_owned(),
                Crumb::Detail => title.to_owned(),
            };
            entries.push(child_entry(target, *child, &label, *child == open, cx));
        }
        if open != target && matches!(open.crumb(), Crumb::Detail) {
            entries.push(child_entry(target, open, title, true, cx));
        }
    }
    entries
}

fn search_field(shell: &Shell) -> AnyElement {
    orbist_trace::skip!("Renders the settings navigation search input");
    control(
        tr!("Find a setting"),
        Role::SearchInput,
        tr!("Find a setting"),
    )
    .w_full()
    .flex()
    .items_center()
    .gap(px(8.0))
    .min_h(px(34.0))
    .px(px(10.0))
    .rounded(px(8.0))
    .border_1()
    .border_color(theme::hairline_strong())
    .bg(theme::surface())
    .child(glyph("search", 14.0, theme::quiet()))
    .child(
        div().flex_1().min_w_0().child(
            gpui_component::input::Input::new(&shell.forms.settings_search).appearance(false),
        ),
    )
    .child(keycap("/"))
    .child(super::settings_scroll::reveal_input(
        shell.forms.settings_search.clone(),
    ))
    .into_any_element()
}

fn navigation(shell: &Shell, title: &str, narrow: bool, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders the settings sidebar from the open page");
    let open = shell.pages.tab;
    let extra = developer_group(shell);
    let query = shell
        .forms
        .settings_search
        .read(cx)
        .value()
        .trim()
        .to_lowercase();
    let groups: Vec<_> = GROUPS
        .into_iter()
        .chain(extra)
        .filter_map(|(name, tabs)| {
            let tabs = tabs
                .iter()
                .filter(|(tab, _)| {
                    let aliases = match *tab {
                        "Accounts" => tr!("intelligence providers subscriptions"),
                        "Routing" => tr!("models assignments reasoning"),
                        "Token optimization" => tr!("models system 1 decisions savings"),
                        "Usage & costs" => tr!("usage quotas spend"),
                        "Limits & safeguards" => tr!("limits budgets approvals"),
                        "General" => tr!("startup notifications updates files dictation"),
                        "Appearance" => tr!("theme fonts color size motion"),
                        "Keyboard" => tr!("shortcuts keys bindings"),
                        "Panels" => tr!("layout rails visibility"),
                        "Projects" => tr!("folders repositories access"),
                        "Skills" => tr!("runbooks skills workflows guidance steps"),
                        "Automation" => tr!("schedules triggers rules"),
                        "Devices" => tr!("computers pairing workers"),
                        "Integrations" => tr!("services mcp tools"),
                        "Secrets" => tr!("credentials keys vault"),
                        _ => "",
                    };
                    query.is_empty()
                        || crate::locale::shown(tab).to_lowercase().contains(&query)
                        || crate::locale::shown(name).to_lowercase().contains(&query)
                        || aliases.contains(&query)
                })
                .flat_map(|(tab, glyph)| navigation_entries(tab, glyph, open, title, cx))
                .collect::<Vec<_>>();
            if tabs.is_empty() {
                return None;
            }
            Some(
                div()
                    .flex()
                    .flex_col()
                    .when(narrow, |group| group.flex_1().min_w(px(140.0)))
                    .gap(px(2.0))
                    .child(
                        div()
                            .px(px(10.0))
                            .pb(px(6.0))
                            .child(heading(crate::locale::shown(name))),
                    )
                    .children(tabs),
            )
        })
        .collect();
    let no_matches = groups.is_empty();
    let groups = div()
        .flex()
        .when(narrow, gpui::Styled::flex_wrap)
        .when(!narrow, gpui::Styled::flex_col)
        .gap(px(if narrow { 12.0 } else { 20.0 }))
        .children(groups);
    div()
        .when(narrow, |nav| nav.w_full().px(px(12.0)))
        .when(!narrow, |nav| {
            nav.w(size_of(200.0)).min_w(px(200.0)).flex_none()
        })
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(search_field(shell))
        .children(no_matches.then(|| boards::quiet(tr!("No matching pages. Try another search."))))
        .child(groups)
        .into_any_element()
}

fn switch(label: &str, on: bool) -> AnyElement {
    let state = if on { tr!("on") } else { tr!("off") };
    control(
        gpui::SharedString::from(format!("switch-{label}")),
        Role::Switch,
        format!("{label}, {state}"),
    )
    .flex_none()
    .w(px(34.0))
    .h(px(20.0))
    .rounded_full()
    .border_1()
    .border_color(if on { theme::accent() } else { theme::edge() })
    .bg(if on {
        theme::accent_fill()
    } else {
        theme::hover()
    })
    .flex()
    .items_center()
    .px(px(2.0))
    .justify_start()
    .children(on.then(|| div().flex_1()))
    .child(div().size(px(14.0)).rounded_full().bg(if on {
        theme::accent()
    } else {
        theme::quiet()
    }))
    .into_any_element()
}

fn button_intent(label: &str, action: &str) -> Option<Intent> {
    orbist_trace::skip!("Pure settings button mapping; run_setting traces the selected intent");
    if label == "Purge task data" || label == tr!("Purge task data") {
        Some(Intent::PromptPurge)
    } else if label == "Delete all local data" || label == tr!("Delete all local data") {
        Some(Intent::PromptReset)
    } else if action == tr!("Reset Orbist…") {
        Some(Intent::PromptRemoval(false))
    } else if action == tr!("Uninstall Orbist…") {
        Some(Intent::PromptRemoval(true))
    } else {
        None
    }
}

fn control_of(row: &SettingsRow, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    orbist_trace::skip!("Renders a settings row control; click handlers dispatch traced intents");
    let text = |value: &str| {
        mono(value.to_owned(), 12.0)
            .max_w(px(320.0))
            .text_color(theme::muted())
    };
    match &row.control {
        Control::Switch(on) => vec![switch(&row.label, *on)],
        Control::Value(value) => vec![text(value).into_any_element()],
        Control::Segmented { options, picked } => {
            let options = options.iter().enumerate().map(|(index, option)| {
                let current = index == *picked;
                button(
                    gpui::SharedString::from(format!("{}-{option}", row.label)),
                    format!("{}: {option}", row.label),
                )
                .h(px(26.0))
                .px(px(10.0))
                .text_size(size_of(12.5))
                .bg(if current {
                    theme::hover()
                } else {
                    theme::clear()
                })
                .text_color(if current {
                    theme::text()
                } else {
                    theme::quiet()
                })
                .child(option.clone())
            });
            vec![
                div()
                    .flex()
                    .gap(px(2.0))
                    .p(px(2.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(theme::hairline())
                    .children(options)
                    .into_any_element(),
            ]
        }
        Control::Link { action, value } => {
            let link = button(
                gpui::SharedString::from(format!("link-{}", row.label)),
                format!("{}: {action}", row.label),
            )
            .px(px(6.0))
            .h(px(28.0))
            .text_size(size_of(13.0))
            .text_color(theme::muted())
            .child(action.clone())
            .child(icon("chevron", 12.0, theme::quiet()))
            .into_any_element();
            value
                .as_deref()
                .map(|value| text(value).into_any_element())
                .into_iter()
                .chain([link])
                .collect()
        }
        Control::Button { action, danger } => {
            let color = if *danger {
                theme::lava()
            } else {
                theme::text()
            };
            let intent = button_intent(&row.label, action);
            let label = format!("{}: {action}", row.label);
            let btn = if let Some(intent) = intent {
                boards::act(label, intent, cx)
            } else {
                button(
                    gpui::SharedString::from(format!("button-{}", row.label)),
                    label,
                )
            }
            .h(px(30.0))
            .px(px(14.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(if *danger {
                theme::danger_edge()
            } else {
                theme::hairline_strong()
            })
            .text_size(size_of(13.0))
            .text_color(color)
            .child(action.clone());
            vec![btn.into_any_element()]
        }
    }
}

fn setting(row: &SettingsRow, first: bool, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders a single settings row without mutating state");
    let danger = matches!(row.control, Control::Button { danger: true, .. });
    let mut line = div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .min_h(px(52.0))
        .px(px(16.0))
        .py(px(10.0))
        .child(glyph(
            row.icon,
            16.0,
            if danger {
                theme::lava()
            } else {
                theme::quiet()
            },
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(size_of(14.0))
                        .text_color(if danger { theme::lava() } else { theme::text() })
                        .child(row.label.clone()),
                )
                .children(row.hint.clone().map(boards::quiet)),
        )
        .children(row.keycap.clone().map(keycap));
    if !first {
        line = line.border_t_1().border_color(theme::hairline_faint());
    }
    line.children(control_of(row, cx)).into_any_element()
}

fn permissions(shell: &Shell, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    orbist_trace::skip!("Draws the cached local policy and grant summaries");
    let view = shell.sources().permissions();
    let mut rows = Vec::new();
    for grant in view.grants {
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(tr!("Always"))
            .child(div().flex_1().child(grant.summary.clone()));
        if grant.ended {
            row = row.child(mono(tr!("Ended"), 12.0));
        } else {
            row = row.child(boards::outline(
                format!("{} {} {}", tr!("Revoke"), grant.summary, grant.id),
                tr!("Revoke"),
                Intent::RevokeAlways(grant.id),
                cx,
            ));
        }
        rows.push(row.into_any_element());
    }
    rows
}

const KEY_GROUPS: [(&str, &[Command]); 4] = [
    (
        "Talking",
        &[
            Command::Search,
            Command::MainMessage,
            Command::SwitchFirstMate,
        ],
    ),
    (
        "Cards",
        &[
            Command::Cards,
            Command::PreviousCard,
            Command::NextCard,
            Command::PutAside,
            Command::PutAllAside,
            Command::Maximize,
            Command::Open,
        ],
    ),
    (
        "Tasks",
        &[
            Command::Board,
            Command::FindTask,
            Command::PreviousCrew,
            Command::NextCrew,
        ],
    ),
    (
        "Windows",
        &[
            Command::Settings,
            Command::Save,
            Command::ZoomIn,
            Command::ZoomOut,
            Command::ResetZoom,
            Command::Dismiss,
        ],
    ),
];

pub(super) fn command_icon(command: Command) -> &'static str {
    orbist_trace::skip!("Static icon lookup for shortcut rows");
    match command {
        Command::Talk => "mic",
        Command::ZoomIn => "plus",
        Command::ZoomOut => "type",
        Command::ResetZoom => "reset",
        Command::Search | Command::FindTask => "search",
        Command::MainMessage => "msg",
        Command::SwitchFirstMate => "route",
        Command::Cards => "cards",
        Command::PreviousCard => "prev",
        Command::NextCard => "next",
        Command::NextCrew => "crew-next",
        Command::PutAside => "inbox",
        Command::PutAllAside => "layers",
        Command::Maximize => "max",
        Command::Open => "enter",
        Command::Board => "board",
        Command::PreviousCrew => "crew-prev",
        Command::Settings => "general",
        Command::Save => "download",
        Command::Abandon | Command::Dismiss => "close",
    }
}

fn talk_row() -> gpui::Stateful<gpui::Div> {
    orbist_trace::skip!("Static keyboard help for local recording");
    let name = tr!("Talk to your first mate");
    let reason = tr!("Alt+M to record or accept, Alt+B to abandon");
    control("talk", Role::Label, format!("{name}: {reason}"))
        .flex()
        .items_center()
        .gap(px(10.0))
        .min_h(px(34.0))
        .py(px(4.0))
        .px(px(16.0))
        .child(icon("mic", 14.0, theme::quiet()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(size_of(13.0))
                .text_color(theme::muted())
                .child(name),
        )
        .child(
            div()
                .debug_selector(|| "talk-shortcut-help".to_owned())
                .flex_1()
                .min_w_0()
                .text_size(size_of(12.0))
                .text_color(theme::quiet())
                .child(reason),
        )
}

fn key_control(
    id: impl Into<gpui::ElementId>,
    control: gpui::Stateful<gpui::Div>,
    cx: &mut Context<Shell>,
    activate: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + Copy + 'static,
) -> gpui::Stateful<gpui::Div> {
    orbist_trace::skip!("Keyboard and pointer share an activation handler");
    let control = control
        .on_action(cx.listener(move |shell, _: &super::Open, window, cx| {
            activate(shell, window, cx);
            cx.stop_propagation();
        }))
        .on_click(cx.listener(move |shell, _, window, cx| {
            activate(shell, window, cx);
        }));
    super::settings_scroll::reveal_tab_stop(control, id, cx)
}

fn key_actions(shell: &Shell, command: Command, cx: &mut Context<Shell>) -> gpui::Div {
    let act = |id: &'static str, name: &str| {
        button((id, command as usize), labelled(name, command.name()))
            .min_h(px(26.0))
            .px(px(10.0))
            .border_1()
            .border_color(theme::hairline_strong())
            .text_size(size_of(12.0))
    };
    orbist_trace::skip!("Render scope without recording shortcuts");
    let scope = if shell.keymap.keystroke(command).is_none() {
        tr!("unbound")
    } else if shell.keymap.while_typing(command) {
        tr!("Also while typing")
    } else {
        tr!("When not typing")
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .pl(px(42.0))
        .pr(px(16.0))
        .pb(px(10.0))
        .child(key_control(
            ("record", command as usize),
            act("record", tr!("Record"))
                .border_color(theme::accent())
                .bg(theme::accent().opacity(0.1))
                .child(dot(theme::accent(), 5.0))
                .child(tr!("Record").to_owned()),
            cx,
            move |shell, window, cx| {
                shell.key_test_mode = false;
                shell.key_test_result = None;
                shell.collision = None;
                shell.recording = Some(command);
                shell.root_focus.focus(window, cx);
                cx.notify();
            },
        ))
        .child(key_control(
            ("remove", command as usize),
            act("remove", tr!("Remove")).child(tr!("Remove").to_owned()),
            cx,
            move |shell, window, cx| {
                shell.remove_key(command, window, cx);
            },
        ))
        .child(key_control(
            ("reset", command as usize),
            act("reset", tr!("Reset")).child(tr!("Reset").to_owned()),
            cx,
            move |shell, window, cx| {
                let _collision_is_shown = shell.reset_key(command, window, cx);
            },
        ))
        .child(div().flex_1())
        .child(
            control(
                "where",
                Role::Label,
                tr!("Where it works: {scope}", scope = scope),
            )
            .min_w_0()
            .text_size(size_of(12.0))
            .child(scope),
        )
}

fn key_row(shell: &Shell, command: Command, cx: &mut Context<Shell>) -> gpui::Div {
    orbist_trace::skip!("Render a shortcut row without exposing its binding");
    let chosen = shell.views.key_row == command;
    let cap = if shell.recording == Some(command) {
        tr!("press keys").to_owned()
    } else {
        shell.keymap.keycap(command)
    };
    let row = control(
        ("binding", command as usize),
        Role::Button,
        format!("{}: {cap}", command.name()),
    )
    .flex()
    .items_center()
    .gap(px(10.0))
    .min_h(px(34.0))
    .px(px(16.0))
    .cursor_pointer()
    .child(icon(command_icon(command), 14.0, theme::quiet()))
    .child(
        div()
            .flex_1()
            .text_size(size_of(13.0))
            .child(command.name()),
    )
    .children(
        shell
            .keymap
            .changed(command)
            .then(|| dot(theme::accent(), 5.0)),
    )
    .child(super::common::full_keycap(cap));
    let row = key_control(
        ("binding", command as usize),
        row,
        cx,
        move |shell, _, cx| {
            shell.collision = None;
            shell.key_test_mode = false;
            shell.key_test_result = None;
            shell.recording = None;
            shell.views.key_row = command;
            cx.notify();
        },
    );
    div()
        .flex()
        .flex_col()
        .child(row)
        .children(chosen.then(|| key_actions(shell, command, cx)))
}

fn key_tools(shell: &Shell, cx: &mut Context<Shell>) -> gpui::Div {
    orbist_trace::skip!("Render shortcut controls without recording typed keys");
    let preset = |name: &str, current: bool| {
        control(
            gpui::SharedString::from(format!("preset-{name}")),
            Role::Label,
            tr!("Preset {name}", name = name),
        )
        .px(px(10.0))
        .h(px(24.0))
        .flex()
        .items_center()
        .rounded(px(6.0))
        .text_size(size_of(12.0))
        .bg(if current {
            theme::hover()
        } else {
            theme::clear()
        })
        .text_color(if current {
            theme::text()
        } else {
            theme::idle()
        })
        .child(name.to_owned())
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .px(px(16.0))
        .py(px(10.0))
        .child(heading(tr!("Preset")))
        .child(
            div()
                .flex()
                .gap(px(2.0))
                .p(px(2.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(theme::hairline())
                .child(preset(tr!("Orbist"), true))
                .child(preset(tr!("Tmux"), false)),
        )
        .child(div().flex_1())
        .child(key_control(
            "test-keys",
            button("test-keys", tr!("Test shortcuts")).child(tr!("Test shortcuts")),
            cx,
            Shell::start_key_test,
        ))
        .child(super::boards::field(tr!("Search keys"), &shell.forms.key_search).w(px(220.0)))
}

fn keyboard_filter(shell: &Shell, cx: &Context<Shell>) -> (String, bool) {
    orbist_trace::skip!("Match shortcut search text");
    let query = shell
        .forms
        .key_search
        .read(cx)
        .value()
        .trim()
        .to_lowercase();
    let talk_matches = query.is_empty()
        || tr!("Talk to your first mate")
            .to_lowercase()
            .contains(&query)
        || tr!("Alt+M to record or accept, Alt+B to abandon")
            .to_lowercase()
            .contains(&query);
    (query, talk_matches)
}

fn key_collision(shell: &Shell, cx: &mut Context<Shell>) -> Option<gpui::Div> {
    orbist_trace::skip!("Render private shortcut conflict and optional reassignment");
    let (command, stroke, owner) = shell.collision.as_ref()?;
    let name = owner
        .map(Command::name)
        .or_else(|| crate::keys::reserved_action(stroke).map(crate::locale::shown))?;
    let text = tr!(
        "{a0} already runs {a1}",
        a0 = crate::keys::keycap_for(stroke),
        a1 = name
    );
    Some(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(
                control("collision", Role::Alert, text.clone())
                    .text_size(size_of(13.0))
                    .text_color(theme::ember())
                    .child(text),
            )
            .children(owner.map(|_| {
                let label = tr!("Reassign to {action}", action = command.name());
                key_control(
                    "reassign",
                    button("reassign", label.clone())
                        .child(label)
                        .text_size(size_of(13.0))
                        .text_color(theme::accent()),
                    cx,
                    Shell::reassign_key,
                )
            })),
    )
}

fn key_cleaned_notice(shell: &Shell) -> Option<gpui::Stateful<gpui::Div>> {
    orbist_trace::skip!("Render one-time cleaned keymap notice");
    shell.key_cleaned_notice.clone().map(|text| {
        control("key-cleaned-notice", Role::Alert, text.clone())
            .px(px(12.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(theme::ember())
            .text_size(size_of(12.5))
            .text_color(theme::text())
            .child(text)
    })
}

fn keyboard(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Static platform availability and shortcut rows");
    let availability =
        tr!("Showing cards over other apps is unavailable. Shortcuts work only in Orbist.");
    let (query, talk_matches) = keyboard_filter(shell, cx);
    let groups: Vec<_> = KEY_GROUPS
        .into_iter()
        .filter_map(|(name, commands)| {
            let shown = crate::locale::shown(name);
            let rows: Vec<_> = commands
                .iter()
                .filter(|command| {
                    query.is_empty()
                        || command.name().to_lowercase().contains(&query)
                        || shell
                            .keymap
                            .keycap(**command)
                            .to_lowercase()
                            .contains(&query)
                })
                .map(|command| key_row(shell, *command, cx))
                .collect();
            if rows.is_empty() && !(name == KEY_GROUPS[0].0 && talk_matches) {
                return None;
            }
            Some(
                div()
                    .flex()
                    .flex_col()
                    .border_t_1()
                    .border_color(theme::hairline())
                    .child(
                        control(
                            gpui::SharedString::from(format!("keys-{name}")),
                            Role::Heading,
                            shown,
                        )
                        .px(px(16.0))
                        .pt(px(10.0))
                        .pb(px(4.0))
                        .child(heading(shown)),
                    )
                    .children((name == KEY_GROUPS[0].0 && talk_matches).then(talk_row))
                    .children(rows),
            )
        })
        .collect();
    let no_matches = groups.is_empty();
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .px(px(4.0))
                .child(heading(tr!("Keys")))
                .child(
                    control("scope", Role::Label, availability)
                        .flex_1()
                        .min_w_0()
                        .text_size(size_of(12.0))
                        .text_color(theme::quiet())
                        .child(availability),
                ),
        )
        .children(key_cleaned_notice(shell))
        .children(
            shell
                .key_test_result
                .clone()
                .map(|text| control("key-test-result", Role::Label, text.clone()).child(text)),
        )
        .children(key_collision(shell, cx))
        .child(
            div()
                .rounded(px(12.0))
                .border_1()
                .border_color(theme::hairline())
                .bg(theme::surface())
                .child(key_tools(shell, cx))
                .children(no_matches.then(|| {
                    super::boards::quiet(tr!("No matching shortcuts. Try another search."))
                        .px(px(16.0))
                        .pb(px(12.0))
                }))
                .children(groups),
        )
        .into_any_element()
}

fn header(shell: &Shell, cx: &mut Context<Shell>) -> TitleBar {
    orbist_trace::skip!("Title bar displays the selected target");
    TitleBar::new().h(px(40.0)).pl(px(14.0)).child(
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                button("leave-settings", tr!("Back to the workspace"))
                    .focusable()
                    .tab_stop(true)
                    .focus(|style| style.border_2().border_color(theme::accent()))
                    .on_action(cx.listener(|shell, _: &super::Open, window, cx| {
                        shell.dismiss(window, cx);
                        cx.stop_propagation();
                    }))
                    .p(px(4.0))
                    .child(icon("back", 14.0, theme::muted()))
                    .on_click(cx.listener(|shell, _, window, cx| shell.dismiss(window, cx))),
            )
            .w_full()
            .child(div().flex_1())
            .child(div().text_size(size_of(13.0)).child(tr!("Settings")))
            .child(
                button("close-settings", shell.keymap.label(Command::Dismiss))
                    .focusable()
                    .tab_stop(true)
                    .focus(|style| style.border_2().border_color(theme::accent()))
                    .on_action(cx.listener(|shell, _: &super::Open, window, cx| {
                        shell.dismiss(window, cx);
                        cx.stop_propagation();
                    }))
                    .p(px(4.0))
                    .child(icon("close", 14.0, theme::muted()))
                    .child(keycap(shell.keymap.keycap(Command::Dismiss)))
                    .on_click(cx.listener(|shell, _, window, cx| shell.dismiss(window, cx))),
            ),
    )
}

fn confirmation_labels(
    prompt: &crate::pages::DestructivePrompt,
) -> (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Intent,
) {
    orbist_trace::skip!("Read-only confirmation labels and corresponding intent");
    match prompt {
        crate::pages::DestructivePrompt::Purge { .. } => (
            tr!("Purge task data?"),
            tr!("Removes saved task records on this computer. Your project folders are kept."),
            "attempts",
            tr!("Confirm purge"),
            Intent::ConfirmPurge,
        ),
        crate::pages::DestructivePrompt::Removal(false) => (
            tr!("Reset Orbist?"),
            tr!("Orbist will quit. Projects, checkouts and provider logins are kept."),
            tr!("Local data, settings, traces, leases, Orbist credentials and autostart"),
            tr!("Confirm reset"),
            Intent::ConfirmRemoval(false),
        ),
        crate::pages::DestructivePrompt::Removal(true) => (
            tr!("Uninstall Orbist?"),
            tr!("Orbist will quit. Projects, checkouts and provider logins are kept."),
            tr!(
                "Local data, settings, traces, leases, Orbist credentials, autostart, app, launcher and icons. Remove managed packages separately."
            ),
            tr!("Confirm uninstall"),
            Intent::ConfirmRemoval(true),
        ),
        crate::pages::DestructivePrompt::Reset => (
            tr!("Delete all local data?"),
            tr!(
                "Removes engine state, attempts, requests, approvals, effects and checkpoints on this computer. Desktop settings, devices, credentials, history and project folders are kept."
            ),
            crate::pages::RESET_SCOPES_TEXT,
            tr!("Confirm delete"),
            Intent::ConfirmReset,
        ),
    }
}

fn destructive_confirmation(
    prompt: &crate::pages::DestructivePrompt,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders the inline destructive confirmation prompt");
    let (title, lead, scope, confirm_label, confirm_intent) = confirmation_labels(prompt);
    let scope_line = tr!("Scope: {scope}", scope = scope);
    let kept_line = tr!("Kept: your project folders");
    let mut panel = div()
        .p(px(16.0))
        .border_t_1()
        .border_color(theme::danger_edge())
        .bg(theme::raised())
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            control("destructive-title", Role::Heading, title)
                .text_size(size_of(14.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(theme::lava())
                .child(title),
        )
        .child(
            control("destructive-lead", Role::Label, lead)
                .text_size(size_of(12.5))
                .text_color(theme::muted())
                .child(lead),
        )
        .child(
            control("destructive-scope", Role::Label, scope_line.clone())
                .text_size(size_of(12.5))
                .text_color(theme::text())
                .child(scope_line),
        )
        .child(
            control("destructive-kept", Role::Label, kept_line)
                .text_size(size_of(12.5))
                .text_color(theme::muted())
                .child(kept_line),
        );
    if let crate::pages::DestructivePrompt::Purge {
        preview: Some(count),
    } = prompt
    {
        let preview_line = tr!("Records to remove: {count}", count = count);
        panel = panel.child(
            control("destructive-preview", Role::Label, preview_line.clone())
                .text_size(size_of(12.5))
                .text_color(theme::text())
                .child(preview_line),
        );
    }
    panel
        .child(
            div()
                .flex()
                .gap(px(8.0))
                .pt(px(4.0))
                .child(
                    boards::act(confirm_label, confirm_intent, cx)
                        .h(px(30.0))
                        .px(px(14.0))
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(theme::danger_edge())
                        .text_size(size_of(13.0))
                        .text_color(theme::lava())
                        .child(confirm_label),
                )
                .child(
                    boards::act(tr!("Cancel"), Intent::CancelDestructive, cx)
                        .h(px(30.0))
                        .px(px(14.0))
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(theme::hairline_strong())
                        .text_size(size_of(13.0))
                        .text_color(theme::text())
                        .child(tr!("Cancel")),
                ),
        )
        .into_any_element()
}

#[allow(clippy::zombie_processes)]
pub(super) fn remove_after_exit(uninstall: bool) -> std::io::Result<()> {
    use std::io::Write;
    use std::process::{ChildStdin, Command, Stdio};
    static CONFIRMATION: std::sync::OnceLock<ChildStdin> = std::sync::OnceLock::new();
    orbist_trace::event!("desktop.removal_confirmed", "uninstall": uninstall);
    let mut child = Command::new(std::env::current_exe()?)
        .arg(if uninstall { "uninstall" } else { "clean" })
        .stdin(Stdio::piped())
        .spawn()?;
    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| std::io::Error::other(tr!("Missing confirmation pipe")))?;
    input.write_all(b"yes")?;
    CONFIRMATION
        .set(input)
        .map_err(|_| std::io::Error::other(tr!("Already quitting")))
}

fn live_start_over(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Composes the live Start over section with destructive confirmation rows");
    let rows = [
        SettingsRow {
            icon: "trash",
            label: tr!("Purge task data").to_owned(),
            hint: Some(
                tr!("Erases saved task attempts. Keeps settings, other service data, history and project folders.")
                    .to_owned(),
            ),
            keycap: None,
            control: Control::Button {
                action: tr!("Purge").to_owned(),
                danger: true,
            },
        },
        SettingsRow {
            icon: "drop",
            label: tr!("Delete all local data").to_owned(),
            hint: Some(
                tr!("Erases engine state, attempts, requests, approvals, effects and checkpoints. Keeps desktop settings, devices, credentials, history and project folders.")
                    .to_owned(),
            ),
            keycap: None,
            control: Control::Button {
                action: tr!("Delete").to_owned(),
                danger: true,
            },
        },
        SettingsRow {
            icon: "reset",
            label: tr!("Reset this computer").to_owned(),
            hint: Some(
                tr!("Erases local data, settings, traces, checkout leases, Orbist credentials and autostart, then quits. Keeps projects, checkouts and provider logins.")
                    .to_owned(),
            ),
            keycap: None,
            control: Control::Button {
                action: tr!("Reset Orbist…").to_owned(),
                danger: true,
            },
        },
        SettingsRow {
            icon: "close",
            label: tr!("Remove the app").to_owned(),
            hint: Some(
                tr!("Erases local data, settings, traces, checkout leases, Orbist credentials, autostart, app, launcher and icons, then quits. Keeps projects, checkouts and provider logins.")
                    .to_owned(),
            ),
            keycap: None,
            control: Control::Button {
                action: tr!("Uninstall Orbist…").to_owned(),
                danger: true,
            },
        },
    ];
    let mut card = div()
        .rounded(px(12.0))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::surface())
        .children(
            rows.iter()
                .enumerate()
                .map(|(index, row)| setting(row, index == 0, cx)),
        );
    if let Some(prompt) = &shell.pages.destructive {
        card = card.child(destructive_confirmation(prompt, cx));
    }
    boards::section(tr!("Start over"), card)
}

fn general(shell: &Shell, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    orbist_trace::skip!(
        "Composes General settings with shared preferences before the local computer group"
    );
    let mut rows = super::general_page::sections(shell, &shell.sources().general(), cx);
    rows.extend(permissions(shell, cx));
    let scope_heading = super::device_scope::local_group_heading(shell);
    rows.push(
        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .pt(px(8.0))
            .border_t_1()
            .border_color(theme::hairline_faint())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        control(
                            "general-computer-scope",
                            Role::Heading,
                            scope_heading.clone(),
                        )
                        .pl(px(4.0))
                        .child(heading(&scope_heading)),
                    )
                    .child(div().pl(px(4.0)).child(boards::quiet(tr!(
                        "Settings that stay on this computer and do not sync."
                    )))),
            )
            .child(shell.dictation.settings(cx))
            .child(shell.update_settings(cx))
            .child(live_start_over(shell, cx))
            .into_any_element(),
    );
    rows
}

fn breadcrumb(tab: SettingsTab, title: &str, cx: &mut Context<Shell>) -> gpui::Div {
    orbist_trace::skip!("Renders the settings path; each link dispatches a traced intent");
    let path = tab.path();
    let last = path.len().saturating_sub(1);
    let mut line = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .text_size(size_of(12.5));
    for (index, (crumb, target)) in path.into_iter().enumerate() {
        let name = match crumb {
            Crumb::Named(name) => crate::locale::shown(name).to_owned(),
            Crumb::Detail => title.to_owned(),
        };
        if index > 0 {
            line = line.child(div().text_color(theme::quiet()).child("/"));
        }
        line = if index == last {
            line.child(
                control(
                    "settings-current",
                    Role::Label,
                    tr!("Current page: {name}", name = name),
                )
                .min_w_0()
                .px(px(2.0))
                .text_color(theme::text())
                .child(name),
            )
        } else {
            line.child(
                boards::act(tr!("Back: {name}", name = name), Intent::Open(target), cx)
                    .px(px(2.0))
                    .text_color(theme::muted())
                    .child(name),
            )
        };
    }
    line
}

fn heading_of(head: Head, tab: SettingsTab, cx: &mut Context<Shell>) -> gpui::Div {
    orbist_trace::skip!("Renders the page header from the open page");
    let actions = head.actions;
    let trail = breadcrumb(tab, &head.title, cx);
    let text = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(trail)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    control("settings-title", Role::Heading, tr!("Settings page"))
                        .text_size(size_of(28.0))
                        .min_w_0()
                        .child(
                            div()
                                .when_some(super::probe::title(&head.title), |title, selector| {
                                    title.debug_selector(move || selector)
                                })
                                .child(head.title),
                        ),
                )
                .children(head.beside),
        )
        .children((!head.lede.is_empty()).then(|| {
            div()
                .text_size(size_of(13.0))
                .text_color(theme::quiet())
                .child(head.lede)
        }));
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(text.flex_1().min_w_0())
        .children(actions)
}

pub fn view(shell: &Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Settings render only reads current controls");
    super::settings_scroll::begin_page(shell.pages.tab, cx);
    let search = &shell.forms.settings_search;
    let hint = tr!("Find a setting");
    if search.read(cx).presentation().placeholder() != hint {
        search.update(cx, |field, cx| {
            field.set_placeholder(hint, window, cx);
        });
    }
    let narrow = window.viewport_size().width < px(900.0);
    let drawn = if shell.remote_only_unavailable() {
        Some((Head::new(super::device_scope::title(shell), ""), Vec::new()))
    } else {
        boards::view(shell, &shell.pages, window, cx)
    };
    let (head, body) = drawn.unwrap_or_else(|| match () {
        () if shell.pages.tab == SettingsTab::Keyboard => (
            Head::new(
                tr!("Keyboard"),
                tr!("Pick a preset, then change any key. Click a row to edit it."),
            ),
            vec![keyboard(shell, cx)],
        ),
        () => (
            Head::new(
                tr!("General"),
                tr!("How Orbist starts, talks and keeps its files."),
            ),
            general(shell, cx),
        ),
    });
    let title = head.title.clone();
    let gap = match shell.pages.tab {
        SettingsTab::PersonalCloud | SettingsTab::DeviceHealth(_) => 16.0,
        _ => 28.0,
    };
    let mut body = body;
    if let Some(group) = super::device_scope::banner(shell, cx) {
        if matches!(
            shell.pages.tab,
            SettingsTab::Secrets | SettingsTab::Models | SettingsTab::Usage | SettingsTab::Limits
        ) {
            body.insert(0, group);
        } else {
            body.push(group);
        }
    }
    let content = div()
        .flex()
        .flex_col()
        .gap(px(gap))
        .map(|content| {
            let content = if narrow {
                content.w_full().px(px(12.0))
            } else {
                content.flex_1().min_w_0().max_w(px(760.0))
            };
            content.debug_selector(|| "settings-column".to_owned())
        })
        .child(heading_of(head, shell.pages.tab, cx))
        .children(body);
    let dialog = (shell.pages.tab == SettingsTab::Devices)
        .then(|| boards::phone_dialog(shell, cx))
        .flatten();
    let element = div()
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .child(header(shell, cx))
        .children(shell.update_banner(cx))
        .child(
            div()
                .id("settings-scroll")
                .track_scroll(&shell.settings_scroll)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(super::settings_scroll::reveal_host(
                    shell.settings_scroll.clone(),
                    shell.settings_reveal.clone(),
                    div()
                        .w_full()
                        .flex()
                        .when(narrow, |body| body.flex_col().justify_start())
                        .when(!narrow, gpui::Styled::justify_center)
                        .items_start()
                        .gap(px(40.0))
                        .py(px(32.0))
                        .child(navigation(shell, &title, narrow, cx))
                        .child(content),
                )),
        )
        .children(dialog)
        .into_any_element();
    super::settings_scroll::end_page(cx);
    element
}
