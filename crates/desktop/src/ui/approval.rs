use gpui::{
    AnyElement, ClipboardItem, Context, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::input::Input;

use super::Shell;
use super::cards::hotkey_cap;
use super::common::{button, control, icon, keycap, mono, size_of};
use crate::card::{Card, mask};
use crate::card_guard;
use crate::keys::labelled;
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
    orbist_trace::skip!("Pure approval title selection");
    if card
        .command
        .as_deref()
        .is_some_and(card_guard::pushes_to_main)
    {
        tr!("Push to main?")
    } else {
        tr!("Run this command?")
    }
}

#[must_use]
pub fn risk_display(risk: Option<&str>) -> RiskDisplay {
    orbist_trace::skip!("Pure risk label and icon mapping");
    match risk.map(str::trim) {
        Some("read-only" | "reads") => RiskDisplay {
            label: tr!("Reads only"),
            icon: "eye",
            ember: false,
        },
        Some("writes" | "write") => RiskDisplay {
            label: tr!("Writes files"),
            icon: "doc",
            ember: false,
        },
        Some("network") => RiskDisplay {
            label: tr!("Uses the network"),
            icon: "network",
            ember: true,
        },
        Some("secrets") => RiskDisplay {
            label: tr!("Reads secrets"),
            icon: "secrets",
            ember: true,
        },
        _ => RiskDisplay {
            label: tr!("Risk unknown"),
            icon: "alert",
            ember: true,
        },
    }
}

#[must_use]
pub fn meta_line(card: &Card) -> String {
    orbist_trace::skip!("Pure approval metadata line formatter");
    let mut parts = vec![risk_display(card.risk.as_deref()).label.to_owned()];
    if let Some(computer) = card
        .computer
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(computer.to_owned());
    }
    if let Some(folder) = card
        .folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(folder.to_owned());
    }
    parts.join(" · ")
}

#[must_use]
pub fn command_lines(card: &Card) -> (Vec<String>, usize) {
    orbist_trace::skip!("Pure command line splitting for approval display");
    let Some(raw) = card.command.as_deref().filter(|cmd| !cmd.trim().is_empty()) else {
        return (vec![tr!("Command not provided").to_owned()], 0);
    };
    let lines: Vec<String> = raw.lines().map(mask).collect();
    let hidden = lines.len().saturating_sub(VISIBLE_LINES);
    (lines, hidden)
}

pub fn render(shell: &Shell, card: &Card, inline: bool, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders the shared approval body for stack and task detail");
    let heading = title(card);
    let risk = risk_display(card.risk.as_deref());
    let risk_color = if risk.ember {
        theme::ember()
    } else {
        theme::muted()
    };
    let meta = meta_line(card);
    let (lines, hidden) = command_lines(card);
    let has_command = card
        .command
        .as_deref()
        .is_some_and(|cmd| !cmd.trim().is_empty());
    let copy_text = card.command.clone().unwrap_or_default();
    let box_id = SharedString::from(if inline {
        format!("approval-command-inline-{}", card.id)
    } else {
        format!("approval-command-stack-{}", card.id)
    });
    let line_elements = lines.into_iter().enumerate().map(|(index, text)| {
        control(
            SharedString::from(format!("{box_id}-line-{index}")),
            Role::Label,
            text.clone(),
        )
        .w_full()
        .min_w_0()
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
    let command_scroll = div()
        .id(SharedString::from(format!("{box_id}-scroll")))
        .track_focus(&shell.approval_cmd_focus)
        .track_scroll(&shell.approval_cmd_scroll)
        .w_full()
        .min_w_0()
        .max_h(px(124.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(1.0))
        .children(line_elements);
    let copy_button = has_command.then(|| {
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
    });
    let command_box = control(box_id.clone(), Role::Group, tr!("Command to run"))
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
        .children((hidden > 0).then(|| {
            control(
                SharedString::from(format!("{box_id}-more")),
                Role::Label,
                tr!("{count} more lines", count = hidden),
            )
            .text_size(size_of(11.5))
            .text_color(theme::quiet())
            .child(tr!("{count} more lines", count = hidden))
        }));
    let meta_row = control(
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
    .child(icon(risk.icon, 13.0, risk_color))
    .child(div().min_w_0().child(meta));
    let reply_open = shell.expanded_replies.contains(&card.id);
    let reply_card_id = card.id.clone();
    let reply_row = (!inline && !shell.deck.inert(card)).then(|| {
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
    });
    let actions = card_guard::ordered_approval_actions(card)
        .into_iter()
        .map(|(index, action)| {
            let label = card.action_label(action).to_owned();
            let cap = hotkey_cap(action.hotkey);
            let accessible = cap
                .as_deref()
                .map_or_else(|| label.clone(), |cap| labelled(&label, cap));
            let id = SharedString::from(if inline {
                format!("inline-action-{index}")
            } else {
                format!("card-action-{index}")
            });
            button(id, accessible)
                .flex_none()
                .h(px(32.0))
                .px(px(12.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(if action.primary {
                    theme::accent()
                } else {
                    theme::hairline_strong()
                })
                .bg(if action.primary && !shell.deck.inert(card) {
                    theme::accent_wash()
                } else {
                    theme::clear()
                })
                .text_size(size_of(13.0))
                .child(label)
                .children(cap.map(keycap))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.act(index, window, cx);
                }))
        });
    div()
        .id(SharedString::from(if inline {
            format!("approval-body-inline-{}", card.id)
        } else {
            format!("approval-body-stack-{}", card.id)
        }))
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
        .child(
            control(
                SharedString::from(if inline {
                    "approval-title-inline"
                } else {
                    "approval-title-stack"
                }),
                Role::Heading,
                heading.to_owned(),
            )
            .w_full()
            .min_w_0()
            .text_size(size_of(14.5))
            .text_color(theme::text())
            .child(heading),
        )
        .child(command_box)
        .child(meta_row)
        .children(reply_row)
        .child(
            div()
                .flex_none()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap(px(8.0))
                .pt(px(8.0))
                .border_t_1()
                .border_color(theme::hairline())
                .children(actions),
        )
        .into_any_element()
}
