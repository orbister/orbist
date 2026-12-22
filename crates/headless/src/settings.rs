use std::path::{Path, PathBuf};

use orbist_domain::{
    projects::{NavigationTarget, ProjectId, RepositoryId},
    tasks::TaskId,
};
use orbist_engine::{
    desktop::{self, Journal},
    execution, work,
};
use orbist_fleet::{Coordinator, MoveStatus};
use orbist_protocol::{
    AccountAction, DEVICE_CONTROL, DeviceControl, KnowledgeKind, LocalReply, LocalRequest, NodeKey,
    ProjectEdit, RuleEdit,
    control::{SettingKey, SettingValue},
};
use orbist_store::{Confirmation, Scope};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::view::PRINCIPAL;

type Outcome = Result<(), String>;

#[allow(clippy::needless_pass_by_value)]
fn text(error: impl ToString) -> String {
    error.to_string()
}

fn decode<T: DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(text)
}

fn decode_scopes(scopes: Vec<String>) -> Result<Vec<Scope>, String> {
    orbist_trace::skip!("Pure scope validation before store export or reset");
    if scopes.is_empty() {
        return Err("choose at least one scope".to_owned());
    }
    scopes
        .into_iter()
        .map(|scope| decode::<Scope>(Value::String(scope)))
        .collect()
}

fn export_data(home: &Coordinator, scopes: Vec<String>) -> Result<LocalReply, String> {
    let scopes = decode_scopes(scopes)?;
    let export = home.export(&scopes).map_err(text)?;
    orbist_trace::event!(
        "settings.export_data",
        "scopes": scopes.len(),
        "records": export.records.len()
    );
    Ok(LocalReply::Output(
        serde_json::to_value(export).map_err(text)?,
    ))
}

fn preview_retain(home: &Coordinator, scope: &str, older_than: u64) -> Result<LocalReply, String> {
    orbist_trace::skip!("Read-only retention preview before destructive confirmation");
    let decoded: Scope = decode(Value::String(scope.to_owned()))?;
    let keys: Vec<String> = home
        .records(decoded)
        .map_err(text)?
        .into_iter()
        .filter(|record| record.updated_at < older_than)
        .map(|record| record.key)
        .collect();
    Ok(LocalReply::Output(json!({
        "scope": scope,
        "older_than": older_than,
        "count": keys.len(),
        "keys": keys,
    })))
}

fn confirm_retain(
    home: &mut Coordinator,
    scope: String,
    older_than: u64,
    confirm_scope: String,
    confirm_older_than: u64,
) -> Result<LocalReply, String> {
    let scope: Scope = decode(Value::String(scope))?;
    let confirm_scope: Scope = decode(Value::String(confirm_scope))?;
    let removed = home
        .retain(
            scope,
            older_than,
            Confirmation::Retain(confirm_scope, confirm_older_than),
        )
        .map_err(text)?;
    orbist_trace::event!("settings.confirm_retain", "removed": removed);
    Ok(LocalReply::Output(json!({ "removed": removed })))
}

fn reset_data(home: &mut Coordinator, scopes: Vec<String>, confirm_scopes: Vec<String>) -> Outcome {
    let scopes = decode_scopes(scopes)?;
    let confirmed: Vec<Scope> = confirm_scopes
        .into_iter()
        .map(|scope| decode::<Scope>(Value::String(scope)))
        .collect::<Result<_, _>>()?;
    home.reset(&scopes, Confirmation::Reset(&confirmed))
        .map_err(text)?;
    orbist_trace::event!("settings.reset_data", "scopes": scopes.len());
    Ok(())
}

fn records(home: &Coordinator, scope: String) -> Result<LocalReply, String> {
    let records = home
        .records(decode(Value::String(scope))?)
        .map_err(text)?
        .iter()
        .filter(|record| {
            ![crate::service::cloud::PREFIX, "health/", "setup/session/"]
                .iter()
                .any(|prefix| record.key.starts_with(prefix))
        })
        .map(serde_json::to_value)
        .collect::<Result<_, _>>()
        .map_err(text)?;
    Ok(LocalReply::Records { records })
}

fn home_relative(folder: &str) -> PathBuf {
    orbist_trace::skip!("Expands a private user path; callers trace the request");
    let folder = if folder == "~" { "~/" } else { folder };
    match (folder.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(folder),
    }
}

fn local_folder(folder: &str) -> Result<PathBuf, String> {
    orbist_trace::skip!("Resolves a private user path; callers trace the request");
    home_relative(folder).canonicalize().map_err(text)
}

pub(crate) fn add_project(
    home: &mut Coordinator,
    folder: &str,
    goal: &str,
    name: Option<&str>,
) -> Result<ProjectId, String> {
    orbist_trace::event!("project.setup_requested");
    let path = local_folder(folder)?;
    if !path.is_dir() {
        return Err(format!("{} is not a folder", path.display()));
    }
    let existing = desktop::projects(home).map_err(text)?;
    if let Some(project) = existing.iter().find(|project| project.folder == path) {
        return Ok(project.id);
    }
    let mut appearance = [0; 2];
    getrandom::fill(&mut appearance).map_err(text)?;
    appearance = appearance.map(|byte| byte % 6);
    for _ in 0..36 {
        if !existing
            .iter()
            .any(|p| p.settings.appearance == Some(appearance))
        {
            break;
        }
        if appearance[0] == 5 {
            appearance[1] = (appearance[1] + 1) % 6;
        }
        appearance[0] = (appearance[0] + 1) % 6;
    }
    let repositories: Vec<PathBuf> = path
        .join(".git")
        .exists()
        .then(|| path.clone())
        .into_iter()
        .collect();
    let id = work::register(home, &path, &repositories).map_err(text)?;
    work::finish_setup(home, id).map_err(text)?;
    work::create_project(home, id, goal).map_err(|refusal| format!("{refusal:?}"))?;
    let mut settings = desktop::projects(home)
        .map_err(text)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or("missing registration")?
        .settings;
    settings.appearance = Some(appearance);
    if let Some(name) = name {
        name.clone_into(&mut settings.name);
    }
    desktop::save_project(home, id, &settings).map_err(text)?;
    Ok(id)
}

fn remove_project(home: &mut Coordinator, id: ProjectId) -> Outcome {
    orbist_trace::event!("project.removal_requested", "project": id.0);
    work::removal_scope(home, id)
        .and_then(|shown| work::remove_project(home, id, &shown))
        .map(drop)
        .map_err(text)
}

fn edit_project(home: &mut Coordinator, id: u64, edit: ProjectEdit) -> Outcome {
    orbist_trace::event!("settings.project_edited", "project": id);
    let mut saved = desktop::all_projects(home)
        .map_err(text)?
        .into_iter()
        .find(|project| project.id == ProjectId(id))
        .ok_or("no such project")?;
    let settings = &mut saved.settings;
    match edit {
        ProjectEdit::Appearance(pair) => {
            if pair.iter().any(|value| *value >= 6) {
                return Err("invalid project appearance".into());
            }
            settings.appearance = Some(pair);
        }
        ProjectEdit::Name(name) => settings.name = name,
        ProjectEdit::Tag(tag) => {
            if !settings.tags.contains(&tag) {
                settings.tags.push(tag);
            }
        }
        ProjectEdit::Cap(amount) => {
            settings.cap = Some(amount);
            settings.cost_limit = 1;
        }
        ProjectEdit::Grant(action, on) => {
            if !matches!(
                action.as_str(),
                "pr" | "check" | "review" | "merge" | "deploy" | "batch-paused"
            ) {
                return Err("Unknown delivery grant".into());
            }
            settings.grants.retain(|key| key != &action);
            if on {
                settings.grants.push(action);
            }
        }
        ProjectEdit::Rigor(3..)
        | ProjectEdit::Autonomy(3..)
        | ProjectEdit::Delivery(3..)
        | ProjectEdit::CostLimit(3..) => return Err("Invalid project option".into()),
        ProjectEdit::Rigor(rigor) => settings.rigor = rigor,
        ProjectEdit::CostLimit(limit) => settings.cost_limit = limit,
        ProjectEdit::Delivery(delivery) => settings.delivery = delivery,
        ProjectEdit::Autonomy(autonomy) => settings.autonomy = autonomy,
        ProjectEdit::Priority(priority) => settings.priority = priority,
        ProjectEdit::SpecPath(path) => {
            work::set_spec_location(home, saved.id, &path).map_err(text)?;
            settings.spec_path = path;
        }
        ProjectEdit::AskBeforeTools(enabled) => settings.ask_before_tools = enabled,
    }
    desktop::save_project(home, saved.id, settings).map_err(text)
}

#[allow(clippy::too_many_lines)]
fn edit_rule(home: &mut Coordinator, id: u64, edit: RuleEdit) -> Result<Option<u64>, String> {
    orbist_trace::event!("rule.edit", "rule": id);
    match &edit {
        RuleEdit::PauseAll(paused) => {
            return work::pause_all(home, *paused).map(|()| None).map_err(text);
        }
        RuleEdit::Pause(paused) => {
            return desktop::pause_runner_rule(home, id, *paused)
                .map(|()| None)
                .map_err(text);
        }
        RuleEdit::RetryRun(occurrence) => {
            return desktop::retry_rule_run(home, id, occurrence)
                .map(|()| None)
                .map_err(text);
        }
        RuleEdit::Create => {
            return desktop::save_rule(
                home,
                &desktop::Rule {
                    id: 0,
                    name: "New automation".into(),
                    project: None,
                    when: "every day at 09:00".into(),
                    what: String::new(),
                    only_if: String::new(),
                    minutes: 30,
                    zone: "UTC".into(),
                    approved: None,
                    placement: desktop::RulePlacement::Auto,
                    fallback_to_auto: false,
                },
            )
            .map(Some)
            .map_err(text);
        }
        RuleEdit::CreateDraft {
            name,
            project,
            when,
            what,
            only_if,
            minutes,
            zone,
            device,
            harness,
            account,
            model,
            fallback_to_auto,
        } => {
            let trimmed_name = name.trim();
            if trimmed_name.is_empty() {
                return Err("Name is required".into());
            }
            let placement = desktop::RulePlacement::from_fields(
                device.clone(),
                harness.clone(),
                account.clone(),
                model.as_deref(),
            )?;
            return desktop::save_rule(
                home,
                &desktop::Rule {
                    id: 0,
                    name: trimmed_name.to_owned(),
                    project: *project,
                    when: when.clone(),
                    what: what.clone(),
                    only_if: only_if.clone(),
                    minutes: *minutes,
                    zone: zone.clone(),
                    approved: None,
                    placement,
                    fallback_to_auto: *fallback_to_auto,
                },
            )
            .map(Some)
            .map_err(text);
        }
        _ => {}
    }
    let mut rule = desktop::rules(home)
        .map_err(text)?
        .into_iter()
        .find(|rule| rule.id == id)
        .ok_or("no such rule")?;
    match edit {
        RuleEdit::Create
        | RuleEdit::CreateDraft { .. }
        | RuleEdit::Pause(_)
        | RuleEdit::PauseAll(_)
        | RuleEdit::RetryRun(_) => {
            return Err("invalid edit".into());
        }
        RuleEdit::Approve(declared) => {
            rule.approved = Some(declared);
            if !desktop::declaration_matches(home, &rule) {
                return Err("Check the exact text and default branch declaration".into());
            }
        }
        RuleEdit::What(what) => rule.what = what,
        RuleEdit::Draft {
            when,
            what,
            only_if,
            minutes,
        } => {
            rule.when = when;
            rule.what = what;
            rule.only_if = only_if;
            rule.minutes = minutes;
        }
        RuleEdit::Frequency(frequency) => {
            if matches!(frequency.as_str(), "issue" | "pull_request") {
                rule.when = frequency;
                rule.what = "Send to inbox".into();
                rule.only_if.clear();
            } else {
                rule.when = match rule.when.split_once(" at ") {
                    Some((_, time)) => format!("{frequency} at {time}"),
                    None => format!("{frequency} at 09:00"),
                };
            }
        }
        RuleEdit::Zone(zone) => rule.zone = zone,
        RuleEdit::Project(project) => {
            if rule.project != project
                && let desktop::RulePlacement::Pinned {
                    device,
                    harness,
                    account,
                    ..
                } = &rule.placement
            {
                let agents = project
                    .map(|id| desktop::fleet::rule_agents(home, id))
                    .transpose()
                    .map_err(text)?
                    .unwrap_or_default();
                if !agents.iter().any(|(id, _, driver, login)| {
                    id == device && driver == harness && account.as_ref().is_none_or(|a| a == login)
                }) {
                    rule.placement = desktop::RulePlacement::Auto;
                    rule.fallback_to_auto = false;
                }
            }
            rule.project = project;
        }
        RuleEdit::Placement {
            device,
            harness,
            account,
            model,
            fallback_to_auto,
        } => {
            rule.fallback_to_auto = fallback_to_auto;
            rule.placement =
                desktop::RulePlacement::from_fields(device, harness, account, model.as_deref())?;
        }
    }
    desktop::save_rule_at(home, &rule, Some(crate::view::millis()))
        .map(Some)
        .map_err(text)
}

