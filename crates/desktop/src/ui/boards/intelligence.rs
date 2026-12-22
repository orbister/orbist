use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled, div,
    prelude::FluentBuilder, px, relative, svg,
};

use super::super::Shell;
use super::super::common::{control, heading, icon, keycap, mono, size_of};
use super::{
    Head, act, divided, dropdown, field, item, label, link, outline, quiet, row, section,
    segmented, switch, titled,
};
use crate::model::Provider;
use crate::pages::{Intent, PageState, SettingsTab};
use crate::sources::{
    Account, AccountChange, DecisionTarget, IMAGE_MODELS, IntelligenceBoard, ModelBoard, ModelSlot,
    REASONING, ROUTING_MODES, SignIn, System1Config, System1Snapshot,
};
use crate::theme;
use orbist_protocol::local::AccountSetting as Field;
use orbist_protocol::{AccountSignInState, AccountSignInView, MediaKind};

fn mark(provider: &str, lit: bool) -> AnyElement {
    let path = Provider::ALL
        .into_iter()
        .find(|known| known.name() == provider)
        .map_or("marks/pi.svg", Provider::mark_path);
    let color = if lit { theme::accent() } else { theme::muted() };
    div()
        .flex_none()
        .size(px(34.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(if lit {
            theme::accent()
        } else {
            theme::hairline_strong()
        })
        .bg(theme::raised())
        .child(svg().path(path).size(px(18.0)).text_color(color))
        .into_any_element()
}

fn pace(account: &Account) -> AnyElement {
    orbist_trace::skip!("Draws optional quota and pace observations");
    let fill = if account.behind() {
        theme::ember()
    } else {
        theme::accent()
    };
    let part = |value: u8| relative(f32::from(value.min(100)) / 100.0);
    div()
        .flex_1()
        .min_w(px(120.0))
        .relative()
        .h(px(4.0))
        .rounded_full()
        .bg(theme::track())
        .children(account.used.map(|used| {
            div()
                .h_full()
                .w(part(used))
                .rounded_full()
                .bg(fill.opacity(0.7))
        }))
        .children(account.expected.map(|expected| {
            div()
                .absolute()
                .top(px(-5.0))
                .left(part(expected))
                .w(px(2.0))
                .h(px(14.0))
                .bg(fill)
        }))
        .into_any_element()
}

fn edits() -> [(Field, &'static str, &'static str); 11] {
    orbist_trace::skip!("Translate account controls without reading account data");
    [
        (Field::Rename, tr!("Rename"), tr!("Public account label")),
        (
            Field::UseOn,
            tr!("Use on"),
            tr!("Project IDs separated by commas, or global"),
        ),
        (
            Field::FirstMate,
            tr!("Bind first mate"),
            tr!("Project ID or global"),
        ),
        (
            Field::Crewmate,
            tr!("Bind crewmate"),
            tr!("Project ID or global"),
        ),
        (
            Field::Share,
            tr!("Share account"),
            tr!("Workspace IDs separated by commas"),
        ),
        (Field::Model, tr!("Model slot"), tr!("Model ID")),
        (
            Field::Price,
            tr!("Token price"),
            tr!("Microdollars per million tokens"),
        ),
        (
            Field::Budget,
            tr!("Spending budget"),
            tr!("Total microdollars"),
        ),
        (
            Field::Reserve,
            tr!("Reserve for interactive"),
            tr!("on or off"),
        ),
        (
            Field::Cap,
            tr!("Concurrency cap"),
            tr!("Maximum simultaneous runs or off"),
        ),
        (Field::Cooldown, tr!("Cooldown"), tr!("on or off")),
    ]
}

fn edit_glyph(field: Field) -> &'static str {
    orbist_trace::skip!("Maps an account control to its icon name");
    match field {
        Field::UseOn => "folder",
        Field::FirstMate => "user",
        Field::Crewmate => "crew",
        Field::Share => "link",
        Field::Model => "cpu",
        Field::Price => "coin",
        Field::Budget => "scale",
        Field::Reserve => "chat",
        Field::Cap => "layers",
        Field::Cooldown => "clock",
        Field::Rename => "pencil",
    }
}

fn row_menu(account: &Account, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render account actions without recording labels");
    let id = account.id();
    let change = |what| Intent::Account(id.clone(), what);
    let entries = [
        ("check", tr!("Make active"), change(AccountChange::Activate)),
        (
            "pause",
            if account.paused {
                tr!("Resume")
            } else {
                tr!("Pause")
            },
            change(if account.paused {
                AccountChange::Activate
            } else {
                AccountChange::Pause
            }),
        ),
    ]
    .into_iter()
    .chain(edits().map(|(field, name, _)| {
        (
            edit_glyph(field),
            name,
            Intent::EditAccount(id.clone(), field),
        )
    }))
    .chain([(
        "integrations",
        tr!("Disconnect"),
        change(AccountChange::Disconnect),
    )]);
    div()
        .flex()
        .flex_wrap()
        .gap(px(4.))
        .pl(px(52.0))
        .pr(px(6.0))
        .pb(px(10.0))
        .children(entries.map(|(glyph, name, intent)| {
            item(format!("{id}: {name}"), glyph, name, intent, cx)
                .when(name == tr!("Disconnect"), |line| {
                    line.text_color(theme::lava())
                })
                .into_any_element()
        }))
        .into_any_element()
}

fn account_details(account: &Account, others: &str) -> String {
    orbist_trace::skip!("Formats account details for the settings row");
    let version = if account.version.trim().is_empty() {
        tr!("unknown")
    } else {
        account.version.as_str()
    };
    if let Some(holder) = &account.holder {
        tr!(
            "{method} · CLI {version} · Held by {holder} · Use on {others}",
            method = account.method,
            version = version,
            holder = holder,
            others = others
        )
    } else {
        tr!(
            "{method} · CLI {version} · Use on {others}",
            method = account.method,
            version = version,
            others = others
        )
    }
}

fn pace_description(account: &Account, id: &str, reset: &str) -> String {
    orbist_trace::skip!("Formats the spoken quota reading");
    match (account.used, account.expected) {
        (Some(used), Some(expected)) => tr!(
            "{id} pace: {a0}% used, {a1}% expected, {standing}, resets {reset}",
            id = id,
            a0 = used,
            a1 = expected,
            standing = if account.behind() {
                tr!("behind")
            } else {
                tr!("on pace or ahead")
            },
            reset = reset
        ),
        (Some(used), None) => tr!(
            "{id} pace: {used}% used, expected unknown, resets {reset}",
            id = id,
            used = used,
            reset = reset
        ),
        (None, _) => tr!("{a0} quota unknown", a0 = id),
    }
}

fn detail_line(id: &str, details: String) -> impl IntoElement {
    orbist_trace::skip!("Aligns account details with the account name");
    control(
        gpui::SharedString::from(format!("account-details-{id}")),
        gpui::Role::Label,
        details.clone(),
    )
    .pl(px(62.0))
    .pr(px(16.0))
    .pb(px(12.0))
    .child(quiet(details))
}

fn account_row(account: &Account, state: &PageState, cx: &mut Context<Shell>) -> AnyElement {
    let id = account.id();
    let others = if account.machines.is_empty() {
        tr!("None").to_owned()
    } else {
        account.machines.join(", ")
    };
    let details = account_details(account, &others);
    let reset = account
        .reset
        .clone()
        .unwrap_or_else(|| tr!("time unknown").to_owned());
    orbist_trace::skip!("Draws account metadata without recording identities");
    let spoken = pace_description(account, &id, &reset);
    let menu = tr!("menu {id}", id = id);
    let open = state.menu.as_deref() == Some(menu.as_str());
    let dim = account.paused;
    div()
        .flex()
        .flex_col()
        .child(
            row(format!("{id}: {others}"))
                .flex_wrap()
                .child(mark(&account.provider, account.active))
                .child(
                    div()
                        .w(px(130.0))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(size_of(14.0))
                                .text_color(if dim { theme::idle() } else { theme::text() })
                                .child(account.name.clone()),
                        )
                        .child(mono(account.plan.clone(), 11.5).text_color(theme::quiet())),
                )
                .child(
                    control(
                        gpui::SharedString::from(spoken.clone()),
                        gpui::Role::Image,
                        spoken,
                    )
                    .flex_1()
                    .flex()
                    .items_center()
                    .child(pace(account)),
                )
                .child(
                    mono(
                        account.used.map_or_else(
                            || tr!("unavailable").to_owned(),
                            |used| tr!("{used}% used", used = used),
                        ),
                        12.5,
                    )
                    .w(px(100.0))
                    .flex_none(),
                )
                .child(
                    mono(reset, 12.0)
                        .w(px(84.0))
                        .flex_none()
                        .text_color(theme::quiet()),
                )
                .child(
                    div()
                        .w(px(8.0))
                        .flex_none()
                        .children(account.active.then(|| {
                            control(
                                gpui::SharedString::from(tr!("active {id}", id = id)),
                                gpui::Role::Image,
                                tr!("{id}: active", id = id),
                            )
                            .size(px(7.0))
                            .rounded_full()
                            .bg(theme::accent())
                        })),
                )
                .child(
                    div().relative().flex_none().child(
                        act(tr!("{id}: More", id = id), Intent::Menu(menu.clone()), cx)
                            .size(px(28.0))
                            .child(icon("dots", 16.0, theme::muted())),
                    ),
                ),
        )
        .child(detail_line(&id, details))
        .children(open.then(|| row_menu(account, cx)))
        .children(
            account
                .first_mate
                .then(|| quiet(tr!("First mate")).pl(px(62.0)).pb(px(12.0))),
        )
        .into_any_element()
}

