use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use orbist_engine::desktop::RulePlacement;

use super::super::Shell;
use super::super::common::mark;
use super::super::common::{control, dot, heading, icon, keycap, mono, size_of};
use super::{
    Head, act, card, divided, dropdown, field, item, label, outline, row, section, switch, tile,
    titled,
};
use crate::cues::{Cue, RuleState};
use crate::pages::{Intent, PageState, RuleDraftState, SettingsTab};
use crate::sources::{FREQUENCIES, Rule};
use crate::theme;

fn time_zone_picker(
    shell: &Shell,
    index: usize,
    current: &str,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders searchable IANA time zone picker with current UTC offsets");
    let name = tr!("Time zone");
    let open = state.menu.as_deref() == Some(name);
    let popup = open.then(|| {
        let query = shell.forms.zone_search.read(cx).value().to_string();
        let (system_zone, _) = shell.sources().system_time_zone();
        let options = orbist_engine::desktop::time_zone_options(
            &system_zone,
            crate::sources::fleet_time(),
            &query,
        );
        let list: Vec<AnyElement> = if options.is_empty() {
            vec![
                div()
                    .px(px(10.0))
                    .py(px(8.0))
                    .text_size(size_of(12.5))
                    .text_color(theme::quiet())
                    .child(tr!("No matching time zones"))
                    .into_any_element(),
            ]
        } else {
            options
                .into_iter()
                .map(|(zone, display)| {
                    let glyph = if zone == current { "check" } else { "dots" };
                    item(
                        tr!("{name} option: {option}", name = name, option = zone),
                        glyph,
                        display,
                        Intent::SetRule(index, crate::sources::RuleChoice::Zone(zone)),
                        cx,
                    )
                    .into_any_element()
                })
                .collect()
        };
        gpui::deferred(
            card()
                .absolute()
                .top_full()
                .mt(px(4.0))
                .right_0()
                .w(px(360.0))
                .p(px(6.0))
                .gap(px(6.0))
                .bg(theme::raised())
                .border_color(theme::hairline_strong())
                .occlude()
                .child(field(tr!("Search time zones"), &shell.forms.zone_search))
                .child(
                    div()
                        .id("automation-time-zone-list")
                        .flex()
                        .flex_col()
                        .max_h(px(260.0))
                        .overflow_y_scroll()
                        .children(list),
                ),
        )
        .into_any_element()
    });
    div()
        .relative()
        .min_w_0()
        .max_w_full()
        .child(
            act(
                format!("{name}: {current}"),
                Intent::Menu(name.to_owned()),
                cx,
            )
            .min_h(px(30.0))
            .min_w_0()
            .max_w_full()
            .px(px(12.0))
            .gap(px(8.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(theme::hairline_strong())
            .font_family(theme::mono())
            .text_size(size_of(12.5))
            .child(div().min_w_0().child(current.to_owned()))
            .child(icon("down", 12.0, theme::quiet())),
        )
        .children(popup)
        .into_any_element()
}

fn state_dot(rule: &Rule) -> AnyElement {
    let (state, color) = match rule.state() {
        "On" => (RuleState::On, theme::accent()),
        "Draft" => (RuleState::Draft, theme::quiet()),
        "Paused" => (RuleState::Paused, theme::idle()),
        _ => (RuleState::Changed, theme::ember()),
    };
    mark(Cue::rule(state), color, 8.0)
}

fn pill(text: &str) -> AnyElement {
    mono(text.to_owned(), 11.5)
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(theme::hairline())
        .text_color(theme::muted())
        .into_any_element()
}

fn is_invalid_schedule(rule: &Rule) -> bool {
    orbist_trace::skip!("Pure check for scheduled rule with no valid upcoming occurrences");
    if !rule.when.starts_with("every ") {
        return false;
    }
    let temp = orbist_engine::desktop::Rule {
        id: 0,
        name: String::new(),
        project: None,
        when: rule.when.clone(),
        what: rule.what.clone(),
        only_if: rule.only_if.clone(),
        minutes: rule.minutes,
        zone: rule.zone.clone(),
        approved: None,
        placement: rule.placement.clone(),
        fallback_to_auto: rule.fallback_to_auto,
    };
    orbist_engine::desktop::next_runs(&temp, crate::sources::fleet_time(), 1).is_empty()
}

fn entry(index: usize, rule: &Rule, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render localized automation labels that wrap to fit the column");
    let on = rule.state() == "On";
    let when = if rule.state() == "Draft" && rule.name != "Morning review" {
        tr!("Draft").to_owned()
    } else {
        rule.next_run.clone()
    };
    let spoken = format!(
        "{}: {}, {}, {}",
        rule.name,
        rule.project,
        rule.next_run,
        crate::locale::shown(rule.state())
    );
    let open = act(
        tr!("{a0}: Open", a0 = rule.name),
        Intent::Open(SettingsTab::AutomationRule(index)),
        cx,
    )
    .size(px(24.0))
    .child(icon("chevron", 12.0, theme::quiet()));
    row(spoken)
        .child(tile(
            rule.icon,
            if on { theme::accent() } else { theme::quiet() },
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(150.0))
                .text_size(size_of(14.0))
                .text_color(if on { theme::text() } else { theme::muted() })
                .child(rule.name.clone()),
        )
        .child(pill(&rule.project))
        .child(
            mono(when, 12.0)
                .w(px(120.0))
                .flex_none()
                .text_color(theme::quiet()),
        )
        .child(state_dot(rule))
        .child(open)
        .into_any_element()
}

fn kept(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let processes = shell.sources().processes();
    if processes.is_empty() {
        return None;
    }
    let rows: Vec<_> = processes
        .into_iter()
        .map(|process| {
            row(format!(
                "{}: {}, {}",
                process.name, process.checked, process.computer
            ))
            .child(icon("terminal", 16.0, theme::quiet()))
            .child(titled(process.name.clone(), process.checked.clone()))
            .child(pill(&process.computer))
            .child(outline(
                tr!("{a0}: Check", a0 = process.name),
                tr!("Check"),
                Intent::CheckProcess(process.name.clone()),
                cx,
            ))
            .child(
                outline(
                    tr!("{a0}: Remove", a0 = process.name),
                    tr!("Remove"),
                    Intent::RemoveProcess(process.name),
                    cx,
                )
                .border_color(theme::danger_edge())
                .text_color(theme::lava()),
            )
            .into_any_element()
        })
        .collect();
    Some(section(tr!("Kept running"), divided(rows)))
}

fn heavy_section(shell: &Shell) -> Option<AnyElement> {
    orbist_trace::skip!("Pure render of heavy command allowlist, host load, and hook outcome");
    let heavy = shell.sources().heavy_summary()?;
    let load = tr!(
        "CPU {cpu}% · {ram} MiB",
        cpu = heavy.cpu_percent,
        ram = heavy.ram_mib
    );
    let allowed = if heavy.allowlist.is_empty() {
        tr!("None configured").to_owned()
    } else {
        heavy.allowlist.join(", ")
    };
    let mut rows = vec![
        row(format!("{}: {load}", tr!("Host load")))
            .child(icon("terminal", 16.0, theme::quiet()))
            .child(titled(tr!("Host load"), load))
            .into_any_element(),
        row(format!("{}: {allowed}", tr!("Allowed commands")))
            .child(icon("shield", 16.0, theme::quiet()))
            .child(titled(tr!("Allowed commands"), allowed))
            .into_any_element(),
    ];
    if heavy.last_command.is_some() || heavy.hook_failure.is_some() {
        let outcome = match (&heavy.hook_failure, heavy.last_succeeded) {
            (Some(failure), _) => tr!("Hook: {failure}", failure = failure),
            (None, Some(true)) => tr!("Succeeded").to_owned(),
            (None, Some(false)) => tr!("Failed").to_owned(),
            (None, None) => tr!("Vetoed").to_owned(),
        };
        let command = heavy
            .last_command
            .unwrap_or_else(|| tr!("Last heavy task").to_owned());
        let color = if heavy.hook_failure.is_some() || heavy.last_succeeded == Some(false) {
            theme::lava()
        } else {
            theme::quiet()
        };
        rows.push(
            row(format!("{command}: {outcome}"))
                .child(icon("alert", 16.0, color))
                .child(titled(command, outcome))
                .into_any_element(),
        );
    }
    Some(section(tr!("Heavy tasks"), divided(rows)))
}

fn service_section(
    shell: &Shell,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    orbist_trace::skip!("Pure render of macOS background service reporting and confirmation");
    let service = shell.sources().background_service()?;
    if !service.supported {
        return None;
    }
    let note = match service.authorized {
        None => tr!("macOS has not confirmed permission yet"),
        Some(false) => tr!("macOS denied permission to restart fseventsd"),
        Some(true) => tr!("fseventsd background indexing can be restarted on macOS"),
    };
    let detail = service
        .last_action
        .map_or_else(|| note.to_owned(), |last| format!("{note} · {last}"));
    let mut rows = Vec::new();
    let mut entry = row(format!("{}: {detail}", tr!("macOS fseventsd")))
        .child(icon("shield", 16.0, theme::quiet()))
        .child(titled(tr!("macOS fseventsd"), detail));
    if !state.confirming_fsevents {
        entry = entry.child(outline(
            tr!("Restart fseventsd"),
            tr!("Restart fseventsd"),
            Intent::PromptFsevents,
            cx,
        ));
    }
    rows.push(entry.into_any_element());
    if state.confirming_fsevents {
        rows.push(
            row(tr!("Restart fseventsd on this Mac?").to_owned())
                .child(icon("alert", 16.0, theme::ember()))
                .child(
                    div()
                        .flex_1()
                        .text_size(size_of(13.0))
                        .child(tr!("Restart fseventsd on this Mac?")),
                )
                .child(outline(
                    tr!("Cancel"),
                    tr!("Cancel"),
                    Intent::CancelFsevents,
                    cx,
                ))
                .child(
                    outline(
                        tr!("Confirm restart"),
                        tr!("Confirm restart"),
                        Intent::ConfirmFsevents,
                        cx,
                    )
                    .border_color(theme::danger_edge())
                    .text_color(theme::lava()),
                )
                .into_any_element(),
        );
    }
    Some(section(tr!("Background services"), divided(rows)))
}

fn automatic_placement(rule_index: usize, is_auto: bool, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render the placement mode switch");
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(titled(
                    tr!("Auto (let Orbist decide)"),
                    tr!("Independent of Settings device selection"),
                ))
                .child(switch(
                    tr!("Auto (let Orbist decide)"),
                    is_auto,
                    Intent::SetRuleAuto(rule_index, !is_auto),
                    cx,
                )),
        )
        .into_any_element()
}

fn pin_agent(
    index: usize,
    id: &str,
    (driver, account): &(String, Option<String>),
    fallback: bool,
) -> Intent {
    orbist_trace::skip!("Build the selected placement without logging account identifiers");
    Intent::SetRulePlacement(
        index,
        RulePlacement::Pinned {
            device: id.to_owned(),
            harness: driver.clone(),
            account: account.clone(),
            model: None,
        },
        fallback,
    )
}

fn rule_projects(shell: &Shell, index: usize) -> Vec<(String, Intent)> {
    orbist_trace::skip!("Project labels are presentation only");
    shell
        .sources()
        .projects()
        .into_iter()
        .map(|p| {
            (
                p.project.name.clone(),
                Intent::SetRule(
                    index,
                    crate::sources::RuleChoice::Project(p.id, p.project.name),
                ),
            )
        })
        .collect()
}

fn placement_controls(
    shell: &Shell,
    rule_index: usize,
    project: Option<u64>,
    placement: &RulePlacement,
    fallback_to_auto: bool,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Renders Auto vs Pinned rule placement independent of Settings scope");
    let mut content = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(heading(tr!("Runs on")))
        .child(automatic_placement(
            rule_index,
            matches!(placement, RulePlacement::Auto),
            cx,
        ));
    if let RulePlacement::Pinned {
        device,
        harness,
        account,
        ..
    } = placement
    {
        let devices = shell.sources().available_rule_devices(project);
        let selected_device = devices.iter().find(|(id, _, _)| id == device);
        let removed = selected_device.is_none()
            && !shell
                .sources()
                .fleet()
                .workers
                .iter()
                .any(|w| w.id.0 == *device);
        let pin = |id: &str, agent: &(String, Option<String>)| {
            pin_agent(rule_index, id, agent, fallback_to_auto)
        };
        let device_options = devices
            .iter()
            .filter_map(|(id, name, agents)| Some((name.clone(), pin(id, agents.first()?))))
            .collect();
        let label = |driver: &str, account: Option<&String>| {
            account.map_or_else(|| driver.to_owned(), |a| format!("{driver} · {a}"))
        };
        let agent_options = selected_device
            .into_iter()
            .flat_map(|(_, _, agents)| agents)
            .map(|agent| (label(&agent.0, agent.1.as_ref()), pin(device, agent)))
            .collect();
        let device_label = selected_device.map_or(device.as_str(), |(_, name, _)| name.as_str());
        content = content
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.0))
                    .child(dropdown(
                        tr!("Computer"),
                        device_label,
                        device_options,
                        state,
                        cx,
                    ))
                    .child(dropdown(
                        tr!("Agent"),
                        &label(harness, account.as_ref()),
                        agent_options,
                        state,
                        cx,
                    )),
            )
            .when(removed, |el| {
                el.child(
                    div()
                        .text_size(size_of(12.5))
                        .text_color(theme::lava())
                        .child(tr!(
                            "Pinned computer removed: choose another or switch to Auto"
                        )),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(titled(
                        tr!("Use project placement if unavailable"),
                        tr!("Uses the project pin or Auto and records why"),
                    ))
                    .child(switch(
                        tr!("Use project placement if unavailable"),
                        fallback_to_auto,
                        Intent::SetRulePlacement(rule_index, placement.clone(), !fallback_to_auto),
                        cx,
                    )),
            );
    }
    content.into_any_element()
}

