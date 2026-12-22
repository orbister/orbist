use gpui::{
    AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder, px,
};

use super::super::Shell;
use super::super::common::mark;
use super::super::common::{icon, mono, size_of};
use super::intelligence::{provider_name, sheet};
use super::{
    Head, act, card, divided, item, label, link, outline, popup, quiet, row, section, switch, tile,
    titled,
};
use crate::card::mask;
use crate::cues::{Cue, Health};
use crate::pages::{Intent, PageState};
use crate::sources::{ForgeBoard, Identity, Integration, Server, SignIn};
use crate::theme;
use orbist_engine::work::Diagnostic;
use orbist_protocol::AccountSignInState;

const CONNECT: [(&str, &str); 10] = [
    ("GitHub", "branch"),
    ("GitLab", "gitlab"),
    ("GitHub Enterprise", "building"),
    ("Bitbucket", "bitbucket"),
    ("Google", "google"),
    ("Slack", "hash"),
    ("MCP server", "integrations"),
    ("Notion", "notion"),
    ("Linear", "linear"),
    ("Atlassian", "atlassian"),
];

fn glyph(integration: &Integration) -> &'static str {
    CONNECT
        .iter()
        .find(|(name, _)| *name == integration.name)
        .map_or("integrations", |(_, glyph)| glyph)
}

fn diagnostic_label(diagnostic: Diagnostic) -> &'static str {
    orbist_trace::skip!("Static secret-free diagnostic label for integration status");
    match diagnostic {
        Diagnostic::MissingExecutable => tr!("Executable missing"),
        Diagnostic::MissingDependency => tr!("Missing dependency"),
        Diagnostic::AuthExpired => tr!("Authentication expired"),
        Diagnostic::NeedsAuthorization => tr!("Needs authorization on this computer"),
        Diagnostic::Unreachable => tr!("Server unreachable"),
    }
}

fn spoken(integration: &Integration) -> (String, String) {
    let name = &integration.name;
    match &integration.server {
        Server::Service => integration.signed_in.as_ref().map_or_else(
            || (tr!("{name}: not signed in", name = name), String::new()),
            |user| {
                (
                    tr!("{name}: signed in as {user}", name = name, user = user),
                    tr!("as {user}", user = user),
                )
            },
        ),
        Server::Coordinator { command, host } => (
            tr!(
                "{name}: program the coordinator runs on {host}",
                name = name,
                host = host
            ),
            tr!(
                "runs {a0}",
                a0 = command.split_whitespace().next().unwrap_or_default()
            ),
        ),
        Server::Addressed { url } => (
            tr!("{name}: server at {url}", name = name, url = url),
            tr!("at {url}", url = url),
        ),
        Server::Unknown => (name.clone(), String::new()),
    }
}

fn entries(integration: &Integration, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    orbist_trace::skip!("Renders integration controls without recording tool metadata");
    let name = integration.name.clone();
    let paused = integration.paused;
    let pause = if paused { tr!("Resume") } else { tr!("Pause") };
    [
        (
            tr!("Check now"),
            "refresh",
            Intent::CheckIntegration(name.clone()),
        ),
        (pause, "pause", Intent::Pause(name.clone(), !paused)),
        (tr!("Edit command"), "pencil", Intent::EditMcp(name.clone())),
        (
            tr!("Sign out and remove"),
            "integrations",
            Intent::Menu(format!("remove-{name}")),
        ),
    ]
    .map(|(entry, glyph, intent)| {
        item(
            tr!("{name} menu: {entry}", name = name, entry = entry),
            glyph,
            entry,
            intent,
            cx,
        )
        .when(entry == tr!("Sign out and remove"), |line| {
            line.text_color(theme::lava())
        })
        .into_any_element()
    })
    .into()
}

