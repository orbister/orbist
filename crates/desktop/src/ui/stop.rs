use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use orbist_domain::stop::{
    StopOutcomeCode, StopPhase, TaskStopState, continue_click_allowed, stop_phase_transition,
    summarize_outcomes,
};
use orbist_protocol::{StopAllReport, StopOutcomeKind, StopReasonCode, StopTaskReport};

use super::common::{button, control, icon, size_of};
use super::{Open, Shell, search_panel};
use crate::model::{CrewState, Crewmate, StopTaskOutcome, Workspace};
use crate::theme;

#[derive(Clone, Debug)]
struct TaskStop {
    attempt: Option<String>,
    phase: StopPhase,
    phase_at: Instant,
    confirm_children: Option<usize>,
    confirm_checkpoint: bool,
    error: Option<String>,
}

#[derive(Clone, Debug)]
struct ConfirmAll {
    count: usize,
    projects: Vec<String>,
    work_kept: bool,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    tasks: HashMap<String, TaskStop>,
    confirm_all: Option<ConfirmAll>,
    report: Option<StopAllReport>,
    tab_nav: bool,
}

fn task_stop_state(workspace: &dyn Workspace, crew: &Crewmate) -> TaskStopState {
    orbist_trace::skip!("Map crew state and confirmed-stop flag to canonical stop state");
    if crew.state == CrewState::Failed && workspace.task_stopped(&crew.key) {
        TaskStopState::StoppedFinal
    } else {
        crew.state.to_stop_state()
    }
}

pub(crate) fn reason_text(item: &StopTaskReport) -> String {
    orbist_trace::skip!("Translate typed stop reason codes through locale strings");
    match item.reason_code {
        Some(StopReasonCode::StoppedBeforeStart) => tr!("Stopped before start").to_owned(),
        Some(StopReasonCode::StopRequested) => match &item.device {
            Some(device) => tr!("Stop requested on {device}", device = device),
            None => tr!("Stop requested").to_owned(),
        },
        Some(StopReasonCode::Stopping) => tr!("Stopping…").to_owned(),
        Some(StopReasonCode::DeviceUnreachable) => match &item.device {
            Some(device) => tr!(
                "Device {device} is unreachable; stop queued for reconnect",
                device = device
            ),
            None => tr!("Device is unreachable; stop queued for reconnect").to_owned(),
        },
        Some(StopReasonCode::DeviceRevoked) => match &item.device {
            Some(device) => tr!("Device {device} was revoked", device = device),
            None => tr!("Device was revoked").to_owned(),
        },
        Some(StopReasonCode::DeviceUnknown) => match &item.device {
            Some(device) => tr!("Device {device} is unknown", device = device),
            None => tr!("Device is unknown").to_owned(),
        },
        Some(StopReasonCode::NoProcessHandle) => {
            tr!("No active process handle. Restart the service to recover this task.").to_owned()
        }
        Some(StopReasonCode::AlreadyLanded) => tr!("Task already landed").to_owned(),
        Some(StopReasonCode::AlreadyFailed) => tr!("Task already failed").to_owned(),
        Some(StopReasonCode::StillRunning) => tr!("Still running").to_owned(),
        Some(StopReasonCode::ParentStopped) => {
            tr!("Stopped with its parent task before it started.").to_owned()
        }
        Some(StopReasonCode::CheckpointConfirmRequired) => {
            tr!("Stop again to confirm discarding checkpointed work.").to_owned()
        }
        Some(StopReasonCode::Refused | StopReasonCode::Unknown) | None => item
            .reason
            .clone()
            .unwrap_or_else(|| tr!("Could not stop").to_owned()),
    }
}

impl State {
    pub fn keep_summary_on_tab(&mut self) -> bool {
        orbist_trace::skip!("Preserve crew summary when Tab steps through the composer");
        std::mem::take(&mut self.tab_nav)
    }

    #[must_use]
    pub fn is_confirming_all(&self) -> bool {
        orbist_trace::skip!("Read-only stop-all confirmation state check");
        self.confirm_all.is_some()
    }

