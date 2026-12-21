use super::{
    RETRY_KEY, Shell,
    common::{button, control, icon, keycap, size_of},
};
use crate::{keys::keycap_for, theme};
use gpui::{
    AnyElement, Context, FocusHandle, InteractiveElement, IntoElement, ParentElement, Role,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use std::time::{Duration, Instant};

const LIFETIME: Duration = Duration::from_secs(8);

#[derive(PartialEq, Eq)]
enum Source {
    Message,
    Urgent(usize),
    Summary,
    Card(String),
    Service,
    Unsent(String),
}

struct Toast {
    id: usize,
    source: Source,
    text: String,
    present: bool,
    remaining: Duration,
    running: Option<Instant>,
}

fn remaining(budget: Duration, started: Option<Instant>, now: Instant) -> Duration {
    orbist_trace::skip!("Pure elapsed visible time calculation");
    started.map_or(budget, |start| {
        budget.saturating_sub(now.saturating_duration_since(start))
    })
}

fn visible(count: usize, expanded: bool) -> usize {
    orbist_trace::skip!("Pure visible card limit");
    count.min(if expanded { 3 } else { 1 })
}

pub(super) struct Stack {
    previous: Option<FocusHandle>,
    expanded: bool,
    all: bool,
    entries: Vec<Toast>,
    sequence: usize,
    focus: FocusHandle,
    hovered: bool,
    drag: Option<(usize, gpui::Pixels)>,
    timer: Option<(Instant, gpui::Task<()>)>,
}

impl Stack {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        orbist_trace::skip!("Initializes transient presentation state and focus listeners");
        let focus = cx.focus_handle();
        cx.observe_window_activation(window, |_, _, cx| cx.notify())
            .detach();
        cx.on_focus_in(&focus, window, |_, _, cx| cx.notify())
            .detach();
        cx.on_focus_out(&focus, window, |_, _, _, cx| cx.notify())
            .detach();
        Self {
            previous: None,
            expanded: false,
            all: false,
            entries: vec![],
            sequence: 0,
            focus,
            hovered: false,
            drag: None,
            timer: None,
        }
    }
    pub(super) fn message(&mut self, text: String) {
        orbist_trace::skip!("Each explicit message is a distinct occurrence");
        self.observe(Source::Message, text);
    }
    fn observe(&mut self, source: Source, text: String) {
        if source != Source::Message
            && let Some(t) = self.entries.iter_mut().find(|t| t.source == source)
        {
            t.present = true;
            if t.text == text {
                return;
            }
            t.text = text;
            t.remaining = LIFETIME;
            t.running = None;
            return;
        }
        self.sequence += 1;
        orbist_trace::event!("desktop.notification_arrived","sequence":self.sequence);
        self.entries.push(Toast {
            id: self.sequence,
            source,
            text,
            present: true,
            remaining: LIFETIME,
            running: None,
        });
    }
    fn tick(&mut self, now: Instant, paused: bool) -> Option<Instant> {
        orbist_trace::skip!("Charge only visible time and arm the next expiry");
        let mut deadline = None;
        for t in self.entries.iter_mut().rev() {
            t.remaining = remaining(t.remaining, t.running.take(), now);
            if !paused && !t.remaining.is_zero() && deadline.is_none() {
                t.running = Some(now);
                deadline = Some(now + t.remaining);
            }
        }
        self.entries
            .retain(|t| t.source != Source::Message || !t.remaining.is_zero());
        deadline
    }
    fn close(&mut self, id: usize) {
        orbist_trace::event!("desktop.notification_closed","sequence":id);
        if let Some(t) = self.entries.iter_mut().find(|t| t.id == id) {
            t.remaining = Duration::ZERO;
        }
    }
}

impl Shell {
    fn sync_notifications(&mut self) {
        orbist_trace::skip!("Reconciles live conditions without logging private payloads");
        let stack = &mut self.notifications;
        for t in &mut stack.entries {
            t.present = t.source == Source::Message;
        }
        if !(self.inbox.digest.is_empty()
            && self.inbox.backlog.is_empty()
            && self.inbox.urgent.is_empty())
        {
            stack.observe(Source::Summary, self.inbox.announcement());
        }
        for (i, fact) in self.inbox.urgent.iter().enumerate() {
            stack.observe(Source::Urgent(i), fact.spoken());
        }
        for notice in self.workspace.notices() {
            stack.observe(Source::Card(notice.id), notice.text);
        }
        if let Some(s) = self.workspace.service() {
            let text = if self.pages.confirming_retry && !s.pauses.is_empty() {
                tr!(
                    "Retrying restarts the service and pauses this work until it is back: {work}",
                    work = s.pauses.join(", ")
                )
            } else {
                s.text
            };
            stack.observe(Source::Service, text);
        }
        if let Some(u) = self.workspace.unsent() {
            let words: String = u.words.chars().take(120).collect();
            stack.observe(
                Source::Unsent(u.key),
                tr!("Not sent: {words}", words = words),
            );
        }
        stack.entries.retain(|t| t.present);
    }