fn follow(home: &mut Coordinator, target: NavigationTarget, task: &str, notice: &str) -> Outcome {
    if notice.starts_with("done/") || notice.contains("/approval/") {
        orbist_trace::event!("notice.followed", "task": task, "notice": notice);
        return work::select(home, PRINCIPAL, target).map_err(|refusal| format!("{refusal:?}"));
    }
    orbist_trace::event!("notice.follow_requested","task":task);
    let reminder = notice.starts_with("Review ") || notice.starts_with("Parent unavailable · ");
    if reminder
        && crate::view::read(home)
            .map_err(text)?
            .notices
            .iter()
            .any(|n| n.id == notice && n.task == task && n.mate == target.conversation().0)
    {
        work::settle_notice(home, notice, work::NoticeState::Open).map_err(|r| format!("{r:?}"))?;
    }
    let link = work::Link {
        target,
        task,
        notice,
    };
    work::follow(home, PRINCIPAL, &link).map_err(|refusal| format!("{refusal:?}"))?;
    if reminder {
        work::settle_notice(home, notice, work::NoticeState::Removed)
            .map_err(|r| format!("{r:?}"))?;
    }
    Ok(())
}

fn check_process(home: &mut Coordinator, scope: &str, pid: u32) -> Result<LocalReply, String> {
    orbist_trace::skip!("Delegates to desktop::check_jobs which records cleanup outcomes");
    let cleanup =
        desktop::check_jobs(home, scope, pid, &mut desktop::HostProcesses).map_err(text)?;
    Ok(LocalReply::Output(
        serde_json::to_value(cleanup).map_err(text)?,
    ))
}

fn run_heavy(
    home: &mut Coordinator,
    data: &Path,
    task: &str,
    command: &str,
    effect: Option<String>,
) -> Result<LocalReply, String> {
    orbist_trace::skip!("Delegates to work::run_heavy_command which records outcomes and refusals");
    let mut journal = orbist_store::Store::open(&data.join("heavy-journal.redb")).map_err(text)?;
    let effect = effect.unwrap_or_else(|| format!("heavy-{task}-{}", crate::view::millis()));
    let report =
        work::run_heavy_command(home, &mut journal, data, task, command, &effect).map_err(text)?;
    Ok(LocalReply::Output(
        serde_json::to_value(report).map_err(text)?,
    ))
}

fn service_report_reply(home: &Coordinator) -> Result<LocalReply, String> {
    orbist_trace::skip!("Read-only host load, heavy config, and background service report");
    let platform = work::Platform::current();
    let service = work::service_report(home, platform).map_err(text)?;
    let config = work::heavy_config(home).map_err(text)?;
    let last = work::last_heavy_status(home).map_err(text)?;
    let mut probe = work::HostLoadProbe;
    let load = work::LoadProbe::sample(&mut probe);
    Ok(LocalReply::Output(json!({
        "service": service,
        "config": config,
        "last": last,
        "load": load,
    })))
}

fn run_service_action_reply(
    home: &mut Coordinator,
    action: &str,
    confirmed: bool,
) -> Result<LocalReply, String> {
    orbist_trace::skip!(
        "Delegates to work::run_service_action which records outcomes and refusals"
    );
    let action = match action {
        "restart_fsevents" => work::ServiceAction::RestartFsevents,
        _ => return Err(format!("unsupported service action: {action}")),
    };
    let platform = work::Platform::current();
    let outcome = work::run_service_action(
        home,
        platform,
        action,
        confirmed,
        work::execute_host_service_action,
    )
    .map_err(text)?;
    Ok(LocalReply::Output(json!({ "outcome": outcome })))
}

fn data_reply(result: Result<LocalReply, String>) -> LocalReply {
    orbist_trace::skip!("Pure reply wrapper; called handlers record store transitions");
    result.unwrap_or_else(|reason| LocalReply::Refused { reason })
}

fn settings_reply(result: Result<(), orbist_fleet::ReplicaError>) -> LocalReply {
    orbist_trace::skip!("Formats the result of a recorded router change");
    result.map_or_else(
        |error| LocalReply::Refused {
            reason: text(error),
        },
        |()| LocalReply::Done,
    )
}

fn data_request(home: &mut Coordinator, data: &Path, request: &LocalRequest) -> Option<LocalReply> {
    orbist_trace::skip!("Dispatches local data requests to traced handlers");
    match request {
        LocalRequest::SetRunLimits { task, limits } => Some(match decode(limits.clone()) {
            Ok(policy) => settings_reply(execution::limits::configure(
                &mut Journal(home),
                task.as_deref(),
                &policy,
            )),
            Err(reason) => LocalReply::Refused { reason },
        }),
        LocalRequest::ContextUsage => Some(data_reply(
            execution::limits::usage(&Journal(home))
                .map(|lines| LocalReply::Output(json!(lines)))
                .map_err(text),
        )),
        LocalRequest::SetRoutingMode { mode } => {
            if !matches!(mode.as_str(), "Active" | "Preview" | "Upstream") {
                return Some(LocalReply::Refused {
                    reason: "Unknown routing mode".into(),
                });
            }
            Some(settings_reply(execution::set_routing_mode(
                &mut Journal(home),
                mode,
            )))
        }
        LocalRequest::SetProviderMode {
            provider,
            one_active,
        } => {
            if !execution::Harness::ALL
                .iter()
                .any(|h| format!("{h:?}").eq_ignore_ascii_case(provider))
            {
                return Some(LocalReply::Refused {
                    reason: "Unknown provider".into(),
                });
            }
            Some(settings_reply(execution::set_provider_mode(
                &mut Journal(home),
                &provider.to_ascii_lowercase(),
                if *one_active { "one_active" } else { "spread" },
            )))
        }
        LocalRequest::DecideRoute { task } => Some(data_reply(
            desktop::route_details(home, task)
                .map_err(text)
                .and_then(|rows| {
                    serde_json::to_value(rows)
                        .map(LocalReply::Output)
                        .map_err(text)
                }),
        )),
        _ => storage_request(home, data, request),
    }
}

fn storage_request(
    home: &mut Coordinator,
    data: &Path,
    request: &LocalRequest,
) -> Option<LocalReply> {
    orbist_trace::skip!("Dispatches storage, workspace and service requests to traced handlers");
    match request {
        LocalRequest::Records { scope } => Some(data_reply(records(home, scope.clone()))),
        LocalRequest::ExportData { scopes } => Some(data_reply(export_data(home, scopes.clone()))),
        LocalRequest::PreviewRetain { scope, older_than } => {
            Some(data_reply(preview_retain(home, scope, *older_than)))
        }
        LocalRequest::ConfirmRetain {
            scope,
            older_than,
            confirm_scope,
            confirm_older_than,
        } => Some(data_reply(confirm_retain(
            home,
            scope.clone(),
            *older_than,
            confirm_scope.clone(),
            *confirm_older_than,
        ))),
        LocalRequest::ResetData {
            scopes,
            confirm_scopes,
        } => Some(
            reset_data(home, scopes.clone(), confirm_scopes.clone()).map_or_else(
                |reason| LocalReply::Refused { reason },
                |()| LocalReply::Done,
            ),
        ),
        LocalRequest::CreateWorkspace { name } => Some(data_reply(
            work::create_workspace(home, name)
                .map_err(text)
                .and_then(|record| {
                    Ok(LocalReply::Output(
                        serde_json::to_value(record).map_err(text)?,
                    ))
                }),
        )),
        LocalRequest::RunGit {
            target,
            arguments,
            confirmed,
        } => Some(data_reply({
            let args: Vec<&str> = arguments.iter().map(String::as_str).collect();
            work::run_git(home, *target, &args, *confirmed)
                .map_err(text)
                .map(|output| LocalReply::Output(json!({ "output": output })))
        })),
        LocalRequest::ListRepositories { project } => Some(data_reply(
            work::repositories(home, ProjectId(*project))
                .map_err(text)
                .map(|(repositories, target)| {
                    LocalReply::Output(json!({ "repositories": repositories, "target": target }))
                }),
        )),
        LocalRequest::ListKnowledge => Some(data_reply(list_knowledge(home))),
        LocalRequest::OpenArtifact { task, name } => {
            Some(data_reply(open_artifact(home, task, name)))
        }
        LocalRequest::CheckProcess { scope, pid } => {
            Some(data_reply(check_process(home, scope, *pid)))
        }
        LocalRequest::RunHeavy {
            task,
            command,
            effect,
        } => Some(data_reply(run_heavy(
            home,
            data,
            task,
            command,
            effect.clone(),
        ))),
        LocalRequest::ServiceReport => Some(data_reply(service_report_reply(home))),
        LocalRequest::RunServiceAction { action, confirmed } => Some(data_reply(
            run_service_action_reply(home, action, *confirmed),
        )),
        other => device_request(home, data, other),
    }
}