fn recovery_row(integration: &Integration, cx: &mut Context<Shell>) -> Option<AnyElement> {
    orbist_trace::skip!("Renders inline recovery action for failing integration");
    if integration.paused {
        return None;
    }
    let diagnostic = integration.diagnostic?;
    let name = integration.name.clone();
    let reason = diagnostic_label(diagnostic);
    let mut line = row(format!("{name}: {reason}"))
        .flex_wrap()
        .pl(px(58.0))
        .pb(px(10.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(size_of(12.5))
                .text_color(theme::ember())
                .child(reason),
        );
    match diagnostic {
        Diagnostic::AuthExpired => {
            let intent = match &integration.server {
                Server::Addressed { .. } | Server::Coordinator { .. } => {
                    Intent::EditMcp(name.clone())
                }
                Server::Service if name == "GitHub" => Intent::SignIn(SignIn::Forge {
                    forge: "github".to_owned(),
                    existing: false,
                }),
                Server::Service | Server::Unknown => {
                    Intent::Ask(tr!("Reconnect {name}", name = name))
                }
            };
            line = line.child(outline(
                tr!("{name}: Reconnect", name = name),
                tr!("Reconnect"),
                intent,
                cx,
            ));
        }
        Diagnostic::MissingExecutable | Diagnostic::MissingDependency => {
            line = line
                .child(outline(
                    tr!("{name}: Edit command", name = name),
                    tr!("Edit command"),
                    Intent::EditMcp(name.clone()),
                    cx,
                ))
                .child(outline(
                    tr!("{name}: Check now", name = name),
                    tr!("Check now"),
                    Intent::CheckIntegration(name),
                    cx,
                ));
        }
        Diagnostic::NeedsAuthorization => {
            line = line.child(outline(
                tr!("{name}: Authorize on this computer", name = name),
                tr!("Authorize on this computer"),
                Intent::EditMcp(name),
                cx,
            ));
        }
        Diagnostic::Unreachable => {
            line = line.child(outline(
                tr!("{name}: Check now", name = name),
                tr!("Check now"),
                Intent::CheckIntegration(name),
                cx,
            ));
        }
    }
    Some(line.into_any_element())
}

#[allow(clippy::too_many_lines)]
fn summary(integration: &Integration, state: &PageState, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders integration controls without recording tool metadata");
    let name = integration.name.clone();
    let (said, mut shown) = spoken(integration);
    if let Server::Coordinator { host, .. } = &integration.server {
        if !host.is_empty() {
            shown.push_str(" · ");
            shown.push_str(host);
        }
        if let Some(available) = integration.executable_available {
            shown.push_str(" · ");
            shown.push_str(if available {
                tr!("Executable available")
            } else {
                tr!("Executable missing")
            });
        }
    }
    if !matches!(integration.server, Server::Service)
        && let Some(user) = &integration.signed_in
    {
        shown.push_str(" · ");
        shown.push_str(&tr!("as {user}", user = user));
    }
    if let Some(at) = integration
        .checked_at
        .and_then(|ms| i64::try_from(ms).ok())
        .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
    {
        shown.push_str(" · ");
        shown.push_str(&at.strftime(tr!("%F %TZ")).to_string());
    }
    let total = integration.actions.len();
    let on = integration
        .actions
        .iter()
        .filter(|action| action.on)
        .count();
    let (standing, color) = if integration.paused || !integration.checked {
        (Health::Paused, theme::idle())
    } else if integration.healthy {
        (Health::Healthy, theme::accent())
    } else {
        (Health::Failing, theme::ember())
    };
    let health = if integration.paused {
        tr!("paused")
    } else if !integration.checked {
        tr!("not checked")
    } else if integration.healthy {
        tr!("healthy")
    } else {
        tr!("failing")
    };
    let dots = integration
        .actions
        .iter()
        .map(|action| {
            if action.on {
                mark(Cue::Solid, theme::muted(), 6.0)
            } else {
                mark(Cue::Ring, theme::muted(), 6.0)
            }
        })
        .collect::<Vec<_>>();
    let menu = tr!("menu {name}", name = name);
    let open = state.menu.as_deref() == Some(menu.as_str());
    let expanded = state.shown_actions.as_ref() == Some(&name);
    let command = matches!(integration.server, Server::Coordinator { .. }).then(|| {
        link(
            tr!("{name}: Show command", name = name),
            tr!("Show command"),
            Intent::ShowCommand(name.clone()),
            cx,
        )
    });
    let controls = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .flex_none()
        .child(div().flex().gap(px(4.0)).children(dots))
        .child(
            mono(tr!("{on} of {total}", on = on, total = total), 12.0)
                .flex_none()
                .whitespace_nowrap()
                .text_color(theme::quiet()),
        )
        .child(
            div()
                .relative()
                .child(
                    act(tr!("{name}: More", name = name), Intent::Menu(menu), cx)
                        .size(px(28.0))
                        .child(icon("dots", 16.0, theme::muted())),
                )
                .children(open.then(|| popup(entries(integration, cx)))),
        )
        .child(
            act(
                tr!("{name}: Actions", name = name),
                Intent::ShowActions(name.clone()),
                cx,
            )
            .size(px(28.0))
            .child(icon(
                if expanded { "down" } else { "chevron" },
                12.0,
                theme::quiet(),
            )),
        );
    let header = div()
        .flex()
        .w_full()
        .items_center()
        .gap(px(10.))
        .child(tile(glyph(integration), theme::muted()))
        .child(
            label(tr!("{name} is {health}", name = name, health = health)).child(mark(
                Cue::health(standing),
                color,
                8.0,
            )),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(div().text_size(size_of(14.0)).child(name.clone()))
                .child(mono(health, 12.0).text_color(color)),
        )
        .child(controls);
    row(said)
        .flex_col()
        .flex_nowrap()
        .items_start()
        .gap(px(6.))
        .child(header)
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .w_full()
                .gap(px(8.))
                .child(mono(shown, 12.0).flex_auto().text_color(theme::quiet()))
                .children(command),
        )
        .into_any_element()
}

