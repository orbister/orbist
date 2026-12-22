use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Role,
    StatefulInteractiveElement, Styled, canvas, div, px,
};

use super::common::mark;
use super::common::{button, control, dot, heading, heading_in, icon, keycap, mono, size_of};
use super::draw::tesseract;
use super::stage::{crew_pod, glow, state_color};
use super::stages;
use super::{RETRY_KEY, Shell};
use crate::cues::Cue;
use crate::keys::{Command, keycap_for, labelled};
use crate::model::{CrewState, Crewmate, Event};
use crate::session::{Overlay, Panel, Stage};
use crate::theme;

const TASK_GROUPS: [(&str, &str, &[CrewState]); 4] = [
    (
        "Waiting",
        "Waiting on you",
        &[CrewState::Asking, CrewState::Failed],
    ),
    ("Working", "Working", &[CrewState::Working]),
    ("Queued", "Queued", &[CrewState::Queued, CrewState::Blocked]),
    ("Done", "Done · 7d", &[CrewState::Landed]),
];

pub fn crew(shell: &Shell) -> Vec<Crewmate> {
    shell
        .workspace
        .first_mate(shell.session.active())
        .map_or_else(Vec::new, |mate| mate.crew.clone())
}

fn task_row(crew: &Crewmate, id: &'static str, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Pure task row rendering in the Tasks panel");
    let key = crew.key.clone();
    button(
        gpui::SharedString::from(format!("{id}-{}", crew.key)),
        tr!("Open task {a0} {a1}", a0 = crew.key, a1 = crew.title),
    )
    .justify_start()
    .min_h(size_of(26.0))
    .px(size_of(6.0))
    .child(crew_pod(crew.provider, crew.state, 20.0))
    .child(mono(crew.key.clone(), 11.0).text_color(theme::quiet()))
    .child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(size_of(12.5))
            .child(crew.title.clone()),
    )
    .children(
        matches!(crew.state, CrewState::Queued | CrewState::Blocked)
            .then(|| icon("pause", 11.0, theme::quiet())),
    )
    .on_click(cx.listener(move |shell, _, window, cx| {
        shell.show_stage(Stage::Record(key.clone()), window, cx);
    }))
    .into_any_element()
}

pub fn group_count(id: &'static str, name: &str, shown: &str, count: usize) -> AnyElement {
    control(
        gpui::SharedString::from(format!("{id}-{name}")),
        Role::Heading,
        format!("{name}: {count}"),
    )
    .flex()
    .gap(px(6.0))
    .child(match (id, name) {
        ("panel", "Waiting") => heading_in(shown, theme::accent()),
        ("panel", "Working") => heading_in(shown, theme::ember()),
        _ => heading(shown),
    })
    .child(mono(count.to_string(), 10.5).text_color(theme::quiet()))
    .into_any_element()
}

fn group(
    name: &str,
    shown: &str,
    states: &[CrewState],
    members: &[Crewmate],
    cx: &mut Context<Shell>,
) -> gpui::Div {
    orbist_trace::skip!("Render localized task group headings");
    let rows: Vec<_> = members
        .iter()
        .filter(|crew| states.contains(&crew.state))
        .map(|crew| task_row(crew, "panel", cx))
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(group_count(
            "panel",
            name,
            crate::locale::shown(shown),
            rows.len(),
        ))
        .children(rows)
}

pub fn stage(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    match shell.session.stage() {
        Stage::Orbit | Stage::Viewer(_) => None,
        Stage::Board => Some(stages::board(shell, cx)),
        Stage::Browser => Some(stages::browser(shell, cx)),
        Stage::Knowledge => Some(stages::knowledge(shell, cx)),
        Stage::Record(key) => Some(stages::record(shell, &key.clone(), cx)),
    }
}

pub const STARTS: [(&str, &str); 3] = [
    ("Work in a folder on my computer", "folder"),
    ("Build something new", "plus"),
    ("Find something out", "search"),
];

pub fn start(typed: &str) -> Option<&'static str> {
    let number = typed.parse::<usize>().ok()?.checked_sub(1)?;
    STARTS.get(number).map(|(text, _)| *text)
}

fn start_tile(
    index: usize,
    text: &'static str,
    glyph: &'static str,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let number = (index + 1).to_string();
    button(
        ("start", index),
        labelled(crate::locale::shown(text), &number),
    )
    .relative()
    .flex_col()
    .items_start()
    .justify_between()
    .w(px(200.0))
    .h(px(132.0))
    .p(px(14.0))
    .rounded(px(14.0))
    .border_1()
    .border_color(theme::hairline_strong())
    .bg(theme::raised())
    .child(
        div()
            .size(px(36.0))
            .rounded(px(9.0))
            .bg(theme::hover())
            .flex()
            .items_center()
            .justify_center()
            .child(icon(glyph, 18.0, theme::muted())),
    )
    .child(
        div()
            .absolute()
            .top(px(12.0))
            .right(px(12.0))
            .child(keycap(number)),
    )
    .child(
        div()
            .text_size(size_of(13.5))
            .child(crate::locale::shown(text)),
    )
    .on_click(cx.listener(move |shell, _, window, cx| {
        shell.start_with(text, window, cx);
    }))
}

