use super::{
    Shell,
    common::{button, control, dot},
};
use crate::{pages::SettingsTab, theme};
use gpui::{
    AnyElement, AppContext, Context, InteractiveElement, IntoElement, ParentElement, Role,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use orbist_protocol::{
    LocalReply, LocalRequest, NodeKey,
    control::{DeviceSettings, SettingKey, SettingValue},
};
use serde_json::Value;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SettingScope {
    Shared,
    Computer,
    SharedWithOverride,
}

pub(super) struct ScopeEntry {
    pub key: &'static str,
    pub scope: SettingScope,
}

/// Single ADR 0019 registry mapping every setting key and scoped surface to
/// exactly one scope (`Shared`, `Computer`, or `SharedWithOverride`).
pub(super) const SETTING_SCOPES: &[ScopeEntry] = &[
    ScopeEntry {
        key: "Preset",
        scope: SettingScope::Computer,
    },
    ScopeEntry {
        key: "Cap",
        scope: SettingScope::Computer,
    },
    ScopeEntry {
        key: "Routing",
        scope: SettingScope::SharedWithOverride,
    },
    ScopeEntry {
        key: "Permission",
        scope: SettingScope::SharedWithOverride,
    },
    ScopeEntry {
        key: "Mcp",
        scope: SettingScope::SharedWithOverride,
    },
    ScopeEntry {
        key: "Diagnostics",
        scope: SettingScope::Computer,
    },
    ScopeEntry {
        key: "Reference",
        scope: SettingScope::SharedWithOverride,
    },
    ScopeEntry {
        key: "Appearance",
        scope: SettingScope::Computer,
    },
    ScopeEntry {
        key: "Keyboard",
        scope: SettingScope::Computer,
    },
    ScopeEntry {
        key: "Panels",
        scope: SettingScope::Computer,
    },
    ScopeEntry {
        key: "General",
        scope: SettingScope::Shared,
    },
    ScopeEntry {
        key: "Dictation",
        scope: SettingScope::Computer,
    },
    ScopeEntry {
        key: "Updates",
        scope: SettingScope::Computer,
    },
    ScopeEntry {
        key: "Projects",
        scope: SettingScope::Shared,
    },
    ScopeEntry {
        key: "Runbooks",
        scope: SettingScope::Shared,
    },
    ScopeEntry {
        key: "Automation",
        scope: SettingScope::Shared,
    },
    ScopeEntry {
        key: "Integrations",
        scope: SettingScope::Shared,
    },
    ScopeEntry {
        key: "Secrets",
        scope: SettingScope::Computer,
    },
];

pub(super) fn scope_of_setting(key: SettingKey) -> SettingScope {
    orbist_trace::skip!("Read-only ADR 0019 scope registry lookup");
    let name = format!("{key:?}");
    SETTING_SCOPES
        .iter()
        .find(|entry| entry.key == name)
        .map_or(SettingScope::Computer, |entry| entry.scope)
}

fn shared_default(key: SettingKey) -> Option<SettingValue> {
    orbist_trace::skip!("Default value used to reset a SharedWithOverride row back to shared");
    match key {
        SettingKey::Routing => Some(SettingValue::Automatic),
        SettingKey::Permission => Some(SettingValue::Inherit),
        SettingKey::Mcp => Some(SettingValue::Configured),
        SettingKey::Reference => Some(SettingValue::Automatic),
        SettingKey::Preset | SettingKey::Cap | SettingKey::Diagnostics => None,
    }
}

#[derive(Default)]
pub(super) struct Scope {
    node: Option<NodeKey>,
    menu: bool,
    generation: u64,
    busy: bool,
    checked: Option<Instant>,
    config: Option<DeviceSettings>,
    view: Value,
    error: Option<String>,
    write_failed: bool,
}

pub(super) fn title(shell: &Shell) -> &'static str {
    orbist_trace::skip!("Static page scope classification");
    match shell.pages.tab {
        SettingsTab::Intelligence => tr!("Accounts"),
        SettingsTab::Routing => tr!("Routing"),
        SettingsTab::Models => tr!("Token optimization"),
        SettingsTab::Usage => tr!("Usage & costs"),
        SettingsTab::Limits => tr!("Limits & safeguards"),
        SettingsTab::Projects => tr!("Projects"),
        SettingsTab::Integrations => tr!("Integrations"),
        SettingsTab::Observe if crate::pages::observe_shown(shell.sources()) => tr!("Observe"),
        SettingsTab::Secrets => tr!("Secrets"),
        SettingsTab::Panels
        | SettingsTab::Appearance
        | SettingsTab::Keyboard
        | SettingsTab::General
        | SettingsTab::Devices
        | SettingsTab::DeviceHealth(_)
        | SettingsTab::PersonalCloud
        | SettingsTab::MachineSetup(_)
        | SettingsTab::ProjectPage(_)
        | SettingsTab::Runbooks
        | SettingsTab::Automation
        | SettingsTab::AutomationRule(_)
        | SettingsTab::Observe => "",
    }
}