fn device_request(
    home: &mut Coordinator,
    data: &Path,
    request: &LocalRequest,
) -> Option<LocalReply> {
    orbist_trace::skip!("Carries setting and heavy payloads; the service records the operation");
    Some(match request {
        LocalRequest::DeviceConfig { device } => {
            output(target(home, device.clone()).and_then(|node| config_view(home, data, &node)))
        }
        LocalRequest::SetDeviceSetting {
            device,
            key,
            value,
            base_revision,
        } => output(target(home, device.clone()).and_then(|node| {
            if (*key == SettingKey::Routing && node == home.identity().node_key)
                || (*key == SettingKey::Reference
                    && *value != SettingValue::Automatic
                    && !references(home, data, &node)?[format!("{value:?}")]
                        .as_bool()
                        .unwrap_or(false))
            {
                orbist_trace::event!("device.setting_refused");
                return Err("unsupported setting".into());
            }
            let config = home.edit_device(&node, *key, *value, *base_revision)?;
            if node == home.identity().node_key {
                let result = desktop::install_revision(data, config.desired, &config.values);
                home.settle_local_settings(config.desired, result.clone().err())
                    .map_err(text)?;
                result?;
            }
            config_view(home, data, &node)
        })),
        LocalRequest::DeviceSignIn { device } => {
            output(target(home, Some(device.clone())).and_then(|node| {
                if !home
                    .status(&node, orbist_protocol::Timestamp(crate::view::millis()))
                    .is_some_and(|s| s.liveness == orbist_fleet::Liveness::Online)
                {
                    return Err("Offline".into());
                }
                if home.control(&node).map_err(text)?.is_some_and(|c| {
                    matches!(
                        c.state,
                        orbist_fleet::ControlState::Waiting | orbist_fleet::ControlState::Sent
                    )
                }) {
                    return Err("Device busy".into());
                }
                home.order_control(&node, DeviceControl::SignInCodex)
                    .map_err(text)?;
                config_view(home, data, &node)
            }))
        }
        LocalRequest::ApplySetting { name, .. }
            if name.starts_with("device.") || name == "machine.overrides" =>
        {
            orbist_trace::event!("device.setting_refused");
            output(Err("unsupported setting".into()))
        }
        LocalRequest::ApplySetting {
            name,
            revision,
            value,
        } => output(
            desktop::apply_device_setting(data, name, *revision, value)
                .and_then(|receipt| serde_json::to_value(receipt).map_err(text)),
        ),
        LocalRequest::AppliedSettings => output(
            desktop::applied_device_settings(data)
                .and_then(|receipts| serde_json::to_value(receipts).map_err(text)),
        ),
        LocalRequest::StartHeavy { task, command } => output(
            desktop::start_heavy_command(home, data, task, command)
                .and_then(|report| serde_json::to_value(report).map_err(text)),
        ),
        LocalRequest::HeavyStatus => output(desktop::heavy_status(home)),
        LocalRequest::StopHeavy => desktop::stop_heavy_job().map_or_else(
            |reason| LocalReply::Refused { reason },
            |()| LocalReply::Done,
        ),
        _ => return None,
    })
}

fn device_control(home: &mut Coordinator, target: &str, action: DeviceControl) -> Outcome {
    let Some(node) = desktop::fleet::resolve_member(home, target) else {
        orbist_trace::event!("device.control_refused", "reason": "not_found");
        return Err(format!("No such device: {target}"));
    };
    let capabilities = home.capabilities(&node);
    if !capabilities.contains(DEVICE_CONTROL)
        || (action == DeviceControl::Restart
            && !capabilities.contains(orbist_protocol::DEVICE_RESTART))
    {
        orbist_trace::event!("device.control_refused", "reason": "unsupported");
        return Err("This peer does not support remote update or restart.".to_owned());
    }
    home.order_control(&node, action).map(drop).map_err(text)?;
    orbist_trace::event!("device.control_ordered");
    Ok(())
}

fn rename_device(home: &mut Coordinator, target: &str, name: &str) -> Outcome {
    let Some(node) = desktop::fleet::resolve_member(home, target) else {
        orbist_trace::event!("device.rename_refused", "reason": "not_found");
        return Err(format!("No such device: {target}"));
    };
    home.rename_member(&node, name)
        .map_err(|refusal| format!("{refusal:?}"))?;
    orbist_trace::event!("device.renamed");
    Ok(())
}

fn change_device_address(home: &mut Coordinator, target: &str, address: &str) -> Outcome {
    let Some(node) = desktop::fleet::resolve_member(home, target) else {
        orbist_trace::event!("device.address_refused", "reason": "not_found");
        return Err(format!("No such device: {target}"));
    };
    home.set_member_address(&node, address)
        .map_err(|refusal| format!("{refusal:?}"))?;
    orbist_trace::event!("device.address_changed");
    Ok(())
}

fn start_home_move(home: &mut Coordinator, target: &str) -> Outcome {
    orbist_trace::skip!(
        "Delegates to Coordinator::start_home_move which records fleet.home_move_started"
    );
    let target = member_name(home, target);
    let projects = desktop::fleet::home_move_projects(home).map_err(text)?;
    let now = crate::view::millis();
    let id = format!("move-{now}");
    home.start_home_move(&id, &target, &projects, now)
        .map(drop)
        .map_err(text)
}

fn retry_home_move(home: &mut Coordinator, id: &str) -> Outcome {
    orbist_trace::skip!("Delegates to Coordinator home move helpers which record the transition");
    let moves = home.home_moves().map_err(text)?;
    let prior = moves
        .iter()
        .find(|moving| moving.id == id)
        .filter(|moving| moving.status != MoveStatus::Completed)
        .ok_or("no interrupted move to retry")?;
    if prior.status == MoveStatus::Active {
        let projects = desktop::fleet::home_move_projects(home).map_err(text)?;
        return home
            .advance_home_move(&prior.id, &projects, crate::view::millis())
            .map(drop)
            .map_err(text);
    }
    let target = prior.target.clone();
    start_home_move(home, &target)
}

fn member_name(home: &Coordinator, node: &str) -> String {
    orbist_trace::skip!("Read-only resolution of a member key to the replica name");
    desktop::fleet::resolve_member(home, node).map_or_else(
        || node.to_owned(),
        |key| {
            home.member_name(&key)
                .filter(|name| !name.is_empty())
                .unwrap_or(&key.0)
                .to_owned()
        },
    )
}

fn appoint_node(home: &mut Coordinator, node: &str, witness: bool) -> Outcome {
    orbist_trace::skip!("Coordinator records voter changes");
    let resolved = member_name(home, node);
    if witness {
        home.appoint_witness(&resolved).map_err(text)
    } else {
        home.appoint_standby(&resolved).map_err(text)
    }
}

fn output(outcome: Result<Value, String>) -> LocalReply {
    orbist_trace::skip!("Reply formatting helper; callers already trace the request");
    outcome.map_or_else(|reason| LocalReply::Refused { reason }, LocalReply::Output)
}

fn skills_folder_program(platform: work::Platform) -> &'static str {
    orbist_trace::skip!("Maps platform to its default file manager executable");
    match platform {
        work::Platform::MacOs => "open",
        work::Platform::Windows => "explorer",
        work::Platform::Linux => "xdg-open",
    }
}

fn spawn_and_reap(
    command: &mut std::process::Command,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    orbist_trace::skip!("Spawns a file manager child and reaps it on a background thread");
    let mut child = command.spawn()?;
    std::thread::Builder::new()
        .name("orbist-skills-open-wait".into())
        .stack_size(64 * 1024)
        .spawn(move || {
            drop(child.wait());
        })
}

fn open_skills_folder_with_program(
    data: &Path,
    platform: work::Platform,
    disabled: bool,
    program_lookup: impl FnOnce(work::Platform) -> &'static str,
) -> Result<(Value, Option<std::thread::JoinHandle<()>>), String> {
    orbist_trace::skip!("Delegates to open_skills_folder_with_name which traces the outcome");
    let program = program_lookup(platform);
    let mut reaper = None;
    let value = open_skills_folder_with_name(data, program, disabled, |command| {
        reaper = Some(spawn_and_reap(command)?);
        Ok(())
    })?;
    Ok((value, reaper))
}

fn open_skills_folder_with_name(
    data: &Path,
    program: &str,
    disabled: bool,
    opener: impl FnOnce(&mut std::process::Command) -> std::io::Result<()>,
) -> Result<Value, String> {
    let dir = work::ensure_personal_skills_dir(data).map_err(text)?;
    let abs_dir = std::path::absolute(&dir).map_err(text)?;
    let path = abs_dir.to_string_lossy().into_owned();
    if disabled {
        orbist_trace::event!("skills.folder_opened", "spawned": false);
        return Ok(json!({
            "path": path,
            "opened": false,
            "reason": "folder_ready",
            "note": "Folder ready",
        }));
    }
    let mut command = std::process::Command::new(program);
    command.arg(&abs_dir);
    match opener(&mut command) {
        Ok(()) => {
            orbist_trace::event!("skills.folder_opened", "spawned": true);
            Ok(json!({ "path": path, "opened": true }))
        }
        Err(err) => {
            orbist_trace::event!("skills.folder_opened", "spawned": false);
            let error = err.to_string();
            Ok(json!({
                "path": path,
                "opened": false,
                "reason": "opener_failed",
                "program": program,
                "error": error,
                "note": format!("Could not open file manager ({program}): {error}"),
            }))
        }
    }
}

#[cfg(test)]
fn open_skills_folder_with(
    data: &Path,
    platform: work::Platform,
    disabled: bool,
    opener: impl FnOnce(&mut std::process::Command) -> std::io::Result<()>,
) -> Result<Value, String> {
    open_skills_folder_with_name(data, skills_folder_program(platform), disabled, opener)
}

fn open_skills_folder(data: &Path) -> Result<Value, String> {
    orbist_trace::skip!("Delegates to open_skills_folder_with_program which traces the outcome");
    let disabled = cfg!(test) || std::env::var_os("ORBIST_DISABLE_SYSTEM_OPEN").is_some();
    open_skills_folder_with_program(
        data,
        work::Platform::current(),
        disabled,
        skills_folder_program,
    )
    .map(|(value, _reaper)| value)
}

