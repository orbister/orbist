use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, px};
use orbist_engine::execution::cli_versions::{BrokenRoute, BrokenRouteReason};

use super::super::Shell;
use super::super::common::{control, heading, icon, mono, size_of};
use super::{divided, outline, quiet, row, section};
use crate::pages::Intent;
use crate::sources::CliVersionRow;
use crate::theme;

fn method_label(raw: &str) -> &'static str {
    orbist_trace::skip!("Maps engine install method names to localized labels");
    match raw {
        "Direct" => tr!("Direct"),
        "Homebrew" => tr!("Homebrew"),
        "npm" => tr!("npm"),
        "Winget" => tr!("Winget"),
        "Nix" => tr!("Nix"),
        "mise" => tr!("mise"),
        "System package" => tr!("System package"),
        _ => tr!("Unknown"),
    }
}

fn route_reason_label(raw: BrokenRouteReason) -> &'static str {
    orbist_trace::skip!("Maps broken route reason codes to localized labels");
    match raw {
        BrokenRouteReason::ModelUnlisted => tr!("Model unlisted"),
        BrokenRouteReason::AccountMissing => tr!("Account missing"),
        BrokenRouteReason::CliMissing => tr!("CLI missing"),
        BrokenRouteReason::LoginRequired => tr!("Login required"),
    }
}

fn version_line(entry: &CliVersionRow) -> String {
    orbist_trace::skip!("Formats installed and available CLI versions");
    let installed = entry.installed.as_deref().map_or_else(
        || tr!("Installed unknown").to_owned(),
        |v| tr!("Installed {version}", version = v),
    );
    let available = entry
        .available
        .as_deref()
        .map(|v| tr!("Available {version}", version = v));
    match available {
        Some(latest) => format!("{installed} · {latest}"),
        None => installed,
    }
}

fn broken_route_line(host: &str, route: &BrokenRoute) -> AnyElement {
    orbist_trace::skip!("Renders one broken route warning without changing model selection");
    let title = tr!(
        "Broken route: {slot} ({model})",
        slot = route.slot,
        model = route.model
    );
    let reason = route_reason_label(route.reason);
    let spoken = format!("{title} · {reason}");
    control(
        gpui::SharedString::from(format!(
            "broken-route-{host}-{}-{}",
            route.slot, route.model
        )),
        gpui::Role::Label,
        spoken,
    )
    .w_full()
    .flex()
    .flex_wrap()
    .items_center()
    .gap_x(px(8.0))
    .gap_y(px(2.0))
    .child(icon("alert", 13.0, theme::lava()))
    .child(
        div()
            .text_size(size_of(12.0))
            .text_color(theme::lava())
            .child(title),
    )
    .child(mono(reason.to_owned(), 11.0).text_color(theme::ember()))
    .into_any_element()
}

fn updating_badge(entry: &CliVersionRow) -> Option<(&'static str, gpui::Hsla)> {
    orbist_trace::skip!("Selects the updating or overdue badge text and color");
    if !entry.updating {
        return None;
    }
    if entry.update_overdue {
        Some((tr!("Update past deadline"), theme::lava()))
    } else {
        Some((tr!("Updating…"), theme::accent()))
    }
}

fn overdue_notice(entry: &CliVersionRow) -> Option<&'static str> {
    orbist_trace::skip!("Returns the overdue update guidance text when a hold passed its deadline");
    (entry.updating && entry.update_overdue).then(|| {
        tr!(
            "The update passed its deadline and is still blocking this CLI. Cancel it to stop the updater process."
        )
    })
}