struct Choice {
    node: Option<NodeKey>,
    name: String,
    online: bool,
}

impl Shell {
    pub(super) fn clear_scoped_secrets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        orbist_trace::skip!("Clear credential drafts without recording their contents");
        for field in [
            &self.forms.api_key,
            &self.forms.secret_value,
            &self.forms.search_api_key,
        ] {
            field.update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    fn select_scoped_device(
        &mut self,
        node: Option<NodeKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        orbist_trace::event!("desktop.device_selection", "remote": node.is_some());
        if self.scope.node != node {
            self.clear_scoped_secrets(window, cx);
        }
        self.scope = Scope {
            node,
            generation: self.scope.generation,
            ..Scope::default()
        };
        self.read_device(cx);
        cx.notify();
    }

    pub(super) fn close_scope_menu(&mut self, cx: &mut Context<Self>) -> bool {
        orbist_trace::skip!("Closing the picker changes no saved device settings");
        if !self.scope.menu {
            return false;
        }
        self.scope.menu = false;
        cx.notify();
        true
    }

    fn retry_device_settings(&mut self, cx: &mut Context<Self>) {
        orbist_trace::event!("desktop.device_settings_retry");
        self.scope.error = None;
        self.scope.write_failed = false;
        self.read_device(cx);
    }

    pub(super) fn remote_only_unavailable(&self) -> bool {
        orbist_trace::skip!("Checks whether the current page lacks remote editing support");
        self.scope.node.is_some()
            && matches!(
                self.pages.tab,
                SettingsTab::Models | SettingsTab::Limits | SettingsTab::Usage
            )
    }

    pub(super) fn remote_scope(&self) -> bool {
        orbist_trace::skip!("Guard against displaying local forms under a remote name");
        self.scope.node.is_some() && !title(self).is_empty()
    }

    fn choices(&self) -> Vec<Choice> {
        orbist_trace::skip!("Snapshot enrolled computers by stable identity");
        let fleet = self.sources().fleet();
        let mut choices = vec![Choice {
            node: None,
            name: fleet
                .home_device
                .map_or_else(|| tr!("This computer").into(), |(_, name)| name),
            online: true,
        }];
        choices.extend(
            fleet
                .devices
                .into_iter()
                .filter(|d| d.role.runs_work())
                .map(|d| Choice {
                    node: Some(d.node),
                    name: d.name,
                    online: d.online,
                }),
        );
        choices
    }

    pub(super) fn refresh_device(&mut self, cx: &mut Context<Self>) {
        orbist_trace::skip!("Throttle read-only status refreshes while Settings is open");
        if title(self).is_empty()
            || self.scope.busy
            || self
                .scope
                .checked
                .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.read_device(cx);
    }

    fn read_device(&mut self, cx: &mut Context<Self>) {
        orbist_trace::skip!("Read selected device without changing selection");
        self.device_call(
            LocalRequest::DeviceConfig {
                device: self.scope.node.clone(),
            },
            cx,
        );
    }

    fn device_call(&mut self, request: LocalRequest, cx: &mut Context<Self>) {
        let write = !matches!(request, LocalRequest::DeviceConfig { .. });
        orbist_trace::event!("desktop.device_settings","write":write);
        self.scope.checked = Some(Instant::now());
        self.scope.generation += 1;
        let generation = self.scope.generation;
        let Some(reply) = self.sources().device_request(request) else {
            if write || !self.scope.write_failed {
                self.scope.error = Some("unsupported".into());
            }
            self.scope.write_failed |= write;
            self.scope.config = None;
            cx.notify();
            return;
        };
        self.scope.busy = true;
        let task = cx.background_spawn(async move {
            match reply.recv_timeout(Duration::from_secs(10)) {
                Ok(Ok(LocalReply::Output(view))) => {
                    serde_json::from_value::<DeviceSettings>(view["revision"].clone())
                        .map(|config| (config, view))
                        .map_err(|_| "unsupported".to_owned())
                }
                Ok(Err(reason)) => Err(reason),
                _ => Err("Device unavailable".into()),
            }
        });
        cx.spawn(async move |shell, cx| {
            let result = task.await;
            let _updated = shell.update(cx, |shell, cx| {
                if shell.scope.generation != generation {
                    return;
                }
                shell.scope.busy = false;
                match result {
                    Ok((config, view)) => {
                        shell.scope.config = Some(config);
                        shell.scope.view = view;
                        if write || !shell.scope.write_failed {
                            shell.scope.error = None;
                            shell.scope.write_failed = false;
                        }
                    }
                    Err(reason) => {
                        shell.scope.config = None;
                        if write || !shell.scope.write_failed {
                            shell.scope.error = Some(reason);
                        }
                        shell.scope.write_failed |= write;
                        if write {
                            shell.read_device(cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn reset_to_shared(&mut self, key: SettingKey, cx: &mut Context<Self>) {
        orbist_trace::skip!("device_call traces the submitted reset edit");
        if self.scope.busy {
            return;
        }
        let Some(default) = shared_default(key) else {
            return;
        };
        let Some(config) = self.scope.config.as_mut() else {
            return;
        };
        let base_revision = config.desired;
        config.desired += 1;
        self.scope.view["settings"][format!("{key:?}")]["desired"] =
            Value::String(format!("{default:?}"));
        self.scope.error = None;
        self.scope.write_failed = false;
        self.device_call(
            LocalRequest::SetDeviceSetting {
                device: self.scope.node.clone(),
                key,
                value: default,
                base_revision,
            },
            cx,
        );
    }

    fn toggle_device(&mut self, key: SettingKey, cx: &mut Context<Self>) {
        orbist_trace::skip!("device_call traces the submitted edit");
        if self.scope.busy {
            return;
        }
        let Some(config) = self.scope.config.as_mut() else {
            return;
        };
        let references = &self.scope.view["references"];
        let row = &self.scope.view["settings"][format!("{key:?}")];
        let Some(current) = row["desired"].as_str().or_else(|| row["value"].as_str()) else {
            return;
        };
        let Some(value) = next_value(key, current, references) else {
            return;
        };
        let base_revision = config.desired;
        config.desired += 1;
        self.scope.view["settings"][format!("{key:?}")]["desired"] =
            Value::String(format!("{value:?}"));
        self.scope.error = None;
        self.scope.write_failed = false;
        self.device_call(
            LocalRequest::SetDeviceSetting {
                device: self.scope.node.clone(),
                key,
                value,
                base_revision,
            },
            cx,
        );
    }
}

fn next_value(key: SettingKey, current: &str, references: &Value) -> Option<SettingValue> {
    orbist_trace::skip!("Cycle only through available choices on the selected device");
    let choices = key.choices();
    let start = choices
        .iter()
        .position(|v| format!("{v:?}") == current || (*v == SettingValue::Two && current == "2"))
        .map_or(1, |index| index + 1);
    choices
        .iter()
        .copied()
        .cycle()
        .skip(start)
        .take(choices.len())
        .find(|v| {
            key != SettingKey::Reference
                || (*v == SettingValue::Automatic || references[format!("{v:?}")] == true)
                    && format!("{v:?}") != current
        })
}

pub(super) fn picker(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    orbist_trace::skip!("Render compact computer picker on the On-<computer> group header");
    if title(shell).is_empty() {
        return None;
    }
    let choices = shell.choices();
    if choices.len() < 2 {
        return None;
    }
    let selected = choices.iter().find(|d| d.node == shell.scope.node);
    let name = selected.map_or(tr!("unavailable"), |d| d.name.as_str());
    let online = selected.is_some_and(|d| d.online);
    let state = if online { "" } else { tr!("Offline") };
    Some(
        div()
            .relative()
            .flex_none()
            .child(
                button("device-scope", tr!("Device"))
                    .aria_label(if online {
                        tr!("Device: {label}", label = name)
                    } else {
                        tr!("Device: {label} · Offline", label = name)
                    })
                    .aria_expanded(shell.scope.menu)
                    .focusable()
                    .tab_stop(true)
                    .focus(|style| style.border_2().border_color(theme::accent()))
                    .on_action(cx.listener(|shell, _: &super::Open, _, cx| {
                        shell.scope.menu = !shell.scope.menu;
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .p(px(4.))
                    .gap(px(6.))
                    .child(dot(
                        if online {
                            theme::accent()
                        } else {
                            theme::muted()
                        },
                        7.,
                    ))
                    .child(if state.is_empty() {
                        format!("{name} ▾")
                    } else {
                        tr!("{name}  {state} ▾", name = name, state = state)
                    })
                    .on_click(cx.listener(|shell, _, _, cx| {
                        shell.scope.menu = !shell.scope.menu;
                        cx.notify();
                    })),
            )
            .children(shell.scope.menu.then(|| popover_menu(shell, cx)))
            .into_any_element(),
    )
}

fn popover_menu(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render anchored keyboard-accessible device popover without shifting layout");
    div()
        .absolute()
        .top(px(32.0))
        .right(px(0.0))
        .min_w(px(180.0))
        .flex()
        .flex_col()
        .items_start()
        .p(px(6.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(theme::hairline_strong())
        .bg(theme::raised())
        .children(shell.choices().into_iter().enumerate().map(|(index, d)| {
            let label = if d.online {
                d.name
            } else {
                tr!("{name} · Offline", name = d.name)
            };
            let node = d.node;
            let action_node = node.clone();
            button(
                ("choose-device", index),
                tr!("Device: {label}", label = label),
            )
            .w_full()
            .justify_start()
            .p(px(6.))
            .child(label)
            .focusable()
            .tab_stop(true)
            .focus(|style| style.border_2().border_color(theme::accent()))
            .on_action(cx.listener(move |shell, _: &super::Open, window, cx| {
                shell.select_scoped_device(action_node.clone(), window, cx);
                cx.stop_propagation();
            }))
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.select_scoped_device(node.clone(), window, cx);
            }))
        }))
        .into_any_element()
}

pub(super) fn menu(_shell: &Shell, _cx: &mut Context<Shell>) -> Option<AnyElement> {
    orbist_trace::skip!("Popover is anchored directly to the On-<computer> group header");
    None
}

fn unavailable_page(body: gpui::Div, device: &Choice, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render the local device fallback");
    let message = tr!(
        "This page is unavailable on {name}. Choose this computer to continue.",
        name = device.name
    );
    body.children((!device.online).then(|| div().child(tr!("Offline"))))
        .child(control("remote-unavailable", Role::Label, message.clone()).child(message))
        .child(
            button("choose-local-page", tr!("Choose this computer"))
                .child(tr!("Choose this computer"))
                .focusable()
                .tab_stop(true)
                .focus(|style| style.border_2().border_color(theme::accent()))
                .on_action(cx.listener(|shell, _: &super::Open, window, cx| {
                    shell.select_scoped_device(None, window, cx);
                    cx.stop_propagation();
                }))
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.select_scoped_device(None, window, cx);
                })),
        )
        .into_any_element()
}

pub(super) fn banner(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    orbist_trace::skip!("Display resolved rows without exposing local editors on another computer");
    if title(shell).is_empty() {
        return None;
    }
    let choices = shell.choices();
    if choices.len() < 2
        && shell.scope.node.is_none()
        && (shell.pages.tab == SettingsTab::Intelligence
            || (shell.scope.error.is_none()
                && (shell.scope.config.is_none()
                    || matches!(
                        shell.pages.tab,
                        SettingsTab::Models | SettingsTab::Limits | SettingsTab::Usage
                    ))))
    {
        return None;
    }
    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(8.))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::surface());
    let Some(device) = choices.iter().find(|d| d.node == shell.scope.node) else {
        return Some(
            body.child(tr!("Device unavailable · no longer available"))
                .child(
                    button("reset-device", tr!("Choose this computer"))
                        .child(tr!("Choose this computer"))
                        .focusable()
                        .tab_stop(true)
                        .focus(|style| style.border_2().border_color(theme::accent()))
                        .on_action(cx.listener(|shell, _: &super::Open, window, cx| {
                            shell.select_scoped_device(None, window, cx);
                            cx.stop_propagation();
                        }))
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.select_scoped_device(None, window, cx);
                        })),
                )
                .into_any_element(),
        );
    };
    let name = &device.name;
    let heading = if choices.len() < 2 {
        tr!("On this computer").to_owned()
    } else {
        tr!("On {name}", name = name)
    };
    body = body.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                control("device-scope-heading", Role::Heading, heading.clone())
                    .text_color(theme::muted())
                    .child(heading),
            )
            .children(picker(shell, cx)),
    );
    if let Some(message) = &shell.scope.error {
        let message = label_for(message);
        body = body
            .child(control("device-error", Role::Alert, message).child(message))
            .child(
                button("retry-device-settings", tr!("Retry"))
                    .child(tr!("Retry"))
                    .focusable()
                    .tab_stop(true)
                    .focus(|style| style.border_2().border_color(theme::accent()))
                    .on_action(cx.listener(|shell, _: &super::Open, _, cx| {
                        shell.retry_device_settings(cx);
                        cx.stop_propagation();
                    }))
                    .on_click(cx.listener(|shell, _, _, cx| shell.retry_device_settings(cx))),
            );
    }
    if device.node.is_some()
        && matches!(
            shell.pages.tab,
            SettingsTab::Models | SettingsTab::Limits | SettingsTab::Usage
        )
    {
        return Some(unavailable_page(body, device, cx));
    }
    let Some(config) = &shell.scope.config else {
        if shell.scope.error.is_none() {
            body = body.child(tr!("Loading device settings…"));
        }
        return Some(body.into_any_element());
    };
    body = health(body, shell.pages.tab, &shell.scope.view, device, config);
    if config.failed {
        body = body.child(tr!("Install failed · review settings"));
    } else if config.pending() {
        body = body.child(if device.online {
            tr!("Pending rev {revision}", revision = config.desired)
        } else {
            tr!(
                "Pending rev {revision} · applies when {name} reconnects",
                revision = config.desired,
                name = name
            )
        });
    }
    Some(rows(shell, device, body, cx).into_any_element())
}

fn health(
    mut body: gpui::Div,
    tab: SettingsTab,
    view: &Value,
    device: &Choice,
    config: &DeviceSettings,
) -> gpui::Div {
    orbist_trace::skip!("Display health only for the selected computer");
    let contact = view["last_contact_ms"].as_u64().map(|last| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .saturating_sub(last / 1000)
    });
    if tab == SettingsTab::Observe {
        let state = if device.online {
            tr!("Online")
        } else {
            tr!("Offline")
        };
        let revision = tr!(
            "rev {applied}/{desired}",
            applied = config.applied,
            desired = config.desired
        );
        let status = format!("{state} · {revision}");
        body = body.child(control("device-status", Role::Label, status.clone()).child(status));
        if let Some(free) = view["free_mib"].as_u64() {
            body = body.child(tr!("{free} MiB free", free = free));
        }
        if device.online {
            body = body.child(contact.map_or_else(
                || format!("{} · {}", tr!("Last contact"), tr!("unknown")),
                |seconds| tr!("Last contact · {seconds}s ago", seconds = seconds),
            ));
        }
    }
    if !device.online {
        body = body.child(contact.map_or_else(
            || tr!("Offline · stale rev {revision}", revision = config.applied),
            |seconds| {
                tr!(
                    "Offline · stale rev {revision} · last contact {seconds}s ago",
                    revision = config.applied,
                    seconds = seconds
                )
            },
        ));
    }
    body
}

fn scoped_keys(tab: SettingsTab, remote: bool) -> &'static [SettingKey] {
    orbist_trace::skip!("List visible device settings");
    match tab {
        SettingsTab::Routing if remote => {
            &[SettingKey::Preset, SettingKey::Cap, SettingKey::Routing]
        }
        SettingsTab::Routing => &[SettingKey::Preset, SettingKey::Cap],
        SettingsTab::Projects => &[SettingKey::Permission],
        SettingsTab::Integrations => &[SettingKey::Mcp],
        SettingsTab::Observe => &[SettingKey::Diagnostics],
        SettingsTab::Secrets => &[SettingKey::Reference],
        _ => &[],
    }
}