fn legend() -> AnyElement {
    let key = |color: gpui::Hsla, width: f32, height: f32, text: &str| {
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(div().w(px(width)).h(px(height)).rounded_full().bg(color))
            .child(quiet(text.to_owned()))
    };
    control(
        "legend",
        gpui::Role::Image,
        tr!("Pace legend: pace, on pace or ahead, behind"),
    )
    .flex()
    .gap(px(20.0))
    .child(key(theme::accent(), 2.0, 14.0, tr!("pace")))
    .child(key(theme::accent(), 10.0, 5.0, tr!("on pace or ahead")))
    .child(key(theme::ember(), 10.0, 5.0, tr!("behind")))
    .into_any_element()
}

fn providers(
    board: &IntelligenceBoard,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> Vec<AnyElement> {
    orbist_trace::skip!("Groups accounts by provider for display");
    let mut names: Vec<&str> = Vec::new();
    for account in &board.accounts {
        if !names.contains(&account.provider.as_str()) {
            names.push(&account.provider);
        }
    }
    names
        .into_iter()
        .map(|name| {
            let rows: Vec<_> = board
                .accounts
                .iter()
                .filter(|account| account.provider == name)
                .map(|account| account_row(account, state, cx))
                .collect();
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    control(
                        gpui::SharedString::from(format!("provider-{name}")),
                        gpui::Role::Heading,
                        tr!("Provider: {name}", name = name),
                    )
                    .child(heading(name)),
                )
                .child(divided(rows))
                .into_any_element()
        })
        .collect()
}

fn add_accounts(remote: bool, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders provider availability without starting sign-in");
    let chips = [
        (tr!("Claude"), Some(Provider::Claude)),
        (tr!("Codex"), Some(Provider::Codex)),
        (tr!("Antigravity"), Some(Provider::Antigravity)),
        (tr!("Cursor"), Some(Provider::Cursor)),
        (tr!("Pi"), Some(Provider::Pi)),
        (tr!("Custom API"), None),
    ]
    .into_iter()
    .filter(|(_, provider)| !remote || !matches!(provider, None | Some(Provider::Pi)))
    .map(|(name, provider)| {
        let glyph = provider.map_or_else(
            || icon("code", 14.0, theme::muted()),
            |provider| {
                svg()
                    .path(provider.mark_path())
                    .size(px(14.0))
                    .text_color(theme::muted())
                    .into_any_element()
            },
        );
        let spoken = tr!("Add account: {name}", name = name);
        let chip = if provider == Some(Provider::Cursor) {
            act(
                spoken,
                Intent::OpenSignInUrl("https://github.com/orbister/orbist/issues/216".into()),
                cx,
            )
            .child(glyph)
            .child(name)
            .child(quiet(tr!("No Orbist driver")))
            .child(" #216")
        } else {
            act(
                spoken,
                if provider.is_none() {
                    Intent::CustomEndpoint(None)
                } else if provider == Some(Provider::Pi) {
                    Intent::CustomEndpoint(Some("OpenRouter"))
                } else {
                    Intent::SignIn(SignIn::Start {
                        provider: if provider == Some(Provider::Antigravity) {
                            "antigravity"
                        } else if provider == Some(Provider::Claude) {
                            "claude"
                        } else {
                            "codex"
                        }
                        .to_owned(),
                        device: true,
                        replace: None,
                    })
                },
                cx,
            )
            .child(glyph)
            .child(name)
            .child(icon("plus", 12.0, theme::quiet()))
        };
        chip.h(px(36.0))
            .px(px(14.0))
            .rounded_full()
            .border_1()
            .border_color(theme::hairline_strong())
            .when(provider.is_none(), Styled::border_dashed)
            .text_size(size_of(13.0))
    });
    div()
        .flex()
        .flex_wrap()
        .gap(px(8.0))
        .children(chips)
        .into_any_element()
}

pub(super) fn provider_name(provider: &str) -> &str {
    orbist_trace::skip!("Display name lookup for service provider IDs");
    match provider {
        "claude" => tr!("Claude"),
        "codex" => tr!("Codex"),
        "antigravity" => tr!("Antigravity"),
        "github" => tr!("GitHub"),
        _ => provider,
    }
}

fn code_entry(
    login: &AccountSignInView,
    window: &mut gpui::Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Masked input belongs only to the requesting session");
    let code = window.use_keyed_state(
        gpui::SharedString::from(login.session.clone()),
        cx,
        |window, cx| {
            gpui_component::input::InputState::new(window, cx)
                .masked(true)
                .placeholder(tr!("Paste sign-in code"))
        },
    );
    row(tr!("Enter sign-in code"))
        .child(super::field(tr!("Sign-in code"), &code).flex_1())
        .child(outline(
            tr!("Submit"),
            tr!("Submit"),
            Intent::ReadCode(login.session.clone(), code),
            cx,
        ))
        .into_any_element()
}

pub(super) fn sheet(
    login: &AccountSignInView,
    cancel: Intent,
    cx: &mut Context<Shell>,
) -> Vec<AnyElement> {
    orbist_trace::skip!("Sign-in render contains private links and codes");
    let state = match login.state {
        AccountSignInState::Waiting => tr!("Waiting for sign-in…"),
        AccountSignInState::SignedIn => tr!("Signed in"),
        AccountSignInState::Failed => tr!("Sign-in failed"),
        AccountSignInState::Missing => tr!("CLI not installed"),
    };
    let close = if login.state == AccountSignInState::Waiting {
        tr!("Cancel")
    } else {
        tr!("Done")
    };
    let mut rows = vec![
        row(state)
            .child(titled(state, login.detail.clone()))
            .child(outline(close, close, cancel, cx))
            .into_any_element(),
    ];
    if let Some(url) = &login.url {
        let open = tr!("Open in browser");
        let copy = tr!("Copy link");
        rows.push(
            row(tr!("Sign-in link"))
                .child(outline(open, open, Intent::OpenSignInUrl(url.clone()), cx))
                .child(outline(copy, copy, Intent::CopySignIn(url.clone()), cx))
                .into_any_element(),
        );
    }
    let linkless = login.state == AccountSignInState::Waiting && login.url.is_none();
    let reason = match login.reason.as_str() {
        "link_refused" => Some(tr!(
            "The CLI printed a sign-in link that Orbist refused to open. Run the recovery command in a terminal."
        )),
        "link_missing" => Some(tr!(
            "The CLI did not print a usable sign-in link. Run the recovery command in a terminal, or enter the code if it asks for one."
        )),
        _ => None,
    }
    .filter(|_| linkless);
    if let Some(reason) = reason {
        rows.push(row(reason).child(quiet(reason)).into_any_element());
    }
    for (name, value) in [
        (tr!("Device code"), login.device_code.as_deref()),
        (
            tr!("Recovery command"),
            (login.state == AccountSignInState::Failed || reason.is_some())
                .then_some(login.recovery.as_str()),
        ),
        (
            tr!("Install command"),
            (login.state == AccountSignInState::Missing).then_some(login.install.as_str()),
        ),
    ] {
        if let Some(value) = value.filter(|s| !s.is_empty()) {
            rows.push(
                row(name)
                    .child(quiet(name))
                    .child(mono(value.to_owned(), 13.0).flex_1().min_w(px(150.0)))
                    .child(outline(
                        tr!("Copy {name}", name = name),
                        tr!("Copy"),
                        Intent::CopySignIn(value.to_owned()),
                        cx,
                    ))
                    .into_any_element(),
            );
        }
    }
    rows
}