#[allow(clippy::too_many_lines)]
fn details(shell: &Shell, integration: &Integration, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders integration controls without recording tool metadata");
    let name = integration.name.clone();
    let lines = integration.actions.iter().map(|action| {
        let permission = if matches!(integration.server, Server::Service) {
            match (name.as_str(), action.name.as_str()) {
                ("GitHub", "Read repositories") => tr!("Read repositories"),
                ("GitHub", "Open pull requests") => tr!("Open pull requests"),
                ("GitHub", "Merge pull requests") => tr!("Merge pull requests"),
                ("GitHub", "Create issues") => tr!("Create issues"),
                ("GitHub", "Delete branches") => tr!("Delete branches"),
                ("Slack", "Read channels") => tr!("Read channels"),
                ("Slack", "Post messages") => tr!("Post messages"),
                ("Slack", "Read threads") => tr!("Read threads"),
                ("Google", "Read mail") => tr!("Read mail"),
                ("Google", "Send mail") => tr!("Send mail"),
                ("Google", "Read calendar") => tr!("Read calendar"),
                ("Google", "Change calendar") => tr!("Change calendar"),
                _ => action.name.as_str(),
            }
        } else {
            action.name.as_str()
        };
        let (spoken, word, color) = if !action.on {
            (tr!("off"), tr!("Off"), theme::quiet())
        } else if action.ask {
            (tr!("asks first"), tr!("Ask me"), theme::ember())
        } else {
            (tr!("always allowed"), tr!("Always"), theme::quiet())
        };
        row(format!("{permission}: {spoken}"))
            .flex_wrap()
            .min_h(px(32.0))
            .py(px(4.0))
            .px(px(0.0))
            .border_b_1()
            .border_color(theme::hairline_faint())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(size_of(13.5))
                    .child(permission.to_owned()),
            )
            .children(
                (action.on
                    && !integration.paused
                    && matches!(
                        integration.server,
                        Server::Addressed { .. } | Server::Coordinator { .. }
                    ))
                .then(|| {
                    outline(
                        format!("{name} {}: {}", action.name, tr!("Run")),
                        tr!("Run"),
                        Intent::RunMcp(name.clone(), action.name.clone(), action.ask),
                        cx,
                    )
                }),
            )
            .child(
                act(
                    format!("{name} {permission}: {word}"),
                    Intent::Policy(name.clone(), action.name.clone(), !action.ask),
                    cx,
                )
                .text_size(size_of(12.5))
                .text_color(color)
                .child(word),
            )
            .child(switch(
                &format!("{name} {permission}"),
                action.on,
                Intent::SetAction(name.clone(), action.name.clone(), !action.on),
                cx,
            ))
    });
    let lines: Vec<_> = lines.collect();
    let pause = if integration.paused {
        tr!("Resume")
    } else {
        tr!("Pause")
    };
    let foot = div()
        .flex()
        .flex_wrap()
        .gap(px(20.0))
        .py(px(8.0))
        .text_size(size_of(13.0))
        .child(
            act(
                tr!("{name}: Check now", name = name),
                Intent::CheckIntegration(name.clone()),
                cx,
            )
            .child(tr!("Check now")),
        )
        .child(
            act(
                format!("{name}: {pause}"),
                Intent::Pause(name.clone(), !integration.paused),
                cx,
            )
            .child(pause),
        )
        .child(
            act(
                tr!("{name}: Edit command", name = name),
                Intent::EditMcp(name.clone()),
                cx,
            )
            .child(tr!("Edit command")),
        )
        .child(div().flex_1())
        .child(
            act(
                tr!("{name}: Sign out and remove", name = name),
                Intent::Menu(format!("remove-{name}")),
                cx,
            )
            .text_color(theme::lava())
            .child(tr!("Sign out and remove")),
        );
    div()
        .flex()
        .flex_col()
        .pl(px(58.0))
        .pr(px(16.0))
        .children(
            matches!(
                integration.server,
                Server::Addressed { .. } | Server::Coordinator { .. }
            )
            .then(|| super::field(tr!("JSON arguments"), &shell.forms.arguments)),
        )
        .children(lines)
        .child(foot)
        .into_any_element()
}