fn rows(shell: &Shell, device: &Choice, mut body: gpui::Div, cx: &mut Context<Shell>) -> gpui::Div {
    orbist_trace::skip!("Render only allowlisted fields on the selected page");
    let view = &shell.scope.view;
    let name = &device.name;
    for &key in scoped_keys(shell.pages.tab, device.node.is_some()) {
        let row = &view["settings"][format!("{key:?}")];
        let (Some(value), Some(source)) = (row["value"].as_str(), row["winner"].as_str()) else {
            body = body.child(tr!("unsupported"));
            continue;
        };
        let limit = row["policy_limit"]
            .as_str()
            .map_or_else(String::new, |limit| tr!(" · limit {limit}", limit = limit));
        let desired = row["desired"].as_str().map_or_else(String::new, |desired| {
            tr!(
                " · desired {desired}",
                desired = setting_label(key, desired)
            )
        });
        let label = tr!(
            "{key}: {value}",
            key = key_label(key),
            value = if key == SettingKey::Cap {
                value
            } else {
                setting_label(key, value)
            }
        );
        let detail = tr!(
            "{label} · {source}{limit}{desired}",
            label = label,
            source = label_for(source),
            limit = limit,
            desired = desired
        );
        let id = ("device-row", key as usize);
        let current = row["desired"].as_str().unwrap_or(value);
        let overridden = scope_of_setting(key) == SettingScope::SharedWithOverride
            && (row["desired"].is_string()
                || row["winner"]
                    .as_str()
                    .is_some_and(|w| w != "Default" && w != "default"));
        let mut line = div().flex().items_center().justify_between().gap(px(8.));
        if next_value(key, current, &view["references"]).is_none() {
            line = line.child(control(id, Role::Label, label).child(detail));
        } else {
            line = line.child(
                button(id, label)
                    .flex_1()
                    .justify_start()
                    .p(px(6.))
                    .child(detail)
                    .focusable()
                    .tab_stop(true)
                    .focus(|style| style.border_2().border_color(theme::accent()))
                    .on_action(cx.listener(move |shell, _: &super::Open, _, cx| {
                        shell.toggle_device(key, cx);
                        cx.stop_propagation();
                    }))
                    .on_click(cx.listener(move |shell, _, _, cx| shell.toggle_device(key, cx))),
            );
        }
        if overridden
            && shared_default(key).is_some_and(|def| format!("{def:?}") != current)
        {
            line = line.child(
                button(("reset-shared", key as usize), tr!("Reset to shared"))
                    .p(px(4.))
                    .text_color(theme::muted())
                    .child(tr!("Reset to shared"))
                    .focusable()
                    .tab_stop(true)
                    .focus(|style| style.border_2().border_color(theme::accent()))
                    .on_action(cx.listener(move |shell, _: &super::Open, _, cx| {
                        shell.reset_to_shared(key, cx);
                        cx.stop_propagation();
                    }))
                    .on_click(cx.listener(move |shell, _, _, cx| shell.reset_to_shared(key, cx))),
            );
        }
        body = body.child(line);
    }
    if shell.pages.tab == SettingsTab::Secrets {
        return reference_list(body, view);
    }
    if shell.pages.tab == SettingsTab::Intelligence
        && let Some(node) = device.node.clone().filter(|_| device.online)
    {
        let label = tr!("Sign in on {name}", name = name);
        let action_node = node.clone();
        body = body.child(
            button("device-login", label.clone())
                .child(tr!("Codex · {label}", label = label))
                .focusable()
                .tab_stop(true)
                .focus(|style| style.border_2().border_color(theme::accent()))
                .on_action(cx.listener(move |shell, _: &super::Open, _, cx| {
                    shell.device_call(
                        LocalRequest::DeviceSignIn {
                            device: action_node.clone(),
                        },
                        cx,
                    );
                    cx.stop_propagation();
                }))
                .on_click(cx.listener(move |shell, _, _, cx| {
                    shell.device_call(
                        LocalRequest::DeviceSignIn {
                            device: node.clone(),
                        },
                        cx,
                    );
                })),
        );
        if let Some(status) = view["sign_in"].as_str() {
            body = body.child(label_for(status));
        }
    }
    body
}