fn sign_in(
    login: &AccountSignInView,
    window: &mut gpui::Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Sign-in render contains private links and codes");
    let title = format!("{} · {}", provider_name(&login.provider), login.account);
    let mut rows = sheet(
        login,
        Intent::SignIn(SignIn::Cancel(login.session.clone())),
        cx,
    );
    if login.needs_code {
        rows.push(code_entry(login, window, cx));
    }
    if login.state == AccountSignInState::Failed {
        rows.push(
            outline(
                tr!("Try again"),
                tr!("Try again"),
                Intent::SignIn(SignIn::Start {
                    provider: login.provider.clone(),
                    device: true,
                    replace: Some(login.session.clone()),
                }),
                cx,
            )
            .into_any_element(),
        );
    }
    section(&title, divided(rows))
}

fn models_list(names: &[&str], slot: ModelSlot) -> Vec<(String, Intent)> {
    names
        .iter()
        .map(|name| ((*name).to_owned(), Intent::Model(slot, (*name).to_owned())))
        .collect()
}

fn lined(
    glyph: &str,
    title: &str,
    sub: &str,
    spoken: String,
    controls: Vec<AnyElement>,
) -> AnyElement {
    orbist_trace::skip!("Renders one settings row");
    row(spoken)
        .child(super::super::common::glyph(glyph, 16.0, theme::muted()))
        .child(titled(title.to_owned(), sub.to_owned()))
        .children(controls)
        .into_any_element()
}

fn mate(
    board: &IntelligenceBoard,
    models: &ModelBoard,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("First mate settings reflect current accounts");
    if board.accounts.is_empty() {
        return super::card()
            .child(
                row(tr!("No accounts"))
                    .child(quiet(tr!("Add an account above to choose a first mate."))),
            )
            .into_any_element();
    }
    let model = dropdown(
        tr!("First mate model"),
        &board.mate_model,
        catalog(models, ModelSlot::Mate),
        state,
        cx,
    );
    let accounts = board
        .accounts
        .iter()
        .map(|account| {
            (
                account.id(),
                Intent::Account(account.id(), AccountChange::FirstMate),
            )
        })
        .collect();
    let account = dropdown(
        tr!("First mate account"),
        &board.mate_account,
        accounts,
        state,
        cx,
    );
    divided([
        lined(
            "cpu",
            tr!("Model"),
            "",
            tr!("Setting Model").to_owned(),
            vec![model],
        ),
        lined(
            "user",
            tr!("Account"),
            "",
            tr!("Setting Account").to_owned(),
            vec![account],
        ),
    ])
    .into_any_element()
}

fn connection_form(state: &PageState, shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Rendering endpoint and key entry must not expose field contents");
    section(
        state
            .pi_provider
            .map_or(tr!("Custom API"), crate::locale::shown),
        super::card()
            .p(px(16.0))
            .gap(px(10.0))
            .when(state.pi_provider.is_none(), |card| {
                card.child(div().child(tr!("Base URL")))
                    .child(super::field(tr!("Base URL"), &shell.forms.base))
            })
            .when(state.pi_provider.is_some(), |mut card| {
                for (provider, name) in [
                    ("OpenRouter", tr!("OpenRouter")),
                    ("Grok", tr!("Grok")),
                    ("Kimi Code", tr!("Kimi Code")),
                ] {
                    if state.pi_provider != Some(provider) {
                        card = card.child(
                            act(name, Intent::CustomEndpoint(Some(provider)), cx).child(name),
                        );
                    }
                }
                card
            })
            .child(div().child(tr!("API key")))
            .child(super::field(tr!("API key"), &shell.forms.api_key))
            .when(state.pi_provider.is_none(), |card| {
                card.child(quiet(tr!(
                    "Leave the key blank to reuse the key saved for this exact URL."
                )))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        act(tr!("Cancel"), Intent::CustomEndpoint(state.pi_provider), cx)
                            .child(tr!("Cancel")),
                    )
                    .child(act(tr!("Connect"), Intent::ConnectEndpoint, cx).child(tr!("Connect"))),
            )
            .child(quiet(state.vault_notice.clone().unwrap_or_default())),
    )
}

fn accounts_tab(
    state: &PageState,
    shell: &Shell,
    window: &mut gpui::Window,
    cx: &mut Context<Shell>,
) -> (Head, Vec<AnyElement>) {
    orbist_trace::skip!("Renders the latest account and sign-in views");
    let board = shell.sources().intelligence();
    let mut head = Head::new(tr!("Accounts"), tr!("Your AI subscriptions, by computer."));
    head.actions = vec![
        label(tr!("Accounts as of {a0}", a0 = board.as_of))
            .font_family(theme::mono())
            .text_size(size_of(12.0))
            .text_color(theme::quiet())
            .child(tr!("as of {a0}", a0 = board.as_of))
            .into_any_element(),
        outline(tr!("Refresh"), tr!("Refresh"), Intent::Refresh, cx)
            .child(icon("refresh", 13.0, theme::muted()))
            .into_any_element(),
    ];
    let mut body = vec![];
    if !board.accounts.is_empty() {
        body.push(legend());
        body.extend(providers(&board, state, cx));
    }
    if let Some(provider) = &board.starting {
        body.push(section(
            provider_name(provider),
            super::card().child(row(tr!("Starting…")).child(quiet(tr!("Starting…")))),
        ));
    } else {
        body.push(section(tr!("Add account"), add_accounts(board.remote, cx)));
    }
    if board.starting.is_none() {
        if state.custom_endpoint && !board.remote {
            body.push(connection_form(state, shell, cx));
        }
        body.extend(
            board
                .sign_ins
                .iter()
                .map(|login| sign_in(login, window, cx)),
        );
    }
    if let Some((id, setting)) = &state.account_edit
        && let Some((_, label, hint)) = edits().iter().find(|(field, _, _)| field == setting)
    {
        body.push(section(
            &format!("{id} · {label}"),
            super::card()
                .child(quiet(*hint))
                .child(super::field(label, &shell.forms.account_value))
                .child(outline(tr!("Save"), tr!("Save"), Intent::SaveAccount, cx))
                .child(outline(
                    tr!("Cancel"),
                    tr!("Cancel"),
                    Intent::CancelAccount,
                    cx,
                )),
        ));
    }
    if !board.accounts.is_empty() {
        for (provider, one_active) in &board.provider_modes {
            let title = tr!("{provider} placement", provider = provider);
            let choices = [tr!("Spread"), tr!("One at a time")]
                .into_iter()
                .enumerate()
                .map(|(i, name)| {
                    (
                        name.to_owned(),
                        Intent::ProviderMode(provider.clone(), i == 1),
                    )
                })
                .collect();
            let toggle = segmented(&title, choices, usize::from(*one_active), cx);
            body.push(lined(
                "scale",
                provider,
                tr!("Concurrent crew"),
                title,
                vec![toggle],
            ));
        }
    }
    body.push(section(
        tr!("First mate"),
        mate(&board, &shell.sources().models(), state, cx),
    ));
    (head, body)
}

fn catalog(board: &ModelBoard, slot: ModelSlot) -> Vec<(String, Intent)> {
    orbist_trace::skip!("Model choices retain the provider associated with each catalog entry");
    board
        .available_models
        .iter()
        .map(|model| (model.clone(), Intent::Model(slot, model.clone())))
        .collect()
}

