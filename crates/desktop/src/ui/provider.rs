use super::Shell;
use super::common::button;
use crate::provider_cli::connect;
use crate::theme;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, Hsla, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use orbist_routing::placement::{Placement, recommend};
use std::sync::mpsc::{Receiver, Sender};
#[derive(Default)]
pub(super) struct Cloud {
    selected: Option<&'static str>,
    channel: Option<(Sender<String>, Receiver<String>)>,
    status: String,
    owner: String,
    ran: bool,
}

impl Cloud {
    pub(super) fn selected_for(&self, mate: &str) -> Option<&'static str> {
        orbist_trace::skip!("Reads selected cloud provider for the active mate");
        self.selected.filter(|_| self.owner == mate)
    }

    pub(super) fn select(&mut self, mate: &str, provider: Option<&'static str>) {
        orbist_trace::skip!("Selects composer cloud placement without recording private input");
        *self = Self {
            channel: provider.map(connect),
            selected: provider,
            owner: mate.to_owned(),
            ..Self::default()
        };
    }

    pub(super) fn send(&mut self, mate: &str, text: &str) -> Option<bool> {
        orbist_trace::skip!("Provider queue contains private input");
        let provider = self.selected.filter(|_| self.owner == mate)?;
        let (queue, _) = self.channel.get_or_insert_with(|| connect(provider));
        self.status = tr!("Queued").into();
        Some(queue.send(text.to_owned()).is_ok())
    }

    pub(super) fn pump(&mut self) -> bool {
        orbist_trace::skip!("Frequent provider status refresh");
        if let Some((_, output)) = &self.channel
            && let Ok(next) = output.try_recv()
        {
            if next == "session_confirmed" {
                self.ran = true;
            } else {
                self.status = if let Some(branch) = next.strip_prefix("verified=") {
                    tr!("Device diff checked · {branch}", branch = branch)
                } else if let Some(id) = next.strip_prefix("gate=") {
                    tr!("Approval requested · /allow {id} within 20s", id = id)
                } else {
                    rust_i18n::t!(next.as_str()).into_owned()
                };
            }
            return true;
        }
        false
    }
}

pub(crate) fn choice_color(selected: Option<&'static str>, provider: Option<&'static str>) -> Hsla {
    orbist_trace::skip!("Pure theme color lookup for composer placement buttons");
    if selected == provider {
        theme::accent()
    } else {
        theme::text()
    }
}

pub(super) fn placement(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render placement controls without recording the draft");
    let cloud = &shell.provider;
    let selected = cloud.selected_for(shell.session.active());
    let advice = match recommend(shell.session.draft()) {
        Placement::Device => tr!("Device for local tools, caches or decisions"),
        Placement::Cloud => tr!("Cloud for independent work"),
    };
    let choices = [
        ("placement-device", tr!("Device"), None),
        ("placement-claude", tr!("Cloud · Claude"), Some("Claude")),
        ("placement-codex", tr!("Cloud · Codex"), Some("Codex")),
    ];
    let row = div()
        .w_full()
        .flex()
        .flex_wrap()
        .justify_center()
        .gap_x(px(10.))
        .gap_y(px(4.))
        .items_center()
        .child(advice)
        .children(choices.map(|(id, label, provider)| {
            button(id, label)
                .flex_none()
                .px(px(6.))
                .py(px(2.))
                .text_color(choice_color(selected, provider))
                .child(
                    div()
                        .when_some(super::probe::text(label), |el, selector| {
                            el.debug_selector(move || selector)
                        })
                        .child(label),
                )
                .on_click(cx.listener(move |shell, _, _, cx| {
                    shell.provider.select(shell.session.active(), provider);
                    cx.notify();
                }))
        }));
    div()
        .w_full()
        .max_w(px(560.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.))
        .text_size(px(12.))
        .text_color(theme::muted())
        .child(row)
        .children(selected.map(|provider| {
            let boundary = if provider == "Claude" {
                tr!("provider sandbox · gated hooks fail closed")
            } else {
                tr!("provider sandbox · no Orbist hooks")
            };
            let status = if cloud.status.is_empty() {
                tr!("Uses configured GitHub checkout").to_owned()
            } else {
                cloud.status.clone()
            };
            let title = if cloud.ran {
                tr!("ran in {provider} cloud", provider = provider)
            } else {
                tr!("{provider} cloud", provider = provider)
            };
            let summary = tr!(
                "{title} · {boundary} · device verification",
                title = title,
                boundary = boundary
            );
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .when_some(super::probe::text(&summary), |el, selector| {
                            el.debug_selector(move || selector)
                        })
                        .child(summary),
                )
                .child(
                    div()
                        .when_some(super::probe::text(&status), |el, selector| {
                            el.debug_selector(move || selector)
                        })
                        .child(status),
                )
        }))
        .into_any_element()
}