fn greeting_composer(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Greeting shares the recording controls with the main composer");
    div()
        .w(px(560.0))
        .h(px(48.0))
        .rounded_full()
        .border_1()
        .border_color(theme::hairline_strong())
        .bg(theme::composer())
        .px(px(16.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(icon("brand", 18.0, theme::accent()))
        .child(shell.composer_input(cx))
        .child(shell.talk_control(cx))
        .child(shell.dictation.control(cx))
        .into_any_element()
}

pub fn greeting(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Greeting reflects whether a first mate can run");
    let starts = STARTS
        .iter()
        .enumerate()
        .map(|(index, (text, glyph))| start_tile(index, text, glyph, cx));
    let tiles = div().flex().gap(px(10.0)).children(starts);
    let migrate = button("migrate", tr!("Move my projects over"))
        .gap(px(6.0))
        .px(px(12.0))
        .h(px(30.0))
        .rounded_full()
        .border_1()
        .border_color(theme::hairline())
        .text_size(size_of(12.5))
        .text_color(theme::muted())
        .child(tr!("→ Move my projects over"))
        .on_click(cx.listener(|shell, _, window, cx| {
            shell.start_with(tr!("Move my projects over"), window, cx);
        }));
    let hero = control("first-mate-hero", Role::Image, tr!("First mate"))
        .size(px(150.0))
        .rounded_full()
        .shadow(glow(theme::accent_glow().opacity(0.3), 80.0))
        .child(
            canvas(
                |_, _, _| (),
                |bounds, (), window, _| tesseract(bounds.origin, 150.0, 0.0, window),
            )
            .size_full(),
        );
    let middle = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(14.0))
        .child(hero)
        .child(
            control(
                "greeting",
                Role::Heading,
                tr!("What should we work on first?"),
            )
            .text_size(size_of(40.0))
            .font_weight(FontWeight::LIGHT)
            .child(tr!("What should we work on first?")),
        )
        .child(if shell.workspace.quotas().is_empty() {
            let add = tr!("Add an account for your first mate");
            button(add, add)
                .text_color(theme::accent())
                .child(add)
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.show_settings(crate::pages::SettingsTab::Intelligence, window, cx);
                }))
                .into_any_element()
        } else {
            div()
                .text_color(theme::muted())
                .child(tr!("Tell me in the message box."))
                .into_any_element()
        })
        .child(
            div()
                .mt(px(10.0))
                .text_size(size_of(11.0))
                .text_color(theme::quiet())
                .child(tr!("OR START WITH ONE:")),
        )
        .child(tiles)
        .child(div().w(px(360.0)).h(px(1.0)).bg(theme::hairline()))
        .child(migrate);
    div()
        .flex_1()
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .pb(px(8.0))
        .child(middle)
        .child(super::provider::placement(shell, cx))
        .child(greeting_composer(shell, cx))
        .into_any_element()
}

fn marks(members: &[Crewmate]) -> impl Iterator<Item = AnyElement> {
    TASK_GROUPS.into_iter().map(|(name, _, states)| {
        let count = members
            .iter()
            .filter(|crew| states.contains(&crew.state))
            .count();
        let state = states.first().copied().unwrap_or(CrewState::Queued);
        control(
            gpui::SharedString::from(format!("mark-{name}")),
            Role::Image,
            format!("{count} {}", name.to_lowercase()),
        )
        .flex()
        .items_center()
        .gap(px(3.0))
        .child(crew_pod_dot(state))
        .child(mono(count.to_string(), 11.0))
        .into_any_element()
    })
}

fn crew_pod_dot(state: CrewState) -> AnyElement {
    mark(Cue::crew(state), state_color(state), 10.0)
}