#[allow(clippy::too_many_lines)]
fn work_request(home: &mut Coordinator, data: &Path, request: LocalRequest) -> LocalReply {
    orbist_trace::skip!("Carries work request payloads that stay out of the trace");
    let done = match request {
        LocalRequest::MachinePolicy { node, update } => {
            return output(desktop::machine::configure(
                home,
                data,
                node.as_deref(),
                update,
            ));
        }
        LocalRequest::ExpireSession { task } => {
            work::expire_session(&mut Journal(home), &TaskId(task)).map_err(text)
        }
        LocalRequest::TeachLesson { project, lesson } => {
            work::teach(home, ProjectId(project), &lesson).map_err(text)
        }
        LocalRequest::RecallLessons { project } => {
            let id = ProjectId(project);
            return output(
                work::applicable(home, id)
                    .and_then(|applicable| {
                        let episodes = work::recall(home, id)?;
                        Ok(json!({ "applicable": applicable, "episodes": episodes }))
                    })
                    .map_err(text),
            );
        }
        LocalRequest::SaveRunbook {
            project,
            name,
            steps,
        } => work::save_runbook(home, ProjectId(project), &name, &steps).map_err(text),
        LocalRequest::ListSkills { project } => {
            let mut migration_errors = match work::migrate_runbooks(home, data) {
                Ok(report) => report.errors,
                Err(error) => {
                    return LocalReply::Refused {
                        reason: text(error),
                    };
                }
            };
            let folder = work::personal_skills_dir(data)
                .to_string_lossy()
                .into_owned();
            return output(
                work::list_skills(home, data, project)
                    .map(|mut skills| {
                        for skill in &mut skills {
                            if let Some(err) = migration_errors.remove(&skill.name) {
                                skill.sync_error = Some(err);
                            }
                        }
                        json!({ "skills": skills, "folder": folder })
                    })
                    .map_err(text),
            );
        }
        LocalRequest::SaveSkill {
            project,
            slug,
            name,
            description,
            body,
            enabled,
            expected_disk_hash,
        } => {
            return output(
                work::save_skill_checked(
                    home,
                    data,
                    (project != 0).then_some(project),
                    slug.as_deref(),
                    &name,
                    &description,
                    &body,
                    enabled,
                    expected_disk_hash.as_deref(),
                )
                .map(|skill| json!({ "skill": skill }))
                .map_err(|err| match err {
                    work::MemoryError::ChangedOnDisk(skill_name) => {
                        format!("changed_on_disk:{skill_name}")
                    }
                    other => text(other),
                }),
            );
        }
        LocalRequest::DeleteSkill {
            project,
            slug,
            expected_disk_hash,
        } => work::delete_skill(home, data, project, &slug, expected_disk_hash.as_deref()).map_err(
            |err| match err {
                work::MemoryError::ChangedOnDisk(skill_name) => {
                    format!("changed_on_disk:{skill_name}")
                }
                other => text(other),
            },
        ),
        LocalRequest::CopySkill { name, project } => {
            return output(
                work::copy_built_in_skill(home, data, &name, project)
                    .map(|skill| json!({ "skill": skill }))
                    .map_err(text),
            );
        }
        LocalRequest::ToggleSkill {
            project,
            slug,
            enabled,
        } => work::toggle_skill(home, project, &slug, enabled).map_err(text),
        LocalRequest::OpenSkillsFolder => {
            return output(open_skills_folder(data));
        }
        LocalRequest::AllowCommands { task, limit } => {
            desktop::allow_task_commands(home, data, &task, limit)
        }
        LocalRequest::WithdrawCommands { task } => {
            desktop::withdraw_task_commands(home, data, &task)
        }
        LocalRequest::RunCommand { task, command } => {
            return output(
                desktop::run_task_command(home, data, &task, &command)
                    .map(|ran| json!({ "succeeded": ran.succeeded, "output": ran.output })),
            );
        }
        LocalRequest::CommandRecord { task } => {
            return output(
                work::command_record(home, &TaskId(task))
                    .map_err(text)
                    .and_then(|record| serde_json::to_value(record).map_err(text)),
            );
        }
        LocalRequest::PinTask { task } => {
            work::pin_task(home, &TaskId(task)).map_err(|refusal| format!("{refusal:?}"))
        }
        LocalRequest::CloseTask { task, at } => {
            work::close_task(home, &TaskId(task), at).map_err(|refusal| format!("{refusal:?}"))
        }
        LocalRequest::PreviewCleanSession { task } => {
            return output(preview_clean_session(home, &task));
        }
        LocalRequest::CleanSession {
            task,
            options,
            request_id,
        } => {
            return output(clean_session(home, &task, options, request_id.as_deref()));
        }
        LocalRequest::RetainTasks { cutoff, confirmed } => {
            return output(if confirmed {
                work::retain_tasks(home, cutoff)
                    .map(|removed| {
                        let tasks: Vec<String> = removed.into_iter().map(|id| id.0).collect();
                        json!({ "removed": tasks })
                    })
                    .map_err(text)
            } else {
                Err("confirm retention before removing expired tasks".to_owned())
            });
        }
        LocalRequest::SetCopyRetention { days } => {
            return output(crate::copies::set_retention(home, data, days));
        }
        LocalRequest::ExportHistory => {
            return output(
                desktop::export_history(home)
                    .and_then(|exported| serde_json::to_value(exported).map_err(text)),
            );
        }
        other => Err(format!("{other:?} is not a settings request")),
    };
    done.map_or_else(
        |reason| LocalReply::Refused { reason },
        |()| LocalReply::Done,
    )
}

fn task_cleanup_context(
    home: &Coordinator,
    task: &str,
    now: u64,
) -> Result<(bool, Option<String>, Option<String>, bool), String> {
    orbist_trace::skip!("Read-only lookup of run state and worker liveness for session cleanup");
    let running = desktop::runs(home).map_err(text)?.into_iter().any(|run| {
        run.task == task
            && matches!(
                run.state,
                desktop::RunState::Waiting
                    | desktop::RunState::Working
                    | desktop::RunState::WaitingOnUser
            )
    });
    let local_node = &home.identity().node_key;
    let latest_assignment = home
        .assignments()
        .filter(|(id, _)| id.task_id.0 == task)
        .max_by(|(left, _), (right, _)| left.attempt_id.0.cmp(&right.attempt_id.0));
    let remote = latest_assignment.and_then(|(id, assignment)| {
        (assignment.node != *local_node).then(|| (assignment.node.clone(), id.attempt_id.0.clone()))
    });
    let (worker_name, attempt_id, remote_offline) = match remote {
        Some((node, attempt)) => {
            let offline = home
                .status(&node, orbist_protocol::Timestamp(now))
                .is_none_or(|status| status.liveness != orbist_fleet::Liveness::Online);
            (Some(node.0), Some(attempt), offline)
        }
        None => (None, None, false),
    };
    Ok((running, worker_name, attempt_id, remote_offline))
}

pub(crate) fn preview_clean_session_details(
    home: &Coordinator,
    task: &str,
) -> Result<work::TaskDeletionPreview, String> {
    orbist_trace::skip!("Read-only typed preview of session cleanup impact");
    let now = crate::view::millis();
    let (running, remote_worker, _, remote_offline) = task_cleanup_context(home, task, now)?;
    work::preview_task_deletion(
        home,
        &TaskId(task.to_owned()),
        running,
        remote_worker,
        remote_offline,
    )
    .map_err(text)
}

pub(crate) fn preview_clean_session(home: &Coordinator, task: &str) -> Result<Value, String> {
    orbist_trace::skip!("Read-only preview of session cleanup impact");
    let preview = preview_clean_session_details(home, task)?;
    serde_json::to_value(preview).map_err(text)
}

pub(crate) fn check_clean_session(
    home: &Coordinator,
    task: &str,
    options: orbist_protocol::SessionCleanupOptions,
) -> Result<work::SessionCleanupPlan, String> {
    orbist_trace::skip!("Read-only pre-flight eligibility check for session cleanup");
    let now = crate::view::millis();
    let (running, remote_worker, _, remote_offline) = task_cleanup_context(home, task, now)?;
    let task_id = TaskId(task.to_owned());
    let pinned = work::is_pinned_for_cleanup(home, &task_id).map_err(text)?;
    let has_dependents = work::has_dependents(home, &task_id).map_err(text)?;
    work::plan_session_cleanup(work::SessionCleanupInput {
        running,
        pinned,
        has_dependents,
        remote_assigned: remote_worker.is_some(),
        remote_offline,
        options,
    })
    .map_err(|refusal| refusal.to_string())
}

pub(crate) fn clean_session(
    home: &mut Coordinator,
    task: &str,
    options: orbist_protocol::SessionCleanupOptions,
    request_id: Option<&str>,
) -> Result<Value, String> {
    let receipt_key = request_id
        .filter(|id| !id.is_empty() && !id.contains('/'))
        .map(|id| format!("clean-receipt/{task}/{id}"));
    if let Some(key) = &receipt_key
        && let Some(record) = home
            .records(orbist_store::Scope::Engine)
            .map_err(text)?
            .into_iter()
            .find(|record| record.key == *key)
        && let Ok(cached) = serde_json::from_value::<work::SessionCleanupOutcome>(record.value)
    {
        orbist_trace::event!("settings.session_cleaned_replayed", "task": task);
        return serde_json::to_value(cached).map_err(text);
    }
    let now = crate::view::millis();
    let (running, remote_worker, remote_attempt, remote_offline) =
        task_cleanup_context(home, task, now)?;
    let task_id = TaskId(task.to_owned());
    let pinned = work::is_pinned_for_cleanup(home, &task_id).map_err(text)?;
    let has_dependents = work::has_dependents(home, &task_id).map_err(text)?;
    let input = work::SessionCleanupInput {
        running,
        pinned,
        has_dependents,
        remote_assigned: remote_worker.is_some(),
        remote_offline,
        options,
    };
    let outcome = work::clean_task_session(
        home,
        &task_id,
        input,
        remote_worker.as_deref(),
        remote_attempt.as_deref(),
        request_id.unwrap_or_default(),
        now,
        &mut desktop::HostProcesses,
    )?;
    if let Some(key) = receipt_key
        && !outcome.history_deleted
    {
        let value = serde_json::to_value(&outcome).map_err(text)?;
        let change = orbist_store::Change::Put(orbist_store::Record {
            scope: orbist_store::Scope::Engine,
            key,
            updated_at: now,
            value,
        });
        if let Err(error) = home.commit_with(None, &[change]) {
            orbist_trace::err!("cannot store cleanup receipt for {task}: {error}");
        }
    }
    if !remote_offline && let Some(worker) = outcome.queued_remote.as_ref() {
        drop(work::dispatch_pending_remote_cleanups(
            home,
            &NodeKey(worker.clone()),
            now,
        ));
    }
    orbist_trace::event!(
        "settings.session_cleaned",
        "task": task,
        "deleted_history": outcome.history_deleted,
        "queued_remote": outcome.queued_remote.is_some(),
    );
    serde_json::to_value(outcome).map_err(text)
}

fn list_knowledge(home: &Coordinator) -> Result<LocalReply, String> {
    orbist_trace::skip!("Read-only knowledge list query");
    let entries = work::recall_entries(home).map_err(text)?;
    let collections = work::collections(home).map_err(text)?;
    let items: Vec<Value> = entries
        .into_iter()
        .map(|recalled| {
            json!({
                "id": recalled.entry.id,
                "collection": recalled.entry.collection,
                "kind": match recalled.entry.kind {
                    work::Kind::Finding => "finding",
                    work::Kind::Reference => "reference",
                    work::Kind::Direction => "direction",
                },
                "text": recalled.entry.text,
                "source": recalled.entry.source,
                "missing": recalled.missing,
            })
        })
        .collect();
    let collections: Vec<Value> = collections
        .into_iter()
        .map(|(name, enabled)| json!({ "name": name, "enabled": enabled }))
        .collect();
    Ok(LocalReply::Output(
        json!({ "entries": items, "collections": collections }),
    ))
}

fn open_artifact(home: &Coordinator, task: &str, name: &str) -> Result<LocalReply, String> {
    let viewer = home.identity().clone();
    let task_id = TaskId(task.to_owned());
    let (listed, bytes) = work::open_artifact(home, &viewer, &task_id, name).map_err(text)?;
    let preview = String::from_utf8(bytes.clone()).ok();
    orbist_trace::event!("settings.artifact_opened", "task": task, "size": bytes.len());
    Ok(LocalReply::Output(json!({
        "task": listed.task,
        "name": listed.shared.name,
        "digest": listed.shared.digest,
        "size": listed.shared.size,
        "details": listed.details,
        "content": preview,
    })))
}

fn parse_advice_kind(kind: &str) -> Result<work::Advice, String> {
    orbist_trace::skip!("Pure advice kind parser");
    match kind {
        "preference" | "Preference" => Ok(work::Advice::Preference),
        "guard" | "Guard" => Ok(work::Advice::Guard),
        _ => Err(format!("unknown suggestion kind: {kind}")),
    }
}

fn project_folder(home: &Coordinator, project: ProjectId) -> Result<PathBuf, String> {
    orbist_trace::skip!("Read-only project folder lookup");
    work::spec_folder(home, project).map_err(text)
}

