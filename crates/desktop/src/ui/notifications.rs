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
    Service(String),
    Unsent(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Severity {
    Success,
    Info,
    Warning,
    Error,
    Progress,
}

impl Severity {
    fn label(self) -> (&'static str, &'static str) {
        orbist_trace::skip!("Static translated icon labels");
        match self {
            Self::Success => (tr!("Success"), "check-circle"),
            Self::Info => (tr!("Information"), "bell"),
            Self::Warning => (tr!("Warning"), "alert"),
            Self::Error => (tr!("Error"), "close"),
            Self::Progress => (tr!("Progress"), "activity"),
        }
    }
}

impl Source {
    fn description(&self) -> (&'static str, &'static str) {
        orbist_trace::skip!("Only fixed, localized copy may be retained for review");
        match self {
            Self::Card(_) => (tr!("Task"), tr!("Open the card to review this update.")),
            Self::Unsent(_) => (
                tr!("Unsent message"),
                tr!("Message not sent. Your draft is kept."),
            ),
            Self::Service(_) => (
                tr!("Service"),
                tr!("Review service status before retrying."),
            ),
            Self::Message => (tr!("Notification"), tr!("Review the latest activity.")),
            Self::Urgent(_) | Self::Summary => (tr!("Inbox"), tr!("Review the latest activity.")),
        }
    }
}

struct Toast {
    topic: Topic,
    severity: Severity,
    details: bool,
    announced: bool,
    id: usize,
    source: Source,
    text: String,
    present: bool,
    remaining: Duration,
    running: Option<Instant>,
}

pub(super) fn device_label(device: &str) -> String {
    orbist_trace::skip!("Translate only the fixed local-device label, never other names");
    if device.eq_ignore_ascii_case("this computer") {
        tr!("This computer").to_owned()
    } else {
        device.to_owned()
    }
}

impl Toast {
    fn title(&self, label: &str, source: &str) -> String {
        orbist_trace::skip!("Build a localized heading without recording device names");
        let subject = match self.topic {
            Topic::Account => tr!("Account"),
            Topic::Purge | Topic::Delete => tr!("This computer"),
            Topic::Outbox => tr!("Unsent message"),
            Topic::General => source,
            topic => topic.label(),
        };
        match &self.source {
            Source::Service(device) if !device.trim().is_empty() => {
                format!("{label} · {subject} · {}", device_label(device))
            }
            _ => format!("{label} · {subject}"),
        }
    }
}

fn remaining(budget: Duration, started: Option<Instant>, now: Instant) -> Duration {
    orbist_trace::skip!("Pure elapsed visible time calculation");
    started.map_or(budget, |start| {
        budget.saturating_sub(now.saturating_duration_since(start))
    })
}

const STACK_BOTTOM: f32 = 68.;
const STACK_GAP: f32 = 12.;

struct Room {
    width: f32,
    height: f32,
    bottom: f32,
}

fn stack_right(rem: f32) -> f32 {
    orbist_trace::skip!("Pure geometry that keeps toasts beside the scaled rail");
    super::chrome::RAIL_WIDTH * rem / 16. + STACK_GAP
}

fn stack_room(
    width: f32,
    height: f32,
    edge: f32,
    header: f32,
    composer: Option<(f32, f32, f32)>,
) -> Option<Room> {
    orbist_trace::skip!("Pure geometry that keeps toasts clear of the composer");
    let (right, top, bottom) = composer?;
    let beside = width - edge - (right + STACK_GAP);
    if beside >= 200. {
        return Some(Room {
            width: beside.min(360.),
            height: height - 94.,
            bottom: STACK_BOTTOM,
        });
    }
    let narrow = (width - edge - 24.).clamp(0., 360.);
    let below = height - bottom - STACK_GAP - STACK_BOTTOM;
    if below >= 120. {
        return Some(Room {
            width: narrow,
            height: below,
            bottom: STACK_BOTTOM,
        });
    }
    Some(Room {
        width: narrow,
        height: (top - STACK_GAP - header).max(56.),
        bottom: height - top + STACK_GAP,
    })
}

fn released(frozen: Option<usize>, id: usize) -> bool {
    orbist_trace::skip!("Pure check that a notice arrived before the stack froze");
    frozen.is_none_or(|f| id <= f)
}

fn held_alerts(feed: &Feed, frozen: Option<usize>) -> Vec<gpui::Stateful<gpui::Div>> {
    orbist_trace::skip!("Hidden alert nodes announce urgent notices that wait behind the count");
    feed.entries
        .iter()
        .filter(|t| {
            !t.remaining.is_zero()
                && !t.announced
                && matches!(t.source, Source::Urgent(_))
                && !released(frozen, t.id)
        })
        .map(|t| {
            div()
                .id(("urgent-held", t.id))
                .role(Role::Alert)
                .aria_label(t.text.clone())
                .absolute()
                .size(px(1.))
                .overflow_hidden()
                .child(t.text.clone())
        })
        .collect()
}

fn announce_visible(feed: &mut Feed, frozen: Option<usize>, limit: usize) {
    orbist_trace::skip!("Mark shown notices and waiting urgent ones as announced");
    for t in feed
        .entries
        .iter_mut()
        .rev()
        .filter(|t| !t.remaining.is_zero() && released(frozen, t.id))
        .take(limit)
    {
        t.announced = true;
    }
    for t in &mut feed.entries {
        t.announced |= matches!(t.source, Source::Urgent(_)) && !released(frozen, t.id);
    }
}

fn visible(count: usize, expanded: bool) -> usize {
    orbist_trace::skip!("Pure visible card limit");
    count.min(if expanded { 3 } else { 1 })
}

#[allow(clippy::struct_excessive_bools)]
pub(super) struct Stack {
    previous: Option<FocusHandle>,
    expanded: bool,
    opened: bool,
    scroll: gpui::ScrollHandle,
    all: bool,
    feed: Feed,
    focus: FocusHandle,
    bell: FocusHandle,
    hovered: bool,
    frozen: Option<usize>,
    drag: Option<(usize, gpui::Pixels)>,
    pub(super) composer: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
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
            opened: false,
            scroll: gpui::ScrollHandle::new(),
            all: false,
            feed: Feed::default(),
            focus,
            bell: cx.focus_handle().tab_stop(true),
            hovered: false,
            frozen: None,
            drag: None,
            composer: std::rc::Rc::default(),
            timer: None,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Topic {
    General,
    Service,
    Move,
    Outbox,
    Task,
    Completed,
    Inbox,
    Account,
    Save,
    Purge,
    Delete,
    Settings,
    Copy,
}
impl Topic {
    fn label(self) -> &'static str {
        orbist_trace::skip!("Only translated allowlisted labels enter notification history");
        match self {
            Self::General => tr!("Notification"),
            Self::Service => tr!("Service"),
            Self::Move => tr!("Home moved"),
            Self::Outbox => tr!("Message not sent. Your draft is kept."),
            Self::Task => tr!("Task"),
            Self::Completed => tr!("Completed"),
            Self::Inbox => tr!("Inbox"),
            Self::Account => tr!("First mate login changed. Existing tasks are kept."),
            Self::Save => tr!("Save"),
            Self::Purge => tr!("Task data purged."),
            Self::Delete => tr!("Local data deleted."),
            Self::Settings => tr!("Settings"),
            Self::Copy => tr!("Copy"),
        }
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Unread,
    Read,
    Pinned,
}
struct Receipt {
    id: usize,
    topic: Topic,
    severity: Severity,
    time: jiff::Timestamp,
    repeats: usize,
    unread: bool,
    pinned: bool,
    target: Option<String>,
}
impl Receipt {
    fn matches(&self, filter: Filter) -> bool {
        orbist_trace::skip!("Pure history filter");
        match filter {
            Filter::All => true,
            Filter::Unread => self.unread,
            Filter::Read => !self.unread,
            Filter::Pinned => self.pinned,
        }
    }
}
#[derive(Default)]
struct Feed {
    entries: Vec<Toast>,
    sequence: usize,
    history: Vec<Receipt>,
    filter: Filter,
}
impl Feed {
    fn record(
        &mut self,
        id: usize,
        topic: Topic,
        severity: Severity,
        pinned: bool,
        target: Option<String>,
    ) {
        orbist_trace::skip!("Preserve only safe event metadata, independent of active payloads");
        let repeats = if let Some(i) = self.history.iter().position(|h| h.id == id) {
            self.history.remove(i).repeats + 1
        } else {
            1
        };
        self.history.push(Receipt {
            id,
            topic,
            severity,
            time: jiff::Timestamp::now(),
            repeats,
            unread: true,
            pinned,
            target,
        });
        self.trim();
    }
    fn trim(&mut self) {
        orbist_trace::skip!("Retain the last fifty records plus older active recovery controls");
        let mut older = self.history.len().saturating_sub(50);
        self.history.retain(|h| {
            let keep = older == 0 || h.pinned;
            older = older.saturating_sub(1);
            keep
        });
    }
    fn finish(&mut self) {
        orbist_trace::skip!("Drop resolved payloads and actions while retaining safe receipts");
        self.entries.retain(|t| {
            if !t.present
                && let Some(h) = self.history.iter_mut().find(|h| h.id == t.id)
            {
                h.pinned = false;
                if h.severity == Severity::Progress {
                    h.severity = Severity::Success;
                }
            }
            t.present
        });
        self.trim();
    }
    fn message(&mut self, text: String, severity: Severity, topic: Topic) {
        orbist_trace::skip!("Each explicit message is a distinct occurrence");
        self.observe(Source::Message, text, severity, topic);
    }
    fn observe(&mut self, source: Source, text: String, severity: Severity, topic: Topic) {
        let pinned = matches!(source, Source::Service(_) | Source::Unsent(_));
        let target = match &source {
            Source::Service(device) if !device.trim().is_empty() => Some(device.clone()),
            _ => None,
        };
        if source != Source::Message
            && let Some(t) = self.entries.iter_mut().find(|t| t.source == source)
        {
            t.present = true;
            if t.text == text && t.severity == severity {
                return;
            }
            t.text = text;
            t.severity = severity;
            t.topic = topic;
            t.details = false;
            t.announced = false;
            t.remaining = LIFETIME;
            t.running = None;
            let id = t.id;
            self.record(id, topic, severity, pinned, target);
            return;
        }
        self.sequence += 1;
        orbist_trace::event!("desktop.notification_arrived","sequence":self.sequence);
        self.record(self.sequence, topic, severity, pinned, target);
        self.entries.push(Toast {
            topic,
            id: self.sequence,
            severity,
            details: false,
            announced: false,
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

impl Stack {
    pub(super) fn message(&mut self, text: String, severity: Severity, topic: Topic) {
        orbist_trace::skip!("Forward shell outcome and fixed topic to the session feed");
        self.feed.message(text, severity, topic);
    }
}
impl Shell {
    pub(super) fn show_retry_confirmation(&mut self) {
        orbist_trace::skip!("Keep private work names in the live confirmation, outside history");
        let stack = &mut self.notifications;
        stack.all = false;
        if let Some(index) = stack
            .feed
            .entries
            .iter()
            .position(|t| matches!(t.source, Source::Service(_)))
        {
            let mut service = stack.feed.entries.remove(index);
            service.remaining = LIFETIME;
            stack.feed.entries.push(service);
        }
    }

    pub(super) fn show_discard_confirmation(&mut self) {
        orbist_trace::skip!("Bring the unsent message forward so its question is seen");
        let stack = &mut self.notifications;
        stack.all = false;
        if let Some(index) = stack
            .feed
            .entries
            .iter()
            .position(|t| matches!(t.source, Source::Unsent(_)))
        {
            let mut unsent = stack.feed.entries.remove(index);
            unsent.remaining = LIFETIME;
            stack.feed.entries.push(unsent);
        }
    }

    pub(super) fn sync_inbox(&mut self, previous_urgent: usize) {
        orbist_trace::skip!("Feed records inbox arrivals in order without logging their contents");
        let stack = &mut self.notifications;
        if stack.frozen.is_none()
            || self.inbox.urgent.len() == previous_urgent
            || stack
                .feed
                .entries
                .iter()
                .any(|t| t.source == Source::Summary)
        {
            stack.feed.observe(
                Source::Summary,
                self.inbox.announcement(),
                Severity::Info,
                Topic::Inbox,
            );
        }
        if let Some(fact) = self.inbox.urgent.get(previous_urgent) {
            stack.feed.observe(
                Source::Urgent(previous_urgent),
                fact.spoken(),
                Severity::Error,
                Topic::Inbox,
            );
        }
    }

    pub(super) fn sync_notifications(&mut self) {
        orbist_trace::skip!("Reconciles live conditions without logging private payloads");
        let stack = &mut self.notifications;
        for t in &mut stack.feed.entries {
            t.present = matches!(
                t.source,
                Source::Message | Source::Summary | Source::Urgent(_)
            );
        }
        for notice in self.workspace.notices() {
            let topic = if notice.id.starts_with("done/") {
                Topic::Completed
            } else {
                Topic::Task
            };
            stack
                .feed
                .observe(Source::Card(notice.id), notice.text, Severity::Info, topic);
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
            stack.feed.observe(
                Source::Service(self.workspace.computer().to_owned()),
                text,
                if s.retry || s.reconnect {
                    Severity::Error
                } else {
                    Severity::Progress
                },
                if s.reconnect {
                    Topic::Move
                } else {
                    Topic::Service
                },
            );
        }
        self.pages.confirming_discard &= self.workspace.unsent().is_some();
        let stack = &mut self.notifications;
        if let Some(u) = self.workspace.unsent() {
            let words: String = u.words.chars().take(120).collect();
            let text = if self.pages.confirming_discard {
                tr!("Discard this unsent message? Your draft will be lost.").to_owned()
            } else {
                tr!("Not sent: {words}", words = words)
            };
            stack.feed.observe(
                Source::Unsent(u.key),
                text,
                Severity::Warning,
                Topic::Outbox,
            );
        }
        stack.feed.finish();
    }

    pub(super) fn notification_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        orbist_trace::skip!("Prevent global Open from firing under notification controls");
        self.notifications.bell.is_focused(window)
            || self.notifications.focus.contains_focused(window, cx)
    }

    pub(super) fn notification_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        orbist_trace::skip!("Route only notification controls without recording keystrokes");
        let covered = self.notifications_covered();
        let stack = &mut self.notifications;
        let focused = stack.focus.contains_focused(window, cx);
        if key == "alt-t" {
            if focused || covered || !stack.feed.entries.iter().any(|t| !t.remaining.is_zero()) {
                self.show_history(window, cx);
                return true;
            }
            stack.previous = window.focused(cx);
            stack.expanded = true;
            stack.focus.focus(window, cx);
        } else if key == "escape" && (focused || stack.all) {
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
        } else {
            return false;
        }
        cx.notify();
        true
    }

    fn stack_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Closing records the notification ID without recording keystrokes");
        let stack = &mut self.notifications;
        if !stack.focus.is_focused(window)
            || !matches!(super::spelled(&event.keystroke).as_str(), "enter" | "space")
        {
            return;
        }
        cx.stop_propagation();
        if !event.is_held
            && let Some(t) = stack
                .feed
                .entries
                .iter()
                .rev()
                .find(|t| !t.remaining.is_zero() && released(stack.frozen, t.id))
        {
            stack.feed.close(t.id);
            cx.notify();
        }
    }

    fn notifications_covered(&self) -> bool {
        orbist_trace::skip!("Pure check that a full-window surface owns the screen");
        let under_a_window = self.session.overlay().is_some() || self.pages.menu.is_some();
        self.session.in_first_run()
            || self.workspace.store_recovery().is_some()
            || (under_a_window && !self.pages.confirming_retry)
    }

    fn schedule_notifications(&mut self, window: &Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Keep a single timer for the next visible expiry");
        let covered = self.notifications_covered() && !self.notifications.all;
        let stack = &mut self.notifications;
        if covered {
            stack.hovered = false;
            stack.expanded = false;
        }
        let now = cx.background_executor().now();
        stack.expanded &= stack.hovered || stack.focus.contains_focused(window, cx);
        let holding = stack.hovered || stack.focus.contains_focused(window, cx);
        stack.frozen = match (holding, stack.frozen) {
            (true, None) => Some(stack.feed.sequence),
            (false, _) => None,
            (true, held) => held,
        };
        let paused = covered
            || self.pages.confirming_retry
            || self.pages.confirming_discard
            || holding
            || stack.all
            || !window.is_window_active();
        let deadline = stack.feed.tick(now, paused);
        if deadline != stack.timer.as_ref().map(|t| t.0) {
            stack.timer = deadline.map(|at| {
                (
                    at,
                    cx.spawn(async move |shell, cx| {
                        cx.background_executor()
                            .timer(at.saturating_duration_since(cx.background_executor().now()))
                            .await;
                        let _updated = shell.update(cx, |_, cx| cx.notify());
                    }),
                )
            });
        }
    }

    pub(super) fn render_notifications(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        orbist_trace::skip!("Render and schedule visible toast expiry without changing work");

        self.schedule_notifications(window, cx);
        let stack = &self.notifications;
        if stack.all {
            return Some(self.history(window, cx));
        }
        if self.notifications_covered() {
            return None;
        }
        let frozen = stack.frozen;
        let total = stack
            .feed
            .entries
            .iter()
            .filter(|t| !t.remaining.is_zero())
            .count();
        let count = stack
            .feed
            .entries
            .iter()
            .filter(|t| !t.remaining.is_zero() && released(frozen, t.id))
            .count();
        let focused = stack.focus.contains_focused(window, cx);
        if count == 0 {
            let stack = &mut self.notifications;
            stack.hovered = false;
            stack.expanded = false;
            stack.opened = false;
            stack.all = false;
            stack.frozen = None;
            if focused {
                if let Some(prev) = stack.previous.take() {
                    prev.focus(window, cx);
                } else {
                    self.sync_focus(window, cx);
                }
            }
            if total > 0 {
                cx.notify();
            }
            return None;
        }
        let expanded = stack.hovered || focused || stack.expanded;
        if expanded && !stack.opened {
            stack.scroll.scroll_to_bottom();
        }
        let limit = visible(count, expanded);
        let (width, height, bottom) = self.notification_room(window);
        let panel = div()
            .id("notifications")
            .debug_selector(|| "notifications".to_owned())
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .track_focus(&stack.focus)
            .capture_key_down(cx.listener(Self::stack_key_down))
            .tab_group()
            .role(Role::Group)
            .aria_label(tr!("Notifications (Alt+T)"))
            .aria_keyshortcuts(keycap_for("alt-t"))
            .absolute()
            .right(px(stack_right(window.rem_size().into())))
            .bottom(px(bottom))
            .w(width)
            .max_h(height)
            .overflow_y_scroll()
            .track_scroll(&stack.scroll)
            .occlude()
            .flex()
            .flex_col()
            .gap(px(6.))
            .on_hover(cx.listener(|shell, hovered: &bool, _, cx| {
                shell.notifications.hovered = *hovered;
                cx.notify();
            }))
            .children((total > limit).then(|| expand_button(expanded, total, cx)));
        let view = panel
            .children(
                stack
                    .feed
                    .entries
                    .iter()
                    .filter(|t| !t.remaining.is_zero() && released(frozen, t.id))
                    .skip(count - limit)
                    .map(|t| self.toast(t, cx)),
            )
            .children(held_alerts(&stack.feed, frozen))
            .into_any_element();
        announce_visible(&mut self.notifications.feed, frozen, limit);
        self.notifications.opened = expanded;
        Some(view)
    }
    fn notification_room(&self, window: &Window) -> (gpui::Pixels, gpui::Pixels, f32) {
        orbist_trace::skip!("Pure geometry that keeps toasts clear of the composer");
        super::probe::note("notifications");
        let view = window.viewport_size();
        let edge = stack_right(window.rem_size().into());
        let composer = self.notifications.composer.get();
        stack_room(
            view.width.into(),
            view.height.into(),
            edge,
            48. * f32::from(window.rem_size()) / 20.,
            composer.map(|c| (c.right().into(), c.top().into(), c.bottom().into())),
        )
        .map_or_else(
            || {
                (
                    px(360.).min(view.width - px(edge + 24.)),
                    view.height - px(94.),
                    STACK_BOTTOM,
                )
            },
            |r| (px(r.width), px(r.height), r.bottom),
        )
    }
    pub(super) fn notification_bell(&self, cx: &mut Context<Self>) -> AnyElement {
        orbist_trace::skip!("Show only unread totals in window chrome");
        let unread = self
            .notifications
            .feed
            .history
            .iter()
            .filter(|r| r.unread)
            .count();
        button("notifications-bell", tr!("Notifications (Alt+T)"))
            .aria_description(format!("{} {unread}", tr!("Unread")))
            .aria_keyshortcuts(keycap_for("alt-t"))
            .aria_expanded(self.notifications.all)
            .track_focus(&self.notifications.bell)
            .focus(|s| s.bg(theme::hover()))
            .min_w(px(32.))
            .h(px(32.))
            .child(icon("bell", 15., theme::text()))
            .children((unread > 0).then(|| unread.to_string()))
            .on_click(cx.listener(|shell, _, window, cx| {
                if shell.notifications.all {
                    shell.notification_key("escape", window, cx);
                } else {
                    shell.show_history(window, cx);
                }
            }))
            .into_any_element()
    }

    fn show_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.notification_history_opened");
        let stack = &mut self.notifications;
        if !stack.focus.contains_focused(window, cx) {
            stack.previous = window.focused(cx);
        }
        stack.all = true;
        stack.feed.filter = Filter::All;
        stack.focus.focus(window, cx);
        cx.notify();
    }

    fn history_row(&self, r: &Receipt, cx: &mut Context<Self>) -> AnyElement {
        orbist_trace::skip!("Render safe receipt metadata with live actions only");
        let id = r.id;
        let (severity, glyph) = r.severity.label();
        let topic = r.topic.label();
        let label = if r.unread {
            tr!("Mark read")
        } else {
            tr!("Mark unread")
        };
        let live = self.notifications.feed.entries.iter().find(|t| t.id == id);
        let actions = live.map_or_default(|t| self.recovery_actions(t, cx));
        let when = r.time.strftime(tr!("%F %R UTC"));
        let title = match &r.target {
            Some(target) => format!("{severity} · {topic} · {}", device_label(target)),
            None => format!("{severity} · {topic}"),
        };
        let status = if r.unread { tr!("Unread") } else { tr!("Read") };
        let mut row = div()
            .id(("receipt", id))
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(6.))
            .p(px(8.))
            .border_t_1()
            .border_color(theme::hairline_strong())
            .child(
                control(("receipt-title", id), Role::Label, title.clone())
                    .flex()
                    .gap(px(6.))
                    .child(icon(glyph, 14., theme::text()))
                    .child(div().flex_1().min_w_0().child(title)),
            )
            .child(if r.pinned {
                format!("{when} · {status} · {} · ×{}", tr!("Unresolved"), r.repeats)
            } else {
                format!("{when} · {status} · ×{}", r.repeats)
            });
        if let Some(t) = live
            && let Source::Card(key) = &t.source
        {
            let key = key.clone();
            row = row.child(
                button(
                    ("review-card", id),
                    tr!("Open the card to review this update."),
                )
                .focusable()
                .tab_stop(true)
                .focus(|s| s.bg(theme::hover()))
                .child(tr!("Open the card to review this update."))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.notifications.all = false;
                    shell.follow_notice(&key, window, cx);
                })),
            );
        }
        row.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .children(actions)
                .child(
                    button(("read-receipt", id), label)
                        .focusable()
                        .tab_stop(true)
                        .focus(|s| s.bg(theme::hover()))
                        .child(label)
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            if let Some(h) = shell
                                .notifications
                                .feed
                                .history
                                .iter_mut()
                                .find(|h| h.id == id)
                            {
                                h.unread = !h.unread;
                                cx.notify();
                            }
                        })),
                ),
        )
        .into_any_element()
    }

    fn history(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        orbist_trace::skip!("History filtering never acknowledges or resolves live work");
        let feed = &self.notifications.feed;
        let mut view = div()
            .id("notification-history")
            .track_focus(&self.notifications.focus)
            .tab_group()
            .role(Role::Group)
            .aria_label(tr!("Notifications (Alt+T)"))
            .absolute()
            .right(px(24.))
            .top(px(48.))
            .w(px(410.).min(window.viewport_size().width - px(48.)))
            .max_h(window.viewport_size().height - px(100.))
            .overflow_y_scroll()
            .occlude()
            .flex()
            .flex_col()
            .bg(theme::raised())
            .border_1()
            .border_color(theme::hairline_strong())
            .rounded(px(12.))
            .p(px(12.))
            .gap(px(8.))
            .text_size(size_of(13.))
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .flex_wrap()
                    .gap(px(10.))
                    .child(tr!("Notifications (Alt+T)"))
                    .child(
                        action("read-all", tr!("Mark all read")).on_click(cx.listener(
                            |shell, _, _, cx| {
                                for h in &mut shell.notifications.feed.history {
                                    h.unread = false;
                                }
                                cx.notify();
                            },
                        )),
                    )
                    .child(action("close-history", tr!("Close")).on_click(cx.listener(
                        |shell, _, window, cx| {
                            shell.notification_key("escape", window, cx);
                        },
                    ))),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .flex_wrap()
                    .gap(px(10.))
                    .children(
                        [
                            (Filter::All, tr!("All")),
                            (Filter::Unread, tr!("Unread")),
                            (Filter::Read, tr!("Read")),
                            (Filter::Pinned, tr!("Unresolved")),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, (filter, name))| {
                            button(("notification-filter", i), name)
                                .focusable()
                                .tab_stop(true)
                                .focus(|s| s.bg(theme::hover()))
                                .aria_selected(feed.filter == filter)
                                .child(name)
                                .children(
                                    (feed.filter == filter)
                                        .then(|| icon("check", 12., theme::text())),
                                )
                                .on_click(cx.listener(move |shell, _, _, cx| {
                                    shell.notifications.feed.filter = filter;
                                    cx.notify();
                                }))
                        }),
                    ),
            );
        for pinned in [true, false] {
            let rows = feed
                .history
                .iter()
                .rev()
                .filter(|h| h.pinned == pinned && h.matches(feed.filter));
            view = view.children(rows.map(|h| self.history_row(h, cx)));
        }
        view.into_any_element()
    }
    fn recovery_actions(&self, t: &Toast, cx: &mut Context<Self>) -> Vec<AnyElement> {
        orbist_trace::skip!("Render only actions supported by current workspace state");
        let service = self.workspace.service();
        match &t.source {
            Source::Service(_) => service.map_or_default(|s| {
                if s.retry {
                    service_actions(self.pages.confirming_retry && !s.pauses.is_empty(), cx)
                } else if s.reconnect {
                    reconnect_actions(cx)
                } else {
                    vec![]
                }
            }),
            Source::Unsent(_) => unsent_actions(
                !service.is_some_and(|s| s.retry || s.reconnect),
                self.pages.confirming_discard,
                cx,
            ),
            _ => vec![],
        }
    }
    fn toast(&self, t: &Toast, cx: &mut Context<Self>) -> AnyElement {
        orbist_trace::skip!("Render controls separately from the swipe surface");
        let id = t.id;
        let actions = self.recovery_actions(t, cx);
        let (label, glyph) = t.severity.label();
        let (source, impact) = t.source.description();
        let title = t.title(label, source);
        let role = if t.announced {
            Role::Label
        } else if t.severity == Severity::Error {
            Role::Alert
        } else {
            Role::Status
        };
        let diagnostic = t.source == Source::Message && t.severity == Severity::Error;
        let impact = if diagnostic && t.topic == Topic::Service {
            tr!("Review service status before retrying.")
        } else {
            impact
        };
        let confirming = matches!(t.source, Source::Service(_)) && self.pages.confirming_retry;
        let disclosure = !confirming && (diagnostic || t.text.len() > 150 || t.text.contains('\n'));
        let message = if disclosure && !t.details {
            impact.to_owned()
        } else {
            t.text.clone()
        };
        let body = toast_body(t, message, cx);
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
                control(("notification-title", id), role, title.clone())
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(icon(glyph, 14., theme::text()))
                    .child(div().flex_1().min_w_0().child(title)),
            )
            .child(
                div().flex().gap(px(8.)).child(body).child(
                    button(
                        ("close-notification", id),
                        tr!(
                            "Close notification: {message}",
                            message = if diagnostic { source } else { &t.text }
                        ),
                    )
                    .focusable()
                    .tab_stop(true)
                    .focus(|s| s.bg(theme::hover()))
                    .size(px(24.))
                    .child(icon("close", 14., theme::text()))
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        shell.notifications.feed.close(id);
                        cx.stop_propagation();
                        cx.notify();
                    })),
                ),
            )
            .children(disclosure.then(|| {
                let label = if t.details {
                    tr!("Hide details")
                } else {
                    tr!("Details")
                };
                button(("toast-details", id), label)
                    .focusable()
                    .tab_stop(true)
                    .focus(|s| s.bg(theme::hover()))
                    .aria_expanded(t.details)
                    .child(label)
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        if let Some(entry) = shell
                            .notifications
                            .feed
                            .entries
                            .iter_mut()
                            .find(|e| e.id == id)
                        {
                            entry.details = !entry.details;
                            cx.notify();
                        }
                    }))
            }))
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
            self.notifications.feed.close(id);
            cx.stop_propagation();
            cx.notify();
        }
    }
}
fn toast_body(t: &Toast, message: String, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Separate swipe capture from link activation and recovery controls");
    let id = t.id;
    let body = if let Source::Card(key) = &t.source {
        let key = key.clone();
        button(("notice-link", id), message.clone())
            .focusable()
            .tab_stop(true)
            .focus(|s| s.bg(theme::hover()))
            .child(message)
            .on_click(
                cx.listener(move |shell, _, window, cx| shell.follow_notice(&key, window, cx)),
            )
            .into_any_element()
    } else {
        control(("notice", id), Role::Label, message.clone())
            .child(message)
            .into_any_element()
    };
    div()
        .flex_1()
        .min_w_0()
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |shell, e: &gpui::MouseDownEvent, _, _| {
                shell.notifications.drag = Some((id, e.position.x));
            }),
        )
        .capture_any_mouse_up(cx.listener(move |shell, e: &gpui::MouseUpEvent, _, cx| {
            shell.swipe(id, e.position.x, cx);
        }))
        .on_mouse_up_out(
            gpui::MouseButton::Left,
            cx.listener(move |shell, e: &gpui::MouseUpEvent, _, cx| {
                shell.swipe(id, e.position.x, cx);
            }),
        )
        .child(body)
        .into_any_element()
}
fn expand_button(expanded: bool, count: usize, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render the collapsed-count or View all control");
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
        .p(px(4.))
        .text_size(size_of(11.5))
        .child(label)
        .child(keycap(keycap_for("alt-t")))
        .on_click(cx.listener(move |shell, _, window, cx| {
            if expanded {
                shell.show_history(window, cx);
            } else {
                shell.notifications.expanded = true;
            }
            cx.notify();
        }))
        .into_any_element()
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

fn unsent_actions(keyed: bool, asking: bool, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    orbist_trace::skip!("Rendering outbox controls without draft contents");
    if asking {
        return vec![
            action("confirm-discard-unsent", tr!("Discard"))
                .on_click(cx.listener(|shell, _, _, cx| shell.discard_unsent(cx)))
                .into_any_element(),
            action("keep-unsent", tr!("Cancel"))
                .on_click(cx.listener(|shell, _, _, cx| shell.keep_unsent(cx)))
                .into_any_element(),
        ];
    }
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

#[cfg(feature = "snapshot")]
impl Shell {
    pub(crate) fn preview_notifications(
        &mut self,
        state: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::skip!("Seed synthetic events for offscreen notification captures");
        if state == "translated" {
            self.run_setting(&crate::pages::Intent::Theme(1), window, cx);
            self.set_scale(crate::flows::Scale::Percent(150), window, cx);
        }
        let feed = &mut self.notifications.feed;
        feed.message(
            tr!("Task data purged.").to_owned(),
            Severity::Success,
            Topic::Purge,
        );
        if state == "expired" {
            let now = cx.background_executor().now();
            feed.tick(now, false);
            feed.tick(now + LIFETIME, true);
            return;
        }
        if state == "single" {
            return;
        }
        feed.message(
            tr!("First mate login changed. Existing tasks are kept.").to_owned(),
            Severity::Info,
            Topic::Account,
        );
        if state == "dismissed" {
            feed.close(feed.sequence);
            return;
        }
        if matches!(state, "expanded" | "collapsed") {
            feed.message(
                tr!("Local data deleted.").to_owned(),
                Severity::Success,
                Topic::Delete,
            );
        }
        feed.message(
            tr!("Message not sent. Your draft is kept.").to_owned(),
            Severity::Warning,
            Topic::Outbox,
        );
        self.sync_notifications();
        if state == "review" {
            self.show_history(window, cx);
        } else if state != "collapsed" {
            self.notification_key("alt-t", window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notification_history_keeps_two_machines_and_drafts_pinned_beyond_fifty() {
        let mut feed = Feed::default();
        for machine in ["work", "studio"] {
            for _ in 0..10 {
                feed.observe(
                    Source::Service(machine.into()),
                    "same-error".into(),
                    Severity::Error,
                    Topic::Service,
                );
            }
        }
        feed.observe(
            Source::Unsent("private-key".into()),
            "message-body".into(),
            Severity::Warning,
            Topic::Outbox,
        );
        for id in 1..=3 {
            feed.close(id);
        }
        for _ in 0..51 {
            feed.message("https://private".into(), Severity::Info, Topic::General);
        }
        assert_eq!(feed.history.len(), 53);
        assert_eq!(
            feed.history
                .iter()
                .filter(|h| h.matches(Filter::Pinned))
                .count(),
            3
        );
        assert_eq!(
            feed.history
                .iter()
                .filter(|h| h.matches(Filter::Unread))
                .count(),
            53
        );
        for h in &mut feed.history {
            h.unread = false;
            assert_eq!(h.repeats, 1);
            assert!(!h.topic.label().contains("private"));
        }
        feed.history[0].unread = true;
        assert_eq!(
            feed.history
                .iter()
                .filter(|h| h.matches(Filter::Read))
                .count(),
            52
        );
        assert!(
            feed.entries
                .iter()
                .take(3)
                .all(|t| t.remaining.is_zero() && t.present)
        );
        assert!(Feed::default().history.is_empty());
    }

    #[test]
    fn notification_recurrence_and_progress_do_not_restore_stale_actions() {
        let mut feed = Feed::default();
        let service = || Source::Service("computer".into());
        feed.observe(
            service(),
            "connecting".into(),
            Severity::Progress,
            Topic::Service,
        );
        feed.observe(service(), "failed".into(), Severity::Error, Topic::Service);
        assert_eq!(feed.history.len(), 1);
        assert_eq!(feed.history[0].repeats, 2);
        feed.close(1);
        feed.observe(service(), "failed".into(), Severity::Error, Topic::Service);
        assert!(feed.entries[0].remaining.is_zero());
        feed.entries[0].present = false;
        feed.finish();
        assert!(!feed.history[0].pinned);
        assert!(feed.entries.is_empty());
        feed.observe(service(), "failed".into(), Severity::Error, Topic::Service);
        assert_eq!(feed.history.len(), 2);
        assert_eq!(feed.entries[0].id, 2);
        assert_eq!(feed.entries[0].remaining, LIFETIME);
    }

    #[test]
    fn notification_same_error_from_two_machines_keeps_two_named_pinned_receipts() {
        let mut feed = Feed::default();
        for machine in ["studio", "this computer"] {
            for _ in 0..3 {
                feed.observe(
                    Source::Service(machine.into()),
                    "same-error".into(),
                    Severity::Error,
                    Topic::Service,
                );
            }
        }
        assert_eq!(feed.entries.len(), 2);
        let targets: Vec<_> = feed.history.iter().map(|h| h.target.as_deref()).collect();
        assert_eq!(targets, [Some("studio"), Some("this computer")]);
        assert!(feed.history.iter().all(|h| h.pinned && h.repeats == 1));
        for t in &mut feed.entries {
            t.present = t.source == Source::Service("this computer".into());
        }
        feed.finish();
        let pinned: Vec<_> = feed.history.iter().map(|h| h.pinned).collect();
        assert_eq!(pinned, [false, true]);
    }

    #[test]
    fn notification_burst_promotes_without_charging_queued_time() {
        let mut feed = Feed::default();
        for n in 0..10 {
            feed.message(
                "長いお知らせ".repeat(45),
                if n == 4 {
                    Severity::Error
                } else {
                    Severity::Info
                },
                Topic::General,
            );
        }
        let start = Instant::now();
        for _ in 0..20 {
            assert_eq!(feed.tick(start, false), Some(start + LIFETIME));
        }
        assert_eq!(feed.tick(start + Duration::from_secs(3), true), None);
        assert_eq!(
            feed.tick(start + Duration::from_secs(90), false),
            Some(start + Duration::from_secs(95))
        );
        feed.tick(start + Duration::from_secs(95), false);
        assert_eq!(feed.entries.last().map(|t| t.id), Some(9));
        assert_eq!(feed.entries.last().map(|t| t.remaining), Some(LIFETIME));
        feed.close(9);
        feed.tick(start + Duration::from_secs(95), false);
        assert_eq!(feed.entries.last().map(|t| t.id), Some(8));
        assert_eq!(feed.history.len(), 10);
    }

    #[test]
    fn notification_copy_does_not_echo_private_targets() {
        for secret in ["sk-secret", "https://private/", "message-body"] {
            for source in [Source::Card(secret.into()), Source::Unsent(secret.into())] {
                let (label, impact) = source.description();
                assert!(!label.contains(secret) && !impact.contains(secret));
            }
        }
    }
    #[test]
    fn notification_stack_never_enters_the_composer() {
        for (width, edge) in [640., 1100., 1440., 2200.]
            .into_iter()
            .flat_map(|width| [16., 24.].map(|rem| (width, stack_right(rem))))
        {
            for right in [400., 700., 1000., 1300.] {
                let (top, bottom) = (640., 700.);
                let Some(r) = stack_room(width, 900., edge, 48., Some((right, top, bottom))) else {
                    unreachable!();
                };
                let left = width - edge - r.width;
                let stack_top = 900. - r.bottom - r.height;
                let stack_bottom = 900. - r.bottom;
                assert!(
                    left >= right || stack_top >= bottom || stack_bottom <= top,
                    "{width} {right}: {left} {stack_top}"
                );
            }
        }
        assert!(stack_room(1000., 900., stack_right(16.), 48., None).is_none());
    }

    #[test]
    fn notification_local_device_is_translated_and_others_are_kept() {
        assert_eq!(device_label("home-server"), "home-server");
        assert_eq!(device_label("this computer"), tr!("This computer"));
    }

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