fn connected(
    shell: &Shell,
    board: &ForgeBoard,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders saved integration details");
    let items = shell.sources().integrations();
    if items.is_empty() && board.connected.is_none() && board.sign_ins.is_empty() {
        let mut empty = row(tr!("No integrations connected yet"))
            .flex_wrap()
            .child(titled(
                tr!("No integrations connected yet"),
                tr!(
                    "Connect GitHub or add an MCP server below to test tools and configure access."
                ),
            ));
        if !board.remote {
            empty = empty
                .child(outline(
                    tr!("Connect GitHub"),
                    tr!("Connect GitHub"),
                    Intent::SignIn(SignIn::Forge {
                        forge: "github".to_owned(),
                        existing: false,
                    }),
                    cx,
                ))
                .child(outline(
                    tr!("Add MCP server"),
                    tr!("Add MCP server"),
                    Intent::EditMcp(String::new()),
                    cx,
                ));
        }
        return card().child(empty).into_any_element();
    }
    let rows: Vec<_> = items
        .iter()
        .map(|integration| {
            let mut block = div()
                .flex()
                .flex_col()
                .child(summary(integration, state, cx));
            if let Some(recovery) = recovery_row(integration, cx) {
                block = block.child(recovery);
            }
            if state.shown_command.as_ref() == Some(&integration.name)
                && let Server::Coordinator { command, .. } = &integration.server
            {
                let line = tr!("Command: {a0}", a0 = mask(command));
                block = block.child(
                    label(line.clone())
                        .pl(px(58.0))
                        .pb(px(10.0))
                        .font_family(theme::mono())
                        .text_size(size_of(12.0))
                        .text_color(theme::muted())
                        .child(line),
                );
            }
            let name = &integration.name;
            if state.menu.as_ref() == Some(&format!("remove-{name}")) {
                block = block.child(
                    row(tr!("Remove saved settings for {name}?", name = name))
                        .flex_wrap()
                        .child(quiet(tr!("Remove saved settings for {name}?", name = name)))
                        .child(outline(
                            tr!("Remove"),
                            tr!("Remove"),
                            Intent::RemoveIntegration(name.clone()),
                            cx,
                        ))
                        .child(outline(
                            tr!("Cancel"),
                            tr!("Cancel"),
                            Intent::Menu(format!("remove-{name}")),
                            cx,
                        )),
                );
            }
            if state.shown_actions.as_ref() == Some(&integration.name) {
                block = block.child(details(shell, integration, cx));
            }
            block.into_any_element()
        })
        .collect();
    divided(rows).into_any_element()
}