fn localize_cause(cause: orbist_engine::desktop::PinnedTargetState) -> String {
    use orbist_engine::desktop::PinnedTargetState as State;
    orbist_trace::skip!("Translates structured rule placement target cause");
    match cause {
        State::Paused => tr!("paused").to_owned(),
        State::Workload => tr!("workload limit").to_owned(),
        State::Offline => tr!("offline").to_owned(),
        State::OutOfQuota => tr!("out of quota").to_owned(),
        State::Unavailable => tr!("agent or account unavailable").to_owned(),
        State::Removed => tr!("removed").to_owned(),
        State::Ready | State::ExplicitOnly => tr!("available").to_owned(),
    }
}

fn localize_reason(reason: &orbist_engine::desktop::RuleReason) -> String {
    use orbist_engine::desktop::RuleReason as Reason;
    orbist_trace::skip!("Translates structured rule placement reason");
    match reason {
        Reason::Auto => tr!("Auto (let Orbist decide)").to_owned(),
        Reason::FollowsProjectPin => tr!("Follows project pin").to_owned(),
        Reason::Pinned {
            device,
            harness,
            explicit_only_override: false,
        } => tr!(
            "Pinned to {target}",
            target = format!("{device} ({harness})")
        ),
        Reason::Pinned {
            device,
            harness,
            explicit_only_override: true,
        } => tr!(
            "Pinned to {device} ({harness}, explicit-only allowed)",
            device = device,
            harness = harness
        ),
        Reason::PinnedRemoved => {
            tr!("Pinned computer removed: choose another or switch to Auto").to_owned()
        }
        Reason::Waiting { device, cause } => tr!(
            "Waiting for {device}: {cause}",
            device = device,
            cause = localize_cause(*cause)
        ),
        Reason::FellBackToAuto { device, cause } => tr!(
            "Fell back to Auto: {device} {cause}",
            device = device,
            cause = localize_cause(*cause)
        ),
        Reason::FellBackToProject { device, cause } => tr!(
            "Fell back to project placement: {device} {cause}",
            device = device,
            cause = localize_cause(*cause)
        ),
        Reason::ProjectMissing => tr!("Project missing. Choose another project.").to_owned(),
        Reason::DeclarationChanged => {
            tr!("Rule file changed. Restore the approved text.").to_owned()
        }
        Reason::UnsupportedActions => tr!("Edit unsupported actions in Requires").to_owned(),
        Reason::CannotVerifyPlacement => tr!("Could not verify placement").to_owned(),
    }
}