fn status_badges(entry: &CliVersionRow) -> Vec<AnyElement> {
    orbist_trace::skip!("Builds concise status badges for a host CLI row");
    let mut badges = Vec::new();
    if entry.update_available {
        badges.push(
            mono(tr!("Update available"), 11.0)
                .text_color(theme::accent())
                .into_any_element(),
        );
    } else if entry.installed.is_some() && entry.available.is_some() {
        badges.push(
            mono(tr!("Up to date"), 11.0)
                .text_color(theme::quiet())
                .into_any_element(),
        );
    }
    if entry.active_sessions > 0 {
        let protected = tr!("{count} active · protected", count = entry.active_sessions);
        badges.push(
            mono(protected, 11.0)
                .text_color(theme::ember())
                .into_any_element(),
        );
    }
    if entry.login_ok == Some(false) {
        badges.push(
            mono(tr!("Sign-in required"), 11.0)
                .text_color(theme::lava())
                .into_any_element(),
        );
    }
    if let Some((label, color)) = updating_badge(entry) {
        badges.push(mono(label, 11.0).text_color(color).into_any_element());
    }
    if entry.recheck_pending {
        badges.push(
            mono(tr!("Recheck pending"), 11.0)
                .text_color(theme::ember())
                .into_any_element(),
        );
    }
    badges
}

fn action_controls(entry: &CliVersionRow, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    orbist_trace::skip!("Builds installation-aware update and recheck controls");
    let mut actions = Vec::new();
    if entry.local && entry.updating {
        let spoken = tr!(
            "Cancel update for {provider} on {host}",
            provider = entry.provider,
            host = entry.host
        );
        actions.push(
            outline(
                spoken,
                tr!("Cancel update"),
                Intent::CancelCliUpdate(entry.host.clone(), entry.harness.clone()),
                cx,
            )
            .into_any_element(),
        );
    } else if entry.local && entry.update_available {
        if entry.active_sessions > 0 {
            actions.push(
                mono(tr!("Finish active sessions to update"), 11.5)
                    .text_color(theme::ember())
                    .into_any_element(),
            );
        } else if entry.runnable {
            let spoken = tr!(
                "Update {provider} on {host}",
                provider = entry.provider,
                host = entry.host
            );
            actions.push(
                outline(
                    spoken,
                    tr!("Update"),
                    Intent::UpdateCli(entry.host.clone(), entry.harness.clone()),
                    cx,
                )
                .into_any_element(),
            );
        }
    }
    if entry.local {
        let spoken = tr!(
            "Recheck {provider} on {host}",
            provider = entry.provider,
            host = entry.host
        );
        actions.push(
            outline(
                spoken,
                tr!("Recheck"),
                Intent::RecheckCli(entry.host.clone(), entry.harness.clone()),
                cx,
            )
            .into_any_element(),
        );
    }
    actions
}

fn manual_command_line(entry: &CliVersionRow, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders manual update command with copy action");
    let copy_label = tr!(
        "Copy update command for {provider}",
        provider = entry.provider
    );
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(quiet(tr!("Manual update")))
        .child(
            mono(entry.manual_command.clone(), 12.0)
                .flex_1()
                .min_w(size_of(140.0))
                .text_color(theme::muted()),
        )
        .child(outline(
            copy_label,
            tr!("Copy"),
            Intent::CopySignIn(entry.manual_command.clone()),
            cx,
        ))
        .into_any_element()
}

fn cli_row(entry: &CliVersionRow, cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Renders one host CLI version row with protection and route warnings");
    let method = tr!(
        "Install: {method}",
        method = method_label(&entry.install_method)
    );
    let versions = version_line(entry);
    let show_manual = !entry.runnable && !entry.manual_command.is_empty();
    let show_checked = entry.login_ok.is_some()
        && entry.models_checked
        && entry.quota_checked
        && !entry.recheck_pending;
    let host = entry.host.clone();
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .px(px(16.0))
        .py(px(12.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(12.0))
                        .gap_y(px(6.0))
                        .child(
                            div()
                                .text_size(size_of(13.5))
                                .text_color(theme::text())
                                .flex_none()
                                .child(entry.provider.clone()),
                        )
                        .children(status_badges(entry)),
                )
                .child(quiet(versions))
                .child(quiet(method))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(12.0))
                        .gap_y(px(6.0))
                        .children(action_controls(entry, cx)),
                ),
        )
        .children(show_manual.then(|| manual_command_line(entry, cx)))
        .children(show_checked.then(|| quiet(tr!("Version, login, models and quota checked"))))
        .children(overdue_notice(entry).map(|message| {
            div()
                .text_size(size_of(12.0))
                .text_color(theme::ember())
                .child(message)
                .into_any_element()
        }))
        .children(entry.last_error.is_some().then(|| {
            div()
                .text_size(size_of(12.0))
                .text_color(theme::lava())
                .child(tr!("Update failed. Try again later."))
                .into_any_element()
        }))
        .children(
            entry
                .broken_routes
                .iter()
                .map(|route| broken_route_line(&host, route)),
        )
        .into_any_element()
}