    pub fn has_overlay(&self) -> bool {
        orbist_trace::skip!("Read-only stop overlay check");
        self.confirm_all.is_some() || self.report.is_some()
    }

    pub fn cancel_overlay(&mut self) -> bool {
        orbist_trace::skip!("Dismiss local stop confirmation or report overlay");
        if self.confirm_all.take().is_some() {
            return true;
        }
        self.report.take().is_some()
    }

    pub fn sync(&mut self, workspace: &dyn Workspace) {
        orbist_trace::skip!("Advance stop button phases from latest workspace snapshot");
        let now = Instant::now();
        let mut live_tasks: HashMap<String, (TaskStopState, Option<String>, bool)> = HashMap::new();
        for mate in workspace.first_mates() {
            for crew in &mate.crew {
                live_tasks.insert(
                    crew.key.clone(),
                    (
                        task_stop_state(workspace, crew),
                        workspace.task_attempt(&crew.key).map(str::to_owned),
                        workspace.task_stop_requested(&crew.key),
                    ),
                );
            }
        }
        for (task, (state, attempt, requested)) in &live_tasks {
            if let Some(entry) = self.tasks.get_mut(task) {
                let attempt_changed =
                    entry.attempt.is_some() && attempt.is_some() && entry.attempt != *attempt;
                let elapsed_ms =
                    u64::try_from(now.saturating_duration_since(entry.phase_at).as_millis())
                        .unwrap_or(u64::MAX);
                let next = stop_phase_transition(
                    entry.phase,
                    *state,
                    *requested,
                    elapsed_ms,
                    attempt_changed,
                );
                if attempt_changed {
                    entry.attempt.clone_from(attempt);
                    entry.confirm_children = None;
                    entry.confirm_checkpoint = false;
                    entry.error = None;
                }
                if next != entry.phase {
                    entry.phase = next;
                    entry.phase_at = now;
                }
            } else if state.is_stoppable() && *requested {
                self.tasks.insert(
                    task.clone(),
                    TaskStop {
                        attempt: attempt.clone(),
                        phase: StopPhase::Stopping,
                        phase_at: now,
                        confirm_children: None,
                        confirm_checkpoint: false,
                        error: None,
                    },
                );
            }
        }
    }

    pub fn request_confirm_all(&mut self, workspace: &dyn Workspace) -> bool {
        orbist_trace::skip!("Collect stoppable tasks and projects before stop-all confirm");
        let mut count = 0usize;
        let mut projects = BTreeSet::new();
        let mut work_kept = true;
        for mate in workspace.first_mates() {
            let mut mate_active = 0usize;
            for crew in &mate.crew {
                if crew.state.is_stoppable() {
                    mate_active += 1;
                    if workspace.task_has_checkpoint(&crew.key)
                        || workspace.task_device(&crew.key).is_some()
                    {
                        work_kept = false;
                    }
                }
            }
            if mate_active > 0 {
                count += mate_active;
                projects.insert(mate.name.clone());
            }
        }
        if count == 0 {
            return false;
        }
        self.report = None;
        self.confirm_all = Some(ConfirmAll {
            count,
            projects: projects.into_iter().collect(),
            work_kept,
        });
        true
    }
}

pub(super) fn request_stop_all(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    orbist_trace::event!("desktop.stop_all_opened");
    shell.dismiss(window, cx);
    if !shell.stop.request_confirm_all(shell.workspace.as_ref()) {
        shell.set_notice(Some(tr!("Nothing is running").to_owned()), cx);
    }
    cx.notify();
}

pub(super) fn confirm_stop_all(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    orbist_trace::event!("desktop.stop_all_confirmed");
    shell.stop.confirm_all = None;
    match shell.workspace.stop_all() {
        Ok(report) => {
            let now = Instant::now();
            for item in &report.tasks {
                let phase = match item.outcome {
                    StopOutcomeKind::Stopped => StopPhase::StoppedLanded,
                    StopOutcomeKind::StopRequested => StopPhase::Stopping,
                    StopOutcomeKind::Failed => StopPhase::Idle,
                };
                shell.stop.tasks.insert(
                    item.task.clone(),
                    TaskStop {
                        attempt: item.attempt.clone(),
                        phase,
                        phase_at: now,
                        confirm_children: None,
                        confirm_checkpoint: false,
                        error: (item.outcome == StopOutcomeKind::Failed).then(|| reason_text(item)),
                    },
                );
            }
            shell.stop.report = Some(report);
        }
        Err(error) => {
            shell.set_notice(Some(error), cx);
        }
    }
    shell.refresh(window, cx);
    cx.notify();
}

