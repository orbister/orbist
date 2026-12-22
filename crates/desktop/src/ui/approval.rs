use gpui::{
    AnyElement, ClipboardItem, Context, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::input::Input;

use super::Shell;
use super::cards::hotkey_cap;
use super::common::{button, control, icon, keycap, mono, size_of};
use crate::card::Card;
use crate::card_guard::{
    self, ActionRoute, CardActionKind, CommandRisk, CommandState, CommandVisibility, LocationState,
    PushTitleKind, Rememberable,
};
use crate::keys::{Command, labelled};
use crate::theme;

pub const VISIBLE_LINES: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RiskDisplay {
    pub label: &'static str,
    pub icon: &'static str,
    pub ember: bool,
}

#[must_use]
pub fn is_approval(card: &Card) -> bool {
    orbist_trace::skip!("Delegates to pure card_guard::is_approval");
    card_guard::is_approval(card)
}

#[must_use]
pub fn title(card: &Card) -> &'static str {
    orbist_trace::skip!("Pure approval title selection including uncertain pushes");
    match card
        .command
        .as_deref()
        .map_or(PushTitleKind::RunCommand, card_guard::push_title_kind)
    {
        PushTitleKind::PushToMain => tr!("Push to main?"),
        PushTitleKind::MayPush => tr!("May push?"),
        PushTitleKind::RunCommand => tr!("Run this command?"),
    }
}

#[must_use]
pub fn risk_label(risk: CommandRisk) -> &'static str {
    orbist_trace::skip!("Localized display label for each additive command risk warning");
    match risk {
        CommandRisk::Secrets => tr!("Reads secrets"),
        CommandRisk::ElevatedRights => tr!("Uses elevated rights"),
        CommandRisk::Destructive => tr!("Deletes or overwrites files"),
        CommandRisk::RunsHelper => tr!("Can run another program"),
        CommandRisk::Network => tr!("Uses the network"),
        CommandRisk::CanChange => tr!("Can change files and run programs"),
    }
}

#[must_use]
pub fn risk_display(card: &Card) -> RiskDisplay {
    orbist_trace::skip!("Pure risk display summary using the most serious warning found");
    let risks = card_guard::analyze_command_risks(card.command.as_deref(), card.risk.as_deref());
    let Some(first) = risks.first().copied() else {
        return RiskDisplay {
            label: tr!("Risk unknown"),
            icon: "alert",
            ember: true,
        };
    };
    RiskDisplay {
        label: risk_label(first),
        icon: first.icon(),
        ember: first.is_ember(),
    }
}

fn isolate_ltr(text: &str) -> String {
    orbist_trace::skip!("Wraps paths and host names in Unicode LTR isolate for RTL locales");
    format!("\u{2066}{text}\u{2069}")
}

fn meta_parts(card: &Card) -> Vec<String> {
    orbist_trace::skip!("Collects localized risk warnings, computer, and folder in display order");
    let risks = card_guard::analyze_command_risks(card.command.as_deref(), card.risk.as_deref());
    let mut parts: Vec<String> = if risks.is_empty() {
        vec![tr!("Risk unknown").to_owned()]
    } else {
        risks
            .into_iter()
            .map(|r| risk_label(r).to_owned())
            .collect()
    };
    match card
        .computer
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(computer) => parts.push(computer.to_owned()),
        None => parts.push(tr!("Computer not provided").to_owned()),
    }
    match card
        .folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(folder) => parts.push(folder.to_owned()),
        None => parts.push(tr!("Folder not provided").to_owned()),
    }
    parts
}

#[must_use]
pub fn meta_line(card: &Card) -> String {
    orbist_trace::skip!("Pure approval metadata line listing every warning most serious first");
    let rtl = &*rust_i18n::locale() == "ar";
    let parts = meta_parts(card);
    if rtl {
        let risks_len =
            card_guard::analyze_command_risks(card.command.as_deref(), card.risk.as_deref())
                .len()
                .max(1);
        parts
            .into_iter()
            .enumerate()
            .map(|(i, part)| {
                if i >= risks_len {
                    isolate_ltr(&part)
                } else {
                    part
                }
            })
            .collect::<Vec<_>>()
            .join(" · ")
    } else {
        parts.join(" · ")
    }
}

#[must_use]
pub fn command_lines(card: &Card) -> Vec<String> {
    orbist_trace::skip!("Preserve the exact service text, including empty lines");
    let Some(raw) = card.command.as_deref().filter(|cmd| !cmd.trim().is_empty()) else {
        return vec![tr!("Command not provided").to_owned()];
    };
    raw.split('\n').map(str::to_owned).collect()
}