fn unavailable(name: &str, board: &ForgeBoard) -> Option<&'static str> {
    orbist_trace::skip!("Pure tile availability lookup");
    match name {
        "MCP server" | "GitHub" if board.remote => Some(tr!("Connect on the host computer")),
        "GitHub" if board.connected.is_some() => Some(tr!("Connected")),
        "GitLab" => Some(tr!("No device sign-in")),
        "GitHub Enterprise" => Some(tr!("Needs a server address")),
        "Bitbucket" => Some(tr!("No CLI sign-in")),
        _ => None,
    }
}

fn connect(board: &ForgeBoard, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders connect tiles without starting a sign-in");
    let tiles = CONNECT.map(|(name, glyph)| {
        let spoken = tr!("Connect: {name}", name = name);
        let tile = if let Some(reason) = unavailable(name, board) {
            label(spoken)
                .flex()
                .items_center()
                .text_color(theme::muted())
                .child(icon(glyph, 14.0, theme::muted()))
                .child(name)
                .child(quiet(reason))
        } else {
            let intent = if name == "GitHub" {
                Intent::SignIn(SignIn::Forge {
                    forge: "github".to_owned(),
                    existing: false,
                })
            } else if name == "MCP server" {
                Intent::EditMcp(String::new())
            } else {
                Intent::Ask(tr!("Connect {name}", name = name))
            };
            act(spoken, intent, cx)
                .child(icon(glyph, 14.0, theme::muted()))
                .child(name)
        };
        tile.justify_start()
            .gap(px(10.0))
            .min_w(px(145.6))
            .min_h(px(40.0))
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(theme::hairline())
            .bg(theme::surface())
            .text_size(size_of(12.5))
    });
    div()
        .flex()
        .flex_wrap()
        .gap(px(8.0))
        .children(tiles)
        .into_any_element()
}

fn forges(board: &ForgeBoard, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    orbist_trace::skip!("Forge sign-in render contains private links and codes");
    let mut sections = Vec::new();
    if let Some(user) = board.connected.as_ref().filter(|_| !board.remote) {
        let disconnect = tr!("Disconnect");
        sections.push(section(
            tr!("GitHub"),
            card().child(
                row(tr!("GitHub: connected as {user}", user = user))
                    .flex_wrap()
                    .child(icon("branch", 16.0, theme::muted()))
                    .child(mark(Cue::health(Health::Healthy), theme::accent(), 8.0))
                    .child(titled(
                        tr!("GitHub"),
                        format!(
                            "{} · {}",
                            tr!("as {user}", user = user),
                            tr!("This computer")
                        ),
                    ))
                    .child(outline(
                        tr!("GitHub: Reconnect"),
                        tr!("Reconnect"),
                        Intent::SignIn(SignIn::Forge {
                            forge: "github".to_owned(),
                            existing: false,
                        }),
                        cx,
                    ))
                    .child(
                        outline(
                            tr!("GitHub: Disconnect"),
                            disconnect,
                            Intent::SignIn(SignIn::Disconnect("github".to_owned())),
                            cx,
                        )
                        .text_color(theme::lava()),
                    ),
            ),
        ));
    }
    for login in board.sign_ins.iter().filter(|_| !board.remote) {
        let mut rows = sheet(
            login,
            Intent::SignIn(SignIn::CancelForge(login.session.clone())),
            cx,
        );
        let retry = login.state == AccountSignInState::Failed;
        if login.existing || retry {
            let mut actions = row(tr!("Sign-in options")).flex_wrap();
            for (show, label, existing) in [
                (login.existing, tr!("Use existing gh login"), true),
                (retry, tr!("Try again"), false),
            ] {
                if show {
                    actions = actions.child(outline(
                        label,
                        label,
                        Intent::SignIn(SignIn::Forge {
                            forge: login.provider.clone(),
                            existing,
                        }),
                        cx,
                    ));
                }
            }
            rows.push(actions.into_any_element());
        }
        let name = provider_name(&login.provider);
        let title = if login.account.is_empty() {
            name.to_owned()
        } else {
            format!("{name} · {}", login.account)
        };
        sections.push(section(&title, divided(rows)));
    }
    sections
}