fn press_resume_all(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    orbist_trace::event!("desktop.resume_all_clicked");
    match shell.workspace.resume_all() {
        Ok(()) => {
            shell.stop.report = None;
        }
        Err(error) => {
            shell.set_notice(Some(error), cx);
        }
    }
    shell.refresh(window, cx);
    cx.notify();
}

pub(super) fn handle_key(
    shell: &mut Shell,
    event: &gpui::KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> bool {
    orbist_trace::skip!("Keyboard dispatcher; confirm_stop_all records the action");
    if event.is_held {
        return false;
    }
    let key = event.keystroke.key.as_str();
    let in_task_view = !shell.toolbar.has_focus(window)
        && !shell.session.in_first_run()
        && shell.session.overlay().is_none()
        && matches!(
            shell.session.stage(),
            crate::session::Stage::Orbit | crate::session::Stage::Record(_)
        );
    if key == "tab" && (shell.stop.has_overlay() || in_task_view) {
        shell.stop.tab_nav = true;
        if event.keystroke.modifiers.shift {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        cx.stop_propagation();
        return true;
    }
    if !shell.stop.has_overlay() {
        return false;
    }
    match key {
        "escape" => {
            shell.stop.cancel_overlay();
            cx.notify();
            true
        }
        "enter" if shell.stop.is_confirming_all() => {
            confirm_stop_all(shell, window, cx);
            true
        }
        _ => false,
    }
}

fn press_stop(
    shell: &mut Shell,
    task: &str,
    confirmed_tree: bool,
    confirmed_checkpoint: bool,
    window: &mut Window,
    cx: &mut Context<Shell>,
) {
    let pending_children = shell.workspace.task_pending_children(task);
    if pending_children > 0 && !confirmed_tree {
        let attempt = shell.workspace.task_attempt(task).map(str::to_owned);
        shell.stop.tasks.insert(
            task.to_owned(),
            TaskStop {
                attempt,
                phase: StopPhase::Idle,
                phase_at: Instant::now(),
                confirm_children: Some(pending_children),
                confirm_checkpoint: false,
                error: None,
            },
        );
        cx.notify();
        return;
    }
    let attempt = shell.workspace.task_attempt(task).map(str::to_owned);
    let tree = confirmed_tree && pending_children > 0;
    orbist_trace::event!(
        "desktop.stop_clicked",
        "task": task,
        "tree": tree,
        "confirm_checkpoint": confirmed_checkpoint
    );
    let now = Instant::now();
    match shell
        .workspace
        .stop_task_checked(task, attempt.as_deref(), tree, confirmed_checkpoint)
    {
        Ok(StopTaskOutcome::Stopped) => {
            shell.stop.tasks.insert(
                task.to_owned(),
                TaskStop {
                    attempt,
                    phase: StopPhase::StoppedLanded,
                    phase_at: now,
                    confirm_children: None,
                    confirm_checkpoint: false,
                    error: None,
                },
            );
            shell.set_notice(Some(tr!("Stopped {task}", task = task)), cx);
        }
        Ok(StopTaskOutcome::StopRequested) => {
            shell.stop.tasks.insert(
                task.to_owned(),
                TaskStop {
                    attempt,
                    phase: StopPhase::Stopping,
                    phase_at: now,
                    confirm_children: None,
                    confirm_checkpoint: false,
                    error: None,
                },
            );
            shell.set_notice(Some(tr!("Stop requested for {task}", task = task)), cx);
        }
        Ok(StopTaskOutcome::CheckpointConfirmRequired) => {
            shell.stop.tasks.insert(
                task.to_owned(),
                TaskStop {
                    attempt,
                    phase: StopPhase::Idle,
                    phase_at: now,
                    confirm_children: None,
                    confirm_checkpoint: true,
                    error: None,
                },
            );
        }
        Err(reason) => {
            shell.stop.tasks.insert(
                task.to_owned(),
                TaskStop {
                    attempt,
                    phase: StopPhase::Idle,
                    phase_at: now,
                    confirm_children: None,
                    confirm_checkpoint: false,
                    error: Some(reason.clone()),
                },
            );
            shell.set_notice(Some(reason), cx);
        }
    }
    shell.refresh(window, cx);
    cx.notify();
}

fn press_continue(shell: &mut Shell, task: &str, window: &mut Window, cx: &mut Context<Shell>) {
    let allowed = shell.stop.tasks.get(task).is_none_or(|entry| {
        let elapsed = u64::try_from(entry.phase_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        entry.phase != StopPhase::StoppedLanded || continue_click_allowed(elapsed)
    });
    if !allowed {
        return;
    }
    orbist_trace::event!("desktop.continue_after_stop", "task": task);
    match shell.workspace.continue_task(task) {
        Ok(()) => {
            shell.stop.tasks.remove(task);
        }
        Err(error) => {
            shell.set_notice(Some(error), cx);
        }
    }
    shell.refresh(window, cx);
    cx.notify();
}

fn action_button(
    id: String,
    label: String,
    text: String,
    border: gpui::Hsla,
    color: gpui::Hsla,
    glyph: Option<&'static str>,
) -> gpui::Stateful<gpui::Div> {
    orbist_trace::skip!("Pure styled button builder for stop controls");
    button(id, label)
        .h(px(32.0))
        .px(px(12.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(border)
        .text_size(size_of(12.5))
        .text_color(color)
        .flex_none()
        .focusable()
        .tab_stop(true)
        .focus(|style| style.border_2().border_color(theme::accent()))
        .when_some(glyph, |el, name| el.child(icon(name, 13.0, color)))
        .child(text)
}

fn subtask_confirm(
    id_prefix: &'static str,
    key: &str,
    children: usize,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Pure UI builder for inline subtask stop confirmation");
    let total = children + 1;
    let confirm_task = key.to_owned();
    let cancel_task = key.to_owned();
    let confirm_action = confirm_task.clone();
    let cancel_action = cancel_task.clone();
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .child(
            control(
                format!("{id_prefix}-stop-ask-{key}"),
                Role::Label,
                tr!("Stop {count} tasks?", count = total),
            )
            .min_w_0()
            .text_size(size_of(12.5))
            .text_color(theme::lava())
            .child(tr!("Stop {count} tasks?", count = total)),
        )
        .child(
            action_button(
                format!("{id_prefix}-stop-confirm-{key}"),
                tr!("Stop {count} tasks", count = total),
                tr!("Stop {count}", count = total),
                theme::lava(),
                theme::lava(),
                None,
            )
            .on_action(cx.listener(move |shell, _: &Open, window, cx| {
                press_stop(shell, &confirm_action, true, false, window, cx);
                cx.stop_propagation();
            }))
            .on_click(cx.listener(move |shell, _, window, cx| {
                press_stop(shell, &confirm_task, true, false, window, cx);
            })),
        )
        .child(
            action_button(
                format!("{id_prefix}-stop-cancel-{key}"),
                tr!("Cancel").to_owned(),
                tr!("Cancel").to_owned(),
                theme::hairline(),
                theme::muted(),
                None,
            )
            .on_action(cx.listener(move |shell, _: &Open, _, cx| {
                if let Some(entry) = shell.stop.tasks.get_mut(&cancel_action) {
                    entry.confirm_children = None;
                }
                cx.notify();
                cx.stop_propagation();
            }))
            .on_click(cx.listener(move |shell, _, _, cx| {
                if let Some(entry) = shell.stop.tasks.get_mut(&cancel_task) {
                    entry.confirm_children = None;
                }
                cx.notify();
            })),
        )
        .into_any_element()
}

fn checkpoint_confirm(id_prefix: &'static str, key: &str, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Pure UI builder for inline checkpoint stop confirmation");
    let confirm_task = key.to_owned();
    let keep_task = key.to_owned();
    let confirm_action = confirm_task.clone();
    let keep_action = keep_task.clone();
    let prompt = tr!("Stop again to confirm discarding checkpointed work.");
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .child(
            control(
                format!("{id_prefix}-stop-checkpoint-ask-{key}"),
                Role::Label,
                prompt,
            )
            .min_w_0()
            .text_size(size_of(12.5))
            .text_color(theme::lava())
            .child(prompt),
        )
        .child(
            action_button(
                format!("{id_prefix}-stop-checkpoint-confirm-{key}"),
                tr!("Stop").to_owned(),
                tr!("Stop").to_owned(),
                theme::lava(),
                theme::lava(),
                Some("stop"),
            )
            .on_action(cx.listener(move |shell, _: &Open, window, cx| {
                press_stop(shell, &confirm_action, false, true, window, cx);
                cx.stop_propagation();
            }))
            .on_click(cx.listener(move |shell, _, window, cx| {
                press_stop(shell, &confirm_task, false, true, window, cx);
            })),
        )
        .child(
            action_button(
                format!("{id_prefix}-stop-checkpoint-keep-{key}"),
                tr!("Keep running").to_owned(),
                tr!("Keep running").to_owned(),
                theme::hairline(),
                theme::muted(),
                None,
            )
            .on_action(cx.listener(move |shell, _: &Open, _, cx| {
                if let Some(entry) = shell.stop.tasks.get_mut(&keep_action) {
                    entry.confirm_checkpoint = false;
                }
                cx.notify();
                cx.stop_propagation();
            }))
            .on_click(cx.listener(move |shell, _, _, cx| {
                if let Some(entry) = shell.stop.tasks.get_mut(&keep_task) {
                    entry.confirm_checkpoint = false;
                }
                cx.notify();
            })),
        )
        .into_any_element()
}

fn stopping_pill(id_prefix: &'static str, key: &str, title: &str) -> AnyElement {
    orbist_trace::skip!("Pure UI builder for disabled Stopping pill");
    control(
        format!("{id_prefix}-stopping-{key}"),
        Role::Button,
        tr!("Stop requested · {key}", key = title),
    )
    .flex()
    .items_center()
    .justify_center()
    .gap(px(6.0))
    .h(px(32.0))
    .px(px(12.0))
    .rounded(px(8.0))
    .border_1()
    .border_color(theme::lava())
    .text_size(size_of(12.5))
    .text_color(theme::lava())
    .opacity(0.75)
    .flex_none()
    .child(icon("stop", 13.0, theme::lava()))
    .child(tr!("Stopping…"))
    .into_any_element()
}

fn phase_element(
    phase: StopPhase,
    id_prefix: &'static str,
    key: &str,
    title: &str,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Pure UI builder for Stop button lifecycle phase");
    let task_click = key.to_owned();
    let task_action = key.to_owned();
    match phase {
        StopPhase::Idle => action_button(
            format!("{id_prefix}-stop-{key}"),
            tr!("Stop {key}", key = title),
            tr!("Stop").to_owned(),
            theme::lava(),
            theme::lava(),
            Some("stop"),
        )
        .on_action(cx.listener(move |shell, _: &Open, window, cx| {
            press_stop(shell, &task_action, false, false, window, cx);
            cx.stop_propagation();
        }))
        .on_click(cx.listener(move |shell, _, window, cx| {
            press_stop(shell, &task_click, false, false, window, cx);
        }))
        .into_any_element(),
        StopPhase::Stopping => stopping_pill(id_prefix, key, title),
        StopPhase::StillRunning => div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .child(
                control(
                    format!("{id_prefix}-still-running-{key}"),
                    Role::Label,
                    tr!("Still running"),
                )
                .text_size(size_of(12.5))
                .text_color(theme::lava())
                .child(tr!("Still running")),
            )
            .child(
                action_button(
                    format!("{id_prefix}-stop-retry-{key}"),
                    tr!("Retry stop {key}", key = title),
                    tr!("Retry").to_owned(),
                    theme::lava(),
                    theme::lava(),
                    None,
                )
                .on_action(cx.listener(move |shell, _: &Open, window, cx| {
                    press_stop(shell, &task_action, false, false, window, cx);
                    cx.stop_propagation();
                }))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    press_stop(shell, &task_click, false, false, window, cx);
                })),
            )
            .into_any_element(),
        StopPhase::StoppedLanded => div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .child(
                control(
                    format!("{id_prefix}-stopped-{key}"),
                    Role::Label,
                    tr!("Stopped"),
                )
                .text_size(size_of(12.5))
                .text_color(theme::muted())
                .child(tr!("Stopped")),
            )
            .child(
                action_button(
                    format!("{id_prefix}-continue-{key}"),
                    tr!("Continue {key}", key = title),
                    tr!("Continue").to_owned(),
                    theme::accent(),
                    theme::text(),
                    None,
                )
                .on_action(cx.listener(move |shell, _: &Open, window, cx| {
                    press_continue(shell, &task_action, window, cx);
                    cx.stop_propagation();
                }))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    press_continue(shell, &task_click, window, cx);
                })),
            )
            .into_any_element(),
    }
}