pub fn localize_history_note(entry: &crate::sources::RuleHistoryEntry) -> String {
    orbist_trace::skip!("Translates structured or legacy automation history notes");
    let reason = entry
        .reason
        .clone()
        .or_else(|| orbist_engine::desktop::RuleReason::parse_legacy(&entry.note));
    let note = reason
        .as_ref()
        .map_or_else(|| entry.note.clone(), localize_reason);
    if entry.missed {
        format!("{} · {note}", tr!("Missed"))
    } else if entry.retryable {
        if matches!(
            reason,
            Some(orbist_engine::desktop::RuleReason::Waiting { .. })
        ) {
            note
        } else {
            format!("{} · {note}", tr!("Waiting"))
        }
    } else if entry.failed {
        format!("{} · {note}", tr!("Failed"))
    } else {
        note
    }
}

fn localize_warning(
    code: orbist_engine::desktop::RuleWarning,
    sim: &orbist_engine::desktop::RuleSimulation,
) -> String {
    use orbist_engine::desktop::RuleWarning as Warning;
    orbist_trace::skip!("Translates structured rule simulation warning");
    match code {
        Warning::InvalidSchedule => tr!("Schedule is invalid — no upcoming runs found.").to_owned(),
        Warning::UnsupportedActions => {
            tr!("Required actions are not supported on the target.").to_owned()
        }
        Warning::SimulationOffline => tr!("Could not contact the service to simulate.").to_owned(),
        Warning::FellBackToAuto | Warning::FellBackToProject => sim
            .reason
            .as_ref()
            .map_or_else(|| sim.placement_summary.clone(), localize_reason),
    }
}