fn levels(board: &ModelBoard, state: &PageState, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render stable Low/Medium/High level rows and account link when empty");
    let empty = board.available_models.is_empty();
    let rows: Vec<_> = board
        .levels
        .iter()
        .enumerate()
        .map(|(index, level)| {
            let slot = ModelSlot::Level(index);
            let model_control = if empty {
                link(
                    tr!("{a0}: Set up an account", a0 = level.name),
                    tr!("Set up an account"),
                    Intent::Open(SettingsTab::Intelligence),
                    cx,
                )
                .into_any_element()
            } else {
                dropdown(
                    &tr!("{a0} model", a0 = level.name),
                    &level.preferred,
                    catalog(board, slot),
                    state,
                    cx,
                )
            };
            let assigned = !empty
                && level.preferred != tr!("Unassigned")
                && level.preferred != tr!("Unavailable");
            let fallback = assigned.then(|| {
                dropdown(
                    &tr!("{level} fallback", level = level.name),
                    &level.fallback,
                    catalog(board, ModelSlot::Fallback(index)),
                    state,
                    cx,
                )
            });
            let reasoning = assigned.then(|| {
                segmented(
                    &tr!("{a0} reasoning", a0 = level.name),
                    REASONING
                        .iter()
                        .enumerate()
                        .map(|(choice, name)| ((*name).to_owned(), Intent::Reasoning(slot, choice)))
                        .collect(),
                    REASONING
                        .iter()
                        .position(|name| name.eq_ignore_ascii_case(&level.reasoning))
                        .unwrap_or(usize::MAX),
                    cx,
                )
            });
            let glyph = ["level-low", "level-medium", "level-high", "globe"]
                .get(index)
                .copied()
                .unwrap_or("globe");
            let color = if index == 3 {
                theme::accent()
            } else {
                theme::muted()
            };
            let sub = if empty {
                tr!("No models available yet. Connect an account first.").to_owned()
            } else if level.preferred == tr!("Unassigned") {
                tr!("Not assigned yet").to_owned()
            } else {
                tr!("Try {a0} first", a0 = level.preferred)
            };
            row(tr!(
                "{a0}: {a1} first, then {a2}",
                a0 = level.name,
                a1 = level.preferred,
                a2 = level.fallback
            ))
            .flex_wrap()
            .child(icon(glyph, 26.0, color))
            .child(titled(level.name.clone(), sub))
            .child(model_control)
            .children(fallback.map(|control| captioned(tr!("Fallback"), control)))
            .children(reasoning)
            .into_any_element()
        })
        .collect();
    divided(rows).into_any_element()
}

fn chain_name(chain: &[DecisionTarget]) -> String {
    if chain.is_empty() {
        return tr!("Unconfigured").to_owned();
    }
    chain
        .iter()
        .map(|target| match target {
            DecisionTarget::Clef => tr!("Clef"),
            DecisionTarget::Clairic => tr!("Clairic"),
            DecisionTarget::Jev => tr!("Jev"),
            DecisionTarget::Gemini => tr!("Google Gemini Decision 1"),
            DecisionTarget::CheapestSlotted => tr!("Cheapest slotted"),
        })
        .collect::<Vec<_>>()
        .join(" → ")
}