pub(super) fn task_button(
    shell: &Shell,
    crew: &Crewmate,
    id_prefix: &'static str,
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    orbist_trace::skip!("Pure UI builder for per-task Stop control");
    let state = task_stop_state(shell.workspace.as_ref(), crew);
    let is_stoppable = state.is_stoppable();
    let tracked = shell.stop.tasks.get(&crew.key);
    let workspace_requested = shell.workspace.task_stop_requested(&crew.key);
    let phase = tracked.map_or_else(
        || {
            if is_stoppable && workspace_requested {
                StopPhase::Stopping
            } else {
                StopPhase::Idle
            }
        },
        |entry| {
            let elapsed_ms =
                u64::try_from(entry.phase_at.elapsed().as_millis()).unwrap_or(u64::MAX);
            let live_attempt = shell.workspace.task_attempt(&crew.key);
            let attempt_changed = entry.attempt.is_some()
                && live_attempt.is_some()
                && entry.attempt.as_deref() != live_attempt;
            stop_phase_transition(
                entry.phase,
                state,
                workspace_requested,
                elapsed_ms,
                attempt_changed,
            )
        },
    );
    if !is_stoppable && phase != StopPhase::StoppedLanded {
        return None;
    }
    if let Some(children) = tracked.and_then(|entry| entry.confirm_children) {
        return Some(subtask_confirm(id_prefix, &crew.key, children, cx));
    }
    if tracked.is_some_and(|entry| entry.confirm_checkpoint) {
        return Some(checkpoint_confirm(id_prefix, &crew.key, cx));
    }
    let error = tracked.and_then(|entry| entry.error.as_ref());
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .min_w_0()
            .child(phase_element(phase, id_prefix, &crew.key, &crew.title, cx))
            .when_some(error, |wrap, text| {
                wrap.child(
                    div()
                        .min_w_0()
                        .text_size(size_of(12.0))
                        .text_color(theme::lava())
                        .child(text.clone()),
                )
            })
            .into_any_element(),
    )
}