#[allow(clippy::too_many_lines)]
pub fn panel(shell: &Shell, panel: Panel, cx: &mut Context<Shell>) -> gpui::Stateful<gpui::Div> {
    orbist_trace::skip!("Render the seven-day completion group");
    let mut members = crew(shell);
    if matches!(panel, Panel::Tasks) {
        members.retain(|member| {
            member.state != CrewState::Landed || shell.workspace.recent_completion(&member.key)
        });
    }
    let (label, title, glyph) = match panel {
        Panel::Batches => (tr!("Batches panel"), tr!("Batches"), "batch"),
        Panel::Activity => (tr!("Activity panel"), tr!("Activity"), "activity"),
        Panel::Knowledge => (tr!("Project knowledge"), tr!("Knowledge"), "knowledge"),
        Panel::Tasks => (tr!("Tasks panel"), tr!("Tasks"), "list"),
    };
    let chevron = button("collapse-panel", tr!("Collapse {title}", title = title))
        .size(size_of(20.0))
        .text_size(size_of(10.0))
        .child("▾")
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.toggle_panel(panel, cx);
            if shell.session.panel().is_none() {
                shell.sync_focus(window, cx);
            }
        }));
    let mut header = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .child(chevron)
        .child(icon(glyph, 13.0, theme::muted()))
        .child(
            control("panel-title", Role::Heading, label)
                .flex_1()
                .min_w_0()
                .child(heading(title)),
        );
    let mut batches = Vec::new();
    if panel == Panel::Batches {
        batches = shell.sources().batches();
        header = header.child(mono(batches.len().to_string(), 11.0));
    }
    if panel == Panel::Tasks {
        let tooltip = tr!(
            "Search tasks, {a0}",
            a0 = shell.keymap.keycap(Command::FindTask)
        );
        header = header.children(marks(&members)).child(
            button("find-task", tr!("Find a task"))
                .aria_description(tooltip)
                .size(size_of(22.0))
                .child(icon("search", 12.0, theme::quiet()))
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.open_overlay(Overlay::Search, window, cx);
                })),
        );
    }
    if panel == Panel::Activity
        && let Some(latest) = shell.workspace.activity(shell.session.active()).last()
    {
        let age = tr!("Latest activity {age}", age = latest.age);
        header = header.child(
            control("latest-activity", Role::Label, age)
                .flex()
                .items_center()
                .gap(px(5.0))
                .text_color(theme::quiet())
                .child(mark(
                    Cue::crew(latest.state),
                    state_color(latest.state),
                    8.0,
                ))
                .child(mono(latest.age.clone(), 11.0)),
        );
    }
    let mut card = div()
        .id(("panel-card", panel as usize))
        .min_h_0()
        .overflow_y_scroll()
        .rounded(px(14.0))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::surface())
        .p(px(10.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(header);
    match panel {
        Panel::Batches => {
            card = batches_panel(card, &batches, cx);
        }
        Panel::Tasks => {
            for (name, shown, states) in TASK_GROUPS {
                card = card.child(group(name, shown, states, &members, cx));
            }
        }
        Panel::Knowledge => {
            card = card.child(knowledge_link(cx));
        }
        Panel::Activity => {
            card = activity_panel(shell, card);
        }
    }
    card
}

fn knowledge_link(cx: &mut Context<Shell>) -> gpui::Stateful<gpui::Div> {
    orbist_trace::skip!("Navigation is recorded when the knowledge stage opens");
    button("open-knowledge", tr!("Knowledge"))
        .child(tr!("Project knowledge"))
        .child(icon("arrow-up-right", 13.0, theme::muted()))
        .on_click(cx.listener(|shell, _, window, cx| {
            shell.show_stage(Stage::Knowledge, window, cx);
        }))
}

fn batches_panel(
    mut card: gpui::Stateful<gpui::Div>,
    batches: &[crate::sources::BatchMember],
    cx: &mut Context<Shell>,
) -> gpui::Stateful<gpui::Div> {
    orbist_trace::skip!("Read-only rendering of delivery batches");
    if batches.is_empty() {
        card = card.child(heading(tr!("Nothing to show right now")));
    }
    card.children(
        batches
            .iter()
            .enumerate()
            .map(|(index, member)| batch_row(index, member, cx)),
    )
}

fn batch_row(
    index: usize,
    member: &crate::sources::BatchMember,
    cx: &mut Context<Shell>,
) -> AnyElement {
    use orbist_engine::execution::forge::live::Step;
    orbist_trace::skip!("Project delivery steps into a labelled four-segment strip");
    let project = member.project;
    let (done, state) = match member.step {
        Step::Open => (0, tr!("Open PR")),
        Step::Check => (1, tr!("Check")),
        Step::Review => (2, tr!("Review")),
        Step::Merge => (3, tr!("Merge")),
        Step::Deploy | Step::Complete => (4, tr!("Merged")),
        Step::Cancelled => (0, tr!("Cancelled")),
    };
    let status = if member.held {
        tr!("Held · {state}", state = state)
    } else if member.paused && done < 4 && member.step != Step::Cancelled {
        tr!("Paused · {state}", state = state)
    } else {
        state.to_owned()
    };
    let title = tr!(
        "{project} · {task}",
        project = member.name,
        task = member.task
    );
    let strip = div().flex().gap(px(3.0)).children((0..4).map(|step| {
        div().flex_1().h(px(4.0)).rounded_full().bg(if step < done {
            theme::accent()
        } else {
            theme::hairline_strong()
        })
    }));
    button(
        ("batch-member", index),
        tr!("{title} · {status}", title = title, status = status),
    )
    .flex_col()
    .flex_none()
    .items_start()
    .gap(px(5.0))
    .p(px(6.0))
    .child(mono(title, 12.0).w_full().truncate())
    .child(strip.w_full())
    .child(mono(status, 11.0).text_color(theme::muted()))
    .on_click(cx.listener(move |shell, _, window, cx| {
        shell.show_settings(crate::pages::SettingsTab::ProjectPage(project), window, cx);
    }))
    .into_any_element()
}

fn activity_panel(shell: &Shell, mut card: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    orbist_trace::skip!("Renders recalled context, activity events, and recent turns");
    let events = shell.workspace.activity(shell.session.active());
    let mate = shell.workspace.first_mate(shell.session.active());
    let turns = mate.map_or_else(Vec::new, |mate| mate.history.clone());
    let recalled = mate.map_or_else(Vec::new, |mate| mate.recalled.clone());
    if !recalled.is_empty() {
        card = card.child(heading(tr!("Recalled context"))).children(
            recalled.into_iter().enumerate().map(|(index, line)| {
                control(("recalled", index), Role::Label, line.clone())
                    .text_size(size_of(12.0))
                    .text_color(theme::muted())
                    .child(line)
            }),
        );
    }
    let turns = if events.is_empty() { turns } else { Vec::new() };
    if !events.is_empty() {
        card = card.child(event_rail(events));
    }
    card.children(turns.into_iter().enumerate().map(|(index, turn)| {
        control(("activity", index), Role::Label, turn.text.clone())
            .flex()
            .gap(px(8.0))
            .text_size(size_of(12.5))
            .child(dot(theme::accent(), 6.0))
            .child(div().flex_1().min_w_0().truncate().child(turn.text))
    }))
}

fn event_rail(events: Vec<Event>) -> gpui::Div {
    orbist_trace::skip!("Render activity event rows");
    let rows = events.into_iter().enumerate().map(|(index, event)| {
        let Event {
            key,
            text,
            age,
            state,
        } = event;
        control(
            ("event", index),
            Role::Label,
            format!("{key}, {text}, {age}"),
        )
        .flex()
        .items_center()
        .gap(px(8.0))
        .min_h(size_of(24.0))
        .text_size(size_of(12.5))
        .child(
            div()
                .w(px(12.0))
                .flex_none()
                .flex()
                .justify_center()
                .py(px(2.0))
                .bg(theme::surface())
                .child(mark(Cue::crew(state), state_color(state), 8.0)),
        )
        .child(mono(key, 11.0))
        .child(div().flex_1().min_w_0().truncate().child(text))
        .child(mono(age, 11.0).text_color(theme::quiet()))
    });
    div()
        .relative()
        .flex()
        .flex_col()
        .child(
            div()
                .absolute()
                .left(px(5.5))
                .top(px(4.0))
                .bottom(px(4.0))
                .w(px(1.0))
                .bg(theme::hairline_strong()),
        )
        .children(rows)
}

fn action(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    button(id, label)
        .text_size(size_of(12.5))
        .text_color(theme::ember())
        .child(label)
}

fn unsent_actions(keyed: bool, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    let retry = action("resend", tr!("Retry"))
        .on_click(cx.listener(|shell, _, _, cx| shell.resend(cx)))
        .children(keyed.then(|| keycap(keycap_for(RETRY_KEY))));
    vec![
        retry.into_any_element(),
        action("copy-unsent", tr!("Copy"))
            .on_click(cx.listener(|shell, _, _, cx| shell.copy_unsent(cx)))
            .into_any_element(),
        action("discard-unsent", tr!("Discard"))
            .on_click(cx.listener(|shell, _, _, cx| shell.discard_unsent(cx)))
            .into_any_element(),
    ]
}

fn reconnect_actions(cx: &mut Context<Shell>) -> Vec<AnyElement> {
    orbist_trace::skip!("Builds the button whose click is traced by reconnect_service");
    vec![
        action("reconnect-service", tr!("Reconnect"))
            .on_click(cx.listener(|shell, _, window, cx| shell.reconnect_service(window, cx)))
            .into_any_element(),
    ]
}

fn service_actions(asking: bool, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    let action = |id, label| action(id, label);
    let cap = || keycap(keycap_for(RETRY_KEY));
    let retry = cx.listener(|shell, _, _, cx| shell.retry_service(cx));
    if !asking {
        return vec![
            action("retry-service", tr!("Retry"))
                .child(cap())
                .on_click(retry)
                .into_any_element(),
        ];
    }
    vec![
        action("confirm-retry", tr!("Pause and retry"))
            .child(cap())
            .on_click(retry)
            .into_any_element(),
        action("keep-running", tr!("Keep running"))
            .on_click(cx.listener(|shell, _, _, cx| shell.keep_running(cx)))
            .into_any_element(),
    ]
}

pub fn notices(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    orbist_trace::skip!("Renders existing notices and service status on each frame");
    let mut lines: Vec<(String, gpui::Hsla)> = shell
        .inbox
        .urgent
        .iter()
        .map(|fact| (fact.spoken(), theme::lava()))
        .collect();
    let received = !(shell.inbox.urgent.is_empty()
        && shell.inbox.digest.is_empty()
        && shell.inbox.backlog.is_empty());
    if received {
        lines.push((shell.inbox.announcement(), theme::muted()));
    }
    lines.extend(shell.notice.clone().map(|text| (text, theme::ember())));
    let service = shell.workspace.service();
    let actions = service.as_ref().map_or_default(|service| {
        if service.retry {
            service_actions(
                shell.pages.confirming_retry && !service.pauses.is_empty(),
                cx,
            )
        } else if service.reconnect {
            reconnect_actions(cx)
        } else {
            Vec::new()
        }
    });
    lines.extend(service.map(|service| {
        let asking = shell.pages.confirming_retry && !service.pauses.is_empty();
        let text = if asking {
            tr!(
                "Retrying restarts the service and pauses this work until it is back: {work}",
                work = service.pauses.join(", ")
            )
            .to_owned()
        } else {
            service.text
        };
        (text, theme::ember())
    }));
    let unsent = shell.workspace.unsent();
    let service_retry = !actions.is_empty();
    let held = unsent
        .as_ref()
        .map_or_default(|_| unsent_actions(!service_retry, cx));
    lines.extend(unsent.map(|unsent| {
        let words: String = unsent.words.chars().take(120).collect();
        (
            tr!("Not sent: {words}", words = words).to_owned(),
            theme::ember(),
        )
    }));
    let waiting = shell.workspace.notices();
    if lines.is_empty() && waiting.is_empty() {
        return None;
    }
    let followable = waiting.into_iter().enumerate().map(|(index, notice)| {
        let id = notice.id;
        button(("notice-link", index), notice.text.clone())
            .text_size(size_of(12.5))
            .text_color(theme::ember())
            .child(notice.text)
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.follow_notice(&id, window, cx);
            }))
    });
    let rows = lines.into_iter().enumerate().map(|(index, (text, color))| {
        control(("notice", index), Role::Alert, text.clone())
            .text_size(size_of(12.5))
            .text_color(color)
            .child(text)
    });
    Some(
        div()
            .absolute()
            .right(px(72.0))
            .bottom(px(44.0))
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(theme::hairline_strong())
            .bg(theme::raised())
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(rows)
            .children(followable)
            .child(div().flex().gap(px(12.0)).children(actions))
            .children((!held.is_empty()).then(|| div().flex().gap(px(12.0)).children(held)))
            .into_any_element(),
    )
}