fn task_root(home: &Coordinator, task: &str) -> Result<PathBuf, String> {
    orbist_trace::skip!("Read-only task workspace root lookup");
    let found = desktop::task_of(home, task)
        .map_err(text)?
        .ok_or_else(|| "no such task".to_owned())?;
    match found.target {
        NavigationTarget::Project(project) => project_folder(home, project),
        NavigationTarget::Global => Err("global tasks have no project folder".to_owned()),
    }
}

pub(crate) fn probe_discovery(home: &mut Coordinator) {
    orbist_trace::skip!("Best-effort Tailscale and LAN peer discovery without auto-trust");
    let local_node = home.identity().node_key.clone();
    let now = home.now();
    if orbist_net::system_socket().is_some()
        && let Some(peers) = std::thread::spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()
                .and_then(|rt| {
                    rt.block_on(async {
                        tokio::time::timeout(
                            std::time::Duration::from_millis(350),
                            orbist_net::LocalApi::system().peers(),
                        )
                        .await
                        .ok()
                        .and_then(Result::ok)
                    })
                })
        })
        .join()
        .ok()
        .flatten()
    {
        for peer in peers {
            if peer.identity.node_key == local_node {
                continue;
            }
            if home
                .status(&peer.identity.node_key, now)
                .is_some_and(|status| status.liveness != orbist_fleet::Liveness::Revoked)
            {
                continue;
            }
            home.report_discovered(orbist_protocol::fleet::DiscoveredDevice {
                id: peer.identity.node_key.0.clone(),
                name: peer.identity.device_name,
                address: peer.address.to_string(),
                transport: "Tailscale".to_owned(),
                fingerprint: peer.identity.node_key.0,
            });
        }
    }
    if let Ok(daemon) = mdns_sd::ServiceDaemon::new()
        && let Ok(receiver) = daemon.browse("_orbist._tcp.local.")
    {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(120);
        while let Some(wait) = deadline.checked_duration_since(std::time::Instant::now()) {
            let Ok(event) = receiver.recv_timeout(wait) else {
                break;
            };
            if let mdns_sd::ServiceEvent::ServiceResolved(info) = event {
                let fullname = info.get_fullname().to_owned();
                let address = info
                    .get_addresses_v4()
                    .into_iter()
                    .next()
                    .map_or_else(String::new, |ip| {
                        std::net::SocketAddr::from((ip, info.get_port())).to_string()
                    });
                if address.is_empty() {
                    continue;
                }
                let name = info.get_hostname().trim_end_matches('.').to_owned();
                let node = NodeKey(fullname.clone());
                if node == local_node {
                    continue;
                }
                if home
                    .status(&node, now)
                    .is_some_and(|status| status.liveness != orbist_fleet::Liveness::Revoked)
                {
                    continue;
                }
                home.report_discovered(orbist_protocol::fleet::DiscoveredDevice {
                    id: fullname.clone(),
                    name,
                    address,
                    transport: "LAN".to_owned(),
                    fingerprint: fullname,
                });
            }
        }
        drop(daemon.stop_browse("_orbist._tcp.local."));
        drop(daemon.shutdown());
    }
}

fn fleet_reply(home: &mut Coordinator, data: &Path, request: &LocalRequest) -> Option<LocalReply> {
    orbist_trace::skip!("Dispatches fleet discovery, pairing, configuration and import requests");
    let now_ms = crate::view::millis();
    match request {
        LocalRequest::DiscoverDevices => {
            probe_discovery(home);
            orbist_trace::event!("device.discovered_listed");
            Some(LocalReply::DiscoveredDevices(home.discovered().to_vec()))
        }
        LocalRequest::AuthorizeDevice {
            name,
            profile,
            address: _,
            fingerprint,
        } => Some(data_reply(
            desktop::fleet::pairing::authorize(
                home,
                data,
                name,
                *profile,
                fingerprint.as_deref(),
                now_ms,
            )
            .map(|view| {
                if let Some(fp) = fingerprint.as_deref()
                    && !fp.trim().is_empty()
                {
                    drop(desktop::fleet::config::set_member_profile(
                        home,
                        &NodeKey(fp.trim().to_owned()),
                        *profile,
                    ));
                }
                LocalReply::Pairing(Box::new(view))
            }),
        )),
        LocalRequest::CancelPairing { offer_id } => Some(data_reply(
            desktop::fleet::pairing::cancel(home, offer_id).map(|()| LocalReply::Done),
        )),
        LocalRequest::RevokePairing { target } => Some(data_reply(
            desktop::fleet::pairing::revoke(home, target).map(|()| LocalReply::Done),
        )),
        LocalRequest::MachineConfiguration { node } => Some(data_reply(
            desktop::fleet::config::machine_configuration(home, node)
                .map_err(text)
                .map(|cfg| LocalReply::MachineConfiguration(Box::new(cfg))),
        )),
        LocalRequest::EditMachineSetting { node, key, value } => Some(data_reply(
            desktop::fleet::config::edit_machine_setting(home, node, key, value, now_ms)
                .map(|cfg| LocalReply::MachineConfiguration(Box::new(cfg))),
        )),
        LocalRequest::ResolveSettingConflict {
            node,
            key,
            keep_ours,
        } => Some(data_reply(
            desktop::fleet::config::resolve_setting_conflict(home, node, key, *keep_ours, now_ms)
                .map(|cfg| LocalReply::MachineConfiguration(Box::new(cfg))),
        )),
        LocalRequest::SetStandaloneHomes { .. } => Some(data_reply(Err(
            "Standalone harness homes were removed; logins keep their existing home".to_owned(),
        ))),
        LocalRequest::RetryMachineSettings { node } => Some(data_reply(
            desktop::fleet::config::retry_machine_settings(home, node)
                .map(|cfg| LocalReply::MachineConfiguration(Box::new(cfg))),
        )),
        _ => import_reply(data, request, now_ms),
    }
}

fn import_reply(data: &Path, request: &LocalRequest, now_ms: u64) -> Option<LocalReply> {
    orbist_trace::skip!("Preview and apply branches trace import decisions");
    match request {
        LocalRequest::PreviewImportHome { source, local } => {
            orbist_trace::event!("home.import_preview", "local": *local);
            let unused = data.join(format!("import-preview-{now_ms}"));
            let preview = orbist_engine::setup::import::migrate(
                Path::new(source),
                &unused,
                *local,
                false,
                false,
            )
            .map(|mut value| {
                if let Some(map) = value.as_object_mut()
                    && map.get("warning").is_none_or(Value::is_null)
                {
                    map.insert(
                        "warning".to_owned(),
                        json!("Review selection carefully; credentials and runtime secrets are excluded."),
                    );
                }
                LocalReply::ImportPreview(value)
            });
            Some(data_reply(preview))
        }
        LocalRequest::ImportHome {
            source,
            destination,
            local,
            acknowledge,
            open_pr,
        } => {
            orbist_trace::event!("home.import_apply", "local": *local, "open_pr": *open_pr);
            let target = if destination.trim().is_empty() {
                data.join(format!("imported-home-{now_ms}"))
            } else {
                let candidate = PathBuf::from(destination.trim());
                if candidate.is_absolute() {
                    candidate
                } else {
                    data.join(candidate)
                }
            };
            let result = orbist_engine::setup::import::migrate(
                Path::new(source),
                &target,
                *local,
                true,
                *acknowledge,
            )
            .map(|mut value| {
                if let Some(map) = value.as_object_mut() {
                    map.insert("destination".to_owned(), json!(target.to_string_lossy()));
                    if *open_pr {
                        map.insert("pr_requested".to_owned(), json!(true));
                    }
                }
                LocalReply::Output(value)
            });
            Some(data_reply(result))
        }
        _ => None,
    }
}

pub(crate) fn answer(
    home: &mut Coordinator,
    data: &std::path::Path,
    request: LocalRequest,
) -> LocalReply {
    orbist_trace::skip!("Carries the user's settings answer, which must stay out of the trace");
    if let Some(reply) = data_request(home, data, &request) {
        return reply;
    }
    if let Some(reply) = fleet_reply(home, data, &request) {
        return reply;
    }
    if let LocalRequest::InvokeIntegration {
        name,
        action,
        arguments,
        confirmed,
    } = request
    {
        return crate::integrations::invoke(home, data, &name, &action, &arguments, confirmed)
            .map_or_else(
                |error| LocalReply::Refused {
                    reason: text(error),
                },
                LocalReply::Output,
            );
    }
    if let LocalRequest::InvokeMediaProvider {
        kind,
        effect,
        prompt,
    } = request
    {
        return work::invoke_media_provider(home, data, kind, &effect, &prompt).map_or_else(
            |error| LocalReply::Refused {
                reason: error.to_string(),
            },
            |output| LocalReply::Output(json!({ "output": output })),
        );
    }
    if matches!(
        request,
        LocalRequest::ReadSystem1 { .. } | LocalRequest::EditSystem1 { .. }
    ) {
        return crate::system1::settings(home, data, &request);
    }
    if matches!(
        request,
        LocalRequest::MachinePolicy { .. }
            | LocalRequest::ExpireSession { .. }
            | LocalRequest::TeachLesson { .. }
            | LocalRequest::RecallLessons { .. }
            | LocalRequest::SaveRunbook { .. }
            | LocalRequest::ListSkills { .. }
            | LocalRequest::SaveSkill { .. }
            | LocalRequest::DeleteSkill { .. }
            | LocalRequest::CopySkill { .. }
            | LocalRequest::ToggleSkill { .. }
            | LocalRequest::OpenSkillsFolder
            | LocalRequest::AllowCommands { .. }
            | LocalRequest::WithdrawCommands { .. }
            | LocalRequest::RunCommand { .. }
            | LocalRequest::CommandRecord { .. }
            | LocalRequest::PinTask { .. }
            | LocalRequest::CloseTask { .. }
            | LocalRequest::PreviewCleanSession { .. }
            | LocalRequest::CleanSession { .. }
            | LocalRequest::RetainTasks { .. }
            | LocalRequest::ExportHistory
            | LocalRequest::SetCopyRetention { .. }
    ) {
        return work_request(home, data, request);
    }
    if let LocalRequest::EditRule { rule, edit } = request {
        let is_create = matches!(edit, RuleEdit::CreateDraft { .. });
        return match edit_rule(home, rule, edit) {
            Ok(Some(id)) if is_create => LocalReply::Output(json!({ "id": id })),
            Ok(_) => LocalReply::Done,
            Err(reason) => LocalReply::Refused { reason },
        };
    }
    answer_rule_or_setting(home, data, request)
}