#[must_use]
pub fn command_state(card: &Card) -> CommandState {
    orbist_trace::skip!("Pure check for whether an approval command is present");
    if card
        .command
        .as_deref()
        .is_some_and(|cmd| !cmd.trim().is_empty())
    {
        CommandState::Present
    } else {
        CommandState::Missing
    }
}

#[must_use]
pub fn location_state(card: &Card) -> LocationState {
    orbist_trace::skip!("Pure check requiring both computer and folder for approvals");
    let has_computer = card
        .computer
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty());
    let has_folder = card
        .folder
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty());
    if has_computer && has_folder {
        LocationState::Complete
    } else {
        LocationState::Missing
    }
}

#[must_use]
pub fn command_visibility(shell: &Shell, card: &Card) -> CommandVisibility {
    orbist_trace::skip!("Pure check whether every wrapped line of the command has been shown");
    if shell
        .approval_preview
        .as_ref()
        .is_some_and(|(shown, hidden, _)| {
            *shown == card_guard::card_fingerprint(card) && *hidden == 0
        })
    {
        CommandVisibility::AllVisible
    } else {
        CommandVisibility::Truncated
    }
}

fn block_reason(shell: &Shell, card: &Card) -> Option<&'static str> {
    orbist_trace::skip!(
        "Explains why allow actions are disabled on missing fields, truncation, or non-rememberable commands"
    );
    if command_state(card) == CommandState::Missing {
        Some(tr!("Cannot allow without a command."))
    } else if location_state(card) == LocationState::Missing {
        if card
            .folder
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
        {
            Some(tr!("Folder not provided"))
        } else {
            Some(tr!("Computer not provided"))
        }
    } else if command_visibility(shell, card) == CommandVisibility::Truncated {
        Some(tr!("Scroll to the end or show all lines before allowing."))
    } else if !card.rememberable {
        Some(tr!(
            "Always allow is only available when the service allows remembering this command."
        ))
    } else {
        None
    }
}

fn command_copy_button(
    box_id: &SharedString,
    copy_text: String,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders masked clipboard copy button for approval commands");
    button(
        SharedString::from(format!("{box_id}-copy")),
        tr!("Copy command"),
    )
    .flex_none()
    .h(px(24.0))
    .px(px(8.0))
    .border_1()
    .border_color(theme::hairline())
    .text_size(size_of(11.5))
    .child(icon("copy", 12.0, theme::muted()))
    .child(tr!("Copy"))
    .on_click(cx.listener(move |_, _, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
    }))
    .into_any_element()
}

fn measured_preview(
    shell: &Shell,
    fp: card_guard::CardFingerprint,
    expanded: bool,
    cx: &mut Context<Shell>,
) -> gpui::Div {
    orbist_trace::skip!("Measure wrapped rows from the rendered command viewport");
    let handle = shell.approval_cmd_scroll.clone();
    let entity = cx.weak_entity();
    div().on_children_prepainted(move |_, window, cx| {
        let clipped =
            (handle.bounds().bottom() - window.content_mask().bounds.bottom()).max(px(0.0));
        let remaining = handle.max_offset().y + handle.offset().y + clipped;
        let row = size_of(18.0).to_pixels(window.rem_size());
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let hidden = (f32::from(remaining) / f32::from(row)).ceil() as usize;
        let measured = (fp.clone(), hidden, expanded);
        let _updated = entity.update(cx, |shell, cx| {
            if shell.approval_preview.as_ref() != Some(&measured) {
                shell.approval_preview = Some(measured);
                cx.notify();
            }
        });
    })
}

