use gpui::{
    AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder, px, svg,
};

use super::super::Shell;
use super::super::common::{glyph, mark};
use super::super::common::{heading, icon, keycap, mono, size_of};
use super::{Head, act, card, divided, field, label, outline, row, section, titled};
use crate::cues::Cue;
use crate::model::Provider;
use crate::pages::Intent;
use crate::sources::{KeyringKind, Secret, SecretBoard};
use crate::theme;

use orbist_engine::desktop::SecretUse;

fn use_label(secret: &Secret) -> String {
    orbist_trace::skip!("Translate only structured use metadata");
    match &secret.usage {
        Some(SecretUse::Unused) => tr!("not in use").into(),
        Some(SecretUse::Task { harness, task }) => tr!(
            "{harness} may use it for {task}",
            harness = harness,
            task = task
        ),
        None => secret.use_note.clone(),
    }
}

fn keyring(board: &SecretBoard, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Show keyring availability without disclosing names");
    let kind = match &board.keyring {
        KeyringKind::System => tr!("system keyring"),
        KeyringKind::Sealed => tr!("Secret Service unavailable · sealed device vault"),
        KeyringKind::Host => tr!("Use the host computer"),
        KeyringKind::Legacy(legacy) => legacy.as_str(),
    };
    let state = if board.unlocked {
        tr!("unlocked")
    } else {
        tr!("locked")
    };
    let title = if board.unlocked {
        tr!("Unlocked")
    } else {
        tr!("Locked")
    };
    card()
        .border_color(
            if board.unlocked {
                theme::accent()
            } else {
                theme::ember()
            }
            .opacity(0.4),
        )
        .child(
            row(tr!("Keyring: {a0} · {state}", a0 = kind, state = state))
                .child(
                    div()
                        .size(px(36.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.0))
                        .bg(if board.unlocked {
                            theme::accent_fill()
                        } else {
                            theme::ember().opacity(0.12)
                        })
                        .child(if board.unlocked {
                            glyph("lock", 18.0, theme::accent())
                        } else {
                            glyph("lock-closed", 18.0, theme::ember())
                        }),
                )
                .child(titled(
                    title,
                    tr!("{a0} · {a1} secrets", a0 = kind, a1 = board.secrets.len()),
                ))
                .child(if board.unlocked {
                    mark(Cue::Solid, theme::accent(), 8.0)
                } else {
                    mark(Cue::Ring, theme::ember(), 8.0)
                })
                .child(
                    outline(
                        tr!("Check again"),
                        tr!("Check again"),
                        Intent::CheckKeyring,
                        cx,
                    )
                    .child(icon("refresh", 13.0, theme::muted())),
                ),
        )
        .into_any_element()
}

fn add(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    let save = act(tr!("Save secret"), Intent::SaveSecret, cx)
        .flex_none()
        .h(px(34.0))
        .px(px(14.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(theme::accent())
        .bg(theme::accent_fill())
        .text_size(size_of(13.0))
        .child(tr!("Save secret"))
        .child(keycap("⏎"));
    card()
        .p(px(12.0))
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .child(field(tr!("Secret name"), &shell.forms.secret_name).w(px(210.0)))
        .child(field(tr!("Secret value"), &shell.forms.secret_value).flex_1())
        .child(save)
        .into_any_element()
}

fn agent(note: &str) -> &'static str {
    Provider::ALL
        .into_iter()
        .find(|provider| note.starts_with(&provider.name().to_lowercase()))
        .map_or("marks/codex.svg", Provider::mark_path)
}

fn reference(secret: &Secret) -> gpui::Stateful<gpui::Div> {
    orbist_trace::skip!("Only credential metadata appears in the row");
    row(format!("{}: {}", secret.name, use_label(secret)))
        .child(icon("secrets", 16.0, theme::quiet()))
        .child(
            div()
                .flex_1()
                .min_w(px(220.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .gap(px(12.0))
                        .child(mono(secret.name.clone(), 13.5))
                        .flex_wrap(),
                )
                .child(super::quiet(format!(
                    "{} · {}",
                    tr!("This computer"),
                    if secret.available {
                        tr!("Available")
                    } else {
                        tr!("Unavailable")
                    }
                )))
                .child(label(tr!("Expiry unknown")).child(super::quiet(tr!("Expiry unknown"))))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            svg()
                                .path(agent(&secret.use_note))
                                .size(px(12.0))
                                .text_color(theme::quiet()),
                        )
                        .child(
                            div()
                                .text_size(size_of(12.5))
                                .text_color(theme::quiet())
                                .child(use_label(secret)),
                        ),
                ),
        )
}