fn decisions(
    shell: &Shell,
    board: &ModelBoard,
    s: &System1Snapshot,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> AnyElement {
    use DecisionTarget::{CheapestSlotted, Clairic, Clef, Gemini, Jev};
    orbist_trace::skip!(
        "decisions only builds view elements from current state and changes nothing"
    );
    let config = s.pending.as_ref().unwrap_or(&s.effective);
    let scope = match &s.project {
        Some(project) => tr!(
            "Project override · {project} on {machine}",
            project = project,
            machine = s.machine
        ),
        None => tr!("Computer · {machine}", machine = s.machine),
    };
    let revision = if s.revision == s.applied_revision {
        tr!("Applied revision {revision}", revision = s.applied_revision)
    } else {
        tr!(
            "Applied revision {revision} · Pending revision {pending}",
            revision = s.applied_revision,
            pending = s.revision
        )
    };
    let status = if state.system1_setup.is_some() {
        tr!("Setup pending · finish entering your API key")
    } else if !s.effective.enabled {
        tr!("System 1 is off")
    } else if s.outage {
        tr!("Providers unavailable · Local rules remain active")
    } else if s.effective.chain.is_empty() {
        tr!("Local rules remain active")
    } else {
        tr!("Cloudflare Clef and Clairic · OpenRouter TypeSafe Jev · Google Gemini")
    };
    let options = [
        vec![Clef, Clairic, Jev, CheapestSlotted],
        vec![Jev, Clef, CheapestSlotted],
        vec![Jev, CheapestSlotted],
        vec![Gemini, CheapestSlotted],
        vec![CheapestSlotted],
    ]
    .into_iter()
    .map(|chain| {
        (
            chain_name(&chain),
            Intent::System1(System1Config {
                chain,
                ..config.clone()
            }),
        )
    })
    .collect();
    let title = tr!("Decision & extraction chain");
    let choice = dropdown(title, &chain_name(&config.chain), options, state, cx);
    let mut rows = vec![
        row(scope.clone())
            .flex_wrap()
            .child(scope)
            .child(label(revision.clone()).child(quiet(revision)))
            .child(div().flex_1())
            .child(keycap(tr!("Tab")))
            .child(keycap("⏎"))
            .into_any_element(),
        lined("cpu", title, status, status.to_owned(), vec![choice]),
    ];
    if config.chain != s.effective.chain {
        let applied = tr!(
            "Applied chain · {chain}",
            chain = chain_name(&s.effective.chain)
        );
        rows.push(
            row(applied.clone())
                .child(quiet(applied))
                .into_any_element(),
        );
    }
    append_switches(&mut rows, shell, board, s, config, state, cx);
    rows.push(connection_check_row(state, cx));
    divided(rows).into_any_element()
}

fn connection_check_row(state: &PageState, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders local System 1 connection check row");
    let test_btn = outline(
        tr!("Check saved key"),
        tr!("Check saved key"),
        Intent::System1TestConnection,
        cx,
    );
    let test_note = state.system1_test.as_deref().unwrap_or(tr!(
        "Checks local key readiness only. Never submits samples silently."
    ));
    row(format!("row-{}", tr!("Saved key status")))
        .child(super::super::common::glyph("check", 16.0, theme::muted()))
        .child(
            div()
                .flex_1()
                .min_w(px(150.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    label(tr!("Saved key status")).child(
                        div()
                            .min_w_0()
                            .text_size(size_of(14.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(tr!("Saved key status")),
                    ),
                )
                .child(label(test_note.to_owned()).child(quiet(test_note.to_owned()))),
        )
        .child(test_btn)
        .into_any_element()
}

fn system1_key_setup(
    shell: &Shell,
    board: &ModelBoard,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    orbist_trace::skip!("Renders masked API key setup without exposing key contents");
    let has_ready = board.eligible_providers().any(|p| p.token_present);
    if let Some(setup) = &state.system1_setup {
        let provider_label = setup.provider.label.as_str();
        let prompt = tr!(
            "Enter your {provider} API key to finish setup.",
            provider = provider_label
        );
        let mut content = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .px(px(16.0))
            .py(px(12.0))
            .child(label(prompt.clone()).text_size(size_of(13.0)).child(prompt));
        if board.eligible_providers().count() > 1 {
            let options = board
                .eligible_providers()
                .map(|p| (p.label.clone(), Intent::System1SetupProvider(p.clone())))
                .collect();
            content = content.child(dropdown(
                tr!("System 1 provider"),
                provider_label,
                options,
                state,
                cx,
            ));
        }
        content = content
            .child(field(tr!("API key"), &shell.forms.system1_key))
            .child(quiet(tr!(
                "Stored in this computer's vault only. Never sent to logs or snapshots."
            )));
        if let Some(error) = &setup.error {
            content = content.child(
                control("system1-setup-error", gpui::Role::Alert, error.clone())
                    .text_size(size_of(12.5))
                    .text_color(theme::lava())
                    .child(error.clone()),
            );
        }
        content = content.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.0))
                .child(outline(
                    tr!("Save and enable"),
                    tr!("Save and enable"),
                    Intent::System1SaveAndEnable,
                    cx,
                ))
                .child(outline(
                    tr!("Cancel"),
                    tr!("Cancel"),
                    Intent::System1CancelSetup,
                    cx,
                )),
        );
        return Some(content.into_any_element());
    }
    if !has_ready {
        return Some(system1_disabled_key_row());
    }
    None
}

fn system1_disabled_key_row() -> AnyElement {
    orbist_trace::skip!("Renders disabled masked API key placeholder before setup");
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .px(px(16.0))
        .py(px(10.0))
        .opacity(0.65)
        .child(
            label(tr!("API key (off until setup)")).child(quiet(tr!("API key (off until setup)"))),
        )
        .child(
            control(
                "system1-key-disabled",
                gpui::Role::Label,
                tr!("API key field disabled until System 1 is switched on"),
            )
            .h(px(34.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .rounded(px(8.0))
            .border_1()
            .border_color(theme::hairline())
            .bg(theme::raised())
            .child(quiet("••••••••••••")),
        )
        .child(quiet(tr!(
            "Switch on Enable System 1 to enter a key and finish setup."
        )))
        .into_any_element()
}

fn system1_enable_row(
    s: &System1Snapshot,
    config: &System1Config,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders the Enable System 1 toggle and applied/pending status");
    let enable_on = state.system1_setup.is_some() || config.enabled;
    let enable_toggle = System1Config {
        enabled: !enable_on,
        ..config.clone()
    };
    let mut enable_controls = Vec::new();
    if state.system1_setup.is_some() {
        enable_controls.push(
            label(tr!("Setup pending"))
                .child(quiet(tr!("Setup pending")))
                .into_any_element(),
        );
    } else if config.enabled != s.effective.enabled {
        enable_controls.push(
            quiet(if s.effective.enabled {
                tr!("Applied · On")
            } else {
                tr!("Applied · Off")
            })
            .into_any_element(),
        );
    }
    enable_controls.push(switch(
        tr!("Enable System 1"),
        enable_on,
        Intent::System1(enable_toggle),
        cx,
    ));
    lined(
        "power",
        tr!("Enable System 1"),
        tr!("Requires a configured provider API key"),
        tr!("Requires a configured provider API key").to_owned(),
        enable_controls,
    )
}

fn append_switches(
    rows: &mut Vec<AnyElement>,
    shell: &Shell,
    board: &ModelBoard,
    s: &System1Snapshot,
    config: &System1Config,
    state: &PageState,
    cx: &mut Context<Shell>,
) {
    orbist_trace::skip!(
        "append_switches only builds view elements from current state and changes nothing"
    );
    let coverage = if s.effective.enabled && s.effective.standalone && !s.hooks.is_empty() {
        tr!("CLI coverage · {hooks}", hooks = s.hooks.join(", "))
    } else {
        tr!("Orbist only").to_owned()
    };
    rows.push(system1_enable_row(s, config, state, cx));
    if !s.effective.enabled
        && let Some(setup_row) = system1_key_setup(shell, board, state, cx)
    {
        rows.push(setup_row);
    }
    for (glyph, name, hint, on, applied, change) in [
        (
            "route",
            tr!("Hidden skill routing"),
            tr!("Append only relevant skill descriptions"),
            config.skills,
            s.effective.skills,
            System1Config {
                skills: !config.skills,
                ..config.clone()
            },
        ),
        (
            "layers",
            tr!("Tool-output compression"),
            tr!("Keep diagnostics and store full output for later"),
            config.compress,
            s.effective.compress,
            System1Config {
                compress: !config.compress,
                ..config.clone()
            },
        ),
        (
            "server",
            tr!("MCP tool-list pruning"),
            tr!("Trim oversized tool lists through the stdio proxy"),
            config.prune,
            s.effective.prune,
            System1Config {
                prune: !config.prune,
                ..config.clone()
            },
        ),
        (
            "book",
            tr!("Terse instruction preset"),
            tr!("Ask for concise prose and reuse existing code"),
            config.terse,
            s.effective.terse,
            System1Config {
                terse: !config.terse,
                ..config.clone()
            },
        ),
        (
            "terminal",
            tr!("Standalone CLI hooks"),
            coverage.as_str(),
            config.standalone,
            s.effective.standalone,
            System1Config {
                standalone: !config.standalone,
                ..config.clone()
            },
        ),
    ] {
        let mut controls = Vec::new();
        if on != applied {
            controls.push(
                quiet(if applied {
                    tr!("Applied · On")
                } else {
                    tr!("Applied · Off")
                })
                .into_any_element(),
            );
        }
        controls.push(switch(name, on, Intent::System1(change), cx));
        rows.push(lined(glyph, name, hint, hint.to_owned(), controls));
    }
}

fn sample_comparison(
    config: Option<&System1Config>,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Run the real local schema pruner on the selected sample");
    let choices = [tr!("Build something new"), tr!("Review local edits")];
    let selected = usize::from(state.sample_review);
    let picker = dropdown(
        tr!("Sample task"),
        choices[selected],
        choices
            .iter()
            .enumerate()
            .map(|(i, name)| ((*name).to_owned(), Intent::SampleReview(i == 1)))
            .collect(),
        state,
        cx,
    );
    let names = if state.sample_review {
        &["git_diff", "read_file", "review_comments", "list_files"][..]
    } else {
        &[
            "create_file",
            "write_file",
            "read_file",
            "run_tests",
            "list_files",
        ][..]
    };
    let schemas=names.iter().map(|name| format!(r#"{{"name":"{name}","inputSchema":{{"type":"object","properties":{{"path":{{"type":"string"}}}}}}}}"#)).collect::<Vec<_>>();
    let tools = names
        .iter()
        .zip(&schemas)
        .map(|(name, schema)| orbist_system1::Tool {
            name: (*name).to_owned(),
            schema_bytes: u32::try_from(schema.len()).unwrap_or(u32::MAX),
            relevance: orbist_system1::relevance(names[0], name, schema),
        })
        .collect::<Vec<_>>();
    let pruning = config.is_some_and(|c| c.enabled && c.prune);
    let policy = orbist_system1::PrunePolicy {
        max_bytes: if pruning { 256 } else { u32::MAX },
        required: vec![names[0].into()],
        called: vec![],
    };
    let kept = orbist_system1::prune(&tools, &policy);
    let delivered = kept
        .iter()
        .map(|i| schemas[*i].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let savings = orbist_system1::savings(&schemas.join("\n"), &delivered);
    let delta_text = tr!(
        "{before} → {after} tokens (est. net saved, no paid call made)",
        before = savings.before,
        after = savings.after
    );
    let cost = tr!(
        "Estimated cost at $1 per million tokens · ${before} → ${after}",
        before = orbist_engine::execution::limits::format_budget_usd(savings.before),
        after = orbist_engine::execution::limits::format_budget_usd(savings.after)
    );
    let tools_text = format!("{} → {}", tools.len(), kept.len());
    let changes = if kept.len() < tools.len() {
        tr!("Pruned unused MCP tool schemas")
    } else {
        tr!("No optimizations applied in this preview.")
    };
    divided([
        row(tr!("Sample task")).child(picker).into_any_element(),
        row(delta_text.clone())
            .child(titled(
                tr!("Tokens (local estimate)").to_owned(),
                delta_text,
            ))
            .into_any_element(),
        row(cost.clone()).child(quiet(cost)).into_any_element(),
        row(tools_text.clone())
            .child(titled(tr!("MCP tools").to_owned(), tools_text))
            .into_any_element(),
        row(changes)
            .child(titled(tr!("What changed").to_owned(), changes.to_owned()))
            .into_any_element(),
    ])
    .into_any_element()
}

fn search_service_form(shell: &Shell, kind: MediaKind, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders the direct search service setup form without tracing input");
    let label = if kind == MediaKind::Search {
        tr!("Save search service")
    } else {
        tr!("Save image service")
    };
    let save = act(label, Intent::SaveSearchService, cx)
        .flex_none()
        .h(px(34.0))
        .px(px(14.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(theme::accent())
        .bg(theme::accent_fill())
        .text_size(size_of(13.0))
        .child(label);
    let cancel = link(
        tr!("Cancel adding search service"),
        tr!("Cancel"),
        Intent::MediaForm(None),
        cx,
    );
    div()
        .p(px(12.0))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(10.0))
        .child(field(tr!("Service name"), &shell.forms.search_provider).w(px(160.0)))
        .child(
            field(tr!("Endpoint URL (optional)"), &shell.forms.search_endpoint)
                .flex_1()
                .min_w(px(180.0)),
        )
        .child(field(tr!("API key (optional)"), &shell.forms.search_api_key).w(px(180.0)))
        .child(save)
        .child(cancel)
        .into_any_element()
}

fn helpers(
    shell: &Shell,
    board: &ModelBoard,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders helper model and media provider settings from current state");
    let image = dropdown(
        tr!("Image model"),
        &board.image,
        models_list(&IMAGE_MODELS, ModelSlot::Image),
        state,
        cx,
    );
    let search = link(
        tr!("Web search: Add search service"),
        tr!("Add search service"),
        Intent::MediaForm(Some(MediaKind::Search)),
        cx,
    )
    .into_any_element();
    let built = mono(board.web_search.clone(), 12.0)
        .text_color(theme::quiet())
        .into_any_element();
    let mut search_controls = vec![built, search];
    if board.web_search_active {
        search_controls.push(
            link(
                tr!("Web search: Withdraw"),
                tr!("Withdraw"),
                Intent::WithdrawMedia(MediaKind::Search),
                cx,
            )
            .into_any_element(),
        );
    }
    let mut image_controls = vec![
        image,
        link(
            tr!("Add image service"),
            tr!("Add image service"),
            Intent::MediaForm(Some(MediaKind::Image)),
            cx,
        )
        .into_any_element(),
    ];
    if board.image_active {
        image_controls.push(
            link(
                tr!("Image generation: Withdraw"),
                tr!("Withdraw"),
                Intent::WithdrawMedia(MediaKind::Image),
                cx,
            )
            .into_any_element(),
        );
    }
    let search_hint = if board.web_search_uses > 0 {
        tr!("{a0} uses", a0 = board.web_search_uses)
    } else {
        String::new()
    };
    let image_hint = if board.image_uses > 0 {
        tr!("{a0} uses", a0 = board.image_uses)
    } else {
        String::new()
    };
    let mut rows = Vec::new();
    if board.system1.is_none() {
        let decisions = dropdown(
            tr!("Decisions model"),
            &board.decisions,
            catalog(board, ModelSlot::Decisions),
            state,
            cx,
        );
        rows.push(lined(
            "cpu",
            tr!("Decisions"),
            &board.decisions_uses,
            tr!("Helper: Decisions").to_owned(),
            vec![decisions],
        ));
    }
    rows.push(lined(
        "globe",
        tr!("Web search"),
        &search_hint,
        tr!("Web search: {a0}", a0 = board.web_search),
        search_controls,
    ));
    if let Some(kind) = state.media_form {
        rows.push(search_service_form(shell, kind, cx));
    }
    rows.push(lined(
        "image",
        tr!("Image generation"),
        &image_hint,
        tr!("Helper: Image generation").to_owned(),
        image_controls,
    ));
    divided(rows).into_any_element()
}

fn routing(board: &ModelBoard, cx: &mut Context<Shell>) -> AnyElement {
    let mode = segmented(
        tr!("Routing mode"),
        ROUTING_MODES
            .iter()
            .enumerate()
            .map(|(index, name)| ((*name).to_owned(), Intent::RoutingMode(index)))
            .collect(),
        board.routing_mode,
        cx,
    );
    let compare = vec![
        mono(board.compare.clone(), 12.0)
            .text_color(theme::quiet())
            .into_any_element(),
        link(
            tr!("Compare on: Edit"),
            tr!("Edit"),
            Intent::Ask(tr!("Change what routing compares on: ").to_owned()),
            cx,
        )
        .into_any_element(),
    ];
    divided([
        lined(
            "route",
            tr!("Routing mode"),
            "",
            tr!("Setting Routing mode").to_owned(),
            vec![mode],
        ),
        lined(
            "scale",
            tr!("Compare on"),
            "",
            tr!("Compare on: {a0}", a0 = board.compare),
            compare,
        ),
    ])
    .into_any_element()
}

fn table(board: &ModelBoard, state: &PageState, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Builds the model table from current state and changes nothing");
    let header = div()
        .flex()
        .px(px(16.0))
        .py(px(10.0))
        .child(div().w(px(200.0)).child(heading(tr!("Kind of task"))))
        .child(div().flex_1().child(heading(tr!("Preferred model"))))
        .child(div().w(px(150.0)).child(heading(tr!("Reasoning"))))
        .into_any_element();
    let mut rows = vec![header];
    for (index, task) in board.tasks.iter().enumerate() {
        let slot = ModelSlot::Task(index);
        let glyph = match task.kind.as_str() {
            "Plan" => "bars",
            "Build" => "code",
            "Fix" => "wrench",
            "Research" => "globe",
            _ => "check",
        };
        let model = dropdown(
            &tr!("{a0} model", a0 = task.kind),
            &task.model,
            catalog(board, slot),
            state,
            cx,
        );
        let reasoning = dropdown(
            &tr!("{a0} reasoning", a0 = task.kind),
            &task.reasoning,
            REASONING
                .iter()
                .enumerate()
                .map(|(choice, name)| ((*name).to_owned(), Intent::Reasoning(slot, choice)))
                .collect(),
            state,
            cx,
        );
        rows.push(
            row(tr!("Task {a0}", a0 = task.kind))
                .gap(px(0.0))
                .child(
                    div()
                        .w(px(200.0))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .text_size(size_of(14.0))
                        .child(crate::ui::common::glyph(glyph, 14.0, theme::quiet()))
                        .child(task.kind.clone()),
                )
                .child(div().flex_1().min_w_0().flex().child(model))
                .child(div().w(px(150.0)).flex().child(reasoning))
                .into_any_element(),
        );
    }
    divided(rows).into_any_element()
}

fn route(board: &ModelBoard) -> AnyElement {
    divided(board.route.iter().map(|(name, value)| {
        row(format!("{name}: {value}"))
            .child(titled(name.clone(), value.clone()))
            .into_any_element()
    }))
    .into_any_element()
}

fn captioned(caption: &'static str, control: AnyElement) -> gpui::Div {
    orbist_trace::skip!("Keep a visible caption with the control when rows wrap");
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(quiet(caption))
        .child(control)
}

fn simulator(shell: &Shell, state: &PageState, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders non-executing routing simulation form and result");
    let kind_label = crate::sources::SIM_KINDS
        .get(state.route_sim_kind)
        .copied()
        .unwrap_or("Build");
    let level_label = crate::sources::LEVELS
        .get(state.route_sim_level)
        .copied()
        .unwrap_or("Medium");
    let stage_label = crate::sources::SIM_STAGES
        .get(state.route_sim_stage)
        .copied()
        .unwrap_or("Build");
    let kind_pick = dropdown(
        tr!("Simulate task kind"),
        kind_label,
        crate::sources::SIM_KINDS
            .iter()
            .enumerate()
            .map(|(i, k)| ((*k).to_owned(), Intent::SimKind(i)))
            .collect(),
        state,
        cx,
    );
    let level_pick = dropdown(
        tr!("Simulate level"),
        level_label,
        crate::sources::LEVELS
            .iter()
            .enumerate()
            .map(|(i, l)| ((*l).to_owned(), Intent::SimLevel(i)))
            .collect(),
        state,
        cx,
    );
    let stage_pick = dropdown(
        tr!("Simulate stage"),
        stage_label,
        crate::sources::SIM_STAGES
            .iter()
            .enumerate()
            .map(|(i, s)| ((*s).to_owned(), Intent::SimStage(i)))
            .collect(),
        state,
        cx,
    );
    let mut rows = vec![
        row(tr!("Simulate a task"))
            .flex_wrap()
            .child(
                field(tr!("Sample task"), &shell.forms.sim_prompt)
                    .flex_1()
                    .min_w(px(160.0)),
            )
            .child(captioned(tr!("Simulate task kind"), kind_pick))
            .child(captioned(tr!("Simulate level"), level_pick))
            .child(captioned(tr!("Simulate stage"), stage_pick))
            .child(outline(
                tr!("Simulate"),
                tr!("Simulate"),
                Intent::RunSimulation,
                cx,
            ))
            .into_any_element(),
    ];
    if let Some(error) = &state.route_sim_error {
        rows.push(
            row(error.clone())
                .child(quiet(error.clone()).text_color(theme::lava()))
                .into_any_element(),
        );
    }
    if let Some(sim) = &state.route_sim {
        rows.extend(simulator_result(sim));
    }
    divided(rows).into_any_element()
}

fn simulator_result(sim: &crate::sources::RouteSimulationView) -> Vec<AnyElement> {
    orbist_trace::skip!("Renders read-only routing simulation outcome rows");
    let model = sim.model.as_deref().unwrap_or(tr!("Unassigned"));
    let account = sim.account.as_deref().unwrap_or(tr!("None"));
    let computer = sim.computer.as_deref().unwrap_or(tr!("None"));
    let chain = if sim.model.is_some() {
        format!(
            "{} → {} → {} → {} → {}",
            sim.rule, sim.level, model, account, computer
        )
    } else {
        tr!("No eligible route").to_owned()
    };
    let tier = format!("{} · {}", sim.tier, sim.tier_reason);
    let labeled_row = |spoken: String, heading: &'static str, body: String| {
        row(spoken)
            .child(
                div()
                    .flex_1()
                    .min_w(px(150.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        label(heading).child(
                            div()
                                .min_w_0()
                                .text_size(size_of(14.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(heading),
                        ),
                    )
                    .child(quiet(body)),
            )
            .into_any_element()
    };
    let mut rows = vec![
        labeled_row(chain.clone(), tr!("Decision path"), chain),
        labeled_row(tier.clone(), tr!("Tier"), tier),
        row(sim.allowance.clone())
            .child(titled(tr!("Allowance").to_owned(), sim.allowance.clone()))
            .into_any_element(),
    ];
    if !sim.rejected.is_empty() {
        let text = sim
            .rejected
            .iter()
            .map(|(who, why)| {
                if who.is_empty() {
                    why.clone()
                } else {
                    format!("{who}: {why}")
                }
            })
            .collect::<Vec<_>>()
            .join(" · ");
        rows.push(
            row(text.clone())
                .child(titled(tr!("Rejected alternatives").to_owned(), text))
                .into_any_element(),
        );
    }
    rows.push(
        row(sim.assumption.clone())
            .child(quiet(sim.assumption.clone()))
            .into_any_element(),
    );
    rows
}

#[derive(Clone, Copy)]
enum Unit {
    Seconds,
    Tokens,
    Gib,
}

impl Unit {
    fn value(self, n: u64) -> String {
        orbist_trace::skip!("Presentation only, preserving exact stored units");
        match (self, n) {
            (_, 0) => tr!("Off").to_owned(),
            (Self::Seconds, _) if n.is_multiple_of(60) => tr!("{minutes} min", minutes = n / 60),
            (Self::Seconds, _) => tr!("{seconds} s", seconds = n),
            (Self::Tokens, _) if n.is_multiple_of(1000) => format!("{}k", n / 1000),
            _ => n.to_string(),
        }
    }
}

type LimitChange = fn(&mut orbist_engine::execution::limits::Limits, u64);

fn limit_row(
    policy: &orbist_engine::execution::limits::Limits,
    title: &str,
    glyph: &str,
    unit: Unit,
    (current, values): (u64, [u64; 3]),
    change: LimitChange,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Render one limit choice without recording the settings payload");
    let mut choices = values.to_vec();
    if !choices.contains(&current) {
        choices.push(current);
    }
    let picked = choices
        .iter()
        .position(|n| *n == current)
        .unwrap_or_default();
    let options = choices
        .into_iter()
        .map(|n| {
            let mut next = policy.clone();
            change(&mut next, n);
            (unit.value(n), Intent::RunLimits(Box::new(next)))
        })
        .collect();
    lined(
        glyph,
        title,
        "",
        title.to_owned(),
        vec![segmented(title, options, picked, cx)],
    )
}

fn run_limits(board: &ModelBoard, cx: &mut Context<Shell>) -> [AnyElement; 9] {
    orbist_trace::skip!("Render limit choices without recording the settings payload");
    let policy = &board.limits;
    let mut setting = |title: &str,
                       glyph: &str,
                       unit: Unit,
                       current: u64,
                       values: [u64; 3],
                       change: LimitChange| {
        limit_row(policy, title, glyph, unit, (current, values), change, cx)
    };
    [
        setting(
            tr!("Silence"),
            "pause",
            Unit::Seconds,
            policy.silence,
            [300, 600, 1800],
            |p, n| p.silence = n,
        ),
        setting(
            tr!("No progress"),
            "stop",
            Unit::Seconds,
            policy.no_progress,
            [600, 1800, 3600],
            |p, n| p.no_progress = n,
        ),
        setting(
            tr!("Work duration"),
            "clock",
            Unit::Seconds,
            policy.wall_clock.unwrap_or_default(),
            [0, 3600, 7200],
            |p, n| p.wall_clock = (n > 0).then_some(n),
        ),
        setting(
            tr!("Command timeout"),
            "terminal",
            Unit::Seconds,
            policy.commands.timeout,
            [600, 1800, 3600],
            |p, n| p.commands.timeout = n,
        ),
        setting(
            tr!("Command memory (GiB)"),
            "cpu",
            Unit::Gib,
            policy.commands.max_rss >> 30,
            [4, 8, 16],
            |p, n| p.commands.max_rss = n << 30,
        ),
        setting(
            tr!("Context ceiling (tokens)"),
            "gauge",
            Unit::Tokens,
            policy.context.unwrap_or_default(),
            [0, 100_000, 200_000],
            |p, n| p.context = (n > 0).then_some(n),
        ),
        setting(
            tr!("Large turn (tokens)"),
            "max",
            Unit::Tokens,
            policy.large_input,
            [50_000, 100_000, 200_000],
            |p, n| p.large_input = n,
        ),
        setting(
            tr!("Claude cache"),
            "claude",
            Unit::Seconds,
            policy.cache_ttl.get("claude").copied().unwrap_or(300),
            [0, 300, 3600],
            |p, n| {
                p.cache_ttl.insert("claude".into(), n);
            },
        ),
        setting(
            tr!("Codex cache"),
            "hexagon",
            Unit::Seconds,
            policy.cache_ttl.get("codex").copied().unwrap_or(300),
            [0, 300, 3600],
            |p, n| {
                p.cache_ttl.insert("codex".into(), n);
            },
        ),
    ]
}

fn skills_row(board: &ModelBoard, cx: &mut Context<Shell>) -> (String, Vec<AnyElement>) {
    orbist_trace::skip!("Render the skills row from the current board");
    let names: Vec<&str> = board
        .skills
        .split(", ")
        .filter(|name| !name.is_empty())
        .collect();
    let count: String = match names.len() {
        0 => tr!("No skills").to_owned(),
        1 => tr!("1 skill").to_owned(),
        many => tr!("{count} skills", count = many),
    };
    let skills = vec![
        link(
            tr!("Global instructions and skills: Edit"),
            tr!("Edit"),
            Intent::Ask(tr!("Edit the global instructions and skills").to_owned()),
            cx,
        )
        .into_any_element(),
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .pl(px(28.0))
            .children(names.into_iter().map(|name| {
                mono(name.to_owned(), 12.0)
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded(px(6.0))
                    .bg(theme::raised())
                    .text_color(theme::quiet())
            }))
            .into_any_element(),
    ];
    (count, skills)
}

fn budget_control(
    shell: &Shell,
    board: &ModelBoard,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!(
        "Renders spending budget display or inline editor without currency on unset"
    );
    if state.budget_editing {
        let mut group = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .max_w_full()
            .child(
                field(tr!("Budget USD"), &shell.forms.budget)
                    .w(px(120.0))
                    .min_w(px(80.0)),
            )
            .child(outline(tr!("Save"), tr!("Save"), Intent::SaveBudget, cx))
            .child(outline(tr!("Clear"), tr!("Clear"), Intent::ClearBudget, cx))
            .child(outline(
                tr!("Cancel"),
                tr!("Cancel"),
                Intent::CancelBudget,
                cx,
            ));
        if let Some(error) = &state.budget_error {
            group = group.child(
                control("budget-error", gpui::Role::Alert, error.clone())
                    .text_size(size_of(12.0))
                    .text_color(theme::lava())
                    .child(error.clone()),
            );
        }
        return group.into_any_element();
    }
    let (spoken, text) = if let Some(value) = &board.ask_above {
        (
            tr!("Ask before spending more than ${a0}", a0 = value),
            format!("${value}"),
        )
    } else {
        let unset = tr!("Not configured");
        (
            tr!("Ask before spending more than: {state}", state = unset),
            unset.to_owned(),
        )
    };
    act(spoken, Intent::EditBudget, cx)
        .min_h(px(30.0))
        .min_w(px(96.0))
        .max_w_full()
        .px(px(12.0))
        .py(px(4.0))
        .justify_center()
        .rounded(px(8.0))
        .border_1()
        .border_color(theme::hairline_strong())
        .font_family(theme::mono())
        .text_size(size_of(12.5))
        .child(
            div()
                .flex_none()
                .when_some(super::super::probe::text(&text), |value, name| {
                    value.debug_selector(move || name)
                })
                .child(text),
        )
        .into_any_element()
}

fn limits(
    shell: &Shell,
    board: &ModelBoard,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let amount = budget_control(shell, board, state, cx);
    let modes = [tr!("Automatic"), tr!("Each model's limit")];
    let summarize = segmented(
        tr!("Summarize at"),
        modes
            .iter()
            .enumerate()
            .map(|(index, name)| ((*name).to_owned(), Intent::Summarize(index)))
            .collect(),
        board.summarize,
        cx,
    );
    let reporting = switch(
        tr!("Usage reporting"),
        board.reporting,
        Intent::Reporting(!board.reporting),
        cx,
    );
    let (count, skills) = skills_row(board, cx);
    orbist_trace::skip!("Render model and run limits for the current settings");
    divided(
        [
            row(tr!("Setting Spending"))
                .flex_wrap()
                .child(super::super::common::glyph("coin", 16.0, theme::muted()))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(150.0))
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .min_w_0()
                                .text_size(size_of(14.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(tr!("Ask before a task spends more than")),
                        )
                        .child(
                            label(tr!("Per task including children · warns at 80%, holds at 100%. A turn can exceed the limit before cost is reported.")).child(
                                quiet(tr!("Per task including children · warns at 80%, holds at 100%. A turn can exceed the limit before cost is reported.")),
                            ),
                        ),
                )
                .child(amount)
                .into_any_element(),
            lined(
                "layers",
                tr!("Summarize long conversations at"),
                tr!("Controls when long history is compacted"),
                tr!(
                    "Summarize at {a0}",
                    a0 = modes.get(board.summarize).copied().unwrap_or("")
                ),
                vec![summarize],
            ),
            lined(
                "usage",
                tr!("Usage reporting"),
                tr!("Share scrubbed diagnostics only after approval"),
                tr!("Setting Usage reporting").to_owned(),
                vec![reporting],
            ),
            lined(
                "book",
                tr!("Global instructions and skills"),
                &count,
                tr!("Global instructions and skills: {a0}", a0 = board.skills),
                skills,
            ),
        ]
        .into_iter()
        .chain(run_limits(board, cx)),
    )
    .into_any_element()
}

fn sharing_preview(
    preview: &crate::sources::SharingPreview,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Pure render of the diagnostic sharing consent preview");
    let mut rows = vec![
        row(format!("{}: {}", tr!("Payload"), preview.payload))
            .child(titled(tr!("Payload").to_owned(), preview.payload.clone()))
            .into_any_element(),
        row(format!(
            "{}: {}",
            tr!("Never included"),
            preview.never_included
        ))
        .child(titled(
            tr!("Never included").to_owned(),
            preview.never_included.clone(),
        ))
        .into_any_element(),
        row(format!("{}: {}", tr!("Destination"), preview.destination))
            .child(titled(
                tr!("Destination").to_owned(),
                preview.destination.clone(),
            ))
            .into_any_element(),
    ];
    for (channel, status) in &preview.disclosures {
        rows.push(
            row(format!("{channel}: {status}"))
                .child(titled(channel.clone(), status.clone()))
                .into_any_element(),
        );
    }
    rows.push(
        row(tr!("Share"))
            .child(div().flex_1())
            .child(outline(
                tr!("Not now"),
                tr!("Not now"),
                Intent::DeclineReporting,
                cx,
            ))
            .child(outline(
                tr!("Share"),
                tr!("Share"),
                Intent::ApproveReporting,
                cx,
            ))
            .into_any_element(),
    );
    divided(rows).into_any_element()
}

fn priority(board: &ModelBoard, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Present the saved route order and allow edits within each mode");
    if board.route_order.is_empty() {
        return super::card()
            .child(row(tr!("Automatic")).child(quiet(tr!("Automatic"))))
            .into_any_element();
    }
    divided(
        board
            .route_order
            .iter()
            .enumerate()
            .map(|(i, (id, summary, local))| {
                let earlier = board.route_order[..i]
                    .iter()
                    .any(|(_, _, group)| group == local);
                row(summary.clone())
                    .child(quiet(summary.clone()))
                    .child(div().flex_1())
                    .when(earlier, |line| {
                        line.child(link(
                            format!("{} · {summary}", tr!("Move up")),
                            tr!("Move up"),
                            Intent::PromoteRoute(id.clone()),
                            cx,
                        ))
                    })
                    .into_any_element()
            }),
    )
    .into_any_element()
}

fn routing_sections(
    shell: &Shell,
    board: &ModelBoard,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> Vec<AnyElement> {
    orbist_trace::skip!("Keep editable model slots, priority and the last decision together");
    let accounts = shell.sources().intelligence();
    vec![
        section(tr!("Levels"), levels(board, state, cx)),
        section(tr!("First mate"), mate(&accounts, board, state, cx)),
        section(tr!("Account priority"), priority(board, cx)),
        section(tr!("Task routing"), routing(board, cx)),
        table(board, state, cx),
        section(tr!("Simulate a task"), simulator(shell, state, cx)),
        section(tr!("The latest route"), route(board)),
    ]
}

pub fn view(
    shell: &Shell,
    state: &PageState,
    window: &mut gpui::Window,
    cx: &mut Context<Shell>,
) -> (Head, Vec<AnyElement>) {
    orbist_trace::skip!("view only builds view elements from current state and changes nothing");
    if state.tab == SettingsTab::Intelligence {
        return accounts_tab(state, shell, window, cx);
    }
    let board = shell.sources().models();
    let head = match state.tab {
        SettingsTab::Routing => Head::new(
            tr!("Routing"),
            tr!("Where each kind of task goes first, and what it falls back to."),
        ),
        SettingsTab::Limits => Head::new(
            tr!("Limits & safeguards"),
            tr!("When work pauses, stops or asks you first."),
        ),
        _ => Head::new(
            tr!("Token optimization"),
            tr!(
                "System 1 uses smaller models and local rules to reduce token use. Provider calls may incur costs."
            ),
        ),
    };
    let mut body = vec![];
    let all = state.tab == SettingsTab::Models;
    if all {
        let usage = shell.sources().usage(30, 0);
        if usage.savings.is_empty() {
            body.push(section(
                tr!("Estimated savings · last 30 days"),
                super::card().p(px(16.0)).child(quiet(tr!(
                    "No savings recorded yet. Usage appears after System 1 runs."
                ))),
            ));
        } else {
            body.push(section(
                tr!("Estimated savings · last 30 days"),
                super::usage::savings(&usage, state.usage.savings_source, cx),
            ));
        }
        if let Some(snapshot) = &board.system1 {
            body.push(section(
                tr!("System 1 & Decisions"),
                decisions(shell, &board, snapshot, state, cx),
            ));
        }
        body.push(section(
            tr!("Sample comparison · local estimate"),
            sample_comparison(
                board
                    .system1
                    .as_ref()
                    .map(|s| s.pending.as_ref().unwrap_or(&s.effective)),
                state,
                cx,
            ),
        ));
        let learning = shell.sources().fleet().learning;
        let title = tr!("Learn personal preferences");
        let hint = tr!("Remember corrections for future tasks");
        body.push(
            super::card()
                .child(lined(
                    "book",
                    title,
                    hint,
                    hint.to_owned(),
                    vec![switch(
                        title,
                        learning,
                        Intent::Fleet(orbist_protocol::fleet::Action::Learning {
                            enabled: !learning,
                        }),
                        cx,
                    )],
                ))
                .into_any_element(),
        );
        body.push(section(tr!("Helpers"), helpers(shell, &board, state, cx)));
    }
    if state.tab == SettingsTab::Routing {
        body.extend(routing_sections(shell, &board, state, cx));
    }
    if state.tab == SettingsTab::Limits {
        body.push(section(tr!("Limits"), limits(shell, &board, state, cx)));
        if let Some(preview) = shell.sources().sharing_preview() {
            body.push(section(
                tr!("What would leave this computer"),
                sharing_preview(&preview, cx),
            ));
        }
    }
    (head, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_account_details_do_not_invent_a_holder() {
        orbist_trace::skip!("Test formats fixture metadata without credentials");
        let account = Account {
            provider: "Claude".into(),
            name: "Example".into(),
            plan: "Subscription".into(),
            method: "CLI".into(),
            version: "1".into(),
            holder: None,
            first_mate: false,
            used: None,
            expected: None,
            reset: None,
            machines: vec![],
            active: false,
            paused: false,
        };
        let details = account_details(&account, "This computer");
        assert!(!details.contains("Held by"));
        assert!(details.contains("This computer"));
    }
}