    pub(super) fn notification_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        orbist_trace::skip!("Route only notification controls without recording keystrokes");
        let stack = &mut self.notifications;
        let focused = stack.focus.contains_focused(window, cx);
        if key == "alt-t" && stack.entries.iter().any(|t| !t.remaining.is_zero()) {
            if !focused {
                stack.previous = window.focused(cx);
            }
            stack.expanded = true;
            stack.focus.focus(window, cx);
        } else if key == "escape" && (focused || stack.expanded || stack.all) {
            stack.expanded = false;
            stack.hovered = false;
            stack.all = false;
            if focused {
                if let Some(prev) = stack.previous.take() {
                    prev.focus(window, cx);
                } else {
                    self.sync_focus(window, cx);
                }
            }
        } else if focused && matches!(key, "tab" | "shift-tab") {
            if key == "tab" {
                window.focus_next(cx);
            } else {
                window.focus_prev(cx);
            }
        } else if stack.focus.is_focused(window) && matches!(key, "enter" | "space") {
            if let Some(t) = stack.entries.iter().rev().find(|t| !t.remaining.is_zero()) {
                stack.close(t.id);
            }
        } else {
            return false;
        }
        cx.notify();
        true
    }

    pub(super) fn render_notifications(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        orbist_trace::skip!("Render and schedule visible toast expiry without changing work");
        self.sync_notifications();
        let stack = &mut self.notifications;
        let now = cx.background_executor().now();
        let paused = stack.hovered
            || stack.focus.contains_focused(window, cx)
            || stack.expanded
            || stack.all
            || !window.is_window_active();
        let deadline = stack.tick(now, paused);
        if deadline != stack.timer.as_ref().map(|t| t.0) {
            stack.timer = deadline.map(|at| {
                (
                    at,
                    cx.spawn(async move |shell, cx| {
                        cx.background_executor()
                            .timer(at.saturating_duration_since(cx.background_executor().now()))
                            .await;
                        let _ = shell.update(cx, |_, cx| cx.notify());
                    }),
                )
            });
        }
        let stack = &self.notifications;
        let active = stack
            .entries
            .iter()
            .rev()
            .filter(|t| !t.remaining.is_zero());
        let count = active.clone().count();
        let focused = stack.focus.contains_focused(window, cx);
        if count == 0 {
            let stack = &mut self.notifications;
            stack.hovered = false;
            stack.expanded = false;
            stack.all = false;
            if focused {
                if let Some(prev) = stack.previous.take() {
                    prev.focus(window, cx);
                } else {
                    self.sync_focus(window, cx);
                }
            }
            return None;
        }
        let expanded = stack.hovered || focused || stack.expanded;
        let limit = if stack.all {
            count
        } else {
            visible(count, expanded)
        };
        let panel = div()
            .id("notifications")
            .track_focus(&stack.focus)
            .role(Role::Group)
            .aria_label(tr!("Notifications (Alt+T)"))
            .aria_keyshortcuts("Alt+T")
            .absolute()
            .right(px(24.))
            .bottom(px(44.))
            .w(px(360.).min(window.viewport_size().width - px(48.)))
            .max_h(window.viewport_size().height - px(94.))
            .overflow_y_scroll()
            .occlude()
            .flex()
            .flex_col()
            .gap(px(6.))
            .on_hover(cx.listener(|shell, hovered: &bool, _, cx| {
                shell.notifications.hovered = *hovered;
                cx.notify();
            }))
            .children((count > limit).then(|| {
                let label = if expanded {
                    tr!("View all").to_owned()
                } else {
                    tr!("{count} more", count = count - 1)
                };
                button("expand-notifications", label.clone())
                    .focusable()
                    .tab_stop(true)
                    .focus(|s| s.bg(theme::hover()))
                    .bg(theme::raised())
                    .flex_shrink_0()
                    .p(px(6.))
                    .child(label)
                    .child(keycap("Alt+T".to_owned()))
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        shell.notifications.expanded = true;
                        shell.notifications.all = expanded;
                        cx.notify();
                    }))
            }));
        Some(
            panel
                .children(active.take(limit).map(|t| self.toast(t, cx)))
                .into_any_element(),
        )
    }
    fn toast(&self, t: &Toast, cx: &mut Context<Self>) -> AnyElement {
        orbist_trace::skip!("Render controls separately from the swipe surface");
        let id = t.id;
        let service = self.workspace.service();
        let actions = match &t.source {
            Source::Service => service.map_or_default(|s| {
                if s.retry {
                    service_actions(self.pages.confirming_retry && !s.pauses.is_empty(), cx)
                } else if s.reconnect {
                    reconnect_actions(cx)
                } else {
                    vec![]
                }
            }),
            Source::Unsent(_) => {
                unsent_actions(!service.is_some_and(|s| s.retry || s.reconnect), cx)
            }
            _ => vec![],
        };
        let body = if let Source::Card(key) = &t.source {
            let key = key.clone();
            button(("notice-link", id), t.text.clone())
                .focusable()
                .tab_stop(true)
                .focus(|s| s.bg(theme::hover()))
                .child(t.text.clone())
                .on_click(
                    cx.listener(move |shell, _, window, cx| shell.follow_notice(&key, window, cx)),
                )
                .into_any_element()
        } else {
            control(("notice", id), Role::Alert, t.text.clone())
                .child(t.text.clone())
                .into_any_element()
        };
        div()
            .id(("toast", id))
            .flex_shrink_0()
            .p(px(10.))
            .rounded(px(12.))
            .border_1()
            .border_color(theme::hairline_strong())
            .bg(theme::raised())
            .flex()
            .flex_col()
            .gap(px(6.))
            .text_size(size_of(12.5))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(move |shell, e: &gpui::MouseDownEvent, _, _| {
                                    shell.notifications.drag = Some((id, e.position.x))
                                }),
                            )
                            .capture_any_mouse_up(cx.listener(
                                move |shell, e: &gpui::MouseUpEvent, _, cx| {
                                    shell.swipe(id, e.position.x, cx)
                                },
                            ))
                            .on_mouse_up_out(
                                gpui::MouseButton::Left,
                                cx.listener(move |shell, e: &gpui::MouseUpEvent, _, cx| {
                                    shell.swipe(id, e.position.x, cx)
                                }),
                            )
                            .child(body),
                    )
                    .child(
                        button(
                            ("close-notification", id),
                            tr!("Close notification: {message}", message = t.text),
                        )
                        .focusable()
                        .tab_stop(true)
                        .focus(|s| s.bg(theme::hover()))
                        .size(px(24.))
                        .child(icon("close", 14., theme::text()))
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            shell.notifications.close(id);
                            cx.stop_propagation();
                            cx.notify();
                        })),
                    ),
            )
            .child(div().flex().flex_wrap().gap(px(12.)).children(actions))
            .into_any_element()
    }
    fn swipe(&mut self, id: usize, x: gpui::Pixels, cx: &mut Context<Self>) {
        orbist_trace::skip!("Only successful dismissal records a transition");
        if let Some((owner, start)) = self.notifications.drag
            && owner == id
        {
            self.notifications.drag = None;
            if (start - x).abs() < px(56.) {
                return;
            }
            self.notifications.close(id);
            cx.stop_propagation();
            cx.notify();
        }
    }
}
fn action(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    orbist_trace::skip!("Recovery controls record clicks through shell handlers");
    button(id, label)
        .focusable()
        .tab_stop(true)
        .focus(|s| s.bg(theme::hover()))
        .text_size(size_of(12.5))
        .text_color(theme::ember())
        .child(label)
}

fn unsent_actions(keyed: bool, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    orbist_trace::skip!("Rendering outbox controls without draft contents");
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
    orbist_trace::skip!("Building service controls without exposing paused work");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_burst_limit() {
        for count in 0..=10 {
            assert_eq!(visible(count, false), count.min(1));
            assert_eq!(visible(count, true), count.min(3));
        }
    }

    #[test]
    fn notification_clock_excludes_queue_and_pauses() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        assert_eq!(remaining(LIFETIME, None, at(80)), LIFETIME);
        let budget = remaining(LIFETIME, Some(at(80)), at(83));
        assert_eq!(remaining(budget, None, at(110)), Duration::from_secs(5));
        assert_eq!(remaining(budget, Some(at(110)), at(115)), Duration::ZERO);
    }
}