fn replacement(
    secret: &Secret,
    shell: &Shell,
    replace: String,
    cx: &mut Context<Shell>,
) -> gpui::Div {
    orbist_trace::skip!("Masked entry and confirmation without credential contents");
    let name = &secret.name;
    let message = tr!(
        "Replace {name}? Affected use: {use_note}",
        name = name,
        use_note = use_label(secret)
    );
    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .p(px(12.0))
        .child(label(message.clone()).child(super::quiet(message)))
        .child(field(tr!("New value"), &shell.forms.replacement))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.0))
                .child(outline(
                    tr!("Cancel"),
                    tr!("Cancel"),
                    Intent::Menu(replace),
                    cx,
                ))
                .child(outline(
                    tr!("Confirm replacement"),
                    tr!("Confirm replacement"),
                    Intent::ReplaceSecret(name.clone(), secret.use_note.clone()),
                    cx,
                )),
        )
}

fn secret(secret: &Secret, unlocked: bool, shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render credential labels without values");
    if !unlocked {
        return reference(secret).into_any_element();
    }
    let used = !matches!(secret.usage, Some(SecretUse::Unused));
    let name = secret.name.clone();
    let menu = format!("end-secret:{name}");
    let replace = format!("replace-secret:{name}");
    let replacing = shell.pages.menu.as_deref() == Some(replace.as_str());
    let confirming = shell.pages.menu.as_deref() == Some(menu.as_str());
    let warning = tr!(
        "End access for {name}? Affected use: {use_note}",
        name = name,
        use_note = use_label(secret)
    );
    let line = reference(secret)
        .when(cfg!(unix) && secret.available, |row| {
            row.child(outline(
                tr!("{name}: Check secret", name = name),
                tr!("Check secret"),
                Intent::CheckSecret(name.clone()),
                cx,
            ))
        })
        .when(secret.available, |row| {
            row.child(
                outline(
                    tr!("{name}: Copy value", name = name),
                    tr!("Copy value"),
                    Intent::CopySecret(name.clone()),
                    cx,
                )
                .child(icon("copy", 13.0, theme::muted())),
            )
        })
        .child(outline(
            format!("{name}: {}", tr!("Replace")),
            tr!("Replace"),
            Intent::Menu(replace.clone()),
            cx,
        ))
        .child(
            outline(
                tr!("{name}: End access", name = name),
                tr!("End access"),
                Intent::Menu(menu.clone()),
                cx,
            )
            .when(!used, |button| button.text_color(theme::idle())),
        )
        .into_any_element();
    div()
        .flex()
        .flex_col()
        .child(line)
        .children(replacing.then(|| replacement(secret, shell, replace, cx)))
        .children(confirming.then(|| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .p(px(12.0))
                .child(label(warning.clone()).child(super::quiet(warning)))
                .child(outline(
                    tr!("{name}: Cancel ending access", name = name),
                    tr!("Cancel"),
                    Intent::Menu(menu),
                    cx,
                ))
                .child(outline(
                    tr!("{name}: Confirm ending access", name = name),
                    tr!("End access"),
                    Intent::EndAccess(name, secret.use_note.clone()),
                    cx,
                ))
        }))
        .into_any_element()
}

fn chips(
    glyph: &str,
    names: Vec<(String, String)>,
    spoken: String,
    ask: &str,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let count = names.len();
    let chips = names.into_iter().map(|(name, said)| {
        label(said)
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme::hairline())
            .font_family(theme::mono())
            .text_size(size_of(11.5))
            .text_color(theme::muted())
            .child(name)
    });
    let open = act(spoken, Intent::Ask(ask.to_owned()), cx)
        .h(px(24.0))
        .px(px(4.0))
        .child(mono(count.to_string(), 12.0))
        .child(icon("chevron", 11.0, theme::quiet()));
    card()
        .child(
            row(ask.to_owned())
                .flex_nowrap()
                .child(icon(glyph, 16.0, theme::quiet()))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(chips),
                )
                .child(open),
        )
        .into_any_element()
}

fn history(confirm: Option<bool>, board: &SecretBoard, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Access counts are private settings data");
    let export = if confirm == Some(true) {
        tr!("Confirm export")
    } else {
        tr!("Export history")
    };
    let delete = if confirm == Some(false) {
        tr!("Confirm delete")
    } else {
        tr!("Delete history")
    };
    let most = board.reads.iter().copied().max().unwrap_or(1).max(1);
    let bars = board.reads.iter().map(|reads| {
        div()
            .w(px(10.0))
            .h(px(30.0 * f32::from(*reads) / f32::from(most)))
            .rounded(px(2.0))
            .bg(if *reads == most {
                theme::accent()
            } else {
                theme::muted()
            })
    });
    let total: u32 = board.reads.iter().map(|reads| u32::from(*reads)).sum();
    card()
        .p(px(16.0))
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(12.0))
        .child(
            label(tr!("Reads in 14 days: {total}", total = total))
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(heading(tr!("Reads in 14 days")))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(3.0))
                        .h(px(30.0))
                        .children(bars),
                ),
        )
        .child(
            outline(
                export,
                export,
                if confirm == Some(true) {
                    Intent::ExportHistory
                } else {
                    Intent::ReviewHistory(true)
                },
                cx,
            )
            .child(icon("download", 13.0, theme::muted())),
        )
        .child(
            outline(
                delete,
                delete,
                if confirm == Some(false) {
                    Intent::DeleteHistory
                } else {
                    Intent::ReviewHistory(false)
                },
                cx,
            )
            .border_color(theme::danger_edge())
            .text_color(theme::lava()),
        )
        .into_any_element()
}