fn command_box(
    shell: &Shell,
    card: &Card,
    box_id: &SharedString,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders the always-open keyboard-scrollable approval command box");
    let lines = command_lines(card);
    let fp = card_guard::card_fingerprint(card);
    let (hidden, expanded) = shell
        .approval_preview
        .as_ref()
        .filter(|(shown, _, _)| shown == &fp)
        .map_or((0, false), |(_, hidden, expanded)| (*hidden, *expanded));
    let has_command = command_state(card) == CommandState::Present;
    let copy_text = card_guard::command_for_clipboard(card.command.as_deref().unwrap_or_default());
    let line_elements = lines.into_iter().enumerate().map(|(index, text)| {
        control(
            SharedString::from(format!("{box_id}-line-{index}")),
            Role::Label,
            text.clone(),
        )
        .w_full()
        .min_w_0()
        .flex_none()
        .min_h(size_of(18.0))
        .font_family(theme::mono())
        .text_size(size_of(12.5))
        .line_height(size_of(18.0))
        .text_color(if has_command {
            theme::text()
        } else {
            theme::ember()
        })
        .whitespace_normal()
        .child(text)
    });
    let command_scroll = measured_preview(shell, fp.clone(), expanded, cx)
        .id(SharedString::from(format!("{box_id}-scroll")))
        .track_focus(&shell.approval_cmd_focus)
        .track_scroll(&shell.approval_cmd_scroll)
        .w_full()
        .min_w_0()
        .max_h(size_of(108.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .children(line_elements);
    let copy_button = has_command.then(|| command_copy_button(box_id, copy_text, cx));
    let more_button = (hidden > 0 && !expanded).then(|| {
        let label = tr!("{count} more lines, show all", count = hidden);
        button(SharedString::from(format!("{box_id}-more")), label.clone())
            .justify_start()
            .h(px(24.0))
            .px(px(6.0))
            .text_size(size_of(11.5))
            .text_color(theme::accent())
            .child(label)
            .on_click(cx.listener(move |shell, _, _, cx| {
                cx.stop_propagation();
                shell.expand_approval_command(&fp, cx);
            }))
    });
    control(box_id.clone(), Role::Group, tr!("Command to run"))
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(10.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::void())
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(8.0))
                .w_full()
                .min_w_0()
                .child(
                    mono("$".to_owned(), 12.5)
                        .flex_none()
                        .text_color(theme::accent()),
                )
                .child(div().flex_1().min_w_0().child(command_scroll))
                .children(copy_button),
        )
        .children(more_button)
        .into_any_element()
}

fn meta_row(card: &Card, inline: bool) -> AnyElement {
    orbist_trace::skip!("Renders risk warnings, computer and folder metadata for an approval card");
    let risk = risk_display(card);
    let risk_color = if risk.ember {
        theme::ember()
    } else {
        theme::muted()
    };
    let meta = meta_line(card);
    let rtl = &*rust_i18n::locale() == "ar";
    let row = control(
        SharedString::from(if inline {
            "approval-meta-inline"
        } else {
            "approval-meta-stack"
        }),
        Role::Label,
        meta.clone(),
    )
    .w_full()
    .min_w_0()
    .flex()
    .flex_wrap()
    .items_center()
    .gap(px(6.0))
    .text_size(size_of(12.0))
    .text_color(risk_color)
    .child(icon(risk.icon, 13.0, risk_color));
    if rtl {
        let mut children = Vec::new();
        for (idx, part) in meta_parts(card).into_iter().enumerate() {
            if idx > 0 {
                children.push(div().flex_none().child("·").into_any_element());
            }
            let selector = part.clone();
            children.push(
                div()
                    .min_w_0()
                    .debug_selector(move || selector)
                    .child(part)
                    .into_any_element(),
            );
        }
        row.children(children).into_any_element()
    } else {
        let mut children = Vec::new();
        for (idx, part) in meta_parts(card).into_iter().enumerate() {
            if idx > 0 {
                children.push(div().flex_none().child("·").into_any_element());
            }
            let selector = part.clone();
            children.push(
                div()
                    .min_w_0()
                    .debug_selector(move || selector)
                    .child(part)
                    .into_any_element(),
            );
        }
        row.children(children).into_any_element()
    }
}

fn reply_row(shell: &Shell, card: &Card, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders the collapsed Reply instead toggle for approval cards");
    let reply_open = shell.expanded_replies.contains(&card.id);
    let reply_card_id = card.id.clone();
    div()
        .flex_none()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .when(!reply_open, |wrap| {
            wrap.child(
                button(
                    SharedString::from(format!("reply-instead-{}", card.id)),
                    tr!("Reply instead…"),
                )
                .justify_start()
                .h(px(28.0))
                .px(px(8.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme::hairline())
                .text_size(size_of(12.0))
                .text_color(theme::muted())
                .child(tr!("Reply instead…"))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    if shell.expanded_replies.remove(&reply_card_id) {
                        shell.card_focus.focus(window, cx);
                    } else {
                        shell.arm_active_card(window, cx);
                        shell.expanded_replies.insert(reply_card_id.clone());
                        shell.focus_reply(window, cx);
                    }
                    cx.notify();
                })),
            )
        })
        .when(reply_open, |wrap| {
            wrap.child(
                control("free-answer", Role::Group, tr!("Your own answer"))
                    .flex_none()
                    .h(px(34.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(theme::hairline())
                    .child(icon("send", 14.0, theme::quiet()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&shell.reply).appearance(false)),
                    ),
            )
        })
        .into_any_element()
}