fn simulation_card(sim: &orbist_engine::desktop::RuleSimulation) -> AnyElement {
    orbist_trace::skip!("Renders dry-run rule simulation without side effects");
    let color = if !sim.valid_schedule || sim.held_reason.is_some() {
        theme::lava()
    } else if !sim.warnings.is_empty() || !sim.warning_codes.is_empty() {
        theme::ember()
    } else {
        theme::accent()
    };
    let summary = if let Some(reason) = &sim.reason {
        localize_reason(reason)
    } else if let Some(parsed) =
        orbist_engine::desktop::RuleReason::parse_legacy(&sim.placement_summary)
    {
        localize_reason(&parsed)
    } else {
        match sim.placement_summary.as_str() {
            Rule::AUTO_SUMMARY => tr!("Auto (let Orbist decide)").to_owned(),
            "Follows project pin" => tr!("Follows project pin").to_owned(),
            "Simulation unavailable" => tr!("Simulation unavailable").to_owned(),
            "Pinned computer removed: choose another or switch to Auto" => {
                tr!("Pinned computer removed: choose another or switch to Auto").to_owned()
            }
            text => text.strip_prefix(Rule::PIN_PREFIX).map_or_else(
                || text.to_owned(),
                |target| tr!("Pinned to {target}", target = target),
            ),
        }
    };
    let mut rows = vec![
        row(format!("{}: {summary}", tr!("Placement")))
            .min_h(px(36.0))
            .child(titled(tr!("Placement"), summary))
            .into_any_element(),
        row(format!("{}: {}", tr!("Exact text"), sim.declared))
            .min_h(px(36.0))
            .child(titled(tr!("Exact text"), sim.declared.clone()))
            .into_any_element(),
    ];
    if !sim.next_runs.is_empty() {
        let joined = sim.next_runs.join(", ");
        rows.push(
            row(format!("{}: {joined}", tr!("Upcoming runs")))
                .min_h(px(36.0))
                .child(titled(tr!("Upcoming runs"), joined))
                .into_any_element(),
        );
    }
    if sim.requires_approval {
        rows.push(
            row(tr!("Approval required before running").to_owned())
                .min_h(px(36.0))
                .child(titled(
                    tr!("Approval"),
                    tr!("Requires exact-text approval before running"),
                ))
                .into_any_element(),
        );
    }
    let warnings: Vec<String> = if sim.warning_codes.is_empty() {
        sim.warnings
            .iter()
            .map(|text| {
                orbist_engine::desktop::RuleReason::parse_legacy(text)
                    .map_or_else(|| text.clone(), |reason| localize_reason(&reason))
            })
            .collect()
    } else {
        sim.warning_codes
            .iter()
            .map(|code| localize_warning(*code, sim))
            .collect()
    };
    for warning in warnings {
        rows.push(
            row(warning.clone())
                .min_h(px(36.0))
                .child(icon("alert", 15.0, color))
                .child(
                    div()
                        .flex_1()
                        .text_size(size_of(12.5))
                        .text_color(color)
                        .child(warning),
                )
                .into_any_element(),
        );
    }
    section(tr!("Simulation (no side effects)"), divided(rows))
}