fn bring(shell: &Shell, cx: &mut Context<Shell>) -> impl IntoElement {
    orbist_trace::skip!("Construct the local import control without credential data");
    let move_intent = if shell.sources().intelligence().accounts.is_empty() {
        Intent::NeedsAccount
    } else {
        Intent::Menu("move-secret".into())
    };
    card().child(
        row(tr!("Bring your secrets over"))
            .child(icon("move", 16.0, theme::quiet()))
            .child(titled(tr!("Bring your secrets over"), ""))
            .child(outline(tr!("Move"), tr!("Move"), move_intent, cx)),
    )
}

fn locked_notice() -> AnyElement {
    orbist_trace::skip!("Explain locked storage state without exposing credential metadata");

    let locked_note = tr!(
        "A copy may still be stored. Unlock the keyring or start Secret Service, then select Check again to manage or end access."
    );
    label(locked_note)
        .child(super::quiet(locked_note))
        .into_any_element()
}

fn protected_and_sites(board: &SecretBoard, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render protected reference and site labels locally");
    let protected = board
        .secrets
        .iter()
        .filter(|entry| entry.protected)
        .map(|entry| {
            (
                entry.name.clone(),
                format!("{}: {}", entry.name, use_label(entry)),
            )
        })
        .collect();
    let sites = board
        .sites
        .iter()
        .map(|(site, logins)| {
            (
                site.clone(),
                tr!("{site}: {logins} logins", site = site, logins = logins),
            )
        })
        .collect();
    let guarded = chips(
        "shield",
        protected,
        tr!("Protected secrets: open").to_owned(),
        tr!("Show my protected secrets"),
        cx,
    );
    let signed = chips(
        "globe",
        sites,
        tr!("Signed-in sites: open").to_owned(),
        tr!("Show the signed-in sites"),
        cx,
    );
    let column = || div().flex_1().min_w(size_of(180.0));
    div()
        .flex()
        .flex_wrap()
        .gap(px(16.0))
        .child(column().child(section(tr!("Protected secrets"), guarded)))
        .child(column().child(section(tr!("Signed-in sites"), signed)))
        .into_any_element()
}

pub fn view(shell: &Shell, cx: &mut Context<Shell>) -> (Head, Vec<AnyElement>) {
    orbist_trace::skip!("Render only access metadata");
    let head = Head::new(
        tr!("Secrets"),
        tr!("Keys and sign-ins, kept in the keyring and lent for one task."),
    );
    if shell.remote_scope() {
        return (head, Vec::new());
    }
    let board = shell.sources().secrets();
    let open: Vec<_> = board
        .secrets
        .iter()
        .filter(|entry| !entry.protected)
        .map(|entry| secret(entry, board.unlocked, shell, cx))
        .collect();
    let mut sections = vec![keyring(&board, cx)];
    if !board.unlocked {
        sections.push(locked_notice());
    }
    if let Some(notice) = shell.pages.vault_notice.as_ref().filter(|s| !s.is_empty()) {
        sections.push(
            label(notice.clone())
                .child(super::quiet(notice.clone()))
                .into_any_element(),
        );
    }
    if board.unlocked {
        let heading = if shell.pages.menu.as_deref() == Some("move-secret") {
            tr!("Copy one secret into the keyring. The source stays unchanged.")
        } else {
            tr!("Add secret")
        };
        sections.push(section(heading, add(shell, cx)));
    }
    sections.push(section(tr!("Secrets"), divided(open)));
    sections.push(protected_and_sites(&board, cx));
    if board.unlocked {
        sections.push(section(tr!("Move from another tool"), bring(shell, cx)));
    }
    sections.push(section(
        tr!("Access, history & recovery"),
        history(shell.pages.history_confirmation, &board, cx),
    ));
    if !board.scopes.is_empty() {
        sections.push(
            div()
                .flex()
                .flex_col()
                .children(board.scopes.into_iter().map(super::quiet))
                .into_any_element(),
        );
    }
    (head, sections)
}