fn recovery_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    primary: bool,
) -> gpui::Stateful<gpui::Div> {
    orbist_trace::skip!("Styles a wrapping action button on the store recovery screen");
    let label: gpui::SharedString = label.into();
    let shown = label.clone();
    let base = button(id, label)
        .min_h(px(34.0))
        .max_w_full()
        .py(px(6.0))
        .px(px(14.0))
        .rounded(px(10.0))
        .border_1()
        .text_size(size_of(13.0))
        .focus(|style| style.border_2().border_color(theme::accent()))
        .child(div().min_w_0().child(shown));
    if primary {
        base.border_color(theme::accent())
            .bg(theme::accent_fill())
            .text_color(theme::accent())
    } else {
        base.border_color(theme::hairline_strong())
            .text_color(theme::text())
    }
}

fn recovery_action_button(
    action: orbist_store::recovery::RecoveryAction,
    primary: bool,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Binds a pure recovery plan action to its real desktop handler");
    match action {
        orbist_store::recovery::RecoveryAction::CreateFolder => {
            recovery_button("store-recovery-create", tr!("Create data folder"), primary)
                .on_click(cx.listener(|shell, _, _, cx| {
                    shell.recovery_ui.status = shell.workspace.create_recovery_folder().err();
                    cx.notify();
                }))
                .into_any_element()
        }
        orbist_store::recovery::RecoveryAction::CheckForUpdates => {
            let label = tr!("Check for updates");
            recovery_button("store-recovery-check-updates", label, primary)
                .on_click(cx.listener(|shell, _, _, cx| shell.check_recovery_updates(cx)))
                .into_any_element()
        }
        orbist_store::recovery::RecoveryAction::TryAgain => {
            let label = tr!("Try again");
            recovery_button("store-recovery-retry", label, primary)
                .on_click(cx.listener(|shell, _, _, cx| {
                    shell.recovery_ui.status = None;
                    shell.workspace.retry_service();
                    cx.notify();
                }))
                .into_any_element()
        }
        orbist_store::recovery::RecoveryAction::RestoreBackup => {
            let label = tr!("Restore a backup…");
            recovery_button("store-recovery-restore", label, primary)
                .on_click(cx.listener(|shell, _, _, cx| {
                    shell.recovery_ui.chooser_open = !shell.recovery_ui.chooser_open;
                    shell.recovery_ui.selected_backup = None;
                    cx.notify();
                }))
                .into_any_element()
        }
        orbist_store::recovery::RecoveryAction::OpenDataFolder => {
            let label = tr!("Open data folder");
            recovery_button("store-recovery-open-folder", label, primary)
                .on_click(cx.listener(|shell, _, _, cx| shell.open_recovery_folder(cx)))
                .into_any_element()
        }
        orbist_store::recovery::RecoveryAction::ExportReadable => {
            let label = tr!("Export readable data");
            recovery_button("store-recovery-export", label, primary)
                .on_click(cx.listener(|shell, _, _, cx| shell.export_recovery_readable(cx)))
                .into_any_element()
        }
    }
}