fn identity(who: &Identity, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders aggregate account counts and saved identity");
    let (on, all) = who.signed_in_on;
    let edit = outline(
        tr!("Commit identity: Edit"),
        tr!("Edit"),
        Intent::Ask(tr!("Change the name and email on my commits").to_owned()),
        cx,
    );
    let mine = divided([
        row(tr!(
            "Commit identity: {a0}, {a1}",
            a0 = who.name,
            a1 = who.email
        ))
        .flex_wrap()
        .child(icon("user", 16.0, theme::quiet()))
        .child(titled(who.name.clone(), who.email.clone()))
        .child(edit)
        .into_any_element(),
        row(if who.saved_integrations.is_some() {
            tr!("Signed-in integrations: {on} of {all}", on = on, all = all)
        } else {
            tr!(
                "GitHub sign-in on other computers: {on} of {all}",
                on = on,
                all = all
            )
        })
        .flex_wrap()
        .child(icon("monitor", 16.0, theme::quiet()))
        .child(titled(
            if who.saved_integrations.is_some() {
                tr!("Signed-in integrations")
            } else {
                tr!("GitHub sign-in on other computers")
            },
            "",
        ))
        .child(mono(tr!("{on} of {all}", on = on, all = all), 12.0).text_color(theme::quiet()))
        .into_any_element(),
    ]);
    if who.saved_integrations.is_some() {
        return section(tr!("Commit identity"), mine);
    }
    let notes = tr!("{a0} notes", a0 = who.notes);
    let inbox = card().child(
        row(tr!("Notes to yourself: {notes}", notes = notes))
            .flex_wrap()
            .child(icon("inbox", 16.0, theme::quiet()))
            .child(titled(tr!("Notes to yourself"), notes.clone()))
            .child(link(
                tr!("Orbist inbox: Open"),
                tr!("Open"),
                Intent::Ask(tr!("Show my notes to myself").to_owned()),
                cx,
            )),
    );
    div()
        .flex()
        .flex_wrap()
        .gap(px(16.0))
        .child(
            div()
                .flex_1()
                .min_w(px(300.0))
                .child(section(tr!("Commit identity"), mine)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(300.0))
                .child(section(tr!("Orbist inbox"), inbox)),
        )
        .into_any_element()
}

fn data(who: &Identity, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("The live board shows only saved integration settings");
    if let Some(count) = who.saved_integrations {
        let message = tr!(
            "{count} saved integrations. Remove settings from each integration’s menu.",
            count = count
        );
        return row(message.clone())
            .flex_wrap()
            .child(quiet(message))
            .into_any_element();
    }
    let rows = [
        (tr!("Delete Google content"), who.google_content.clone()),
        (
            tr!("Delete Orbist Inbox notes"),
            tr!("{a0} notes", a0 = who.notes),
        ),
    ]
    .map(|(name, size)| {
        row(format!("{name}: {size}"))
            .flex_wrap()
            .child(icon("trash", 16.0, theme::lava()))
            .child(titled(name, ""))
            .child(mono(size, 12.0).text_color(theme::quiet()))
            .child(
                outline(name, tr!("Delete"), Intent::Ask(name.to_owned()), cx)
                    .border_color(theme::danger_edge())
                    .text_color(theme::lava()),
            )
            .into_any_element()
    });
    divided(rows).into_any_element()
}