fn reference_list(mut body: gpui::Div, view: &Value) -> gpui::Div {
    orbist_trace::skip!("Show public reference names and presence flags only");
    for value in SettingKey::Reference.choices() {
        if *value == SettingValue::Automatic {
            continue;
        }
        let key = format!("{value:?}");
        if let Some(available) = view["references"][key.as_str()].as_bool() {
            let label = tr!(
                "{key}: {value}",
                key = setting_label(SettingKey::Reference, &key),
                value = if available {
                    tr!("Available")
                } else {
                    tr!("Missing")
                }
            );
            body = body.child(
                control(
                    ("device-reference", *value as usize),
                    Role::Label,
                    label.clone(),
                )
                .child(label),
            );
        }
    }
    body
}

fn key_label(key: SettingKey) -> &'static str {
    orbist_trace::skip!("Translate machine controls");
    match key {
        SettingKey::Routing => tr!("Routing"),
        SettingKey::Permission => tr!("Tool permission"),
        SettingKey::Mcp => tr!("MCP"),
        SettingKey::Diagnostics => tr!("Health readings in trace"),
        SettingKey::Reference => tr!("Credential reference"),
        SettingKey::Preset => tr!("Preset"),
        SettingKey::Cap => tr!("Cap"),
    }
}

fn setting_label(key: SettingKey, value: &str) -> &'static str {
    orbist_trace::skip!("Only known machine values and preset overrides are displayed");
    let Some(choice) = key.choices().iter().find(|v| format!("{v:?}") == value) else {
        return label_for(value);
    };
    match choice {
        SettingValue::Automatic => tr!("Automatic"),
        SettingValue::ExplicitOnly => tr!("Explicit only"),
        SettingValue::Inherit => tr!("Inherit"),
        SettingValue::Ask => tr!("Ask before tools"),
        SettingValue::Configured => tr!("Configured servers"),
        SettingValue::Disabled => tr!("Disabled"),
        SettingValue::Normal => tr!("Normal"),
        SettingValue::Quiet => tr!("Quiet"),
        SettingValue::SystemCodex => tr!("Codex"),
        SettingValue::SystemClaude => tr!("Claude"),
        SettingValue::SystemAgy => tr!("Antigravity"),
        SettingValue::Kimi => tr!("Kimi Code"),
        SettingValue::OpenRouter => tr!("OpenRouter"),
        SettingValue::Grok => tr!("Grok"),
        SettingValue::Balanced => tr!("Balanced"),
        SettingValue::Background => tr!("Background"),
        SettingValue::One => tr!("One"),
        SettingValue::Two => tr!("Two"),
    }
}