fn actions_row(shell: &Shell, card: &Card, inline: bool, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders approval action buttons through the single guarded route");
    let armed = shell.is_card_armed(card);
    let missing_cmd = command_state(card) == CommandState::Missing;
    let missing_loc = location_state(card) == LocationState::Missing;
    let truncated = command_visibility(shell, card) == CommandVisibility::Truncated;
    let rememberable = if card.rememberable {
        Rememberable::Yes
    } else {
        Rememberable::No
    };
    let route = if inline {
        ActionRoute::DetailSheet
    } else {
        ActionRoute::MouseClick
    };
    let fp = card_guard::card_fingerprint(card);
    let buttons = card_guard::ordered_approval_actions(card)
        .into_iter()
        .map(|(index, action)| {
            let kind = action.kind;
            let is_allow = matches!(
                kind,
                CardActionKind::AllowOnce | CardActionKind::AlwaysForProject
            );
            let disabled = ((missing_cmd || missing_loc || truncated) && is_allow)
                || (rememberable == Rememberable::No && kind == CardActionKind::AlwaysForProject);
            let label = card.action_label(action).to_owned();
            let show_cap = !action.primary || armed;
            let cap = show_cap.then(|| hotkey_cap(action.hotkey)).flatten();
            let accessible = cap
                .as_deref()
                .map_or_else(|| label.clone(), |cap| labelled(&label, cap));
            let id = SharedString::from(if inline {
                format!("inline-action-{}-{:x}-{index}", fp.id, fp.revision)
            } else {
                format!("card-action-{}-{:x}-{index}", fp.id, fp.revision)
            });
            let styled = button(id, accessible)
                .flex_none()
                .h(px(32.0))
                .px(px(12.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(if action.primary && !disabled {
                    theme::accent()
                } else {
                    theme::hairline_strong()
                })
                .bg(if action.primary && !disabled && !shell.deck.inert(card) {
                    theme::accent_wash()
                } else {
                    theme::clear()
                })
                .when(disabled, |btn| btn.opacity(0.45))
                .text_size(size_of(13.0))
                .child(label)
                .children(cap.map(keycap));
            shell.decision_button(
                super::DecisionButton {
                    key: format!("approval-{}-{:x}-{index}", fp.id, fp.revision),
                    card: fp.clone(),
                    route,
                    disabled,
                },
                styled,
                move |shell, route, window, cx| {
                    shell.run_card_action(route, index, false, window, cx);
                },
                cx,
            )
        });
    div()
        .flex_none()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .pt(px(8.0))
        .border_t_1()
        .border_color(theme::hairline())
        .children(block_reason(shell, card).map(|reason| {
            control("approval-block-reason", Role::Label, reason)
                .text_size(size_of(11.5))
                .text_color(theme::ember())
                .child(reason)
        }))
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap(px(8.0))
                .children(buttons),
        )
        .into_any_element()
}

#[must_use]
pub fn interact_hint(shell: &Shell) -> String {
    orbist_trace::skip!("Formats unarmed interaction hint using the user's current shortcut");
    let key = shell.keymap.keycap(Command::Cards);
    tr!("Click, press {key}, or press Tab to interact", key = key)
}

pub fn render(shell: &Shell, card: &Card, inline: bool, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders the shared approval body for stack and task detail");
    super::probe::note("approval-body");
    let heading = title(card);
    let box_id = SharedString::from(if inline {
        format!("approval-command-inline-{}", card.id)
    } else {
        format!("approval-command-stack-{}", card.id)
    });
    let armed = shell.is_card_armed(card);
    let body_id = SharedString::from(if inline {
        format!("approval-body-inline-{}", card.id)
    } else {
        format!("approval-body-stack-{}", card.id)
    });
    div()
        .id(body_id)
        .debug_selector(|| "approval-body".to_owned())
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .when(inline, |wrap| {
            wrap.p(px(12.0))
                .rounded(px(12.0))
                .bg(theme::void().opacity(0.45))
                .border_1()
                .border_color(theme::accent().opacity(0.6))
        })
        .children((!armed && !inline).then(|| {
            let hint = interact_hint(shell);
            control("approval-unarmed-hint", Role::Label, hint.clone())
                .text_size(size_of(11.5))
                .text_color(theme::accent())
                .child(hint)
        }))
        .child(
            control(
                SharedString::from(if inline {
                    "approval-title-inline"
                } else {
                    "approval-title-stack"
                }),
                Role::Heading,
                heading,
            )
            .w_full()
            .min_w_0()
            .text_size(size_of(14.5))
            .text_color(theme::text())
            .child(heading),
        )
        .child(command_box(shell, card, &box_id, cx))
        .child(meta_row(card, inline))
        .children((!inline && !shell.deck.inert(card)).then(|| reply_row(shell, card, cx)))
        .child(actions_row(shell, card, inline, cx))
        .into_any_element()
}