#[allow(clippy::too_many_lines)]
fn draft_editor(
    shell: &Shell,
    draft: &RuleDraftState,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> (Head, Vec<AnyElement>) {
    orbist_trace::skip!("Renders unsaved automation draft editor before writing anything");
    let head = Head::new(
        tr!("New automation"),
        tr!("Nothing is saved until you click Save draft."),
    );
    let project_options = rule_projects(shell, usize::MAX);
    let freq_options: Vec<(String, Intent)> = FREQUENCIES
        .iter()
        .map(|name| {
            (
                crate::locale::shown(name).to_owned(),
                Intent::SetRule(
                    usize::MAX,
                    crate::sources::RuleChoice::Frequency((*name).to_owned()),
                ),
            )
        })
        .collect();
    let when = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(10.0))
        .child(dropdown(
            tr!("Frequency"),
            crate::locale::shown(&draft.frequency),
            freq_options,
            state,
            cx,
        ))
        .child(div().text_color(theme::quiet()).child(tr!("at")))
        .child(field(tr!("Time"), &shell.forms.time).w(px(110.0)))
        .child(time_zone_picker(shell, usize::MAX, &draft.zone, state, cx))
        .into_any_element();
    let form_card = card()
        .p(px(16.0))
        .gap(px(14.0))
        .child(formed(
            tr!("Name"),
            field(tr!("Automation name"), &shell.forms.rule_name)
                .flex_1()
                .into_any_element(),
        ))
        .child(formed(tr!("When"), when))
        .when(draft.zone_fallback, |el| {
            let notice = tr!("Could not determine this computer's time zone; using UTC.");
            el.child(
                label(notice)
                    .text_size(size_of(12.0))
                    .text_color(theme::ember())
                    .child(notice),
            )
        })
        .child(formed(
            tr!("What happens"),
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(field(tr!("What happens"), &shell.forms.what).min_w_0())
                .when_some(draft.what_error.clone(), |el, err| {
                    el.child(
                        label(err.clone())
                            .min_w_0()
                            .text_size(size_of(12.0))
                            .text_color(theme::lava())
                            .child(err),
                    )
                })
                .into_any_element(),
        ))
        .child(formed(
            tr!("Only if"),
            field(tr!("Only if"), &shell.forms.only_if)
                .flex_1()
                .into_any_element(),
        ))
        .child(formed(
            tr!("Project"),
            dropdown(tr!("Project"), &draft.project, project_options, state, cx),
        ))
        .child(div().h(px(1.0)).bg(theme::hairline()))
        .child(placement_controls(
            shell,
            usize::MAX,
            draft.project_id,
            &draft.placement,
            draft.fallback_to_auto,
            state,
            cx,
        ))
        .into_any_element();

    let mut body = Vec::new();
    if let Some(error) = &draft.error {
        let error = if error == "Name is required" {
            tr!("Name is required").to_owned()
        } else {
            error.clone()
        };
        body.push(
            card()
                .border_color(theme::lava())
                .p(px(12.0))
                .child(
                    label(error.clone())
                        .text_size(size_of(13.0))
                        .text_color(theme::lava())
                        .child(error),
                )
                .into_any_element(),
        );
    }
    if draft.phase == crate::pages::DraftPhase::ConfirmDiscard {
        body.push(
            card()
                .border_color(theme::ember())
                .p(px(12.0))
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    label(tr!("Discard draft?"))
                        .text_size(size_of(13.0))
                        .child(tr!("Discard draft?")),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(outline(
                            tr!("Keep editing"),
                            tr!("Keep editing"),
                            Intent::KeepRuleDraft,
                            cx,
                        ))
                        .child(
                            outline(
                                tr!("Discard draft"),
                                tr!("Discard"),
                                Intent::DiscardRuleDraft,
                                cx,
                            )
                            .border_color(theme::danger_edge())
                            .text_color(theme::lava()),
                        ),
                )
                .into_any_element(),
        );
    }
    body.push(form_card);
    if let Some(sim) = &state.rule.simulation {
        body.push(simulation_card(sim));
    }
    let save_label = if draft.phase == crate::pages::DraftPhase::Saving {
        tr!("Saving…")
    } else {
        tr!("Save draft")
    };
    body.push(
        div()
            .flex()
            .flex_wrap()
            .gap(px(10.0))
            .child(outline(
                tr!("Back"),
                tr!("Back"),
                Intent::BackFromRuleDraft,
                cx,
            ))
            .child(outline(
                tr!("Simulate"),
                tr!("Simulate"),
                Intent::SimulateRule(usize::MAX),
                cx,
            ))
            .child(
                act(tr!("Save draft"), Intent::SaveRuleDraft, cx)
                    .h(px(34.0))
                    .px(px(16.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(theme::accent())
                    .bg(theme::accent_fill())
                    .text_size(size_of(13.0))
                    .child(save_label),
            )
            .into_any_element(),
    );
    (head, body)
}

#[allow(clippy::too_many_lines)]
pub fn list(shell: &Shell, state: &PageState, cx: &mut Context<Shell>) -> (Head, Vec<AnyElement>) {
    orbist_trace::skip!("Pure render of Automation settings board; actions dispatch intents");
    if let Some(draft) = &state.rule.draft {
        return draft_editor(shell, draft, state, cx);
    }
    let rules = shell.sources().rules();
    let all_paused = shell.sources().all_paused();
    let mut head = Head::new(
        tr!("Automation"),
        tr!("Work your first mate starts on its own."),
    );
    let pause = if all_paused {
        Intent::ResumeAll
    } else {
        Intent::PauseAll
    };
    head.actions = vec![
        div()
            .text_size(size_of(13.0))
            .text_color(theme::muted())
            .child(tr!("Pause all"))
            .into_any_element(),
        switch(tr!("Pause all"), all_paused, pause, cx),
    ];
    let wanted = shell.forms.search.read(cx).value().to_lowercase();
    let search = field(tr!("Search automations"), &shell.forms.search)
        .flex_1()
        .flex()
        .items_center()
        .gap(px(8.0));
    let new = act(tr!("New automation"), Intent::NewRuleDraft, cx)
        .h(px(34.0))
        .px(px(16.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(theme::accent())
        .bg(theme::accent_fill())
        .text_size(size_of(13.0))
        .child(icon("plus", 13.0, theme::text()))
        .child(tr!("New automation"))
        .child(keycap("N"));

    let mut failed_items = Vec::new();
    let mut upcoming_items = Vec::new();
    for (index, rule) in rules.iter().enumerate() {
        for run in shell.sources().rule_history_entries(index) {
            if run.failed || run.retryable {
                failed_items.push((index, rule.name.clone(), run));
            }
        }
        if rule.state() == "On" {
            upcoming_items.push((index, rule.name.clone(), rule.next_run.clone()));
        }
    }
    let mut body = Vec::new();
    if let Some(notice) = &state.rule.notice {
        body.push(
            card()
                .border_color(theme::accent())
                .p(px(12.0))
                .child(
                    label(notice.clone())
                        .text_size(size_of(13.0))
                        .child(notice.clone()),
                )
                .into_any_element(),
        );
    }
    body.push(
        div()
            .flex()
            .gap(px(10.0))
            .child(search)
            .child(new)
            .into_any_element(),
    );
    if !failed_items.is_empty() || !upcoming_items.is_empty() {
        let mut rows = Vec::new();
        for (index, name, run) in failed_items {
            let note = localize_history_note(&run);
            let marker = if run.failed {
                icon("alert", 15.0, theme::lava())
            } else {
                icon("clock", 15.0, theme::ember())
            };
            rows.push(
                row(format!("{name}: {note}"))
                    .min_h(px(36.0))
                    .child(marker)
                    .child(titled(name.clone(), note))
                    .when(run.retryable, |el| {
                        el.child(outline(
                            tr!("{name}: Retry", name = name),
                            tr!("Retry"),
                            Intent::RetryRuleRun(index, run.occurrence),
                            cx,
                        ))
                    })
                    .into_any_element(),
            );
        }
        for (index, name, next) in upcoming_items.into_iter().take(3) {
            rows.push(
                row(format!("{name}: {next}"))
                    .min_h(px(36.0))
                    .child(icon("clock", 15.0, theme::accent()))
                    .child(titled(name.clone(), next))
                    .child(outline(
                        tr!("{a0}: Open", a0 = name),
                        tr!("Open"),
                        Intent::Open(SettingsTab::AutomationRule(index)),
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        body.push(section(tr!("Upcoming & failed"), divided(rows)));
    }

    let filtered: Vec<_> = rules
        .iter()
        .enumerate()
        .filter(|(_, rule)| rule.name.to_lowercase().contains(&wanted))
        .collect();
    let attention: Vec<_> = filtered
        .iter()
        .filter(|(_, r)| r.state() == Rule::CHANGED || is_invalid_schedule(r))
        .map(|(i, r)| entry(*i, r, cx))
        .collect();
    let active: Vec<_> = filtered
        .iter()
        .filter(|(_, r)| r.state() == "On" && !is_invalid_schedule(r))
        .map(|(i, r)| entry(*i, r, cx))
        .collect();
    let drafts: Vec<_> = filtered
        .iter()
        .filter(|(_, r)| r.state() == "Draft" && !is_invalid_schedule(r))
        .map(|(i, r)| entry(*i, r, cx))
        .collect();
    let paused: Vec<_> = filtered
        .iter()
        .filter(|(_, r)| r.state() == "Paused")
        .map(|(i, r)| entry(*i, r, cx))
        .collect();
    if !attention.is_empty() {
        body.push(section(tr!("Needs attention"), divided(attention)));
    }
    if !active.is_empty() {
        body.push(section(tr!("Active"), divided(active)));
    }
    if !drafts.is_empty() {
        body.push(section(tr!("Drafts"), divided(drafts)));
    }
    if !paused.is_empty() {
        body.push(section(tr!("Paused"), divided(paused)));
    }
    if filtered.is_empty() {
        body.push(section(
            tr!("Automations"),
            card()
                .p(px(16.0))
                .child(
                    div()
                        .text_size(size_of(13.0))
                        .text_color(theme::quiet())
                        .child(tr!("No matching automations.")),
                )
                .into_any_element(),
        ));
    }

    let inbox = shell.sources().inbox();
    if !inbox.is_empty() {
        body.push(section(
            tr!("Inbox"),
            divided(inbox.into_iter().map(|text| {
                row(text.clone())
                    .child(div().child(text))
                    .into_any_element()
            })),
        ));
    }
    body.extend(kept(shell, cx));
    body.extend(heavy_section(shell));
    body.extend(service_section(shell, state, cx));
    (head, body)
}

const TABS: [&str; 3] = ["Setup", "History", "Notes"];

fn tabs(current: usize, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render localized automation labels from the current rule");
    let items = TABS.into_iter().enumerate().map(|(index, name)| {
        let chosen = index == current;
        act(
            tr!("Tab: {name}", name = crate::locale::shown(name)),
            Intent::RuleTab(index),
            cx,
        )
        .h(px(34.0))
        .px(px(4.0))
        .rounded(px(0.0))
        .border_b_1()
        .border_color(if chosen {
            theme::accent()
        } else {
            theme::clear()
        })
        .text_size(size_of(14.0))
        .text_color(if chosen {
            theme::text()
        } else {
            theme::quiet()
        })
        .child(crate::locale::shown(name))
    });
    div()
        .flex()
        .gap(px(20.0))
        .border_b_1()
        .border_color(theme::hairline())
        .children(items)
        .into_any_element()
}

fn formed(name: &str, body: AnyElement) -> AnyElement {
    orbist_trace::skip!("Pure layout wrapper for automation rule fields");
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(12.0))
        .child(div().w(px(120.0)).flex_none().child(heading(name)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(10.0))
                .child(body),
        )
        .into_any_element()
}

#[allow(clippy::too_many_lines)]
fn form(
    shell: &Shell,
    index: usize,
    rule: &Rule,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> AnyElement {
    orbist_trace::skip!("Render automation editor");
    let (frequency, _) = rule.schedule();
    let every = dropdown(
        tr!("Frequency"),
        crate::locale::shown(frequency),
        FREQUENCIES
            .iter()
            .map(|name| {
                (
                    crate::locale::shown(name).to_owned(),
                    Intent::SetRule(
                        index,
                        crate::sources::RuleChoice::Frequency((*name).to_owned()),
                    ),
                )
            })
            .collect(),
        state,
        cx,
    );
    let zone = time_zone_picker(shell, index, &rule.zone, state, cx);
    let project = dropdown(
        tr!("Project"),
        &rule.project,
        rule_projects(shell, index),
        state,
        cx,
    );
    let time = field(tr!("Time"), &shell.forms.time).w(px(110.0));
    let when = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(10.0))
        .child(every)
        .child(div().text_color(theme::quiet()).child(tr!("at")))
        .child(time)
        .child(zone)
        .into_any_element();
    let minutes = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(12.0))
        .child(project)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .flex_none()
                .child(
                    div()
                        .debug_selector(|| "automation-default-branch".to_owned())
                        .child(heading(tr!("Default branch"))),
                )
                .child(pill(&shell.sources().branch(index))),
        )
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .flex_none()
                .child(
                    div()
                        .debug_selector(|| "automation-minutes-between-runs".to_owned())
                        .child(heading(tr!("Minutes between runs"))),
                )
                .child(field(tr!("Minutes between runs"), &shell.forms.minutes).w(px(80.0))),
        )
        .into_any_element();
    let invalid = is_invalid_schedule(rule);
    card()
        .p(px(16.0))
        .gap(px(16.0))
        .child(formed(tr!("When"), when))
        .when(invalid, |el| {
            el.child(
                div()
                    .text_size(size_of(12.5))
                    .text_color(theme::lava())
                    .child(tr!("Schedule is invalid — check the time and time zone.")),
            )
        })
        .child(formed(
            tr!("What happens"),
            field(tr!("What happens"), &shell.forms.what)
                .flex_1()
                .into_any_element(),
        ))
        .child(formed(
            tr!("Only if"),
            field(tr!("Only if"), &shell.forms.only_if)
                .flex_1()
                .into_any_element(),
        ))
        .child(div().h(px(1.0)).bg(theme::hairline()))
        .child(formed(tr!("Project"), minutes))
        .child(div().h(px(1.0)).bg(theme::hairline()))
        .child(placement_controls(
            shell,
            index,
            rule.project_id,
            &rule.placement,
            rule.fallback_to_auto,
            state,
            cx,
        ))
        .into_any_element()
}

const WEEK: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

fn week(rule: &Rule) -> AnyElement {
    orbist_trace::skip!("Render localized automation labels from the current rule");
    let (every, time) = rule.schedule();
    let runs: Vec<&str> = WEEK
        .into_iter()
        .filter(|day| every == "every day" || every.ends_with(day))
        .collect();
    let spoken = tr!(
        "Runs on {a0} at {time}",
        a0 = runs
            .iter()
            .map(|day| crate::locale::shown(day))
            .collect::<Vec<_>>()
            .join(", "),
        time = time
    );
    let short = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let labels = WEEK.into_iter().zip(short);
    let days = labels.enumerate().map(|(index, (day, label))| {
        let on = runs.contains(&day);
        let today = index == 0;
        div()
            .flex_1()
            .min_w(size_of(42.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(size_of(10.5))
                    .text_color(if today {
                        theme::accent()
                    } else {
                        theme::quiet()
                    })
                    .child(crate::locale::shown(label).to_uppercase()),
            )
            .child(
                div()
                    .w_full()
                    .h(px(48.0))
                    .flex()
                    .justify_center()
                    .items_center()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(if today {
                        theme::accent()
                    } else {
                        theme::hairline_faint()
                    })
                    .when(on, |tile| {
                        tile.child(dot(
                            if today {
                                theme::accent()
                            } else {
                                theme::muted()
                            },
                            7.0,
                        ))
                    }),
            )
            .child(mono(if on { time } else { "–" }.to_owned(), 11.0).text_color(theme::quiet()))
    });
    control(SharedString::from(spoken.clone()), Role::Image, spoken)
        .flex()
        .flex_wrap()
        .gap(px(8.0))
        .p(px(12.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(theme::hairline())
        .bg(theme::surface())
        .children(days)
        .into_any_element()
}

fn exact(rule: &Rule, state: &PageState) -> AnyElement {
    orbist_trace::skip!("Render rule exact text, preview and state");
    let declared = rule.declared();
    let preview = state
        .rule
        .preview
        .clone()
        .filter(|preview| *preview != declared);
    let line = |name: &str, value: String| {
        let spoken = format!("{name}: {value}");
        control(SharedString::from(spoken.clone()), Role::Group, spoken)
            .flex()
            .gap(px(12.0))
            .text_size(size_of(13.0))
            .child(div().w(px(120.0)).flex_none().child(heading(name)))
            .child(div().flex_1().min_w_0().child(value))
    };
    card()
        .p(px(16.0))
        .gap(px(10.0))
        .child(line(tr!("Exact text"), declared))
        .children(preview.map(|preview| line(tr!("Preview"), preview)))
        .child(line(
            tr!("State"),
            crate::locale::shown(rule.state()).to_owned(),
        ))
        .into_any_element()
}

fn actions(index: usize, rule: &Rule, all_paused: bool, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Render rule pause and approval controls");
    let transition = if rule.can_turn_on() {
        Some(
            act(tr!("Turn on"), Intent::TurnOn(index), cx)
                .h(px(34.0))
                .px(px(16.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(theme::accent())
                .bg(theme::accent_fill())
                .text_size(size_of(13.0))
                .child(tr!("Turn on…"))
                .child(keycap(crate::keys::keycap_for(
                    &crate::keys::primary_keystroke("enter"),
                )))
                .into_any_element(),
        )
    } else if all_paused {
        None
    } else {
        let label = if rule.paused {
            tr!("Resume")
        } else {
            tr!("Pause")
        };
        Some(outline(label, label, Intent::PauseRule(index, !rule.paused), cx).into_any_element())
    };
    div()
        .flex()
        .flex_wrap()
        .gap(px(10.0))
        .child(outline(
            tr!("Preview"),
            tr!("Preview"),
            Intent::PreviewRule(index),
            cx,
        ))
        .child(outline(
            tr!("Simulate"),
            tr!("Simulate"),
            Intent::SimulateRule(index),
            cx,
        ))
        .child(outline(
            tr!("Save draft"),
            tr!("Save draft"),
            Intent::SaveRule(index),
            cx,
        ))
        .children(transition)
        .child(div().flex_1())
        .child(
            outline(tr!("Delete"), tr!("Delete"), Intent::DeleteRule(index), cx)
                .border_color(theme::danger_edge())
                .text_color(theme::lava())
                .child(icon("trash", 13.0, theme::lava())),
        )
        .into_any_element()
}

fn history(shell: &Shell, index: usize, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders automation run history with retry buttons for failed runs");
    let runs = shell.sources().rule_history_entries(index);
    if runs.is_empty() {
        return label(tr!("No runs yet"))
            .text_size(size_of(13.0))
            .text_color(theme::quiet())
            .child(tr!("No runs yet"))
            .into_any_element();
    }
    divided(runs.into_iter().map(|run| {
        let note = localize_history_note(&run);
        let marker = if run.failed {
            Some(icon("alert", 14.0, theme::lava()))
        } else if run.retryable {
            Some(icon("clock", 14.0, theme::ember()))
        } else {
            None
        };
        let mut line = row(format!("{}: {note}", run.day))
            .child(mono(run.day, 12.0).w(px(120.0)).text_color(theme::quiet()))
            .children(marker)
            .child(
                div()
                    .flex_1()
                    .text_size(size_of(13.0))
                    .text_color(if run.failed {
                        theme::lava()
                    } else if run.retryable {
                        theme::ember()
                    } else {
                        theme::text()
                    })
                    .child(note),
            );
        if run.retryable {
            line = line.child(outline(
                tr!("Retry"),
                tr!("Retry"),
                Intent::RetryRuleRun(index, run.occurrence),
                cx,
            ));
        }
        line.into_any_element()
    }))
    .into_any_element()
}

pub fn rule(
    shell: &Shell,
    index: usize,
    state: &PageState,
    cx: &mut Context<Shell>,
) -> Option<(Head, Vec<AnyElement>)> {
    orbist_trace::skip!("Renders the rule page from the saved rule");
    let rule = shell.sources().rules().into_iter().nth(index)?;
    let mut head = Head::new(rule.name.clone(), "");
    head.beside = vec![state_dot(&rule), pill(&rule.project)];
    head.actions = vec![
        div()
            .text_size(size_of(13.0))
            .text_color(theme::quiet())
            .child(crate::locale::shown(rule.state()))
            .into_any_element(),
    ];
    let mut body = vec![tabs(state.rule.tab, cx)];
    if let Some(notice) = &state.rule.notice {
        body.push(
            card()
                .border_color(theme::accent())
                .p(px(12.0))
                .child(
                    label(notice.clone())
                        .text_size(size_of(13.0))
                        .child(notice.clone()),
                )
                .into_any_element(),
        );
    }
    match state.rule.tab {
        1 => body.push(history(shell, index, cx)),
        2 => {
            let notes = shell.sources().notes(index);
            body.push(
                card()
                    .p(px(16.0))
                    .child(label(notes.clone()).text_size(size_of(13.0)).child(notes))
                    .into_any_element(),
            );
        }
        _ => {
            body.push(form(shell, index, &rule, state, cx));
            body.push(section(tr!("Next 7 days"), week(&rule)));
            body.push(exact(&rule, state));
            if let Some(sim) = &state.rule.simulation {
                body.push(simulation_card(sim));
            }
            body.push(actions(index, &rule, shell.sources().all_paused(), cx));
        }
    }
    Some((head, body))
}