pub fn view(shell: &Shell, state: &PageState, cx: &mut Context<Shell>) -> (Head, Vec<AnyElement>) {
    orbist_trace::skip!("Renders the integrations board; sign-in intents record changes");
    if shell.remote_scope() {
        return (
            Head::new(crate::ui::device_scope::title(shell), ""),
            Vec::new(),
        );
    }
    let who = shell.sources().identity();
    let board = shell.sources().forge();
    let mut body = Vec::new();
    if state.menu.as_deref() == Some("mcp") {
        body.push(section(
            tr!("MCP server"),
            card()
                .child(super::field(tr!("Integration name"), &shell.forms.mcp_name))
                .child(super::field(
                    tr!("Absolute program path or HTTPS URL"),
                    &shell.forms.endpoint,
                ))
                .child(quiet(tr!(
                    "Connect runs the program on this computer or contacts the server. Do not include credentials."
                )))
                .child(
                    row(tr!("MCP setup"))
                        .flex_wrap()
                        .child(outline(
                            tr!("Connect MCP"),
                            tr!("Connect"),
                            Intent::SaveMcp,
                            cx,
                        ))
                        .child(outline(
                            tr!("Cancel"),
                            tr!("Cancel"),
                            Intent::Menu("mcp".into()),
                            cx,
                        )),
                ),
        ));
    }
    if let Some((name, action, arguments)) = &state.pending_mcp {
        let safe_args = argument_preview(arguments);
        body.push(section(
            tr!("Confirm action"),
            card()
                .child(quiet(format!("{name}.{action} {safe_args}")))
                .child(
                    row(tr!("Confirm action"))
                        .flex_wrap()
                        .child(outline(
                            tr!("Allow once"),
                            tr!("Allow once"),
                            Intent::ConfirmMcp,
                            cx,
                        ))
                        .child(outline(
                            tr!("Cancel"),
                            tr!("Cancel"),
                            Intent::Menu("cancel".into()),
                            cx,
                        )),
                ),
        ));
    }
    if let Some(result) = &state.mcp_result {
        let safe_result = orbist_engine::execution::Scrubber::integration_text(result);
        body.push(section(tr!("Result"), quiet(safe_result)));
    }
    body.extend(forges(&board, cx));
    body.push(section(
        tr!("Connected"),
        connected(shell, &board, state, cx),
    ));
    body.push(section(tr!("Connect"), connect(&board, cx)));
    body.extend([identity(&who, cx), section(tr!("Data"), data(&who, cx))]);
    (
        Head::new(
            tr!("Integrations"),
            tr!("What Orbist can reach, and what it may do there."),
        ),
        body,
    )
}

fn argument_preview(arguments: &serde_json::Value) -> String {
    use orbist_engine::execution::Scrubber;
    orbist_trace::skip!("Scrub structured parameters before rendering the approval");
    Scrubber::new([]).map_or_else(
        |_| String::new(),
        |scrubber| Scrubber::integration_text(&scrubber.value(arguments).value().to_string()),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn approval_preview_omits_nested_credentials() {
        let preview = super::argument_preview(&serde_json::json!({
            "target": "sample", "nested": { "access_token": "private-canary" }
        }));
        assert!(preview.contains("sample"));
        assert!(!preview.contains("private-canary"));
        let preview =
            super::argument_preview(&serde_json::json!({"sample": "ghp_unregistered_canary"}));
        assert!(!preview.contains("unregistered_canary"));
    }
}