fn recovery_details(
    shell: &Shell,
    recovery: &crate::model::StoreRecovery,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders collapsible technical details and copy action for store recovery");
    let toggle_label = tr!("Details");
    let copy_text = format!("{}\n{}", recovery.detail, recovery.preserved);
    let copy_label = if shell.recovery_ui.copied {
        tr!("Copied")
    } else {
        tr!("Copy")
    };
    let mut section = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .min_w_0()
        .w_full()
        .child(
            div().flex().flex_wrap().gap(px(8.0)).child(
                button("store-recovery-details-toggle", toggle_label)
                    .min_h(px(28.0))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(theme::hairline())
                    .text_size(size_of(12.5))
                    .text_color(theme::muted())
                    .focus(|style| style.border_2().border_color(theme::accent()))
                    .child(toggle_label)
                    .on_click(cx.listener(|shell, _, _, cx| {
                        shell.recovery_ui.details_open = !shell.recovery_ui.details_open;
                        cx.notify();
                    })),
            ),
        );
    if shell.recovery_ui.details_open {
        section = section.child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .p(px(12.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(theme::hairline())
                .bg(theme::raised())
                .min_w_0()
                .w_full()
                .child(recovery_fact(
                    "store-recovery-reason",
                    tr!("Reason"),
                    recovery.detail.clone(),
                ))
                .child(recovery_fact(
                    "store-recovery-path",
                    tr!("Original data"),
                    recovery.preserved.clone(),
                ))
                .child(
                    div().flex().pt(px(6.0)).child(
                        button("store-recovery-copy", copy_label)
                            .min_h(px(28.0))
                            .px(px(12.0))
                            .py(px(4.0))
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(theme::hairline_strong())
                            .text_size(size_of(12.5))
                            .text_color(theme::text())
                            .focus(|style| style.border_2().border_color(theme::accent()))
                            .child(copy_label)
                            .on_click(cx.listener(move |shell, _, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    copy_text.clone(),
                                ));
                                shell.recovery_ui.copied = true;
                                shell.recovery_ui.status = Some(tr!("Copied details.").to_owned());
                                cx.notify();
                            })),
                    ),
                ),
        );
    }
    section.into_any_element()
}