fn label_for(value: &str) -> &'static str {
    orbist_trace::skip!("Only known device labels and safe errors are displayed");
    match value {
        "Machine policy" => tr!("Machine policy"),
        "Worker capacity" => tr!("Worker capacity"),
        "Load recommendation" => tr!("Load recommendation"),
        "Default" => tr!("Default"),
        "Device" => tr!("Device"),
        "Participation" => tr!("Participation"),
        "Dedicated" => tr!("Dedicated"),
        "Paused" => tr!("Paused"),
        "Waiting" => tr!("Waiting"),
        "Offline" => tr!("Offline"),
        "Failed" => tr!("Failed"),
        "unsupported" => tr!("unsupported"),
        "Device unavailable · no longer available" => {
            tr!("Device unavailable · no longer available")
        }
        "Complete the device prompt on that computer" => {
            tr!("Complete the device prompt on that computer")
        }
        "Signed in" => tr!("Signed in"),
        "Device busy" => tr!("Device busy"),
        "Edited elsewhere — review" => tr!("Edited elsewhere — review"),
        _ => tr!("Device unavailable"),
    }
}

#[cfg(test)]
mod tests {
    use super::{SettingKey, SettingValue, Value, next_value};

    #[test]
    fn every_setting_key_has_exactly_one_registered_scope() {
        use std::collections::BTreeSet;
        let mut seen = BTreeSet::new();
        for entry in super::SETTING_SCOPES {
            assert!(
                seen.insert(entry.key),
                "duplicate scope entry for {}",
                entry.key
            );
        }
        for key in [
            SettingKey::Routing,
            SettingKey::Permission,
            SettingKey::Mcp,
            SettingKey::Diagnostics,
            SettingKey::Reference,
            SettingKey::Preset,
            SettingKey::Cap,
        ] {
            let name = format!("{key:?}");
            assert!(
                seen.contains(name.as_str()),
                "SettingKey::{name} missing from ADR 0019 scope registry"
            );
        }
    }