fn answer_rule_or_setting(
    home: &mut Coordinator,
    data: &Path,
    request: LocalRequest,
) -> LocalReply {
    orbist_trace::skip!("Simulation is read-only and setting edits trace at dispatch");
    if let LocalRequest::SimulateRule {
        rule,
        when,
        what,
        only_if,
        zone,
        project,
        device,
        harness,
        account,
        model,
        fallback_to_auto,
    } = request
    {
        let base = if rule != 0 {
            desktop::rules(home)
                .map_err(text)
                .ok()
                .and_then(|list| list.into_iter().find(|r| r.id == rule))
        } else {
            None
        };
        let draft = desktop::Rule {
            id: rule,
            name: base
                .as_ref()
                .map_or_else(|| "Draft".into(), |r| r.name.clone()),
            project: project.or_else(|| base.as_ref().and_then(|r| r.project)),
            when: when.unwrap_or_else(|| {
                base.as_ref()
                    .map_or_else(|| "every day at 09:00".into(), |r| r.when.clone())
            }),
            what: what
                .unwrap_or_else(|| base.as_ref().map_or_else(String::new, |r| r.what.clone())),
            only_if: only_if.unwrap_or_else(|| {
                base.as_ref()
                    .map_or_else(String::new, |r| r.only_if.clone())
            }),
            minutes: base.as_ref().map_or(30, |r| r.minutes),
            zone: zone.unwrap_or_else(|| {
                base.as_ref()
                    .map_or_else(|| "UTC".into(), |r| r.zone.clone())
            }),
            approved: base.and_then(|r| r.approved),
            placement: match desktop::RulePlacement::from_fields(
                device,
                harness,
                account,
                model.as_deref(),
            ) {
                Ok(pin) => pin,
                Err(reason) => return LocalReply::Refused { reason },
            },
            fallback_to_auto,
        };
        let sim = desktop::simulate_rule(home, &draft, crate::view::millis());
        return LocalReply::Output(serde_json::to_value(sim).unwrap_or_default());
    }
    apply_settings(home, data, request).map_or_else(
        |reason| LocalReply::Refused { reason },
        |()| LocalReply::Done,
    )
}

fn apply_settings(home: &mut Coordinator, data: &Path, request: LocalRequest) -> Outcome {
    orbist_trace::skip!("Dispatches settings mutations to traced engine handlers");
    match request {
        LocalRequest::AddProject { folder, goal } => {
            add_project(home, &folder, &goal, None).map(|_| ())
        }
        LocalRequest::RemoveProject { project } => remove_project(home, ProjectId(project)),
        LocalRequest::EditProject { project, edit } => edit_project(home, project, edit),
        LocalRequest::SelectModel {
            slot,
            harness,
            model,
        } => decode(harness).and_then(|harness| {
            execution::select_model(&mut Journal(home), &slot, harness, &decode(model)?)
                .map(drop)
                .map_err(text)
        }),
        LocalRequest::EditRule { rule, edit } => edit_rule(home, rule, edit).map(drop),
        LocalRequest::RemoveRule { rule } => desktop::remove_rule(home, rule).map_err(text),
        LocalRequest::CopyRunbook { name, project } => {
            work::copy_runbook(home, ProjectId(0), &name, ProjectId(project)).map_err(text)
        }
        LocalRequest::EnableRunbook {
            project,
            name,
            enabled,
        } => work::enable_runbook(home, ProjectId(project), &name, enabled)
            .map(drop)
            .map_err(text),
        LocalRequest::ApproveProposal { name, wording } => {
            desktop::approve_proposal(home, &name, wording.as_deref()).map_err(text)
        }
        LocalRequest::DismissProposal { name } => {
            desktop::dismiss_proposal(home, &name).map_err(text)
        }
        LocalRequest::RemoveJob { scope, pid } => {
            desktop::remove_job(home, &scope, pid).map_err(text)
        }
        LocalRequest::SetHeavyConfig {
            allowlist,
            pre_hook,
            post_hook,
        } => work::set_heavy_config(
            home,
            &work::HeavyConfig {
                allowlist,
                pre_hook,
                post_hook,
            },
        )
        .map_err(text),
        LocalRequest::Follow {
            target,
            task,
            notice,
        } => follow(home, target, &task, &notice),
        LocalRequest::Revoke { node } => {
            let key = desktop::fleet::resolve_member(home, &node).unwrap_or(NodeKey(node));
            home.revoke(&key).map_err(|refusal| format!("{refusal:?}"))
        }
        LocalRequest::DeviceUpdate { node, version } => {
            let version = version.unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
            device_control(home, &node, DeviceControl::Update { version })
        }
        LocalRequest::DeviceRestart { node } => device_control(home, &node, DeviceControl::Restart),
        LocalRequest::RenameDevice { node, name } => rename_device(home, &node, &name),
        LocalRequest::ChangeDeviceAddress { node, address } => {
            change_device_address(home, &node, &address)
        }
        other => fleet_request(home, data, other),
    }
}

fn fleet_request(home: &mut Coordinator, data: &Path, request: LocalRequest) -> Outcome {
    orbist_trace::skip!("Fleet transitions trace in the coordinator");
    match request {
        LocalRequest::StartHomeMove { target } => start_home_move(home, &target),
        LocalRequest::CancelHomeMove { id } => home.cancel_home_move(&id).map_err(text),
        LocalRequest::RetryHomeMove { id } => retry_home_move(home, &id),
        LocalRequest::ManualTakeover { confirmed } => {
            home.manual_takeover(confirmed).map(drop).map_err(text)
        }
        LocalRequest::PlannedTakeover { target } => {
            let resolved = member_name(home, &target);
            home.planned_takeover(&resolved).map_err(text)
        }
        LocalRequest::AppointStandby { node } => appoint_node(home, &node, false),
        LocalRequest::AppointWitness { node } => appoint_node(home, &node, true),
        LocalRequest::SetPhoneApprover { pin, enabled } => {
            crate::phone::set_approver(home, &pin, enabled)
        }
        other => apply_service_settings(home, data, other),
    }
}

fn apply_service_settings(home: &mut Coordinator, data: &Path, request: LocalRequest) -> Outcome {
    orbist_trace::skip!(
        "Delegates credential, integration and provider changes without tracing secrets"
    );
    match request {
        LocalRequest::StoreCredential { name, value } => {
            crate::credentials::store(home, data, name, value.0, None)
        }
        LocalRequest::ReplaceCredential {
            name,
            value,
            expected_use,
        } => crate::credentials::store(home, data, name, value.0, Some(&expected_use)),
        LocalRequest::PiKey { provider, key } => {
            crate::credentials::pi_key(home, data, &provider, key.0)
        }
        LocalRequest::CustomEndpoint { base, key } => {
            crate::credentials::endpoint(home, data, &base, key.0)
        }
        LocalRequest::CheckSecret { name } => crate::credentials::check(data, &name),
        LocalRequest::SaveSecret { name, use_note } => {
            crate::credentials::metadata(home, name, use_note, true)
        }
        LocalRequest::RemoveSecret { name, expected_use } => {
            crate::credentials::remove(home, data, &name, expected_use.as_deref())
        }
        LocalRequest::ConfigureAccount {
            identity,
            setting,
            value,
        } => configure_account(home, &identity, setting, value.trim()),
        LocalRequest::AdmitSharedRun {
            identity,
            workspace,
            run,
        } => admit(home, &identity, &workspace, &run),
        LocalRequest::ChangeAccount { identity, change } => {
            let change = match change {
                AccountAction::Activate => desktop::AccountChange::Activate,
                AccountAction::Pause => desktop::AccountChange::Pause,
                AccountAction::Disconnect => desktop::AccountChange::Disconnect,
                AccountAction::FirstMate => desktop::AccountChange::FirstMate,
            };
            desktop::change_account(home, &identity, change).map_err(text)
        }
        LocalRequest::ConfigureIntegration { name, endpoint } => {
            crate::integrations::configure(home, data, name, endpoint).map_err(text)
        }
        LocalRequest::CheckIntegration { name } => {
            crate::integrations::check(home, data, &name).map_err(text)
        }
        LocalRequest::SetIntegrationPolicy { name, action, ask } => {
            work::set_integration_policy(home, &name, &action, ask).map_err(text)
        }
        LocalRequest::EnableIntegration { name, enabled } => {
            work::enable_integration(home, &name, enabled).map_err(text)
        }
        LocalRequest::EnableAction {
            name,
            action,
            enabled,
        } => work::enable_action(home, &name, &action, enabled).map_err(text),
        LocalRequest::RemoveIntegration { name } => {
            desktop::remove_integration(home, &name).map_err(text)
        }
        LocalRequest::ConfigureMediaProvider {
            kind,
            name,
            model,
            endpoint,
            api_key,
        } => work::configure_media_provider(
            home,
            data,
            kind,
            &name,
            &model,
            &endpoint,
            api_key.as_deref(),
        )
        .map(drop)
        .map_err(text),
        LocalRequest::WithdrawMediaProvider { kind } => {
            work::withdraw_media_provider(home, data, kind).map_err(text)
        }
        LocalRequest::Fleet(action) => desktop::fleet::apply(home, &action, crate::view::millis()),
        other => apply_context_request(home, other),
    }
}

fn switch_workspace_request(home: &mut Coordinator, workspace: &str) -> Outcome {
    orbist_trace::skip!("Delegates to work::switch_workspace and updates selection");
    work::switch_workspace(home, workspace).map_err(text)?;
    let keep = work::selected(home, PRINCIPAL)
        .map_err(text)?
        .is_some_and(|target| match target {
            NavigationTarget::Global => true,
            NavigationTarget::Project(id) => {
                work::project_workspace(home, id).ok().as_deref() == Some(workspace)
            }
        });
    if !keep {
        work::select(home, PRINCIPAL, NavigationTarget::Global)
            .map_err(|refusal| format!("{refusal:?}"))?;
    }
    Ok(())
}

fn approve_suggestion_request(
    home: &mut Coordinator,
    project: u64,
    kind: &str,
    subject: &str,
    wording: Option<&str>,
    personal: bool,
    receipt: &str,
) -> Outcome {
    orbist_trace::skip!("Delegates to traced preference or runbook approval handlers");
    let id = ProjectId(project);
    let parsed = parse_advice_kind(kind)?;
    let chosen = wording.unwrap_or(subject);
    match parsed {
        work::Advice::Preference => {
            let reach = if personal {
                work::Reach::Personal
            } else {
                work::Reach::Project(id)
            };
            work::approve_preference(home, receipt, reach, chosen).map_err(text)?;
        }
        work::Advice::Guard => {
            work::save_runbook(home, id, &format!("guard: {subject}"), chosen).map_err(text)?;
        }
    }
    work::dismiss(home, id, parsed, subject).map_err(text)
}

fn record_evidence_request(
    home: &mut Coordinator,
    task: String,
    criterion: Option<String>,
    check: Option<String>,
    finish: bool,
) -> Outcome {
    orbist_trace::skip!("Delegates to traced task verification and completion handlers");
    let id = TaskId(task);
    if let Some(criterion) = criterion {
        work::require(home, &id, &criterion).map_err(|refusal| format!("{refusal:?}"))?;
    }
    if let Some(check) = check {
        work::record_check(home, &id, &check).map_err(|refusal| format!("{refusal:?}"))?;
    }
    if finish {
        let spec = desktop::task_of(home, &id.0)
            .map_err(text)?
            .and_then(|found| match found.target {
                NavigationTarget::Project(project) => project_folder(home, project)
                    .ok()
                    .and_then(|folder| work::project_layout(home, project, &folder).ok())
                    .map(|layout| layout.spec.to_string_lossy().into_owned()),
                NavigationTarget::Global => None,
            });
        work::finish_task(home, &id, spec.as_deref()).map_err(|refusal| format!("{refusal:?}"))?;
    }
    Ok(())
}