fn outcome_summary(report: &StopAllReport) -> String {
    orbist_trace::skip!("Pure localized summary formatter using domain summarize_outcomes");
    let codes: Vec<StopOutcomeCode> = report
        .tasks
        .iter()
        .map(|item| match item.outcome {
            StopOutcomeKind::Stopped => StopOutcomeCode::Stopped,
            StopOutcomeKind::StopRequested => StopOutcomeCode::StopRequested,
            StopOutcomeKind::Failed => StopOutcomeCode::Failed,
        })
        .collect();
    let (stopped, requested, failed) = summarize_outcomes(&codes);
    let mut parts = Vec::new();
    if stopped > 0 {
        parts.push(tr!("Stopped {count}", count = stopped));
    }
    if requested > 0 {
        parts.push(tr!("Stopping {count}", count = requested));
    }
    if failed > 0 {
        parts.push(tr!("Could not stop {count}", count = failed));
    }
    if parts.is_empty() {
        tr!("Nothing is running").to_owned()
    } else {
        parts.join(" · ")
    }
}

#[allow(clippy::too_many_lines)]
fn confirm_dialog(confirm: &ConfirmAll, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Pure UI builder for Stop all confirmation dialog");
    let project_list = confirm.projects.join(", ");
    let body = if confirm.count == 1 {
        tr!(
            "Stop 1 running task in {projects}?",
            projects = project_list
        )
    } else {
        tr!(
            "Stop {count} running tasks across {projects}?",
            count = confirm.count,
            projects = project_list
        )
    };
    let kept_note = if confirm.work_kept {
        tr!("Work so far is kept.")
    } else {
        tr!("Checkpointed work may be discarded and remote tasks stay running until confirmed.")
    };
    let dialog = control("stop-all-dialog", Role::Dialog, tr!("Stop all crewmates"))
        .w(px(440.0))
        .max_w_full()
        .mt(px(140.0))
        .mx(px(16.0))
        .p(px(20.0))
        .rounded(px(14.0))
        .border_1()
        .border_color(theme::hairline_strong())
        .bg(theme::surface())
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_size(size_of(15.0))
                .font_weight(FontWeight::MEDIUM)
                .child(tr!("Stop all crewmates")),
        )
        .child(
            control(
                "stop-all-body",
                Role::Label,
                SharedString::from(body.clone()),
            )
            .min_w_0()
            .text_size(size_of(13.5))
            .text_color(theme::muted())
            .child(body),
        )
        .child(
            control(
                "stop-all-kept",
                Role::Label,
                SharedString::from(kept_note.to_owned()),
            )
            .min_w_0()
            .text_size(size_of(12.5))
            .text_color(theme::quiet())
            .child(kept_note),
        )
        .child(
            control(
                "stop-all-waits",
                Role::Label,
                SharedString::from(tr!("New work waits until you resume.").to_owned()),
            )
            .min_w_0()
            .text_size(size_of(12.5))
            .text_color(theme::quiet())
            .child(tr!("New work waits until you resume.")),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap(px(8.0))
                .pt(px(4.0))
                .child(
                    action_button(
                        "stop-all-cancel".to_owned(),
                        tr!("Cancel").to_owned(),
                        tr!("Cancel").to_owned(),
                        theme::hairline(),
                        theme::muted(),
                        None,
                    )
                    .on_action(cx.listener(|shell, _: &Open, _, cx| {
                        shell.stop.cancel_overlay();
                        cx.notify();
                        cx.stop_propagation();
                    }))
                    .on_click(cx.listener(|shell, _, _, cx| {
                        shell.stop.cancel_overlay();
                        cx.notify();
                    })),
                )
                .child(
                    action_button(
                        "stop-all-confirm".to_owned(),
                        tr!("Stop all").to_owned(),
                        tr!("Stop all").to_owned(),
                        theme::lava(),
                        theme::lava(),
                        Some("stop"),
                    )
                    .on_action(cx.listener(|shell, _: &Open, window, cx| {
                        confirm_stop_all(shell, window, cx);
                        cx.stop_propagation();
                    }))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        confirm_stop_all(shell, window, cx);
                    })),
                ),
        );
    search_panel::scrim().child(dialog).into_any_element()
}