pub(super) fn section_view(rows: &[CliVersionRow], cx: &mut Context<Shell>) -> AnyElement {
    orbist_trace::skip!("Groups CLI version rows by host inside the Accounts page");
    let check_button = outline(
        tr!("Check versions"),
        tr!("Check versions"),
        Intent::CheckCliVersions,
        cx,
    );
    if rows.is_empty() {
        return section(
            tr!("CLI versions"),
            super::card().child(
                row(tr!("No CLI version checks recorded yet."))
                    .flex_wrap()
                    .child(quiet(tr!("No CLI version checks recorded yet.")))
                    .child(div().flex_1())
                    .child(check_button),
            ),
        );
    }
    let mut hosts: Vec<&str> = Vec::new();
    for entry in rows {
        if !hosts.contains(&entry.host.as_str()) {
            hosts.push(&entry.host);
        }
    }
    let mut content: Vec<AnyElement> = vec![
        div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(8.0))
            .child(check_button)
            .into_any_element(),
    ];
    for host in hosts {
        let host_rows: Vec<AnyElement> = rows
            .iter()
            .filter(|entry| entry.host == host)
            .map(|entry| cli_row(entry, cx))
            .collect();
        content.push(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    control(
                        gpui::SharedString::from(format!("cli-host-{host}")),
                        gpui::Role::Heading,
                        host.to_owned(),
                    )
                    .child(heading(host)),
                )
                .child(divided(host_rows))
                .into_any_element(),
        );
    }
    section(
        tr!("CLI versions"),
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .children(content),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_line_handles_known_and_unknown_versions() {
        let known = CliVersionRow {
            host: "laptop".into(),
            harness: "claude".into(),
            provider: "Claude".into(),
            installed: Some("2.0.0".into()),
            available: Some("2.1.0".into()),
            install_method: "Direct".into(),
            update_available: true,
            runnable: true,
            manual_command: String::new(),
            note: None,
            active_sessions: 0,
            last_error: None,
            login_ok: Some(true),
            models_checked: true,
            quota_checked: true,
            broken_routes: Vec::new(),
            recheck_pending: false,
            updating: false,
            update_overdue: false,
            local: true,
        };
        assert!(version_line(&known).contains("2.0.0"));
        assert!(version_line(&known).contains("2.1.0"));

        let missing = CliVersionRow {
            installed: None,
            available: None,
            ..known.clone()
        };
        assert_eq!(version_line(&missing), tr!("Installed unknown"));

        assert!(updating_badge(&known).is_none());
        assert!(overdue_notice(&known).is_none());
        let active = CliVersionRow {
            updating: true,
            update_overdue: false,
            ..known.clone()
        };
        assert_eq!(
            updating_badge(&active).map(|(l, _)| l),
            Some(tr!("Updating…"))
        );
        assert!(overdue_notice(&active).is_none());
        let overdue = CliVersionRow {
            updating: true,
            update_overdue: true,
            ..known
        };
        assert_eq!(
            updating_badge(&overdue).map(|(l, _)| l),
            Some(tr!("Update past deadline"))
        );
        assert!(overdue_notice(&overdue).is_some());
    }
}