fn apply_context_request(home: &mut Coordinator, request: LocalRequest) -> Outcome {
    orbist_trace::skip!("Dispatches workspace, knowledge, and living-spec requests");
    match request {
        LocalRequest::SwitchWorkspace { workspace } => switch_workspace_request(home, &workspace),
        LocalRequest::AddRepository { project, folder } => {
            local_folder(&folder).and_then(|folder| {
                work::add_repository(home, ProjectId(project), &folder).map_err(text)
            })
        }
        LocalRequest::RemoveRepository {
            project,
            repository,
        } => work::remove_repository(home, ProjectId(project), RepositoryId(repository))
            .map_err(text),
        LocalRequest::MoveRepository {
            project,
            repository,
            destination,
        } => work::move_repository(
            home,
            ProjectId(project),
            RepositoryId(repository),
            &home_relative(&destination),
        )
        .map_err(text),
        LocalRequest::SelectRepository {
            project,
            repository,
        } => work::select_repository(home, ProjectId(project), RepositoryId(repository))
            .map_err(text),
        LocalRequest::SaveKnowledge {
            id,
            collection,
            kind,
            text: body,
            source,
        } => {
            let entry = work::Entry {
                id,
                collection,
                kind: match kind {
                    KnowledgeKind::Finding => work::Kind::Finding,
                    KnowledgeKind::Reference => work::Kind::Reference,
                    KnowledgeKind::Direction => work::Kind::Direction,
                },
                text: body,
                source: PathBuf::from(source),
            };
            work::save_entry(home, &entry).map_err(text)
        }
        LocalRequest::RemoveKnowledge { id } => work::remove_entry(home, &id).map_err(text),
        LocalRequest::EnableKnowledgeCollection {
            collection,
            enabled,
        } => work::enable_collection(home, &collection, enabled).map_err(text),
        LocalRequest::NoteKnowledgeUsed { task, entry } => {
            work::note_knowledge_used(home, &TaskId(task), &entry).map_err(text)
        }
        LocalRequest::ShareArtifact { task, name } => {
            let root = task_root(home, &task)?;
            work::share_file(home, &TaskId(task), &root, &name).map_err(text)
        }
        other => apply_spec_and_advice_request(home, other),
    }
}

fn apply_spec_and_advice_request(home: &mut Coordinator, request: LocalRequest) -> Outcome {
    orbist_trace::skip!("Dispatches living-spec, drift, advice, and evidence requests");
    match request {
        LocalRequest::SetSpecLocation { project, path } => {
            let id = ProjectId(project);
            work::set_spec_location(home, id, &path).map_err(text)?;
            if let Ok(Some(mut saved)) = desktop::all_projects(home)
                .map(|list| list.into_iter().find(|known| known.id == id))
            {
                saved.settings.spec_path = path;
                desktop::save_project(home, id, &saved.settings).map_err(text)?;
            }
            Ok(())
        }
        LocalRequest::PublishSpec {
            project,
            update,
            base,
            content,
        } => {
            let id = ProjectId(project);
            let folder = project_folder(home, id)?;
            let file = work::project_layout(home, id, &folder).map_err(text)?.spec;
            let expected = if base.is_empty() {
                work::spec_digest("")
            } else {
                base
            };
            work::publish_spec(home, &update, &file, &expected, &content)
                .map(drop)
                .map_err(text)
        }
        LocalRequest::SaveInstructions {
            project,
            shared,
            private,
        } => {
            let id = ProjectId(project);
            let folder = project_folder(home, id)?;
            work::save_instructions(home, id, &folder, &shared, &private).map_err(text)
        }
        LocalRequest::CheckDrift {
            project,
            spec,
            documentation,
            code,
            tests,
            settings,
        } => {
            let id = ProjectId(project);
            let folder = project_folder(home, id)?;
            let sources = work::Sources {
                spec: &spec,
                documentation: &documentation,
                code: &code,
                tests: &tests,
            };
            let keys: Vec<&str> = settings.iter().map(String::as_str).collect();
            let found = work::scan_drift(&folder, &sources, &keys)?;
            work::apply_drift_scan(home, id, &found).map_err(text)
        }
        other => apply_advice_request(home, other),
    }
}

fn apply_advice_request(home: &mut Coordinator, request: LocalRequest) -> Outcome {
    orbist_trace::skip!("Dispatches advice, preference, and evidence requests");
    match request {
        LocalRequest::NoteCorrection {
            project,
            correction,
            evidence,
        } => work::note_correction(home, ProjectId(project), &correction, &evidence).map_err(text),
        LocalRequest::NoteFailure {
            project,
            failure,
            evidence,
            reproducible,
        } => work::note_failure(home, ProjectId(project), &failure, &evidence, reproducible)
            .map_err(text),
        LocalRequest::ApproveSuggestion {
            project,
            kind,
            subject,
            wording,
            personal,
            receipt,
        } => approve_suggestion_request(
            home,
            project,
            &kind,
            &subject,
            wording.as_deref(),
            personal,
            &receipt,
        ),
        LocalRequest::DismissSuggestion {
            project,
            kind,
            subject,
        } => {
            let parsed = parse_advice_kind(&kind)?;
            work::dismiss(home, ProjectId(project), parsed, &subject).map_err(text)
        }
        LocalRequest::UndoPreference { receipt } => {
            work::undo_preference(home, &receipt).map_err(text)
        }
        LocalRequest::PromotePreference { receipt } => {
            work::promote_preference(home, &receipt).map_err(text)
        }
        LocalRequest::RecordEvidence {
            task,
            criterion,
            check,
            finish,
        } => record_evidence_request(home, task, criterion, check, finish),
        other => Err(format!("{other:?} is not a settings request")),
    }
}

fn bind_account(
    journal: &mut Journal<'_>,
    account: &execution::SignIn,
    project: &str,
    role: &str,
) -> Outcome {
    orbist_trace::skip!("The settings handler records the role selection without account details");
    let model = execution::pool_account(journal, &account.identity)
        .map_err(text)?
        .metrics
        .remove("model")
        .unwrap_or_default();
    execution::bind_role(
        journal,
        &format!("{project}/{role}"),
        &execution::RoleBinding {
            driver: format!("{:?}", account.harness).to_ascii_lowercase(),
            account: account.identity.clone(),
            model,
        },
    )
    .map_err(text)
}