fn recovery_backups(
    shell: &Shell,
    recovery: &crate::model::StoreRecovery,
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    orbist_trace::skip!("Renders verified backup selection and two-step restore confirmation");
    if let Some(backup) = shell.recovery_ui.selected_backup.as_ref()
        && recovery.backups.contains(backup)
    {
        let selected = backup.clone();
        let summary = restore_summary(recovery, backup);
        return Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .p(px(12.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(theme::hairline_strong())
                .bg(theme::raised())
                .min_w_0()
                .w_full()
                .child(
                    control(
                        "store-recovery-confirm-title",
                        Role::Heading,
                        tr!("Restore this backup?"),
                    )
                    .w_full()
                    .min_w_0()
                    .text_size(size_of(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text())
                    .child(tr!("Restore this backup?")),
                )
                .child(summary)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .pt(px(4.0))
                        .child(
                            recovery_button(
                                "store-recovery-confirm-restore",
                                tr!("Confirm restore"),
                                true,
                            )
                            .on_click(cx.listener(
                                move |shell, _, _, cx| {
                                    shell.restore_recovery_backup(&selected, cx);
                                },
                            )),
                        )
                        .child(
                            recovery_button("store-recovery-cancel-restore", tr!("Cancel"), false)
                                .on_click(cx.listener(|shell, _, _, cx| {
                                    shell.recovery_ui.selected_backup = None;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
        );
    }
    if !shell.recovery_ui.chooser_open || recovery.backups.is_empty() {
        return None;
    }
    Some(backup_list(recovery, cx))
}

fn backup_list(recovery: &crate::model::StoreRecovery, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Lists verified backup dates and sizes");
    let rows: Vec<AnyElement> = recovery
        .backups
        .iter()
        .enumerate()
        .map(|(index, backup)| {
            let size_kb = backup.byte_len.div_ceil(1024);
            let label = tr!(
                "{name} · {count} records · {size} KB",
                name = backup.name,
                count = backup.record_count,
                size = size_kb
            );
            let date = super::boards::cloud::time(backup.modified_unix_secs);
            let selected = backup.clone();
            button(("store-recovery-backup", index), label.clone())
                .w_full()
                .min_w_0()
                .justify_start()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(theme::hairline())
                .text_size(size_of(12.5))
                .text_color(theme::text())
                .focus(|style| style.border_2().border_color(theme::accent()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .min_w_0()
                        .child(label)
                        .child(date),
                )
                .on_click(cx.listener(move |shell, _, _, cx| {
                    shell.recovery_ui.selected_backup = Some(selected.clone());
                    cx.notify();
                }))
                .into_any_element()
        })
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(12.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::raised())
        .min_w_0()
        .w_full()
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_size(size_of(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::text())
                .child(tr!("Verified backups")),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_size(size_of(12.0))
                .text_color(theme::muted())
                .child(tr!(
                    "Choose a backup to review before restoring. Nothing changes until you confirm."
                )),
        )
        .children(rows)
        .into_any_element()
}

pub fn store_recovery(
    shell: &Shell,
    recovery: &crate::model::StoreRecovery,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders the store recovery screen without mutating saved data");
    let plan = recovery.plan();
    let (title, lead, note, announcement) = recovery_text(recovery, plan);
    let actions = recovery_actions(shell, plan, cx);
    let mut card = div()
        .id("store-recovery-card")
        .role(Role::Region)
        .aria_label(title)
        .debug_selector(|| "store-recovery-card".to_owned())
        .w(px(560.0))
        .max_w_full()
        .min_w_0()
        .p(px(24.0))
        .rounded(px(16.0))
        .border_1()
        .border_color(theme::hairline_strong())
        .bg(theme::surface())
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            control("store-recovery-title", Role::Heading, title)
                .track_focus(&shell.recovery_title_focus)
                .tab_stop(true)
                .rounded(px(4.0))
                .focus(|style| style.border_2().border_color(theme::accent()))
                .w_full()
                .min_w_0()
                .text_size(size_of(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            control("store-recovery-lead", Role::Alert, announcement)
                .w_full()
                .min_w_0()
                .text_size(size_of(13.5))
                .text_color(theme::muted())
                .child(lead),
        );
    if let Some(extra) = note {
        card = card.child(
            control("store-recovery-note", Role::Label, extra.clone())
                .w_full()
                .min_w_0()
                .text_size(size_of(12.5))
                .text_color(theme::text())
                .child(extra),
        );
    }
    card = card
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(10.0))
                .pt(px(4.0))
                .min_w_0()
                .w_full()
                .children(actions),
        )
        .children(
            plan.can_restore
                .then(|| recovery_backups(shell, recovery, cx))
                .flatten(),
        );
    if let Some(status) = &shell.recovery_ui.status {
        card = card.child(
            control("store-recovery-status", Role::Status, status.clone())
                .w_full()
                .min_w_0()
                .text_size(size_of(12.5))
                .text_color(theme::muted())
                .child(status.clone()),
        );
    }
    card = card.child(recovery_details(shell, recovery, cx));
    div()
        .id("store-recovery-scroll")
        .flex()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .w_full()
        .overflow_y_scroll()
        .items_center()
        .justify_center()
        .p(px(32.0))
        .child(card)
        .into_any_element()
}

fn recovery_actions(
    shell: &Shell,
    plan: orbist_store::recovery::RecoveryPlan,
    cx: &mut Context<Shell>,
) -> Vec<AnyElement> {
    orbist_trace::skip!("Builds buttons from the store recovery plan");
    let mut actions = vec![recovery_action_button(plan.main_action, true, cx)];
    if plan.secondary_action != plan.main_action {
        actions.push(recovery_action_button(plan.secondary_action, false, cx));
    }
    if plan.can_restore
        && plan.main_action != orbist_store::recovery::RecoveryAction::RestoreBackup
        && plan.secondary_action != orbist_store::recovery::RecoveryAction::RestoreBackup
    {
        actions.push(recovery_action_button(
            orbist_store::recovery::RecoveryAction::RestoreBackup,
            false,
            cx,
        ));
    }
    if plan.can_export_readable {
        actions.push(recovery_action_button(
            orbist_store::recovery::RecoveryAction::ExportReadable,
            false,
            cx,
        ));
    }
    if matches!(
        plan.cause,
        orbist_store::recovery::RecoveryCause::Blocked(
            orbist_store::recovery::OpenFailure::Permission
        )
    ) && shell.workspace.can_open_data_folder()
    {
        actions.push(recovery_action_button(
            orbist_store::recovery::RecoveryAction::OpenDataFolder,
            false,
            cx,
        ));
    }
    if shell.recovery_ui.update_check == Some(super::RecoveryCheck::Finished) {
        actions.push(
            recovery_button("store-recovery-releases", tr!("Open releases"), false)
                .on_click(cx.listener(|_, _, _, cx| {
                    super::open_url("https://github.com/orbister/orbist/releases", cx);
                }))
                .into_any_element(),
        );
    }
    actions
}
fn recovery_fact(id: &'static str, label: &'static str, value: String) -> impl IntoElement {
    orbist_trace::skip!("Renders a labelled diagnostic value");
    control(id, Role::Label, format!("{label}: {value}"))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .py(px(6.0))
        .min_w_0()
        .w_full()
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_size(size_of(12.0))
                .text_color(theme::muted())
                .child(label),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_size(size_of(12.5))
                .text_color(theme::text())
                .child(value),
        )
}

fn recovery_text(
    recovery: &crate::model::StoreRecovery,
    plan: orbist_store::recovery::RecoveryPlan,
) -> (&'static str, &'static str, Option<String>, String) {
    orbist_trace::skip!("Localizes the recovery reason and announcement");
    let title = match plan.cause {
        orbist_store::recovery::RecoveryCause::Blocked(reason) => {
            let (title, lead) = blocked_copy(reason);
            return (title, lead, None, format!("{title}. {lead}"));
        }
        orbist_store::recovery::RecoveryCause::NewerSchema { .. } => {
            tr!("Update Orbist to open this data")
        }
        orbist_store::recovery::RecoveryCause::UnfinishedUpgrade { .. } => {
            tr!("Orbist did not finish updating saved data")
        }
        orbist_store::recovery::RecoveryCause::Damaged => tr!("Orbist can't read its saved data"),
    };
    let lead = tr!("Your files are unchanged. No tasks will start until this is fixed.");
    let note =
        if recovery.disk_full {
            Some(tr!("This disk appears to be full. Free space before trying again.").to_owned())
        } else if !recovery.folder_writable {
            Some(
            tr!("This data folder is read-only. Make it writable before trying again or restoring.")
                .to_owned(),
        )
        } else if let orbist_store::recovery::RecoveryCause::NewerSchema { found, supported } =
            plan.cause
        {
            Some(tr!(
                "This data uses format {found}. This Orbist supports up to {supported}.",
                found = found,
                supported = supported
            ))
        } else {
            None
        };
    let announcement = match &note {
        Some(extra) => format!("{title}. {lead} {extra}"),
        None => format!("{title}. {lead}"),
    };
    (title, lead, note, announcement)
}

pub(super) fn blocked_copy(
    failure: orbist_store::recovery::OpenFailure,
) -> (&'static str, &'static str) {
    use orbist_store::recovery::OpenFailure;
    orbist_trace::skip!("Localized guidance shared by desktop and coordinator startup");
    let unchanged = tr!("Your files are unchanged. No tasks will start until this is fixed.");
    match failure {
        OpenFailure::Locked => (
            tr!("Orbist is already running with this data"),
            tr!("Switch to the running window or close it and try again."),
        ),
        OpenFailure::MissingFolder => (
            tr!("The data folder is missing"),
            tr!("Reconnect the drive to use existing data, or create an empty folder."),
        ),
        OpenFailure::Permission => (
            tr!("Orbist needs permission to open your data"),
            tr!("Allow Orbist to read and write the data folder and its files, then try again."),
        ),
        OpenFailure::Full => (
            tr!("Try opening your data again"),
            tr!("This disk appears to be full. Free space before trying again."),
        ),
        _ => (tr!("Try opening your data again"), unchanged),
    }
}

fn restore_summary(
    recovery: &crate::model::StoreRecovery,
    backup: &crate::model::RecoveryBackup,
) -> impl IntoElement {
    orbist_trace::skip!("Shows the rollback window and preserved directory before confirmation");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let age = |seconds: u64| {
        if seconds == 0 {
            return tr!("Unknown").to_owned();
        }
        let minutes = now.saturating_sub(seconds) / 60;
        format!(
            "{} ({})",
            super::boards::cloud::time(seconds),
            tr!("{minutes} min ago", minutes = minutes)
        )
    };
    let current = tr!(
        "Current file · {age} · {count} readable records",
        age = age(recovery.current_modified.unwrap_or_default()),
        count = recovery.readable_records
    );
    let copy = tr!(
        "Backup · {age} · {count} readable records",
        age = age(backup.modified_unix_secs),
        count = backup.record_count
    );
    let warning = tr!(
        "Work, answers and settings saved since this backup will be missing. Pair devices again. Your current file will be kept in {folder}.",
        folder = std::path::Path::new(&recovery.data_dir)
            .join("backups")
            .display()
    );
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .min_w_0()
        .w_full()
        .text_size(size_of(12.5))
        .child(backup.name.clone())
        .child(control("current-summary", Role::Label, current.clone()).child(current))
        .child(control("copy-summary", Role::Label, copy.clone()).child(copy))
        .child(control("loss-warning", Role::Alert, warning.clone()).child(warning))
}