    #[test]
    fn references_skip_absent_or_missing_credentials_and_wrap_to_automatic() {
        orbist_trace::skip!("Exercise presence flags without accessing credentials");
        let references = serde_json::json!({
            format!("{:?}", SettingValue::SystemCodex): false,
            format!("{:?}", SettingValue::SystemClaude): true,
        });
        let next = |value| next_value(SettingKey::Reference, &format!("{value:?}"), &references);
        assert_eq!(
            next(SettingValue::Automatic),
            Some(SettingValue::SystemClaude)
        );
        assert_eq!(
            next(SettingValue::SystemClaude),
            Some(SettingValue::Automatic)
        );
        assert_eq!(
            next_value(SettingKey::Reference, "Automatic", &Value::Null),
            None
        );
    }
}

#[cfg(test)]
mod credential_tests {
    use super::*;
    use crate::{
        fixture::FixtureWorkspace,
        ui::{self, Motion},
    };
    use std::rc::Rc;

    #[gpui::test]
    fn target_change_clears_secret_drafts(cx: &mut gpui::TestAppContext) {
        orbist_trace::skip!("Exercise draft isolation with fixture credentials");
        cx.update(ui::init);
        let (shell, cx) = cx.add_window_view(|window, cx| {
            Shell::new(
                Rc::new(FixtureWorkspace::sample()),
                Motion::Frozen(0.0),
                window,
                cx,
            )
        });
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                for field in [
                    &shell.forms.api_key,
                    &shell.forms.secret_value,
                    &shell.forms.search_api_key,
                ] {
                    field.update(cx, |input, cx| input.set_value("sample-key", window, cx));
                }
                shell.clear_scoped_secrets(window, cx);
                for field in [
                    &shell.forms.api_key,
                    &shell.forms.secret_value,
                    &shell.forms.search_api_key,
                ] {
                    assert!(field.read(cx).value().is_empty());
                }
            });
        });
    }
}