fn validate_workspaces(list: &[&str]) -> Outcome {
    orbist_trace::skip!("Validate private workspace identifiers before sharing");
    if list.len() < 2
        || list.iter().any(|s| {
            s.is_empty()
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
        || list.iter().all(|s| *s == list[0])
    {
        return Err("Enter at least two different workspace IDs".into());
    }
    Ok(())
}

fn validate_model(journal: &Journal<'_>, account: &execution::SignIn, value: &str) -> Outcome {
    orbist_trace::skip!("Check the configured model against the reviewed endpoint listing");
    if !value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_/.:".contains(&b))
        || value.starts_with('-')
    {
        return Err("Enter a model ID".into());
    }
    if account.method == execution::Method::CustomEndpoint
        && execution::account_models(journal, &account.identity)
            .map_err(text)?
            .is_some_and(|models| !models.iter().any(|m| m == value))
    {
        return Err("Choose a model listed by this endpoint".into());
    }
    Ok(())
}

fn configure_account(
    home: &mut Coordinator,
    id: &str,
    setting: orbist_protocol::local::AccountSetting,
    value: &str,
) -> Outcome {
    use orbist_protocol::local::AccountSetting as Field;
    orbist_trace::event!("account.configure","setting":setting);
    let accounts = desktop::accounts(home).map_err(text)?;
    let account = accounts
        .iter()
        .find(|a| a.sign_in.identity == id)
        .ok_or("Account disconnected")?;
    if value.is_empty() || value.len() > 160 || value.chars().any(char::is_control) {
        return Err("Enter a single value up to 160 characters".into());
    }
    let mut journal = Journal(home);
    let positive = || {
        value
            .parse::<u64>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or("Enter a positive whole number")
    };
    let list: Vec<_> = value.split(',').map(str::trim).collect();
    let project = |s: &str| {
        s == "global"
            || s.parse::<u64>()
                .is_ok_and(|id| id > 0 && id.to_string() == s)
    };
    let (key, stored) = match setting {
        Field::Rename => {
            if accounts
                .iter()
                .any(|a| a.sign_in.identity != id && a.label == value)
                || execution::mask_account_label(execution::Method::Subscription, value) != value
            {
                return Err("Choose a unique public account label".into());
            }
            ("label", value.to_owned())
        }
        Field::Model => {
            validate_model(&journal, &account.sign_in, value)?;
            ("model", value.into())
        }
        Field::Price => {
            execution::set_price(&mut journal, id, positive()?).map_err(text)?;
            ("price", value.into())
        }
        Field::Budget => ("budget", positive()?.to_string()),
        Field::UseOn => {
            if !list.iter().all(|s| project(s)) {
                return Err("Enter comma-separated project IDs or global".into());
            }
            execution::set_use_on(&mut journal, id, &list).map_err(text)?;
            ("projects", list.join(","))
        }
        Field::FirstMate | Field::Crewmate => {
            if !project(value) {
                return Err("Enter a project ID or global".into());
            }
            let role = if setting == Field::FirstMate {
                "first-mate"
            } else {
                "crewmate"
            };
            bind_account(&mut journal, &account.sign_in, value, role)?;
            (role, value.into())
        }
        Field::Share => {
            validate_workspaces(&list)?;
            ("workspaces", list.join(","))
        }
        Field::Reserve | Field::Cooldown => {
            if !matches!(value, "on" | "off") {
                return Err("Enter on or off".into());
            }
            if setting == Field::Reserve {
                (
                    "reserve",
                    if value == "on" { "interactive" } else { "off" }.into(),
                )
            } else {
                ("cooldown", value.into())
            }
        }
        Field::Cap if value == "off" => ("cap", value.into()),
        Field::Cap => (
            "cap",
            u32::try_from(positive()?)
                .map_err(|_| "Cap too large")?
                .to_string(),
        ),
    };
    execution::set_account_metric(&mut journal, id, key, &stored).map_err(text)
}

fn admit(home: &mut Coordinator, id: &str, workspace: &str, run: &str) -> Outcome {
    orbist_trace::event!("account.shared_admission");
    if run.len() > 160
        || run.chars().any(char::is_control)
        || !desktop::accounts(home)
            .map_err(text)?
            .iter()
            .any(|a| a.sign_in.identity == id && !a.paused)
    {
        return Err("No active account for this run".into());
    }
    let mut journal = Journal(home);
    if !execution::pool_account(&journal, id)
        .map_err(text)?
        .metrics
        .get("workspaces")
        .is_some_and(|s| s.split(',').any(|w| w == workspace))
    {
        return Err("Account not shared with this workspace".into());
    }
    if !execution::admit_shared_run(&mut journal, id, workspace, run, crate::view::millis())
        .map_err(text)?
    {
        return Err("Shared run already admitted or allowance unavailable".into());
    }
    Ok(())
}

fn target(home: &Coordinator, device: Option<NodeKey>) -> Result<NodeKey, String> {
    orbist_trace::skip!("Only exact enrollment keys are valid settings targets");
    let Some(node) = device else {
        return Ok(home.identity().node_key.clone());
    };
    if !home
        .status(&node, orbist_protocol::Timestamp(crate::view::millis()))
        .is_some_and(|s| s.role.runs_work() && s.liveness != orbist_fleet::Liveness::Revoked)
    {
        return Err("Device unavailable · no longer available".into());
    }
    if !home
        .capabilities(&node)
        .contains(orbist_protocol::control::SETTINGS)
    {
        return Err("unsupported".into());
    }
    Ok(node)
}

fn references(home: &Coordinator, data: &Path, node: &NodeKey) -> Result<Value, String> {
    use execution::Vault;
    orbist_trace::skip!("Expose availability only for built-in login and vault references");
    let mut result = json!({});
    if node == &home.identity().node_key {
        let secrets = desktop::secrets(home).map_err(text)?;
        let vault = execution::DeviceVault::new(data);
        for value in SettingKey::Reference.choices() {
            if let Some(provider) = value.pi_provider() {
                let name = execution::pi_reference(provider);
                let present = secrets.iter().any(|entry| {
                    entry.protected && entry.name == name && entry.use_note == provider
                }) && vault.contains(&name).unwrap_or(false);
                result[format!("{value:?}")] = json!(present);
            }
        }
    } else {
        let profiles = home
            .worker_profiles()
            .find(|(worker, ..)| *worker == node)
            .map_or(&[][..], |(_, profiles, ..)| profiles);
        for value in SettingKey::Reference.choices() {
            if let Some(name) = value.reference() {
                result[format!("{value:?}")] =
                    json!(profiles.iter().any(|profile| profile.account == name));
            }
        }
    }
    Ok(result)
}

fn config_view(home: &Coordinator, data: &Path, node: &NodeKey) -> Result<Value, String> {
    orbist_trace::skip!("Read-only effective device configuration");
    let config = home.device_settings(node).map_err(text)?;
    let mut resolved = serde_json::Map::new();
    let shared = if node == &home.identity().node_key {
        orbist_protocol::control::Values::new()
    } else {
        home.device_settings(&home.identity().node_key)
            .map_err(text)?
            .installed
    };
    for (key, row) in desktop::machine::device_layers(home, node).map_err(text)? {
        let desired = config
            .values
            .iter()
            .find(|(k, _)| format!("{k:?}") == key)
            .map(|(_, v)| format!("{v:?}"));
        resolved.insert(key, json!({"value":row.value,"winner":row.source,"policy_limit":row.policy_limit,"desired":desired}));
    }
    let last = home
        .status(node, orbist_protocol::Timestamp(crate::view::millis()))
        .map(|s| s.last_seen.0);
    let sign_in = home
        .control(node)
        .map_err(text)?
        .filter(|c| c.order.action == DeviceControl::SignInCodex)
        .map(|c| match c.state {
            orbist_fleet::ControlState::Waiting => "Waiting",
            orbist_fleet::ControlState::Sent => "Complete the device prompt on that computer",
            orbist_fleet::ControlState::Done => "Signed in",
            orbist_fleet::ControlState::Failed(_) => "Failed",
        });
    let history = orbist_engine::health::read_history(home, node, crate::view::millis() / 1000)
        .map_err(text)?;
    let free_mib = history.samples.last().map(|r| r.sample.pressure.free_mib);
    let references = references(home, data, node)?;
    Ok(
        json!({"target":node,"shared":shared,"references":references,"free_mib":free_mib,"settings":resolved,"revision":config,"last_contact_ms":last,"sign_in":sign_in}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    struct RelativeDirGuard(PathBuf);

    impl Drop for RelativeDirGuard {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    #[test]
    fn skills_folder_command_uses_exact_program_per_platform_with_spaces_and_dashes()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let data = temp.path().join("-skills with spaces");
        let expected_dir = std::path::absolute(data.join("skills"))?;
        let cases = [
            (work::Platform::Linux, "xdg-open"),
            (work::Platform::MacOs, "open"),
            (work::Platform::Windows, "explorer"),
        ];
        for (platform, expected_program) in cases {
            let mut captured_program = None;
            let mut captured_args = Vec::new();
            let reply = open_skills_folder_with(&data, platform, false, |command| {
                captured_program = Some(command.get_program().to_owned());
                captured_args = command.get_args().map(ToOwned::to_owned).collect();
                Ok(())
            })?;
            assert_eq!(
                captured_program.as_deref(),
                Some(std::ffi::OsStr::new(expected_program))
            );
            assert_eq!(captured_args, vec![expected_dir.as_os_str().to_owned()]);
            assert!(Path::new(&captured_args[0]).is_absolute());
            assert_eq!(
                reply,
                json!({
                    "path": expected_dir.to_string_lossy(),
                    "opened": true,
                })
            );
        }
        assert!(expected_dir.is_dir());
        Ok(())
    }

    #[test]
    fn skills_folder_relative_path_with_leading_dash_and_spaces_is_absolutized()
    -> Result<(), Box<dyn std::error::Error>> {
        let relative = PathBuf::from(format!("-orbist skills test {}", std::process::id()));
        let _guard = RelativeDirGuard(relative.clone());
        assert!(!relative.is_absolute());
        assert!(relative.to_string_lossy().starts_with('-'));
        assert!(relative.to_string_lossy().contains(' '));
        let expected_dir = std::path::absolute(relative.join("skills"))?;
        let mut captured_args = Vec::new();
        let reply = open_skills_folder_with(&relative, work::Platform::Linux, false, |command| {
            captured_args = command.get_args().map(ToOwned::to_owned).collect();
            Ok(())
        })?;
        assert_eq!(captured_args.len(), 1);
        let launched = Path::new(&captured_args[0]);
        assert!(launched.is_absolute());
        assert!(!launched.to_string_lossy().starts_with('-'));
        assert_eq!(launched, expected_dir.as_path());
        assert_eq!(reply["path"], json!(expected_dir.to_string_lossy()));
        assert_eq!(reply["opened"], json!(true));
        Ok(())
    }

    #[test]
    fn skills_folder_disabled_skips_opener_and_returns_absolute_path()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let data = temp.path().join("skills host");
        let expected_dir = std::path::absolute(data.join("skills"))?;
        let mut called = false;
        let reply = open_skills_folder_with(&data, work::Platform::Linux, true, |_| {
            called = true;
            Err(io::Error::other("opener must not run when disabled"))
        })?;
        assert!(!called);
        assert_eq!(
            reply,
            json!({
                "path": expected_dir.to_string_lossy(),
                "opened": false,
                "reason": "folder_ready",
                "note": "Folder ready",
            })
        );
        assert!(expected_dir.is_dir());
        Ok(())
    }

    #[test]
    fn skills_folder_opener_failure_returns_useful_error() -> Result<(), Box<dyn std::error::Error>>
    {
        let temp = tempfile::tempdir()?;
        let data = temp.path().join("-failing skills dir");
        let expected_dir = std::path::absolute(data.join("skills"))?;
        let cases = [
            (work::Platform::Linux, "xdg-open"),
            (work::Platform::MacOs, "open"),
            (work::Platform::Windows, "explorer"),
        ];
        for (platform, expected_program) in cases {
            let reply = open_skills_folder_with(&data, platform, false, |_| {
                Err(io::Error::new(io::ErrorKind::NotFound, "missing opener"))
            })?;
            assert_eq!(reply["path"], json!(expected_dir.to_string_lossy()));
            assert_eq!(reply["opened"], json!(false));
            let note = reply["note"].as_str().ok_or("missing note")?;
            assert_eq!(reply["reason"], json!("opener_failed"));
            assert_eq!(reply["program"], json!(expected_program));
            assert_eq!(reply["error"], json!("missing opener"));
            assert!(note.contains("Could not open file manager"), "{note}");
            assert!(note.contains(expected_program), "{note}");
            assert!(note.contains("missing opener"), "{note}");
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn real_skills_folder_opener_runs_stub_from_path_and_reaps_child()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt as _;

        if let Some(data) = std::env::var_os("ORBIST_REAL_OPENER_DATA") {
            let (reply, reaper) = open_skills_folder_with_program(
                Path::new(&data),
                work::Platform::current(),
                false,
                skills_folder_program,
            )?;
            assert_eq!(reply["opened"], json!(true));
            let handle = reaper.ok_or("missing reaper handle")?;
            handle.join().map_err(|_| "reaper thread panicked")?;
            return Ok(());
        }

        let temp = tempfile::tempdir()?;
        let bin = temp.path().join("bin");
        std::fs::create_dir_all(&bin)?;
        let program = skills_folder_program(work::Platform::current());
        let stub = bin.join(program);
        std::fs::write(
            &stub,
            "#!/bin/sh\nprintf '%s' \"$1\" > \"$ORBIST_STUB_OUT\"\n",
        )?;
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755))?;
        let data = temp.path().join("-skills with spaces");
        let expected_dir = std::path::absolute(data.join("skills"))?;
        let out = temp.path().join("arg.txt");

        let status = std::process::Command::new(std::env::current_exe()?)
            .arg("--exact")
            .arg("settings::tests::real_skills_folder_opener_runs_stub_from_path_and_reaps_child")
            .env("PATH", &bin)
            .env("ORBIST_REAL_OPENER_DATA", &data)
            .env("ORBIST_STUB_OUT", &out)
            .env_remove("ORBIST_DISABLE_SYSTEM_OPEN")
            .status()?;
        assert!(status.success(), "child opener test failed: {status}");
        let recorded = std::fs::read_to_string(&out)?;
        assert_eq!(recorded, expected_dir.to_string_lossy());
        Ok(())
    }

    #[test]
    fn real_skills_folder_opener_reports_spawn_failure() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let data = temp.path().join("-missing opener dir");
        let expected_dir = std::path::absolute(data.join("skills"))?;
        let (reply, reaper) = open_skills_folder_with_program(
            &data,
            work::Platform::current(),
            false,
            |_| "orbist-nonexistent-opener-xyz",
        )?;
        assert!(reaper.is_none());
        assert_eq!(reply["path"], json!(expected_dir.to_string_lossy()));
        assert_eq!(reply["opened"], json!(false));
        assert_eq!(reply["reason"], json!("opener_failed"));
        assert_eq!(reply["program"], json!("orbist-nonexistent-opener-xyz"));
        assert_ne!(reply["error"].as_str().unwrap_or(""), "");
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn real_skills_folder_opener_reaps_child_on_windows() -> Result<(), Box<dyn std::error::Error>>
    {
        let temp = tempfile::tempdir()?;
        let data = temp.path().join("-skills with spaces");
        let expected_dir = std::path::absolute(data.join("skills"))?;
        let (reply, reaper) =
            open_skills_folder_with_program(&data, work::Platform::Windows, false, |_| "attrib")?;
        assert_eq!(reply["opened"], json!(true));
        assert_eq!(reply["path"], json!(expected_dir.to_string_lossy()));
        reaper
            .ok_or("no reaper for a started opener")?
            .join()
            .map_err(|_| "reaper thread panicked")?;
        assert_eq!(skills_folder_program(work::Platform::Windows), "explorer");
        Ok(())
    }

    #[test]
    fn skills_folder_creation_failure_returns_error_and_skips_opener()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let blocker = temp.path().join("skills");
        std::fs::write(&blocker, "occupied")?;
        let mut called = false;
        let result = open_skills_folder_with(temp.path(), work::Platform::Linux, false, |_| {
            called = true;
            Ok(())
        });
        assert!(!called);
        let error = result.err().ok_or("expected folder creation error")?;
        assert_ne!(error, "");
        assert_eq!(std::fs::read_to_string(&blocker)?, "occupied");
        Ok(())
    }
}