fn hold_banner(remote: bool, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Pure UI builder for persistent emergency stop hold banner");
    let text = tr!("All work held after Stop all");
    let card = control("stop-hold-banner", Role::Status, SharedString::from(text))
        .w(px(520.0))
        .max_w_full()
        .mt(px(56.0))
        .mx(px(16.0))
        .p(px(12.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(theme::lava())
        .bg(theme::raised())
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(size_of(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::lava())
                .child(text),
        )
        .child(if remote {
            control(
                "stop-hold-remote-hint",
                Role::Label,
                tr!("Resume work on the home computer."),
            )
            .min_w_0()
            .text_size(size_of(12.5))
            .text_color(theme::muted())
            .child(tr!("Resume work on the home computer."))
            .into_any_element()
        } else {
            action_button(
                "stop-hold-resume".to_owned(),
                tr!("Resume work").to_owned(),
                tr!("Resume work").to_owned(),
                theme::accent(),
                theme::text(),
                None,
            )
            .on_action(cx.listener(|shell, _: &Open, window, cx| {
                press_resume_all(shell, window, cx);
                cx.stop_propagation();
            }))
            .on_click(cx.listener(|shell, _, window, cx| {
                press_resume_all(shell, window, cx);
            }))
            .into_any_element()
        });
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(card)
        .into_any_element()
}

#[allow(clippy::too_many_lines)]
fn report_banner(
    report: &StopAllReport,
    stop_held: bool,
    remote: bool,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Pure UI builder for Stop all outcome banner");
    let summary = outcome_summary(report);
    let failures: Vec<_> = report
        .tasks
        .iter()
        .filter(|item| item.outcome == StopOutcomeKind::Failed)
        .collect();
    let card = control(
        "stop-all-report",
        Role::Status,
        SharedString::from(summary.clone()),
    )
    .w(px(520.0))
    .max_w_full()
    .mt(px(56.0))
    .mx(px(16.0))
    .p(px(16.0))
    .rounded(px(12.0))
    .border_1()
    .border_color(if failures.is_empty() && !stop_held {
        theme::hairline_strong()
    } else {
        theme::lava()
    })
    .bg(theme::raised())
    .flex()
    .flex_col()
    .gap(px(8.0))
    .child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(size_of(13.5))
                    .font_weight(FontWeight::MEDIUM)
                    .child(summary),
            )
            .when(stop_held && !remote, |row| {
                row.child(
                    action_button(
                        "stop-hold-resume".to_owned(),
                        tr!("Resume work").to_owned(),
                        tr!("Resume work").to_owned(),
                        theme::accent(),
                        theme::text(),
                        None,
                    )
                    .on_action(cx.listener(|shell, _: &Open, window, cx| {
                        press_resume_all(shell, window, cx);
                        cx.stop_propagation();
                    }))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        press_resume_all(shell, window, cx);
                    })),
                )
            })
            .child(
                action_button(
                    "stop-all-dismiss".to_owned(),
                    tr!("Dismiss").to_owned(),
                    tr!("Dismiss").to_owned(),
                    theme::hairline(),
                    theme::muted(),
                    None,
                )
                .on_action(cx.listener(|shell, _: &Open, _, cx| {
                    shell.stop.cancel_overlay();
                    cx.notify();
                    cx.stop_propagation();
                }))
                .on_click(cx.listener(|shell, _, _, cx| {
                    shell.stop.cancel_overlay();
                    cx.notify();
                })),
            ),
    )
    .when(stop_held, |card| {
        let text = if remote {
            tr!("Resume work on the home computer.")
        } else {
            tr!("All work held after Stop all")
        };
        card.child(
            control("stop-report-hold", Role::Label, text)
                .min_w_0()
                .text_size(size_of(12.0))
                .text_color(theme::lava())
                .child(text),
        )
    })
    .children(failures.into_iter().map(|item| {
        let reason = reason_text(item);
        let line = match &item.device {
            Some(device) => format!("{} ({device}): {reason}", item.task),
            None => format!("{}: {reason}", item.task),
        };
        control(
            format!("stop-all-fail-{}", item.task),
            Role::Label,
            SharedString::from(line.clone()),
        )
        .min_w_0()
        .text_size(size_of(12.5))
        .text_color(theme::lava())
        .child(line)
    }));
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(card)
        .into_any_element()
}

pub(super) fn overlay(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    orbist_trace::skip!("Renders Stop all confirmation, outcome summary, or hold banner");
    if let Some(confirm) = &shell.stop.confirm_all {
        return Some(confirm_dialog(confirm, cx));
    }
    let stop_held = shell.workspace.stop_held();
    let remote = shell.workspace.is_remote();
    if let Some(report) = &shell.stop.report {
        return Some(report_banner(report, stop_held, remote, cx));
    }
    stop_held.then(|| hold_banner(remote, cx))
}
