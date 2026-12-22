use crate::flows::{Pairing, Profile};
use execution::{TaskVault, Vault};
use orbist_domain::projects::NavigationTarget;
use orbist_engine::desktop;
use orbist_engine::desktop::machine::{Enrollment as Registration, Policy, Profile as Access};
use orbist_engine::execution::{self, Allowance, Harness, Model, Preset};
use orbist_engine::work;
use orbist_fleet::Liveness;
use orbist_protocol::fleet::{
    DeviceControlView, DiscoveredDevice, MachineConfigurationView, PairingStatus, PairingView,
};
use orbist_protocol::{
    AccountAction, LocalReply, LocalRequest, MediaKind, PhoneSystem, ProjectEdit, RuleEdit,
};
use orbist_store::{Record, Scope};
use secrecy::ExposeSecret;
use serde::Deserialize;
use std::path::{Path, PathBuf};

use super::link::TailscaleProbe;
use super::{Home, link};
use crate::card::{Fact, fact};
use crate::flows::{
    Build, Configuration, Download, Enrollment, Placement, Project, Voice, Workload,
};
use crate::sources::{
    Account, AccountChange, AccountQuotaView, Action, ActivePreference, Appearance,
    AppearanceSource, AutomationSource, BackgroundService, Call, CostKind, DecisionTarget, Device,
    DeviceAction, DeviceBoard, DeviceSource, HeavyGate, HeavySummary, Identity, Integration,
    IntegrationSource, IntelligenceBoard, IntelligenceSource, Level, LiveSuggestion, Mate,
    ModelBoard, ModelSlot, ModelSource, ObserveSource, PanelEntry, PanelSource, PhoneInvite,
    Process, ProjectChange, ProjectSettings, ProjectSource, QuotaWindowView, REASONING, Rule,
    RuleChoice, RuleDraft, Runbook, RunbookSource, Secret, SecretBoard, SecretSource, Server,
    Shortage, Standby, System1Config, System1Snapshot, TailscaleState, Tone, Trace, Turn,
    UsageBoard, UsageFilter, UsageSource, WorkspaceInfo, cycle_panel, default_panels, move_panel,
};

const MATE_SLOT: &str = "mate";
const TASK_KINDS: [&str; 5] = ["Plan", "Build", "Fix", "Research", "Review"];

fn report<T: Default, E: std::fmt::Display>(outcome: Result<T, E>, doing: &str) -> T {
    orbist_trace::skip!("Console fallback; the failing action records its own outcome");
    outcome.unwrap_or_else(|error| {
        orbist_trace::err!("Cannot {doing}: {error}");
        T::default()
    })
}

fn encoded<T: serde::Serialize>(value: &T) -> Result<serde_json::Value, String> {
    serde_json::to_value(value).map_err(|error| error.to_string())
}

impl AppearanceSource for Home {
    fn appearance(&self) -> Appearance {
        self.prefs.borrow().appearance.clone()
    }

    fn set_appearance(&self, appearance: Appearance) {
        self.change(|prefs| prefs.appearance = appearance);
    }

    fn voice(&self) -> Voice {
        orbist_trace::skip!("Read saved sound preferences and installed model presence");
        let prefs = self.prefs.borrow();
        Voice {
            download: if self.folder.join("ggml-tiny.bin").is_file() {
                Download::Ready
            } else {
                Download::Missing
            },
            muted: prefs.muted,
            music: prefs.music,
            volume: prefs.volume,
        }
    }

    fn set_voice(&self, voice: Voice) {
        self.change(|prefs| {
            prefs.muted = voice.muted;
            prefs.music = voice.music;
            prefs.volume = voice.volume;
        });
    }
}

fn expand(folder: &str) -> PathBuf {
    orbist_trace::skip!("Local path expansion contains private paths");
    let folder = if folder == "~" { "~/" } else { folder };
    match (folder.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(folder),
    }
}

impl Home {
    fn stale_as_of(&self, providers: &[desktop::Account]) -> Option<String> {
        orbist_trace::skip!("Display latest stale quota timestamp");
        providers
            .iter()
            .filter_map(|account| {
                let standing = self.meter(&account.sign_in.identity).standing?;
                matches!(standing.allowance, Allowance::Stale(_)).then_some(standing.read_at?)
            })
            .max()
            .map(format_utc_time)
    }

    fn shortage(&self, account: &desktop::Account) -> Option<Shortage> {
        orbist_trace::skip!("Derives shortage advice only from a confirmed zero");

        let meter = self.meter(&account.sign_in.identity);
        if meter.standing?.allowance != Allowance::Fresh(0) {
            return None;
        }
        let remedy = if meter.reset.is_some() {
            tr!("Wait for reset or switch accounts")
        } else {
            tr!("Choose another account")
        };
        Some(Shortage {
            affected: account.label.clone(),
            shortfall: tr!("No allowance left").to_owned(),
            resets: meter.reset,
            remedy: remedy.to_owned(),
        })
    }

    fn listed_projects(&self) -> Vec<desktop::Project> {
        report(desktop::projects(&self.coordinator()), "list the projects")
    }

    fn project_counts(&self, target: NavigationTarget) -> (usize, usize) {
        orbist_trace::skip!("Read-only count of waiting and working tasks for a project");
        let mirror_view = self.link.mirror().view.clone();
        if let Some(view) = &mirror_view {
            let mate = view.mates.iter().find(|mate| mate.target == target);
            let working = mate.map_or(0, |mate| {
                mate.crew
                    .iter()
                    .filter(|crew| crew.status == orbist_protocol::CrewStatus::Working)
                    .count()
            });
            let waiting = mate.map_or(0, |mate| {
                mate.crew
                    .iter()
                    .filter(|crew| {
                        matches!(
                            crew.status,
                            orbist_protocol::CrewStatus::Asking
                                | orbist_protocol::CrewStatus::Queued
                        )
                    })
                    .count()
            });
            (waiting, working)
        } else {
            let coordinator = self.coordinator();
            let waiting = work::tasks(&coordinator, target).map_or(0, |tasks| tasks.len());
            (waiting, 0)
        }
    }

    fn project_batch(&self, project: orbist_domain::projects::ProjectId) -> Vec<String> {
        orbist_trace::skip!("Read-only list of releases queued for batch delivery");
        execution::forge::live::releases(&self.coordinator())
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.project == project && r.mode == 2)
            .map(|r| {
                format!(
                    "{} · {}",
                    r.task.0,
                    r.card().lead.lines().next().unwrap_or_default()
                )
            })
            .collect()
    }

    fn settings_of(&self, saved: &desktop::Project) -> ProjectSettings {
        orbist_trace::skip!("Read-only projection of settings for display");
        let folder = saved.folder.to_string_lossy().into_owned();
        let present = |name: &str| {
            if saved.folder.join(name).is_file() {
                name.to_owned()
            } else {
                String::new()
            }
        };
        let repo_paths: Vec<String> = saved
            .repositories
            .iter()
            .map(|repo| {
                repo.strip_prefix(&saved.folder)
                    .ok()
                    .filter(|relative| !relative.as_os_str().is_empty())
                    .unwrap_or(repo.as_path())
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        let repo_refs: Vec<&str> = repo_paths.iter().map(String::as_str).collect();
        let settings = &saved.settings;
        let mut project = Project::new(&folder, &settings.goal, &repo_refs);
        project.rename(&settings.name);
        for tag in &settings.tags {
            project.tag(tag);
        }
        let (waiting, working) = self.project_counts(NavigationTarget::Project(saved.id));
        let coordinator = self.coordinator();
        let selected_repository = saved.selected_repository.unwrap_or(0);
        let selected_repo = saved
            .selected_repository
            .and_then(|index| saved.repositories.get(index))
            .or_else(|| saved.repositories.first());
        let repo_info = selected_repo.map_or_default(|path| work::repository_info(path));
        let shared_instructions = work::shared_instructions(&saved.folder).unwrap_or_default();
        let private_instructions = work::private_instructions(&coordinator, saved.id)
            .ok()
            .flatten()
            .unwrap_or_default();
        let has_shared =
            saved.folder.join("AGENTS.md").is_file() || !shared_instructions.is_empty();
        let instructions = match (has_shared, !private_instructions.is_empty()) {
            (true, true) => "AGENTS.md + private".to_owned(),
            (true, false) => "AGENTS.md".to_owned(),
            (false, true) => "private".to_owned(),
            (false, false) => String::new(),
        };
        let custom_spec = !settings.spec_path.is_empty()
            || work::spec_location(&coordinator, saved.id)
                .ok()
                .flatten()
                .is_some();
        let spec = if custom_spec {
            work::project_layout(&coordinator, saved.id, &saved.folder)
                .ok()
                .map_or_else(
                    || settings.spec_path.clone(),
                    |layout| {
                        layout.spec.strip_prefix(&saved.folder).map_or_else(
                            |_| layout.spec.to_string_lossy().into_owned(),
                            |relative| relative.to_string_lossy().into_owned(),
                        )
                    },
                )
        } else {
            present("docs/product.md")
        };
        drop(coordinator);
        ProjectSettings {
            project,
            instructions,
            shared_instructions,
            private_instructions,
            spec,
            delivery: settings.delivery,
            autonomy: settings.autonomy,
            priority: settings.priority.clone(),
            waiting: u8::try_from(waiting).unwrap_or(u8::MAX),
            working: u8::try_from(working).unwrap_or(u8::MAX),
            rigor: settings.rigor,
            appearance: settings.appearance.unwrap_or_default(),
            cost_limit: settings.cost_limit,
            cap: settings.cap,
            grants: settings.grants.clone(),
            batch: self.project_batch(saved.id),
            id: saved.id.0,
            accounts: u8::try_from(self.accounts().len()).unwrap_or(u8::MAX),
            remote: repo_info.remote,
            working_branch: repo_info.working_branch,
            default_branch: repo_info.default_branch,
            selected_repository,
            tag_notes: Vec::new(),
            ask_before_tools: settings.ask_before_tools,
        }
    }

    fn forget(&self, index: usize) -> Result<(), String> {
        let Some(id) = self.listed_projects().get(index).map(|project| project.id) else {
            return Ok(());
        };
        self.send(&LocalRequest::RemoveProject { project: id.0 })
    }

    fn edit_project(&self, index: usize, edit: ProjectEdit) {
        let Some(id) = self.listed_projects().get(index).map(|project| project.id) else {
            return;
        };
        let request = LocalRequest::EditProject {
            project: id.0,
            edit,
        };
        report(self.send(&request), "save the project");
    }

    pub(super) fn accounts(&self) -> Vec<desktop::Account> {
        report(desktop::accounts(&self.coordinator()), "list the accounts")
    }

    fn account_key(identity: &str) -> String {
        orbist_trace::skip!("Pure non-secret opaque account key derived from identity digest");
        execution::identity_digest(identity).unwrap_or_else(|| "unknown".to_owned())
    }

    fn account_identity(&self, id: &str) -> Result<String, String> {
        orbist_trace::skip!(
            "Looks up the private account identity matching the displayed row label or opaque key"
        );
        let accounts = self.accounts();
        if let Some(found) = accounts
            .iter()
            .find(|account| Self::account_key(&account.sign_in.identity) == id)
        {
            return Ok(found.sign_in.identity.clone());
        }
        accounts
            .into_iter()
            .find(|account| format!("{:?} · {}", account.sign_in.harness, account.label) == id)
            .map(|account| account.sign_in.identity)
            .ok_or_else(|| "Account disconnected".to_owned())
    }

    fn running_tasks_by_account(&self) -> std::collections::BTreeMap<String, Vec<String>> {
        orbist_trace::skip!("Read-only count of active runs grouped by account identity");
        let mut by_account = std::collections::BTreeMap::<String, Vec<String>>::new();
        for run in report(desktop::runs(&self.coordinator()), "list active runs") {
            if matches!(
                run.state,
                desktop::RunState::Waiting
                    | desktop::RunState::WaitingOnUser
                    | desktop::RunState::Working
            ) {
                by_account.entry(run.account).or_default().push(run.task);
            }
        }
        by_account
    }

    fn project_account(
        &self,
        account: desktop::Account,
        running_tasks: &[String],
        now: u64,
        latest: &mut Option<u64>,
        failed: &mut bool,
    ) -> Account {
        orbist_trace::skip!("Live account projection includes sensitive sign-in data");
        let meter = self.meter(&account.sign_in.identity);
        let standing = meter.standing;
        let (windows, balances) = window_views(
            &desktop::Journal(&mut self.coordinator()),
            &account.sign_in.identity,
            now,
        );
        *latest = (*latest).max(standing.and_then(|value| value.read_at));
        *failed |= standing.is_none_or(|value| value.failed);
        let credential_expired = report(
            execution::pool_account(
                &desktop::Journal(&mut self.coordinator()),
                &account.sign_in.identity,
            ),
            "read account sign-in state",
        )
        .metrics
        .get("signed_in")
        .is_some_and(|value| value == "false");
        Account {
            provider: format!("{:?}", account.sign_in.harness),
            name: account.label,
            method: self.account_summary(&account.sign_in),
            version: account.cli_version.unwrap_or_default(),
            origin: account.origin,
            auth_method: account.auth_method,
            native_identity_changed: account.native_identity_changed,
            priority: account.priority,
            cap: account.cap,
            models: account.models,
            models_are_general: account.models_are_general,
            running_tasks: running_tasks.to_vec(),
            holder: account.holder,
            first_mate: account.first_mate,
            plan: match standing.map_or(Allowance::Unknown, |value| value.allowance) {
                Allowance::Unknown => tr!("allowance unknown").to_owned(),
                Allowance::Fresh(left) => {
                    tr!("{left} remaining · units unavailable", left = left)
                }
                Allowance::Stale(left) => {
                    tr!("{left} remaining · units unavailable · stale", left = left)
                }
            },
            used: meter.used,
            expected: standing.and_then(|value| value.expected),
            reset: meter.reset,
            windows,
            balances,
            machines: account.machines,
            active: !account.paused,
            paused: account.paused,
            credential_expired,
        }
    }

    fn account_summary(&self, login: &execution::SignIn) -> String {
        use std::fmt::Write as _;
        orbist_trace::skip!("Read-only settings projection contains workspace and model labels");
        let settings = report(
            execution::pool_account(&desktop::Journal(&mut self.coordinator()), &login.identity),
            "read account settings",
        )
        .metrics;

        let mut summary = match login.method {
            execution::Method::Subscription => tr!("Subscription"),
            execution::Method::Key => tr!("Key"),
            execution::Method::CustomEndpoint => tr!("Custom endpoint"),
        }
        .to_owned();
        for (key, value) in settings {
            if matches!(
                key.as_str(),
                "budget"
                    | "price"
                    | "cap"
                    | "reserve"
                    | "cooldown"
                    | "projects"
                    | "first-mate"
                    | "crewmate"
                    | "workspaces"
                    | "model"
            ) {
                write!(summary, " · {key} {value}").ok();
            }
        }
        summary
    }

    fn slots(&self) -> Vec<desktop::Slot> {
        report(desktop::slots(&self.coordinator()), "list the models")
    }

    fn select(&self, name: &str, harness: Harness, model: &Model) {
        let request = encoded(&harness).and_then(|harness| {
            Ok(LocalRequest::SelectModel {
                slot: name.to_owned(),
                harness,
                model: encoded(model)?,
            })
        });
        report(
            request.and_then(|request| self.send(&request)),
            "choose the model",
        );
    }

    fn listed_models(&self) -> Vec<(String, Harness, Model)> {
        orbist_trace::skip!("Only offer models reported by a connected provider");
        let mut choices = Vec::new();
        let mut harnesses = Vec::new();
        for account in self.accounts() {
            let harness = account.sign_in.harness;
            if account.paused || harnesses.contains(&harness) {
                continue;
            }
            harnesses.push(harness);
            let models = report(
                execution::listed_models(&desktop::Journal(&mut self.coordinator()), harness),
                "read model listing",
            );
            for model in models {
                choices.push((format!("{harness:?} · {}", model.name), harness, model));
            }
        }
        choices
    }

    fn slot_name(&self, slot: ModelSlot) -> Option<String> {
        orbist_trace::skip!(
            "Resolve stable slot names before the first selection and on later edits"
        );
        let name = match slot {
            ModelSlot::Level(i) | ModelSlot::Fallback(i) => {
                let name = self.models().levels.get(i)?.name.clone();
                if matches!(slot, ModelSlot::Fallback(_)) {
                    format!("{name}-fallback")
                } else {
                    name
                }
            }
            ModelSlot::Task(i) => (*TASK_KINDS.get(i)?).to_owned(),
            ModelSlot::Mate => MATE_SLOT.to_owned(),
            ModelSlot::Decisions => "decisions".to_owned(),
            ModelSlot::Image => return None,
        };
        Some(
            self.slots()
                .into_iter()
                .find(|s| s.name.eq_ignore_ascii_case(&name))
                .map_or_else(|| name.to_ascii_lowercase(), |s| s.name),
        )
    }

    fn proposed(&self) -> Option<desktop::Proposal> {
        report(
            desktop::pending_proposals(&self.coordinator()),
            "list the proposals",
        )
        .into_iter()
        .next()
    }

    pub(super) fn meter(&self, identity: &str) -> Meter {
        orbist_trace::skip!("Projects current allowance for every status bar redraw");
        let now = now_millis();
        let standing =
            execution::standing(&desktop::Journal(&mut self.coordinator()), identity, now);
        let standing = match standing {
            Ok(standing) => standing,
            Err(error) => {
                orbist_trace::err!("Cannot read the allowance: {error}");
                return Meter::default();
            }
        };
        Meter {
            standing: Some(standing),
            used: standing
                .percent
                .map(|left| 100_u8.saturating_sub(u8::try_from(left).unwrap_or(100))),
            reset: standing
                .resets_at
                .and_then(|at| at.checked_sub(now))
                .map(|left| {
                    let minutes = left / 60_000;
                    tr!("in {h}h {m}m", h = minutes / 60, m = minutes % 60)
                }),
        }
    }

    fn targets(&self) -> Vec<(String, NavigationTarget)> {
        let mut targets = vec![(tr!("Global").to_owned(), NavigationTarget::Global)];
        targets.extend(self.listed_projects().into_iter().map(|project| {
            let target = NavigationTarget::Project(project.id);
            (project.settings.name, target)
        }));
        targets
    }

    fn tasks(
        &self,
        targets: &[(String, NavigationTarget)],
    ) -> Vec<(String, String, String, NavigationTarget)> {
        orbist_trace::skip!("Group charges by stable target even for duplicate project names");
        targets
            .iter()
            .flat_map(|(name, target)| {
                report(work::tasks(&self.coordinator(), *target), "list the tasks")
                    .into_iter()
                    .map(move |task| (task.id.0, name.clone(), task.input, *target))
            })
            .collect()
    }

    fn turns(&self, task: &str) -> Vec<Turn> {
        orbist_trace::skip!("Read-only conversion of observed turns for the Observe view");
        let observed = report(
            desktop::turns(&self.coordinator(), task),
            "read the observed turns",
        );
        let total: u64 = observed.iter().map(|turn| turn.tokens).sum();
        observed
            .into_iter()
            .map(|turn| Turn {
                tokens: turn.tokens.to_string(),
                share: crate::usage_projection::share(turn.tokens, total),
                message: turn.message,
                calls: turn
                    .calls
                    .into_iter()
                    .map(|call| Call {
                        tool: call.tool,
                        args: call.arguments,
                        cost: super::diagnostics::format_call_cost(call.tokens, call.duration_ms),
                        failed: call.failed,
                    })
                    .collect(),
            })
            .collect()
    }

    fn integration(&self, name: &str) -> Option<desktop::Listed> {
        report(
            desktop::integrations(&self.coordinator()),
            "list the integrations",
        )
        .into_iter()
        .find(|listed| listed.integration.name == name)
    }

    fn kept_rules(&self) -> Vec<desktop::Rule> {
        report(desktop::rules(&self.coordinator()), "list the rules")
    }

    fn edit_kept(&self, index: usize, edit: RuleEdit) {
        let Some(rule) = self.kept_rules().get(index).map(|rule| rule.id) else {
            return;
        };
        report(
            self.send(&LocalRequest::EditRule { rule, edit }),
            "save the rule",
        );
    }
}

impl ProjectSource for Home {
    fn projects(&self) -> Vec<ProjectSettings> {
        self.listed_projects()
            .iter()
            .map(|saved| self.settings_of(saved))
            .collect()
    }

    fn add_project(&self, folder: &str, goal: &str) -> Result<(), String> {
        orbist_trace::skip!(
            "Coordinator validates the private project path and traces registration"
        );
        let folder = if folder.starts_with('~') || Path::new(folder).is_absolute() {
            folder.to_owned()
        } else {
            format!("{}/{folder}", self.projects_home())
        };
        self.link
            .request(LocalRequest::AddProject {
                folder,
                goal: goal.to_owned(),
            })
            .map(drop)
    }

    fn set_project_appearance(&self, index: usize, pair: [u8; 2]) {
        orbist_trace::skip!("Project settings service records appearance edits");
        self.edit_project(index, ProjectEdit::Appearance(pair));
    }
    fn set_delivery(&self, project: usize, delivery: usize) {
        self.edit_project(project, ProjectEdit::Delivery(delivery));
    }

    fn set_autonomy(&self, project: usize, autonomy: usize) {
        self.edit_project(project, ProjectEdit::Autonomy(autonomy));
    }

    fn change_project(&self, project: usize, change: &ProjectChange) {
        orbist_trace::event!("desktop.project_changed", "index": project);
        match change {
            ProjectChange::Cap(amount) => self.edit_project(project, ProjectEdit::Cap(*amount)),
            ProjectChange::Grant(action, on) => {
                self.edit_project(project, ProjectEdit::Grant(action.clone(), *on));
            }
            ProjectChange::Rename(name) => {
                self.edit_project(project, ProjectEdit::Name(name.clone()));
            }
            ProjectChange::Tag(tag) => {
                self.edit_project(project, ProjectEdit::Tag(tag.clone()));
            }
            ProjectChange::Rigor(rigor) => {
                self.edit_project(project, ProjectEdit::Rigor(*rigor));
            }
            ProjectChange::CostLimit(limit) => {
                self.edit_project(project, ProjectEdit::CostLimit(*limit));
            }
            ProjectChange::Priority(priority) => {
                self.edit_project(project, ProjectEdit::Priority(priority.clone()));
            }
            ProjectChange::SpecPath(path) => {
                if let Some(id) = self.listed_projects().get(project).map(|item| item.id) {
                    report(
                        self.send(&LocalRequest::SetSpecLocation {
                            project: id.0,
                            path: path.clone(),
                        }),
                        "save the spec location",
                    );
                }
            }
            ProjectChange::AskBeforeTools(enabled) => {
                self.edit_project(project, ProjectEdit::AskBeforeTools(*enabled));
            }
            ProjectChange::Remove => report(self.forget(project), "remove the project"),
        }
    }

    fn workspaces(&self) -> Vec<WorkspaceInfo> {
        orbist_trace::skip!("Reads workspaces from coordinator state");
        let coordinator = self.coordinator();
        let all = desktop::all_projects(&coordinator).unwrap_or_default();
        report(work::workspaces(&coordinator), "list the workspaces")
            .into_iter()
            .map(|record| {
                let count = all
                    .iter()
                    .filter(|project| project.workspace == record.name)
                    .count();
                WorkspaceInfo {
                    name: record.name,
                    projects: count,
                }
            })
            .collect()
    }

    fn active_workspace(&self) -> String {
        orbist_trace::skip!("Reads the active workspace name");
        work::active_workspace(&self.coordinator()).unwrap_or_else(|_| "default".to_owned())
    }

    fn create_workspace(&self, name: &str) -> Result<(), String> {
        orbist_trace::event!("desktop.workspace_create", "name": name);
        self.send(&LocalRequest::CreateWorkspace {
            name: name.to_owned(),
        })
    }

    fn switch_workspace(&self, name: &str) -> Result<(), String> {
        orbist_trace::event!("desktop.workspace_switch", "workspace": name);
        self.send(&LocalRequest::SwitchWorkspace {
            workspace: name.to_owned(),
        })
    }

    fn add_repository(&self, project: usize, folder: &str) -> Result<(), String> {
        let Some(id) = self.listed_projects().get(project).map(|item| item.id) else {
            return Ok(());
        };
        orbist_trace::event!("desktop.repo_add", "project": id.0);
        self.send(&LocalRequest::AddRepository {
            project: id.0,
            folder: folder.to_owned(),
        })
    }

    fn remove_repository(&self, project: usize, repository: usize) -> Result<(), String> {
        let Some(id) = self.listed_projects().get(project).map(|item| item.id) else {
            return Ok(());
        };
        orbist_trace::event!("desktop.repo_remove", "project": id.0, "repository": repository);
        self.send(&LocalRequest::RemoveRepository {
            project: id.0,
            repository: u64::try_from(repository).unwrap_or(u64::MAX),
        })
    }

    fn move_repository(
        &self,
        project: usize,
        repository: usize,
        destination: &str,
    ) -> Result<(), String> {
        let Some(id) = self.listed_projects().get(project).map(|item| item.id) else {
            return Ok(());
        };
        orbist_trace::event!("desktop.repo_move", "project": id.0, "repository": repository);
        self.send(&LocalRequest::MoveRepository {
            project: id.0,
            repository: u64::try_from(repository).unwrap_or(u64::MAX),
            destination: destination.to_owned(),
        })
    }

    fn select_repository(&self, project: usize, repository: usize) {
        orbist_trace::event!("desktop.repo_selected", "index": project, "repository": repository);
        if let Some(id) = self.listed_projects().get(project).map(|item| item.id) {
            report(
                self.send(&LocalRequest::SelectRepository {
                    project: id.0,
                    repository: u64::try_from(repository).unwrap_or(u64::MAX),
                }),
                "select the repository",
            );
        }
    }

    fn save_instructions(&self, project: usize, shared: &str, private: &str) -> Result<(), String> {
        let Some(id) = self.listed_projects().get(project).map(|item| item.id) else {
            return Ok(());
        };
        orbist_trace::event!("desktop.instructions_save", "project": id.0);
        self.send(&LocalRequest::SaveInstructions {
            project: id.0,
            shared: shared.to_owned(),
            private: private.to_owned(),
        })
    }

    fn check_drift(&self, project: usize) -> Result<(), String> {
        let Some(saved) = self.listed_projects().into_iter().nth(project) else {
            return Ok(());
        };
        orbist_trace::event!("desktop.drift_check", "project": saved.id.0);
        let layout = work::project_layout(&self.coordinator(), saved.id, &saved.folder)
            .map_err(|error| error.to_string())?;
        let spec = layout.spec.strip_prefix(&saved.folder).map_or_else(
            |_| layout.spec.to_string_lossy().into_owned(),
            |relative| relative.to_string_lossy().into_owned(),
        );
        let documentation = if saved.folder.join("README.md").is_file() {
            "README.md".to_owned()
        } else {
            String::new()
        };
        self.link
            .request(LocalRequest::CheckDrift {
                project: saved.id.0,
                spec,
                documentation,
                code: String::new(),
                tests: String::new(),
                settings: Vec::new(),
            })
            .map(drop)
    }

    fn projects_home(&self) -> String {
        orbist_trace::skip!("Private folder preference");
        self.prefs.borrow().projects_home.clone()
    }

    fn set_projects_home(&self, path: &str) -> Result<(), String> {
        orbist_trace::skip!("Never trace private folder names");
        if path != "~" && !(expand(path).is_absolute() && expand(path).is_dir()) {
            return Err(tr!("Choose an existing absolute folder").into());
        }
        self.change(|prefs| path.clone_into(&mut prefs.projects_home));
        Ok(())
    }

    fn task_key(&self) -> String {
        self.prefs.borrow().task_key.clone()
    }

    fn set_task_key(&self, key: &str) {
        self.change(|prefs| key.clone_into(&mut prefs.task_key));
    }
}

impl PanelSource for Home {
    fn batches(&self) -> Vec<crate::sources::BatchMember> {
        orbist_trace::skip!("Read-only panel projection of batched deliveries");
        let releases = report(
            execution::forge::live::releases(&self.coordinator()),
            "list batches",
        );
        let projects = self.listed_projects();
        releases
            .into_iter()
            .filter(|release| release.mode == 2)
            .filter_map(|release| {
                let (project, saved) = projects
                    .iter()
                    .enumerate()
                    .find(|(_, saved)| saved.id == release.project)?;
                Some(crate::sources::BatchMember {
                    project,
                    name: saved.settings.name.clone(),
                    task: release.task.0,
                    step: release.step,
                    held: !release.hold.is_empty(),
                    paused: saved
                        .settings
                        .grants
                        .iter()
                        .any(|grant| grant == "batch-paused"),
                })
            })
            .collect()
    }

    fn panel_entries(&self) -> Vec<PanelEntry> {
        self.prefs.borrow().panels.clone()
    }

    fn cycle_panel(&self, name: &str) {
        self.change(|prefs| cycle_panel(&mut prefs.panels, name));
    }

    fn move_panel(&self, name: &str, right: bool, bottom: bool) {
        self.change(|prefs| move_panel(&mut prefs.panels, name, right, bottom));
    }

    fn remove_panel(&self, name: &str) {
        self.change(|prefs| prefs.panels.retain(|panel| panel.name != name));
    }

    fn reset_panels(&self) {
        self.change(|prefs| prefs.panels = default_panels());
    }
}

fn device(name: String, role: String, status: &str) -> Device {
    orbist_trace::skip!("Pure Device row constructor");
    Device {
        node: None,
        name,
        role,
        address: String::new(),
        status: status.to_owned(),
        accounts: Vec::new(),
        phone: false,
        restricted: false,
        progress: None,
        control_unavailable: None,
        route: None,
        last_contact_ms: None,
        desired_revision: None,
        applied_revision: None,
        drift: false,
        last_verified_ms: None,
    }
}

fn move_percent(moving: &orbist_protocol::fleet::HomeMoveView) -> (String, u8) {
    orbist_trace::skip!("Projects home move progress for the Devices board");
    let percent = if moving.status == "completed" {
        100
    } else {
        u8::try_from((u16::from(moving.step) * 100) / 6).unwrap_or(0)
    };
    (moving.target.clone(), percent)
}

fn live_configuration(fleet: &orbist_protocol::fleet::View, home: &Home) -> Configuration {
    orbist_trace::skip!("Projects live machine configuration view into desktop rows");
    let Some(machine) = fleet.configurations.first() else {
        let coordinator = home.coordinator();
        let Ok(config) = coordinator.device_settings(&coordinator.identity().node_key) else {
            return Configuration {
                settings: Vec::new(),
            };
        };
        return Configuration {
            settings: orbist_engine::desktop::machine::device_layers(
                &coordinator,
                &coordinator.identity().node_key,
            )
            .unwrap_or_default()
            .into_values()
            .map(|row| crate::flows::Setting {
                name: row.key,
                value: row.value,
                source: row.source,
                host: home.computer.clone(),
                revision: u32::try_from(config.applied).unwrap_or(u32::MAX),
            })
            .collect(),
        };
    };
    let settings = machine
        .settings
        .iter()
        .map(|item| crate::flows::Setting {
            name: item.key.clone(),
            value: item.value.clone(),
            source: item.source.clone(),
            host: item.target.clone(),
            revision: item
                .applied_revision
                .trim_start_matches("rev ")
                .parse::<u32>()
                .unwrap_or(1),
        })
        .collect();
    Configuration { settings }
}

fn control_status(
    online: bool,
    control: Option<&orbist_protocol::fleet::DeviceControlView>,
) -> (String, Option<u8>) {
    orbist_trace::skip!("Pure presentation mapping from device control state to row status");
    match control {
        Some(DeviceControlView::UpdateWaiting { .. }) => (tr!("Updating 0%").to_owned(), Some(0)),
        Some(DeviceControlView::UpdateSent { .. }) => (tr!("Updating 50%").to_owned(), Some(50)),
        Some(DeviceControlView::UpdateDone { version }) => {
            (tr!("Updated to {version}", version = version), None)
        }
        Some(DeviceControlView::UpdateFailed { .. }) => (tr!("Version mismatch").to_owned(), None),
        Some(DeviceControlView::RestartWaiting | DeviceControlView::RestartSent) => {
            (tr!("Restarting").to_owned(), None)
        }
        Some(DeviceControlView::RestartDone) => (tr!("Restarted").to_owned(), None),
        Some(DeviceControlView::RestartFailed { .. }) => (tr!("Restart failed").to_owned(), None),
        None if online => (tr!("Up to date").to_owned(), None),
        None => (tr!("offline").to_owned(), None),
    }
}

fn format_checkpoint(commit_index: u64, tip: u64, last_confirmed_ms: Option<u64>) -> String {
    orbist_trace::skip!("Pure formatting of standby checkpoint timestamp and index");
    let event = if tip > commit_index {
        tr!(
            "event {confirmed} of {tip}",
            confirmed = commit_index,
            tip = tip
        )
    } else {
        format!("event {commit_index}")
    };
    match last_confirmed_ms.filter(|ms| *ms > 0) {
        Some(ms) => {
            let secs = (ms / 1000) % 86_400;
            let hours = secs / 3600;
            let minutes = (secs % 3600) / 60;
            format!("{hours:02}:{minutes:02}, {event}")
        }
        None => event,
    }
}

fn election_status(
    computer: &str,
    view: &orbist_protocol::fleet::StandbyView,
    has_authority: bool,
) -> (Option<String>, Option<String>) {
    orbist_trace::skip!("Projects a read-only explanation for blocked elections");
    if view.contested {
        (
            Some("blocked: authority is contested".to_owned()),
            Some("Choose one home and fence the other".to_owned()),
        )
    } else if let Some(election) = &view.election
        && !election.won
    {
        if election.stale {
            (
                Some("blocked: standby is behind acknowledged state".to_owned()),
                Some(
                    "Reconnect the previous home or a current standby to restore authority"
                        .to_owned(),
                ),
            )
        } else {
            let reason = if election.votes.len() == 1 {
                "blocked: only one vote is reachable".to_owned()
            } else {
                format!(
                    "blocked: only {} of {} votes reachable",
                    election.votes.len(),
                    election.required
                )
            };
            let fix = match (&view.standby, &view.witness) {
                (Some(standby), Some(witness)) => format!("Wake {standby} or {witness}"),
                (Some(standby), None) => format!("Wake {standby}, or keep {computer} on"),
                (None, Some(witness)) => format!("Wake {witness} to restore quorum"),
                (None, None) => "Reconnect another voter to restore authority".to_owned(),
            };
            (Some(reason), Some(fix))
        }
    } else if !has_authority {
        (
            Some("blocked: waiting for authority".to_owned()),
            Some("Reconnect a majority of voters to restore authority".to_owned()),
        )
    } else {
        (None, None)
    }
}

fn takeover_mates(computer: &str, standby: &Standby) -> Vec<Mate> {
    orbist_trace::skip!("Projects standby actions for the Devices board");
    let mut mates = Vec::new();
    if let Some(standby_name) = &standby.handoff {
        mates.push(Mate {
            name: tr!("First mate").to_owned(),
            computer: standby_name.clone(),
            here: false,
            action: tr!("Take over").to_owned(),
        });
    }
    if standby.can_take_over {
        mates.push(Mate {
            name: tr!("First mate").to_owned(),
            computer: computer.to_owned(),
            here: true,
            action: tr!("Take over").to_owned(),
        });
    }
    mates
}

fn first_mates(computer: &str, names: Vec<String>, standby: &Standby) -> Vec<Mate> {
    orbist_trace::skip!("Pure projection of the workspace first mates for the Devices board");
    let runs_on = if standby.active.is_empty() {
        computer
    } else {
        standby.active.as_str()
    };
    names
        .into_iter()
        .map(|name| Mate {
            name,
            computer: runs_on.to_owned(),
            here: runs_on == computer,
            action: String::new(),
        })
        .chain(takeover_mates(computer, standby))
        .collect()
}

fn live_standby(computer: &str, fleet: &orbist_protocol::fleet::View) -> Standby {
    orbist_trace::skip!("Pure projection of fleet standby view for the Devices board");
    let Some(view) = &fleet.standby else {
        let checkpoint = match fleet.last_confirmed_ms.filter(|ms| *ms > 0) {
            Some(ms) => format_checkpoint(0, 0, Some(ms)),
            None => "Standalone".to_owned(),
        };
        return Standby {
            handoff: None,
            can_take_over: false,
            active: computer.to_owned(),
            checkpoint,
            gap: None,
            witness: None,
            election: None,
            remedy: None,
            successor: fleet.successor.clone(),
        };
    };
    let active = if view.active.is_empty() {
        "none".to_owned()
    } else {
        view.active.clone()
    };
    let checkpoint = format_checkpoint(
        view.commit_index,
        view.tip,
        view.last_confirmed_ms.or(fleet.last_confirmed_ms),
    );
    let gap =
        (view.standby_behind > 0 || view.election.as_ref().is_some_and(|e| !e.won)).then(|| {
            if view.standby_behind == 0 {
                return "0 events behind".to_owned();
            }
            let name = view.standby.as_deref().unwrap_or("standby");
            let unit = if view.standby_behind == 1 {
                "event"
            } else {
                "events"
            };
            format!("{name} is {} {unit} behind", view.standby_behind)
        });
    let witness = view
        .witness
        .as_ref()
        .map(|name| match view.witness_reachable {
            Some(true) => format!("{name}, voting only (reachable)"),
            Some(false) => format!("{name}, voting only (unreachable)"),
            None => format!("{name}, voting only"),
        });
    let (election, remedy) = election_status(computer, view, fleet.authority.is_some());
    Standby {
        handoff: if fleet.authority.is_some() {
            view.standby.clone()
        } else {
            None
        },
        can_take_over: fleet.authority.is_none()
            && view.witness.is_none()
            && !view.contested
            && view.standby_behind == 0
            && view.last_confirmed_ms.is_some(),
        active,
        checkpoint,
        gap,
        witness,
        election,
        remedy,
        successor: fleet.successor.clone(),
    }
}

#[derive(Deserialize)]
struct AllowedDesktop {
    role: orbist_protocol::Role,
}

#[derive(Deserialize)]
struct Paired {
    pin: String,
    name: String,
    system: PhoneSystem,
}

impl Home {
    fn device_refusals(&self) -> Vec<(String, String)> {
        orbist_trace::skip!("Projects held runs into device constraint rows");
        report(desktop::runs(&self.coordinator()), "list held runs")
            .into_iter()
            .filter(|r| {
                matches!(
                    r.state,
                    desktop::RunState::Failed
                        | desktop::RunState::Waiting
                        | desktop::RunState::WaitingOnUser
                )
            })
            .filter_map(|r| {
                let constraint = desktop::fleet::constraint(&r.detail)?;
                Some((format!("{} · {constraint}", r.task), r.detail))
            })
            .collect()
    }

    fn device_rows(
        &self,
        fleet: &orbist_protocol::fleet::View,
        tailscale: &TailscaleState,
        view_logins: Vec<String>,
    ) -> Vec<Device> {
        orbist_trace::skip!("Renders private account and address labels from the current snapshot");
        let home_address = match tailscale {
            TailscaleState::Joined(address) | TailscaleState::Unused(address)
                if !address.is_empty() =>
            {
                address.clone()
            }
            _ if !fleet.home_address.is_empty() && fleet.home_address != "127.0.0.1:0" => {
                fleet.home_address.clone()
            }
            _ => "localhost".to_owned(),
        };
        let mut home_accounts: Vec<String> = self
            .accounts()
            .into_iter()
            .map(|account| account.label)
            .collect();
        if home_accounts.is_empty() {
            home_accounts = view_logins;
        }
        let mut local_device = device(
            self.computer.clone(),
            tr!("Home").to_owned(),
            tr!("Up to date"),
        );
        local_device.address = home_address;
        local_device.accounts = home_accounts;
        local_device.route = Some("Local".to_owned());
        if let Some(cfg) = fleet.configurations.first() {
            local_device.desired_revision = Some(cfg.desired_revision.clone());
            local_device.applied_revision = Some(cfg.applied_revision.clone());
            local_device.drift = cfg.desired_revision != cfg.applied_revision;
        }
        let mut devices = vec![local_device];
        if fleet.devices.is_empty() {
            let members = report(desktop::members(&self.coordinator()), "list the computers");
            devices.extend(members.into_iter().map(|member| {
                let status = if member.status.liveness == Liveness::Online {
                    tr!("Up to date")
                } else {
                    tr!("offline")
                };
                let phone = member.status.role == orbist_protocol::Role::Phone;
                Device {
                    address: member.node.0.clone(),
                    phone,
                    restricted: member.status.role == orbist_protocol::Role::Witness,
                    control_unavailable: (!phone)
                        .then(|| tr!("Peer does not support remote update or restart").to_owned()),
                    ..device(member.node.0, format!("{:?}", member.status.role), status)
                }
            }));
        } else {
            devices.extend(fleet.devices.iter().map(|member| {
                let (status, progress) = control_status(member.online, member.control.as_ref());
                let phone = member.role == orbist_protocol::Role::Phone;
                let address = if member.address.is_empty() {
                    member.node.0.clone()
                } else {
                    member.address.clone()
                };
                Device {
                    node: Some(member.node.clone()),
                    name: member.name.clone(),
                    role: format!("{:?}", member.role),
                    address,
                    status,
                    accounts: member.accounts.clone(),
                    phone,
                    restricted: member.role == orbist_protocol::Role::Witness,
                    progress,
                    control_unavailable: (!member.control_supported && !phone)
                        .then(|| tr!("Peer does not support remote update or restart").to_owned()),
                    route: member.route.clone(),
                    last_contact_ms: member.last_contact_ms,
                    desired_revision: member.desired_revision.clone(),
                    applied_revision: member.applied_revision.clone(),
                    drift: member.drift,
                    last_verified_ms: member.last_verified_ms,
                }
            }));
        }
        devices.extend(self.paired_phones().into_iter().map(|(label, phone)| {
            let system = match phone.system {
                PhoneSystem::Ios => "iPhone",
                PhoneSystem::Android => "Android",
            };
            Device {
                address: "paired".to_owned(),
                phone: true,
                ..device(label, tr!("Phone").to_owned(), system)
            }
        }));
        devices
    }

    fn engine_records(&self) -> Vec<Record> {
        report(
            self.coordinator().records(Scope::Engine),
            "list the devices",
        )
    }

    fn paired_phones(&self) -> Vec<(String, Paired)> {
        let mut named: Vec<(String, Paired)> = Vec::new();
        for record in self.engine_records() {
            if !record.key.starts_with("phone/device/") {
                continue;
            }
            let Ok(phone) = serde_json::from_value::<Paired>(record.value) else {
                continue;
            };
            let label = if named.iter().any(|(label, _)| *label == phone.name) {
                let short: String = phone.pin.chars().take(6).collect();
                format!("{} · {short}", phone.name)
            } else {
                phone.name.clone()
            };
            named.push((label, phone));
        }
        named
    }

    fn invitation(&self) -> Option<PhoneInvite> {
        let (link, expires) = self.link.mirror().invite.clone()?;
        self.engine_records()
            .iter()
            .any(|record| record.key.starts_with("phone/invite/"))
            .then(|| PhoneInvite {
                link,
                minutes_left: link::minutes_left(expires),
            })
    }
}

fn workload(preset: Preset) -> Workload {
    orbist_trace::skip!("Pure mapping to desktop workload labels");
    match preset {
        Preset::Dedicated => Workload::Dedicated,
        Preset::Balanced => Workload::Balanced,
        Preset::Background => Workload::Background,
        Preset::Paused => Workload::Paused,
    }
}

impl super::LiveFleetUi {
    fn current_pairing<'a>(
        &'a self,
        fleet: &'a orbist_protocol::fleet::View,
    ) -> Option<&'a PairingView> {
        orbist_trace::skip!("Selects the current offer across discovery and fleet refreshes");
        fleet
            .pairing
            .as_ref()
            .filter(|pair| Some(&pair.offer_id) != self.dismissed_offer.as_ref())
            .or(self.pairing.as_ref())
    }
}

fn pairing_enrollment(
    pairing: Option<&PairingView>,
    fleet_ui: &super::LiveFleetUi,
) -> Option<Enrollment> {
    orbist_trace::skip!("Projects current pairing and discovery state into Devices");
    if let Some(pair) = pairing {
        let state = match pair.status {
            PairingStatus::Waiting | PairingStatus::Expired => crate::flows::Pairing::Waiting,
            PairingStatus::Paired => crate::flows::Pairing::Paired,
            PairingStatus::Revoked => crate::flows::Pairing::Revoked,
        };
        Some(Enrollment {
            state,
            chosen: Some(pair.profile.into()),
        })
    } else {
        fleet_ui.enrollment.or_else(|| {
            fleet_ui.discovery_open.then(|| Enrollment {
                state: crate::flows::Pairing::Discovered,
                chosen: fleet_ui.chosen_profile.map(Into::into),
            })
        })
    }
}

fn enrollment(saved: Registration) -> Enrollment {
    orbist_trace::skip!("Project the installed enrollment state into Devices");
    let profile = |p| match p {
        Access::Personal => Profile::Personal,
        Access::Worker => Profile::Worker,
        Access::Restricted => Profile::Restricted,
    };
    match saved {
        Registration::Discovered => Enrollment::default(),
        Registration::Waiting(p) => Enrollment {
            state: Pairing::Waiting,
            chosen: Some(profile(p)),
        },
        Registration::Paired(p) => Enrollment {
            state: Pairing::Paired,
            chosen: Some(profile(p)),
        },
        Registration::Revoked => Enrollment {
            state: Pairing::Revoked,
            chosen: None,
        },
    }
}

impl Home {
    fn policy(
        &self,
        node: Option<String>,
        update: Option<&Policy>,
    ) -> Result<(Policy, Preset), String> {
        orbist_trace::skip!("The coordinator records policy reads and writes");
        match self.link.request(LocalRequest::MachinePolicy {
            node,
            update: update.map(encoded).transpose()?,
        })? {
            LocalReply::Output(value) => serde_json::from_value(value).map_err(|e| e.to_string()),
            _ => Err("Invalid machine policy response".into()),
        }
    }

    fn edit_policy(
        &self,
        node: Option<String>,
        edit: impl FnOnce(&mut Policy) -> Result<(), String>,
    ) -> Result<(), String> {
        orbist_trace::skip!("The service checks the revision when committing this edit");
        let (mut policy, _) = self.policy(node.clone(), None)?;
        edit(&mut policy)?;
        self.policy(node, Some(&policy))?;
        self.settle();
        Ok(())
    }
}

thread_local! {
    static HEAVY_NOTICE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

const HEAVY_TASK: &str = "devices-heavy";

impl Home {
    fn heavy_outcome(&self, command: &str) -> String {
        orbist_trace::skip!("The service records the heavy request");
        let start = LocalRequest::StartHeavy {
            task: HEAVY_TASK.to_owned(),
            command: command.to_owned(),
        };
        match self.link.request(start) {
            Ok(LocalReply::Output(report)) => {
                if let Some(failure) = report["hook_failure"].as_str() {
                    tr!("A pre hook held the job: {failure}", failure = failure)
                } else if report["ran"]["succeeded"] == true {
                    tr!("Started").to_owned()
                } else {
                    report["ran"]["output"]
                        .as_str()
                        .unwrap_or_else(|| tr!("Not started"))
                        .to_owned()
                }
            }
            Ok(LocalReply::Refused { reason }) | Err(reason) => reason,
            Ok(_) => tr!("The heavy job did not start").to_owned(),
        }
    }
}

impl Home {
    pub fn cancel_open_pairing(&self) {
        orbist_trace::skip!("Best-effort cancellation of any open pairing offer on app close");
        let open_id = {
            let ui = self.fleet_ui.borrow();
            let fleet = self.fleet();
            ui.current_pairing(&fleet)
                .filter(|pair| pair.status == PairingStatus::Waiting)
                .map(|pair| pair.offer_id.clone())
        };
        if let Some(offer_id) = open_id {
            drop(self.send(&LocalRequest::CancelPairing { offer_id }));
        }
    }
}

impl DeviceSource for Home {
    fn heavy_gate(&self) -> Option<HeavyGate> {
        orbist_trace::skip!("Frequent poll of local load; the service records requests");
        if self.link.mirror().remote {
            return None;
        }
        let LocalReply::Output(status) = self.link.request(LocalRequest::HeavyStatus).ok()? else {
            return None;
        };
        let load = tr!("{load}% CPU", load = status["cpu_percent"]);
        let last = status["last"].as_object().map(|last| {
            let how = if last["stopped"] == true {
                tr!("Stopped")
            } else if last["succeeded"] == true {
                tr!("Finished")
            } else {
                tr!("Failed")
            };
            let output = last["output"].as_str().unwrap_or_default().trim();
            let failure = last["hook_failure"].as_str().unwrap_or_default().trim();
            format!("{how} {output} {failure}").trim().to_owned()
        });
        Some(HeavyGate {
            computer: self.computer.clone(),
            busy: status["reason"].as_str().map(str::to_owned),
            load,
            running: status["running"].as_object().map(|running| {
                (
                    running["command"].as_str().unwrap_or_default().to_owned(),
                    running["seconds"].as_u64().unwrap_or_default(),
                )
            }),
            last,
            notice: HEAVY_NOTICE.with(|notice| notice.borrow().clone()),
        })
    }
    fn run_heavy(&self, command: &str) {
        orbist_trace::skip!("The service records the heavy request");
        let outcome = if self.link.mirror().remote {
            tr!("Use the host computer").to_owned()
        } else {
            self.heavy_outcome(command)
        };
        HEAVY_NOTICE.with(|notice| *notice.borrow_mut() = Some(outcome));
    }
    fn stop_heavy(&self) {
        orbist_trace::skip!("The service records the heavy stop");
        let outcome = match self.link.request(LocalRequest::StopHeavy) {
            Ok(LocalReply::Done) => tr!("Stopping").to_owned(),
            Ok(LocalReply::Refused { reason }) | Err(reason) => reason,
            Ok(_) => tr!("The heavy job did not stop").to_owned(),
        };
        HEAVY_NOTICE.with(|notice| *notice.borrow_mut() = Some(outcome));
    }
    fn device_request(&self, request: LocalRequest) -> Option<crate::sources::DeviceReply> {
        orbist_trace::skip!("Forward only settings requests to the service worker");
        match request {
            LocalRequest::DeviceConfig { .. }
            | LocalRequest::SetDeviceSetting { .. }
            | LocalRequest::DeviceSignIn { .. } => self.link.device_request(request),
            _ => None,
        }
    }
    fn local_configuration(&self) -> Option<crate::configuration::Local> {
        use orbist_system1::Scope as ScopeTarget;
        orbist_trace::skip!("Local service paths and account identifiers remain private");
        let mirror = self.link.mirror();
        if mirror.remote || mirror.state != link::State::Connected || mirror.system1_scope.is_some()
        {
            return None;
        }
        let data = mirror.local_data.clone()?;
        let view = mirror.view.as_ref()?;
        let device = match &mirror.system1.as_ref()?.scope {
            ScopeTarget::Computer { machine } | ScopeTarget::Project { machine, .. } => {
                machine.clone()
            }
        };
        let project = match view.selected {
            NavigationTarget::Global => String::new(),
            NavigationTarget::Project(id) => id.0.to_string(),
        };
        let logins = view
            .logins
            .iter()
            .filter(|login| !login.system)
            .map(|login| {
                let profile = match login.harness.as_str() {
                    "antigravity" => "agy",
                    "codex" | "claude" => &login.harness,
                    _ => "pi",
                };
                (login.account.clone(), profile.to_owned())
            })
            .collect();
        Some(crate::configuration::Local {
            data,
            device,
            project,
            logins,
        })
    }

    fn browser_fixture(&self) -> bool {
        orbist_trace::skip!("Live browser pages never use sample content");
        false
    }
    fn browser(
        &self,
        task: &str,
        action: orbist_protocol::local::BrowserAction,
    ) -> Option<Result<orbist_protocol::local::BrowserFrame, String>> {
        orbist_trace::skip!("Browser requests bypass replay and contain private input");
        Some(if self.link.mirror().remote {
            Err(tr!("Browser unavailable").into())
        } else {
            self.link
                .request(LocalRequest::Browser {
                    task: task.to_owned(),
                    action,
                })
                .and_then(|reply| match reply {
                    LocalReply::Output(value) => serde_json::from_value(value)
                        .map_err(|_| tr!("Browser unavailable").to_owned()),
                    _ => Err(tr!("Browser unavailable").into()),
                })
        })
    }
    fn fleet(&self) -> orbist_protocol::fleet::View {
        orbist_trace::skip!(
            "Reads fleet devices for the settings view; the listing can include identifiers not worth recording"
        );
        self.link
            .mirror()
            .view
            .as_ref()
            .map_or_default(|view| view.fleet.clone())
    }

    fn fleet_action(&self, action: &orbist_protocol::fleet::Action) -> Result<(), String> {
        orbist_trace::skip!(
            "Forwards a fleet action to the headless service, which records the transition"
        );
        self.link
            .request(LocalRequest::Fleet(action.clone()))
            .map(drop)
    }

    fn cloud(&self) -> Option<orbist_protocol::cloud::CloudView> {
        self.link.mirror().view.as_ref()?.cloud.as_deref().cloned()
    }

    fn cloud_details(&self) -> crate::cloud::Details {
        use orbist_protocol::cloud::{Id, ProviderKind, Resource};
        let Some(view) = self.cloud() else {
            return crate::cloud::Details::default();
        };
        let mut details = crate::cloud::Details {
            devices: vec![(self.computer.clone(), Id::default())],
            ..crate::cloud::Details::default()
        };
        details.devices.extend(
            view.device_names
                .into_iter()
                .filter(|(id, name)| *id != Id::default() && name != &self.computer)
                .map(|(id, name)| (name, id)),
        );
        if view.routes.primary.kind == ProviderKind::OrbistManaged {
            let workspaces = std::iter::once(view.workspace)
                .chain(
                    view.identity
                        .locked
                        .into_iter()
                        .filter(|id| *id != view.workspace),
                )
                .map(|id| {
                    tr!(
                        "Workspace #{id}",
                        id = serde_json::to_string(&id).unwrap_or_default()
                    )
                })
                .collect();
            let (phones, computers): (Vec<_>, Vec<_>) = self
                .devices()
                .devices
                .into_iter()
                .partition(|device| device.phone);
            details.lists = vec![
                (Resource::Workspaces, workspaces),
                (
                    Resource::Computers,
                    computers.into_iter().map(|device| device.name).collect(),
                ),
                (
                    Resource::Phones,
                    phones.into_iter().map(|device| device.name).collect(),
                ),
            ];
        }
        details
    }

    fn cloud_request(&self, request: LocalRequest) -> Result<LocalReply, String> {
        if !request.is_cloud() {
            return Err(tr!("The Orbist service sent an unexpected reply").to_owned());
        }
        let request = match request {
            LocalRequest::CloudStatus(_)
            | LocalRequest::PlanCloud(_)
            | LocalRequest::DeviceHealth(_)
            | LocalRequest::DeviceHistory(_)
            | LocalRequest::PreviewRestore(_) => request,
            _ => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|error| error.to_string())?;
                let mut next = self.requests.borrow_mut();
                *next += 1;
                request.keyed(format!(
                    "cloud-{}-{}-{next}",
                    std::process::id(),
                    now.as_nanos()
                ))
            }
        };
        self.link.request(request)
    }

    fn decide_desktop(&self, request: &orbist_protocol::DesktopRequest, allow: bool) {
        report(
            self.send(&LocalRequest::DecideDesktop {
                request: request.clone(),
                allow,
            }),
            "answer a desktop request",
        );
    }

    fn invite_phone(&self) {
        report(self.send(&LocalRequest::InvitePhone), "invite a phone");
    }

    fn revoke_invites(&self) {
        report(self.send(&LocalRequest::RevokeInvites), "revoke the invite");
    }

    fn devices(&self) -> DeviceBoard {
        orbist_trace::skip!("Per-render board builder; the probe thread records Tailscale changes");
        let fleet = self.fleet();
        let (remote, tailscale, view_logins) = {
            let mirror = self.link.mirror();
            let logins = mirror.view.as_ref().map_or_default(|view| {
                view.logins
                    .iter()
                    .map(|login| login.account.clone())
                    .collect::<Vec<_>>()
            });
            (
                mirror.remote,
                tailscale_state(&mirror.tailscale, mirror.fallback.as_deref()),
                logins,
            )
        };
        let devices = self.device_rows(&fleet, &tailscale, view_logins);
        let records = self.engine_records();
        let (requests, connections) = remote_desktops(&records, remote);
        let moving = fleet.home_move.as_ref().map(move_percent);
        let standby_info = live_standby(&self.computer, &fleet);
        let mate_names: Vec<String> = std::iter::once(tr!("Global").to_owned())
            .chain(
                self.listed_projects()
                    .into_iter()
                    .filter(|_| !remote)
                    .map(|project| project.settings.name),
            )
            .collect();
        let mut fleet_ui = self.fleet_ui.borrow_mut();
        if let Some(cached) = &fleet_ui.pairing
            && (cached.expires_at_ms <= now_millis()
                || fleet.pairing.as_ref().is_some_and(|pair| {
                    pair.offer_id != cached.offer_id || pair.status != PairingStatus::Waiting
                }))
        {
            fleet_ui.pairing = None;
        }
        let pairing = fleet_ui
            .pairing
            .clone()
            .or_else(|| fleet_ui.current_pairing(&fleet).cloned());
        let discovered = if fleet.discovered.is_empty() {
            fleet_ui.discovered.clone()
        } else {
            fleet.discovered.clone()
        };
        let configurations = if fleet.configurations.is_empty() {
            fleet_ui.configurations.clone()
        } else {
            fleet.configurations.clone()
        };
        let live_enrollment = pairing_enrollment(pairing.as_ref(), &fleet_ui);
        let configuration = live_configuration(&fleet, self);
        drop(fleet_ui);
        let settings = if remote {
            None
        } else {
            desktop::machine::view(&mut self.coordinator(), None).ok()
        };
        let (policy, recommended) = settings.clone().unwrap_or_default();
        DeviceBoard {
            policies: settings
                .into_iter()
                .map(|(p, r)| (None, self.computer.clone(), p, r))
                .chain(fleet.workers.iter().filter_map(|w| {
                    if remote {
                        return None;
                    }
                    let node = Some(w.id.0.clone());
                    let (p, r) = desktop::machine::view(&mut self.coordinator(), Some(w)).ok()?;
                    Some((node, w.name.clone(), p, r))
                }))
                .collect(),
            requests,
            devices,
            mates: first_mates(&self.computer, mate_names, &standby_info),
            standby: standby_info,
            placement: Placement {
                recommended: workload(recommended),
                chosen: policy.chosen.map(|_| workload(policy.capacity.preset)),
            },
            moving,
            home_move: fleet.home_move,
            refusals: self.device_refusals(),
            configuration,
            enrollment: live_enrollment.or_else(|| policy.enrollment.map(enrollment)),
            update: None,
            connections,
            tailscale,
            invite: self.invitation(),
            discovered,
            pairing,
            configurations,
        }
    }

    fn set_preset(&self, preset: Workload) {
        orbist_trace::skip!("The coordinator records the installed preset");
        report(
            self.set_limit(None, "Preset", preset.name()),
            "apply workload",
        );
    }

    fn set_limit(&self, node: Option<String>, key: &str, value: &str) -> Result<(), String> {
        orbist_trace::skip!("The coordinator validates and records resource overrides");
        self.edit_policy(node, |policy| policy.edit(key, value))
    }

    fn set_enrollment(&self, enrollment: Option<Enrollment>) {
        orbist_trace::skip!("The coordinator records the installed enrollment profile");
        let mut ui = self.fleet_ui.borrow_mut();
        ui.discovery_open = enrollment.is_some();
        ui.chosen_profile = enrollment.and_then(|item| item.chosen).map(Into::into);
        ui.enrollment = enrollment;
        drop(ui);
        report(
            self.edit_policy(None, |policy| {
                policy.enrollment = enrollment.map(|e| {
                    let profile = e.chosen.map(|p| match p {
                        Profile::Personal => Access::Personal,
                        Profile::Worker => Access::Worker,
                        Profile::Restricted => Access::Restricted,
                    });
                    match (e.state, profile) {
                        (Pairing::Waiting, Some(p)) => Registration::Waiting(p),
                        (Pairing::Paired, Some(p)) => Registration::Paired(p),
                        (Pairing::Revoked, _) => Registration::Revoked,
                        _ => Registration::Discovered,
                    }
                });
                Ok(())
            }),
            "apply enrollment",
        );
    }

    fn retry_move(&self) {
        orbist_trace::skip!("Forwards retry move to the local service, which records it");
        let Some(moving) = self.fleet().home_move else {
            return;
        };
        report(
            self.send(&LocalRequest::RetryHomeMove { id: moving.id }),
            "retry the home move",
        );
    }

    fn cancel_home_move(&self, id: &str) {
        orbist_trace::skip!("Forwards cancel move to the local service, which records it");
        report(
            self.send(&LocalRequest::CancelHomeMove { id: id.to_owned() }),
            "cancel the home move",
        );
    }

    fn take_over(&self, confirmed: bool) -> Result<(), String> {
        orbist_trace::skip!("Forwards manual takeover to the local service, which records it");
        self.link
            .request(LocalRequest::ManualTakeover { confirmed })
            .map(drop)
    }

    fn planned_takeover(&self, target: &str) {
        orbist_trace::skip!("Forwards planned takeover to the local service, which records it");
        report(
            self.send(&LocalRequest::PlannedTakeover {
                target: target.to_owned(),
            }),
            "hand off to standby",
        );
    }

    fn discover_devices(&self) -> Result<Vec<DiscoveredDevice>, String> {
        orbist_trace::event!("desktop.discover_devices");
        let reply = self.link.request(LocalRequest::DiscoverDevices)?;
        match reply {
            LocalReply::DiscoveredDevices(devices) => {
                let mut ui = self.fleet_ui.borrow_mut();
                ui.discovered.clone_from(&devices);
                ui.discovery_open = true;
                let fleet = self.fleet();
                let current = ui.current_pairing(&fleet);
                if current.is_none_or(|pair| pair.status != PairingStatus::Waiting) {
                    if let Some(pair) = current {
                        ui.dismissed_offer = Some(pair.offer_id.clone());
                    }
                    ui.pairing = None;
                    drop(ui);
                    self.set_enrollment(Some(Enrollment::default()));
                }
                Ok(devices)
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Unexpected response from discovery".to_owned()),
        }
    }

    fn authorize_pairing(
        &self,
        name: &str,
        profile: orbist_protocol::cloud::Profile,
        address: Option<&str>,
        fingerprint: Option<&str>,
    ) -> Result<PairingView, String> {
        orbist_trace::event!("desktop.authorize_pairing");
        let reply = self.link.request(LocalRequest::AuthorizeDevice {
            name: name.to_owned(),
            profile,
            address: address.map(str::to_owned),
            fingerprint: fingerprint.map(str::to_owned),
        })?;
        match reply {
            LocalReply::Pairing(view) => {
                let mut ui = self.fleet_ui.borrow_mut();
                ui.pairing = Some((*view).clone());
                ui.chosen_profile = Some(profile);
                ui.enrollment = Some(Enrollment {
                    state: crate::flows::Pairing::Waiting,
                    chosen: Some(profile.into()),
                });
                Ok(*view)
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Unexpected pairing response".to_owned()),
        }
    }

    fn cancel_pairing(&self, offer_id: &str) -> Result<(), String> {
        orbist_trace::event!("desktop.cancel_pairing");
        self.send(&LocalRequest::CancelPairing {
            offer_id: offer_id.to_owned(),
        })?;
        let mut ui = self.fleet_ui.borrow_mut();
        ui.pairing = None;
        ui.enrollment = Some(Enrollment::default());
        Ok(())
    }

    fn revoke_pairing(&self, target: &str) -> Result<(), String> {
        orbist_trace::event!("desktop.revoke_pairing");
        self.send(&LocalRequest::RevokePairing {
            target: target.to_owned(),
        })?;
        let mut ui = self.fleet_ui.borrow_mut();
        ui.pairing = None;
        ui.enrollment = Some(Enrollment {
            state: crate::flows::Pairing::Revoked,
            chosen: ui.chosen_profile.map(Into::into),
        });
        Ok(())
    }

    fn edit_machine_setting(
        &self,
        node: &str,
        key: &str,
        value: &str,
    ) -> Result<MachineConfigurationView, String> {
        orbist_trace::skip!("Forwards setting edit to headless service which traces the change");
        match self.link.request(LocalRequest::EditMachineSetting {
            node: node.to_owned(),
            key: key.to_owned(),
            value: value.to_owned(),
        })? {
            LocalReply::MachineConfiguration(cfg) => {
                let cfg = *cfg;
                let mut ui = self.fleet_ui.borrow_mut();
                ui.configurations.retain(|item| item.node != cfg.node);
                ui.configurations.push(cfg.clone());
                Ok(cfg)
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Unexpected configuration response".to_owned()),
        }
    }

    fn resolve_setting_conflict(
        &self,
        node: &str,
        key: &str,
        keep_ours: bool,
    ) -> Result<MachineConfigurationView, String> {
        orbist_trace::skip!("Forwards conflict resolution to headless service");
        match self.link.request(LocalRequest::ResolveSettingConflict {
            node: node.to_owned(),
            key: key.to_owned(),
            keep_ours,
        })? {
            LocalReply::MachineConfiguration(cfg) => {
                let cfg = *cfg;
                let mut ui = self.fleet_ui.borrow_mut();
                ui.configurations.retain(|item| item.node != cfg.node);
                ui.configurations.push(cfg.clone());
                Ok(cfg)
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Unexpected conflict resolution response".to_owned()),
        }
    }

    fn retry_machine_settings(&self, node: &str) -> Result<MachineConfigurationView, String> {
        orbist_trace::event!("desktop.machine_settings_retried");
        match self.link.request(LocalRequest::RetryMachineSettings {
            node: node.to_owned(),
        })? {
            LocalReply::MachineConfiguration(cfg) => {
                let cfg = *cfg;
                let mut ui = self.fleet_ui.borrow_mut();
                ui.configurations.retain(|item| item.node != cfg.node);
                ui.configurations.push(cfg.clone());
                Ok(cfg)
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Unexpected configuration response".to_owned()),
        }
    }

    fn preview_import_home(&self, source: &str, local: bool) -> Result<serde_json::Value, String> {
        orbist_trace::event!("desktop.import_home_preview", "local": local);
        match self.link.request(LocalRequest::PreviewImportHome {
            source: source.to_owned(),
            local,
        })? {
            LocalReply::ImportPreview(value) => Ok(value),
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Unexpected import preview response".to_owned()),
        }
    }

    fn import_home(
        &self,
        source: &str,
        destination: &str,
        local: bool,
        acknowledge: bool,
        open_pr: bool,
    ) -> Result<serde_json::Value, String> {
        orbist_trace::event!("desktop.import_home_apply", "local": local, "open_pr": open_pr);
        match self.link.request(LocalRequest::ImportHome {
            source: source.to_owned(),
            destination: destination.to_owned(),
            local,
            acknowledge,
            open_pr,
        })? {
            LocalReply::Output(value) => Ok(value),
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Unexpected import response".to_owned()),
        }
    }

    fn remove_phone(&self, name: &str) -> Result<(), crate::sources::PhoneRemovalError> {
        use crate::sources::PhoneRemovalError;
        orbist_trace::event!("desktop.phone_removal_requested");
        let Some((_, phone)) = self
            .paired_phones()
            .into_iter()
            .find(|(label, _)| label == name)
        else {
            self.link.refresh();
            return Err(PhoneRemovalError::AlreadyGone);
        };
        let reply = self
            .link
            .request(LocalRequest::RemovePhone { device: phone.pin })
            .map_err(|reason| PhoneRemovalError::classify(&reason))?;
        match reply {
            LocalReply::Done => Ok(()),
            LocalReply::Refused { reason } => {
                let err = PhoneRemovalError::classify(&reason);
                if err == PhoneRemovalError::AlreadyGone {
                    self.link.refresh();
                }
                Err(err)
            }
            _ => Err(PhoneRemovalError::Failed),
        }
    }

    fn device_action(&self, name: &str, action: DeviceAction) {
        orbist_trace::skip!("Forwards a device action to the local service, which records it");
        let fleet = self.fleet();
        let matched = fleet
            .devices
            .iter()
            .find(|device| device.name == name || device.node.0 == name);
        let node = matched.map_or_else(|| name.to_owned(), |device| device.node.0.clone());
        match action {
            DeviceAction::PhoneAuthority(enabled) => {
                if let Some((_, phone)) = self
                    .paired_phones()
                    .into_iter()
                    .find(|(label, _)| label == name)
                {
                    report(
                        self.send(&LocalRequest::SetPhoneApprover {
                            pin: phone.pin,
                            enabled,
                        }),
                        "change phone device permissions",
                    );
                }
            }
            DeviceAction::RemovePhone => {
                if let Some((_, phone)) = self
                    .paired_phones()
                    .into_iter()
                    .find(|(label, _)| label == name)
                {
                    report(
                        self.send(&LocalRequest::RemovePhone { device: phone.pin }),
                        "remove the phone",
                    );
                }
            }
            DeviceAction::Update => {
                if matched.is_some_and(|device| !device.control_supported) {
                    return;
                }
                report(
                    self.send(&LocalRequest::DeviceUpdate {
                        node,
                        version: None,
                    }),
                    "update the device",
                );
            }
            DeviceAction::Restart => {
                if matched.is_some_and(|device| !device.restart_supported) {
                    return;
                }
                report(
                    self.send(&LocalRequest::DeviceRestart { node }),
                    "restart the device",
                );
            }
            DeviceAction::Rename(new_name) => {
                report(
                    self.send(&LocalRequest::RenameDevice {
                        node,
                        name: new_name,
                    }),
                    "rename the device",
                );
            }
            DeviceAction::ChangeAddress(address) => {
                report(
                    self.send(&LocalRequest::ChangeDeviceAddress { node, address }),
                    "change the device address",
                );
            }
            DeviceAction::MoveHome => {
                report(
                    self.send(&LocalRequest::StartHomeMove { target: node }),
                    "move home to the device",
                );
            }
            DeviceAction::AppointStandby => {
                report(
                    self.send(&LocalRequest::AppointStandby { node }),
                    "appoint the standby",
                );
            }
            DeviceAction::AppointWitness => {
                report(
                    self.send(&LocalRequest::AppointWitness { node }),
                    "appoint the witness",
                );
            }
        }
    }

    fn end_connection(&self, address: &str) {
        orbist_trace::skip!("Forwards connection revocation to the local service");
        report(
            self.link
                .request(LocalRequest::ForgetDesktop {
                    fingerprint: address.to_owned(),
                })
                .map(drop),
            "end the connection",
        );
    }
}

const fn decision_target(target: orbist_system1::Target) -> DecisionTarget {
    match target {
        orbist_system1::Target::CloudflareClef => DecisionTarget::Clef,
        orbist_system1::Target::CloudflareClairic => DecisionTarget::Clairic,
        orbist_system1::Target::OpenRouterJev => DecisionTarget::Jev,
        orbist_system1::Target::GoogleGeminiDecision1 => DecisionTarget::Gemini,
        orbist_system1::Target::CheapestSlotted => DecisionTarget::CheapestSlotted,
    }
}

const fn system1_target(target: DecisionTarget) -> orbist_system1::Target {
    match target {
        DecisionTarget::Clef => orbist_system1::Target::CloudflareClef,
        DecisionTarget::Clairic => orbist_system1::Target::CloudflareClairic,
        DecisionTarget::Jev => orbist_system1::Target::OpenRouterJev,
        DecisionTarget::Gemini => orbist_system1::Target::GoogleGeminiDecision1,
        DecisionTarget::CheapestSlotted => orbist_system1::Target::CheapestSlotted,
    }
}

fn system1_config(config: &orbist_system1::Config) -> System1Config {
    orbist_trace::skip!(
        "system1_config is a pure decision or conversion and the caller records the outcome"
    );
    System1Config {
        enabled: config.enabled,
        chain: config.chain.iter().copied().map(decision_target).collect(),
        skills: config.skills,
        compress: config.compress,
        prune: config.prune,
        terse: config.terse,
        standalone: config.standalone,
    }
}

fn hook_label(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    if lower.contains("claude") {
        Some("Claude")
    } else if lower.contains("codex") {
        Some("Codex")
    } else if lower.contains("opencode") {
        Some("OpenCode")
    } else {
        None
    }
}

impl Home {
    fn machine_hooks(&self, machine: &str) -> Vec<String> {
        let mut hooks = Vec::new();
        let mirror = self.link.mirror();
        if let Some(view) = &mirror.view
            && let Some(found) = view.machines.iter().find(|item| item.name == machine)
        {
            for driver in &found.drivers {
                if let Some(name) = hook_label(driver)
                    && !hooks.iter().any(|known| known == name)
                {
                    hooks.push(name.to_owned());
                }
            }
        }
        hooks
    }

    fn system1_snapshot(&self) -> Option<System1Snapshot> {
        let snapshot = self.link.mirror().system1.clone()?;
        let (machine, project) = match snapshot.scope {
            orbist_system1::Scope::Computer { machine } => (machine, None),
            orbist_system1::Scope::Project { machine, project } => {
                let display = project
                    .parse::<u64>()
                    .ok()
                    .and_then(|id| {
                        self.listed_projects()
                            .into_iter()
                            .find(|saved| saved.id.0 == id)
                            .map(|saved| saved.settings.name)
                    })
                    .unwrap_or(project);
                (machine, Some(display))
            }
        };
        let pending = (snapshot.revision != snapshot.applied_revision)
            .then(|| {
                orbist_system1::resolve(&snapshot.effective, &snapshot.overrides)
                    .ok()
                    .map(|config| system1_config(&config))
            })
            .flatten();
        let hooks = self.machine_hooks(&machine);
        Some(System1Snapshot {
            machine,
            project,
            revision: snapshot.revision,
            applied_revision: snapshot.applied_revision,
            effective: system1_config(&snapshot.effective),
            pending,
            hooks,
            outage: false,
        })
    }
}

fn image_provider_name(model: &str) -> String {
    orbist_trace::skip!("Pure mapping from selected image model to provider name");
    if model.starts_with("gpt-") {
        "openai".to_owned()
    } else if model.starts_with("gemini-") {
        "google".to_owned()
    } else {
        model.to_owned()
    }
}

fn media_uses(spends: &[desktop::Spend], provider: Option<&work::MediaProvider>) -> u64 {
    orbist_trace::skip!("Pure aggregation of recorded usage for a media provider");
    let Some(provider) = provider else {
        return 0;
    };
    let count = spends
        .iter()
        .filter(|spend| spend.account == provider.name)
        .count();
    u64::try_from(count).unwrap_or(u64::MAX)
}

impl ModelSource for Home {
    fn edit_system1(&self, config: &System1Config) -> Result<(), String> {
        orbist_trace::skip!(
            "Forwards a system1 settings edit that can carry credentials, so nothing is recorded here"
        );
        let snapshot = self
            .link
            .mirror()
            .system1
            .clone()
            .ok_or_else(|| tr!("System 1 settings unavailable").to_owned())?;
        let mut overrides = snapshot.overrides;
        let previous = orbist_system1::resolve(&snapshot.effective, &overrides)
            .map_err(|_| tr!("System 1 settings unavailable").to_owned())?;
        let previous = system1_config(&previous);
        if config.chain != previous.chain {
            overrides.chain = Some(config.chain.iter().copied().map(system1_target).collect());
        }
        for (current, next, value) in [
            (previous.enabled, config.enabled, &mut overrides.enabled),
            (previous.skills, config.skills, &mut overrides.skills),
            (previous.compress, config.compress, &mut overrides.compress),
            (previous.prune, config.prune, &mut overrides.prune),
            (previous.terse, config.terse, &mut overrides.terse),
            (
                previous.standalone,
                config.standalone,
                &mut overrides.standalone,
            ),
        ] {
            if current != next {
                *value = Some(next);
            }
        }
        self.link.edit_system1(LocalRequest::EditSystem1 {
            scope: snapshot.scope,
            revision: snapshot.revision,
            computer_revision: snapshot.computer_revision,
            overrides,
        })
    }

    #[allow(clippy::too_many_lines)]
    fn models(&self) -> ModelBoard {
        orbist_trace::skip!("Read-only models and routing settings projection");
        let account = self
            .accounts()
            .into_iter()
            .find(|a| a.first_mate)
            .map_or_default(|a| a.sign_in.identity);
        let skills = {
            let home = self.coordinator();
            let target = report(work::selected(&home, "local"), "read selection")
                .unwrap_or(NavigationTarget::Global);
            report(
                work::skill_bank(&home, &self.folder, &account, target),
                "list skills",
            )
            .into_iter()
            .map(|s| format!("{} ({:?})", s.name, s.source))
            .collect::<Vec<_>>()
            .join(", ")
        };
        let prefs = self.prefs.borrow();
        let mode = report(
            execution::routing_mode(&desktop::Journal(&mut self.coordinator())),
            "read routing mode",
        );
        let routing_mode = crate::sources::ROUTING_MODES
            .iter()
            .position(|name| Some(*name) == mode.as_deref())
            .unwrap_or(prefs.routing_mode);
        let slots = self.slots();
        let lookup = |name: &str| {
            slots
                .iter()
                .find(|slot| slot.name.eq_ignore_ascii_case(name) && !slot.vanished)
        };
        let chosen = |name: &str| {
            lookup(name).map_or_else(
                || tr!("Not configured").to_owned(),
                |slot| slot.model.name.clone(),
            )
        };
        let mut route = report(
            desktop::latest_route(&mut self.coordinator()),
            "read route details",
        );
        let detail = |name: &str| {
            route
                .iter()
                .find(|(label, _)| label == name)
                .map(|(_, value)| value.clone())
        };
        let limits = report(
            execution::limits::policy(&desktop::Journal(&mut self.coordinator()), ""),
            "read run limits",
        );
        let compare = detail("Preview").unwrap_or_else(|| tr!("Local and upstream").to_owned());
        let ask_above = limits
            .ask_above_micros
            .map(execution::limits::format_budget_usd);
        if route.is_empty() {
            route.push((tr!("Route").into(), tr!("No recent tasks").into()));
        }
        let system1 = self.system1_snapshot();
        let system1_providers = match self.link.request(LocalRequest::System1Providers) {
            Ok(orbist_protocol::LocalReply::Output(value)) => {
                serde_json::from_value::<Vec<execution::provider::ProviderStatus>>(value)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|p| p.configured && p.valid)
                    .map(|p| crate::sources::System1ProviderOption {
                        target: decision_target(p.target),
                        label: match decision_target(p.target) {
                            DecisionTarget::Clef => "Cloudflare Clef".into(),
                            DecisionTarget::Clairic => "Cloudflare Clairic".into(),
                            DecisionTarget::Jev => "OpenRouter TypeSafe Jev".into(),
                            DecisionTarget::Gemini => "Google Gemini Decision 1".into(),
                            DecisionTarget::CheapestSlotted => {
                                format!("{} · {}", tr!("Cheapest slotted"), p.model)
                            }
                        },
                        key_name: p.key,
                        token_present: p.token_present,
                        valid: p.valid,
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        let mut levels: Vec<Level> = crate::sources::LEVELS
            .iter()
            .map(|name| {
                let slot = lookup(name);
                let vanished = slots
                    .iter()
                    .any(|s| s.name.eq_ignore_ascii_case(name) && s.vanished);
                Level {
                    name: (*name).to_owned(),
                    preferred: match slot {
                        Some(s) => s.model.name.clone(),
                        None if vanished => tr!("Unavailable").to_owned(),
                        None => tr!("Unassigned").to_owned(),
                    },
                    fallback: chosen(&format!("{name}-fallback")),
                    reasoning: slot
                        .and_then(|s| s.model.reasoning.clone())
                        .unwrap_or_else(|| tr!("Default").to_owned()),
                }
            })
            .collect();
        for slot in slots.iter().filter(|slot| {
            slot.name != MATE_SLOT
                && !slot.name.eq_ignore_ascii_case("decisions")
                && !slot.name.ends_with("-fallback")
                && !crate::sources::LEVELS
                    .iter()
                    .any(|level| slot.name.eq_ignore_ascii_case(level))
                && !TASK_KINDS
                    .iter()
                    .any(|task| slot.name.eq_ignore_ascii_case(task))
        }) {
            levels.push(Level {
                name: slot.name.clone(),
                preferred: if slot.vanished {
                    tr!("Unavailable").to_owned()
                } else {
                    slot.model.name.clone()
                },
                fallback: chosen(&format!("{}-fallback", slot.name)),
                reasoning: slot
                    .model
                    .reasoning
                    .clone()
                    .unwrap_or_else(|| tr!("Default").to_owned()),
            });
        }
        let mut available_models = self
            .listed_models()
            .into_iter()
            .map(|(label, _, _)| label)
            .collect::<Vec<_>>();
        available_models.sort();
        available_models.dedup();
        let accounts = self.accounts();
        let route_order = report(
            execution::route_options(&desktop::Journal(&mut self.coordinator())),
            "read routing priority",
        )
        .into_iter()
        .map(|option| {
            let account = accounts
                .iter()
                .find(|a| a.sign_in.identity == option.account)
                .map_or_else(
                    || orbist_protocol::account::mask_account(&option.account),
                    |a| a.label.clone(),
                );
            let mode = if option.local {
                tr!("Preferred model")
            } else {
                tr!("Upstream")
            };
            (
                option.account,
                format!("{mode} · {account} · {}", option.model),
                option.local,
            )
        })
        .collect();
        let tasks = TASK_KINDS
            .iter()
            .map(|name| crate::sources::TaskRoute {
                kind: (*name).to_owned(),
                model: chosen(name),
                reasoning: lookup(name)
                    .and_then(|s| s.model.reasoning.clone())
                    .unwrap_or_else(|| tr!("Default").to_owned()),
            })
            .collect();
        let search_provider = report(
            work::media_provider(&self.coordinator(), MediaKind::Search),
            "read the search provider",
        );
        let image_provider = report(
            work::media_provider(&self.coordinator(), MediaKind::Image),
            "read the image provider",
        );
        let spends = report(
            desktop::spends(&self.coordinator()),
            "read the provider usage",
        );
        let web_search_uses = media_uses(&spends, search_provider.as_ref());
        let image_uses = media_uses(&spends, image_provider.as_ref());
        let web_search_active = search_provider.as_ref().is_some_and(|p| p.enabled);
        let image_active = image_provider.as_ref().is_some_and(|p| p.enabled);
        let web_search = match &search_provider {
            Some(provider) if provider.enabled => provider.name.clone(),
            Some(_) => tr!("Withdrawn").to_owned(),
            None => tr!("Not set").to_owned(),
        };
        let image = match &image_provider {
            Some(provider) if provider.enabled => {
                if provider.model.is_empty() {
                    provider.name.clone()
                } else {
                    provider.model.clone()
                }
            }
            Some(_) => tr!("Withdrawn").to_owned(),
            None => String::new(),
        };
        ModelBoard {
            limits,
            system1,
            system1_providers,
            levels,
            available_models,
            route_order,
            decisions: chosen("decisions"),
            decisions_uses: tr!("Task complexity and family").to_owned(),
            web_search,
            web_search_uses,
            web_search_active,
            image,
            image_uses,
            image_active,
            routing_mode,
            compare,
            tasks,
            ask_above,
            summarize: prefs.summarize,
            reporting: prefs.reporting,
            skills,
            route,
        }
    }

    fn set_limits(&self, limits: &execution::limits::Limits) -> Result<(), String> {
        orbist_trace::skip!("The coordinator records successful policy changes");
        self.send(&LocalRequest::SetRunLimits {
            task: None,
            limits: encoded(limits)?,
        })
    }

    fn save_system1_token(&self, key_name: &str, token: &str) -> Result<(), String> {
        orbist_trace::skip!("Sends a System 1 credential directly; nothing sensitive is traced");
        self.credential(LocalRequest::SaveSystem1Token {
            key_name: key_name.to_owned(),
            value: orbist_protocol::local::Credential(token.to_owned()),
        })
    }

    fn simulate_route(
        &self,
        task_kind: &str,
        level: &str,
        stage: &str,
    ) -> Result<crate::sources::RouteSimulationView, String> {
        orbist_trace::skip!("Read-only route simulation via production coordinator logic");
        let reply = self
            .link
            .request(LocalRequest::SimulateRoute {
                task_kind: task_kind.to_owned(),
                level: level.to_owned(),
                stage: stage.to_owned(),
            })
            .map_err(|error| error.clone())?;
        let orbist_protocol::LocalReply::Output(value) = reply else {
            return Err(tr!("Route simulation is unavailable.").to_owned());
        };
        let mut sim: desktop::RouteSimulation =
            serde_json::from_value(value).map_err(|error| error.to_string())?;
        for (_, reason) in &mut sim.rejected {
            *reason = match reason.as_str() {
                "project_limit" => tr!("Project cost limit reached or usage unknown. Review usage or raise the project cap."),
                "reserved" => tr!("Waiting for usage from another task sharing this limit."),
                "quota" => tr!("Quota exhausted"),
                "project_scope" => tr!("Account not allowed for this project"),
                "capacity" => tr!("No eligible computer capacity"),
                "account_limit" => tr!("Account spending budget reached or usage unknown. Review usage or raise the budget in Accounts."),
                "paused" => tr!("Paused"),
                "unassigned" => tr!("Unassigned"),
                "unavailable" => tr!("Unavailable"),
                _ => continue,
            }.into();
        }
        if sim.assumption == "local_preview" {
            sim.assumption = tr!("Simulated locally using production routing rules; no work launched and zero tokens spent.").into();
            sim.tier_reason = if sim.model.is_some() {
                tr!("Task level {level} · System 1 tiers off", level = sim.level)
            } else {
                sim.tier = tr!("Unavailable").into();
                tr!("No eligible route").into()
            };
            sim.allowance = match sim.allowance.as_str() {
                "unknown" => tr!("Unknown").into(),
                "stale" => tr!("Stale").into(),
                "exhausted" => tr!("Quota exhausted").into(),
                "Unavailable" => tr!("Unavailable").into(),
                other => other.strip_prefix("known:").unwrap_or(other).into(),
            };
        }
        Ok(crate::sources::RouteSimulationView {
            rule: sim.rule,
            level: sim.level,
            stage: sim.stage,
            model: sim.model,
            account: sim.account,
            computer: sim.computer,
            mode: sim.mode,
            tier: sim.tier,
            tier_reason: sim.tier_reason,
            allowance: sim.allowance,
            rejected: sim.rejected,
            assumption: sim.assumption,
        })
    }
    fn promote_route(&self, account: &str) -> Result<(), String> {
        orbist_trace::skip!("The selected account ID goes only to the local routing service");
        self.send(&LocalRequest::PromoteRoute {
            account: account.to_owned(),
        })
    }

    fn set_routing_mode(&self, mode: usize) {
        orbist_trace::skip!("The engine records successful routing mode changes");
        if let Some(name) = crate::sources::ROUTING_MODES.get(mode) {
            report(
                self.send(&LocalRequest::SetRoutingMode {
                    mode: (*name).to_owned(),
                }),
                "set routing mode",
            );
        }
    }

    fn set_model(&self, slot: ModelSlot, model: &str) {
        orbist_trace::skip!("Delegates model or image provider selection to the local service");
        if slot == ModelSlot::Image {
            let name = image_provider_name(model);
            report(
                self.configure_media_provider(MediaKind::Image, &name, model, "", None),
                "choose the image model",
            );
            return;
        }
        if let Some(name) = self.slot_name(slot)
            && let Some((_, harness, selected)) = self
                .listed_models()
                .into_iter()
                .find(|(label, _, listed)| label == model || listed.name == model)
        {
            self.select(&name, harness, &selected);
        }
    }

    fn set_reasoning(&self, slot: ModelSlot, reasoning: usize) {
        orbist_trace::skip!("Only select reasoning variants present in the same provider catalog");
        if let Some(name) = self.slot_name(slot)
            && let Some(chosen) = self.slots().into_iter().find(|s| s.name == name)
            && let Some(level) = REASONING.get(reasoning)
            && let Some((_, harness, model)) =
                self.listed_models()
                    .into_iter()
                    .find(|(_, harness, model)| {
                        *harness == chosen.harness
                            && model.name == chosen.model.name
                            && model
                                .reasoning
                                .as_deref()
                                .is_some_and(|r| r.eq_ignore_ascii_case(level))
                    })
        {
            self.select(&name, harness, &model);
        }
    }

    fn set_summarize(&self, choice: usize) {
        self.change(|prefs| prefs.summarize = choice);
    }

    fn set_reporting(&self, on: bool) {
        orbist_trace::skip!(
            "Delegates to Home::request_reporting which traces preview and disable"
        );
        self.request_reporting(on);
    }

    fn sharing_preview(&self) -> Option<crate::sources::SharingPreview> {
        orbist_trace::skip!("Pure read of the current diagnostic sharing preview");
        self.diagnostics.borrow().preview()
    }

    fn approve_reporting(&self) {
        orbist_trace::skip!("Delegates to Home::approve_diagnostic_reporting");
        self.approve_diagnostic_reporting();
    }

    fn decline_reporting(&self) {
        orbist_trace::skip!("Delegates to Home::decline_diagnostic_reporting");
        self.decline_diagnostic_reporting();
    }

    fn configure_media_provider(
        &self,
        kind: MediaKind,
        name: &str,
        model: &str,
        endpoint: &str,
        api_key: Option<&str>,
    ) -> Result<(), String> {
        orbist_trace::skip!(
            "Forwards media provider setup to the local service without tracing credentials"
        );
        if self.link.mirror().remote {
            return Err(tr!("Connect on the host computer").to_owned());
        }
        match self.link.request(LocalRequest::ConfigureMediaProvider {
            kind,
            name: name.to_owned(),
            model: model.to_owned(),
            endpoint: endpoint.to_owned(),
            api_key: api_key.map(str::to_owned),
        })? {
            LocalReply::Done => Ok(()),
            _ => Err(tr!("The Orbist service sent an unexpected reply").to_owned()),
        }
    }

    fn withdraw_media_provider(&self, kind: MediaKind) -> Result<(), String> {
        orbist_trace::skip!("Forwards media provider withdrawal to the local service");
        if self.link.mirror().remote {
            return Err(tr!("Connect on the host computer").to_owned());
        }
        match self
            .link
            .request(LocalRequest::WithdrawMediaProvider { kind })?
        {
            LocalReply::Done => Ok(()),
            _ => Err(tr!("The Orbist service sent an unexpected reply").to_owned()),
        }
    }
}

const DAY: u64 = crate::usage_projection::DAY_MS;

#[derive(Default)]
pub(super) struct Meter {
    standing: Option<execution::Standing>,
    pub(super) used: Option<u8>,
    pub(super) reset: Option<String>,
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

fn date(day: u64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let shifted = day + 719_468;
    let of_era = shifted % 146_097;
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let march_month = (5 * of_year + 2) / 153;
    let month = usize::try_from((march_month + 2) % 12).unwrap_or_default();
    format!(
        "{} {}",
        MONTHS[month],
        of_year - (153 * march_month + 2) / 5 + 1
    )
}

fn push_unique(list: &mut Vec<String>, value: &str) {
    orbist_trace::skip!("Pure deduplication for hook labels");
    if !value.trim().is_empty() && !list.iter().any(|existing| existing == value) {
        list.push(value.to_owned());
    }
}

fn slice_hooks(slice: &execution::System1Slice, providers: &[desktop::Account]) -> Vec<String> {
    if slice.source == execution::Source::Managed {
        return Vec::new();
    }
    let mut hooks = Vec::new();
    for feature in slice.feature.split('+') {
        if let Some(name) = hook_label(feature) {
            push_unique(&mut hooks, name);
        }
    }
    if let Some(name) = hook_label(&slice.account) {
        push_unique(&mut hooks, name);
    }
    if hooks.is_empty()
        && let Some(account) = providers
            .iter()
            .find(|known| known.sign_in.identity == slice.account)
    {
        push_unique(&mut hooks, &format!("{:?}", account.sign_in.harness));
    }
    if hooks.is_empty() {
        push_unique(
            &mut hooks,
            match slice.source {
                execution::Source::Proxy => "MCP proxy",
                execution::Source::Hook => "CLI",
                execution::Source::Managed => "",
            },
        );
    }
    hooks
}

fn target_key(target: NavigationTarget) -> String {
    orbist_trace::skip!("Pure stable work filter key from NavigationTarget");
    match target {
        NavigationTarget::Global => "global".to_owned(),
        NavigationTarget::Project(id) => id.0.to_string(),
    }
}

impl Home {
    fn usage_savings_rows(
        &self,
        providers: &[desktop::Account],
        targets: &[(String, NavigationTarget)],
    ) -> Vec<crate::usage_projection::UsageSavingsRow> {
        orbist_trace::skip!("Maps System 1 receipts into shared projection savings rows");
        let receipts = report(
            execution::system1_receipts(&self.link.records()),
            "read System 1 savings",
        );
        receipts
            .into_iter()
            .map(|(op, receipt)| {
                let feature = match &receipt {
                    execution::System1Receipt::Delivery { features, .. } => features.join("+"),
                    execution::System1Receipt::Attempt { .. } => "decision".to_owned(),
                };
                let slice = execution::System1Slice {
                    source: op.source,
                    feature,
                    account: op.account.clone(),
                };
                let mut totals = execution::System1Totals::empty();
                totals.add(&receipt);
                let work_id = if op.project == "global" {
                    Some("global".to_owned())
                } else {
                    targets
                        .iter()
                        .find(|(name, target)| match target {
                            NavigationTarget::Global => false,
                            NavigationTarget::Project(id) => {
                                op.project == id.0.to_string() || op.project == *name
                            }
                        })
                        .map(|(_, target)| target_key(*target))
                        .or_else(|| (!op.project.is_empty()).then_some(op.project.clone()))
                };
                crate::usage_projection::UsageSavingsRow {
                    hooks: slice_hooks(&slice, providers),
                    work_id,
                    account_id: (!op.account.is_empty()).then(|| Self::account_key(&op.account)),
                    computer: (!op.machine.is_empty()).then_some(op.machine),
                    at_ms: Some(op.timestamp),
                    before: totals.before,
                    after: totals.after,
                    input: totals.input,
                    output: totals.output,
                    usd_micros: totals.usd_micros,
                }
            })
            .collect()
    }
}

fn token_counts(records: &impl orbist_fleet::Durable, account: &str, charge: &str) -> [u64; 4] {
    orbist_trace::skip!("Pure lookup of raw token breakdown counts");
    let Ok(Some(counts)) = execution::token_breakdown(records, account, charge) else {
        return [0; 4];
    };
    [
        counts.input_tokens,
        counts.output_tokens.saturating_add(counts.reasoning_tokens),
        counts.cache_read_tokens,
        counts.cache_write_tokens,
    ]
}

impl Home {
    fn context_days(&self, since: u64) -> Vec<String> {
        orbist_trace::skip!("Read daily context counts without disclosing conversations");

        report(
            execution::limits::daily(&desktop::Journal(&mut self.coordinator()), since),
            "read context usage",
        )
        .into_iter()
        .map(|(day, t)| {
            tr!(
                "{day} · {cold} cold resumes · {large} large turns · {count} compactions",
                day = date(day),
                cold = t.cold,
                large = t.large,
                count = t.compactions
            )
        })
        .collect()
    }
}

fn format_utc_time(ms: u64) -> String {
    orbist_trace::skip!("Pure UTC HH:MM:SS formatter for quota timestamps");
    format!(
        "{:02}:{:02}:{:02} UTC",
        ms / 3_600_000 % 24,
        ms / 60_000 % 60,
        ms / 1000 % 60
    )
}

fn format_reset(resets_at: Option<u64>, now: u64) -> Option<String> {
    orbist_trace::skip!("Pure relative duration formatter for quota reset timestamps");
    resets_at.and_then(|at| at.checked_sub(now)).map(|left| {
        let minutes = left / 60_000;
        if minutes >= 24 * 60 {
            tr!(
                "in {d}d {h}h",
                d = minutes / (24 * 60),
                h = (minutes / 60) % 24
            )
        } else {
            tr!("in {h}h {m}m", h = minutes / 60, m = minutes % 60)
        }
    })
}

fn format_minor(minor: i64, exponent: u8) -> String {
    orbist_trace::skip!("Pure minor-unit currency/credit formatter");
    let divisor = 10_i64.saturating_pow(u32::from(exponent));
    let neg = if minor < 0 { "−" } else { "" };
    let abs = minor.unsigned_abs();
    let whole = abs / divisor.unsigned_abs().max(1);
    let frac = abs % divisor.unsigned_abs().max(1);
    if exponent == 0 {
        format!("{neg}{whole}")
    } else {
        format!("{neg}{whole}.{frac:0width$}", width = usize::from(exponent))
    }
}

fn format_balance(balance: &execution::ExtraBalance) -> String {
    orbist_trace::skip!("Formats an extra usage or credit balance separately from percentages");
    let unit = match balance.currency.as_deref().unwrap_or(&balance.unit) {
        "credits" => tr!("credits"),
        unit => unit,
    };
    if balance.unlimited {
        return tr!("unlimited {unit}", unit = unit);
    }
    match (
        balance.spent_minor,
        balance.limit_minor,
        balance.balance_minor,
    ) {
        (Some(spent), Some(limit), _) => format!(
            "{unit} {} / {}",
            format_minor(spent, balance.exponent),
            format_minor(limit, balance.exponent)
        ),
        (_, _, Some(left)) => format!("{} {unit}", format_minor(left, balance.exponent)),
        _ => unit.to_owned(),
    }
}

fn window_views(
    journal: &impl orbist_fleet::Durable,
    identity: &str,
    now: u64,
) -> (Vec<QuotaWindowView>, Vec<String>) {
    orbist_trace::skip!("Projects independent quota windows and balances for display");
    let windows = execution::windows(journal, identity, now).unwrap_or_default();
    let balances = execution::balances(journal, identity)
        .unwrap_or_default()
        .iter()
        .map(format_balance)
        .collect();
    let views = windows
        .into_iter()
        .map(|w| {
            let used_percent = w
                .percent_used
                .and_then(|pct| u8::try_from(pct.min(100)).ok());
            let remaining_percent = w
                .percent_remaining
                .and_then(|pct| u8::try_from(pct.min(100)).ok());
            let stale = matches!(w.allowance, Allowance::Stale(_)) || w.failed;
            let unit = w.unit.clone().unwrap_or_else(|| {
                if w.percent_remaining.is_some() {
                    "%".to_owned()
                } else {
                    String::new()
                }
            });
            let remaining_amount = match (used_percent, w.allowance) {
                (Some(used), _) => tr!("{used}% used", used = used),
                (None, Allowance::Fresh(left) | Allowance::Stale(left)) if !unit.is_empty() => {
                    format!("{left} {unit}")
                }
                (None, Allowance::Fresh(left) | Allowance::Stale(left)) => {
                    tr!("{left} left", left = left)
                }
                (None, Allowance::Unknown) => tr!("unavailable").to_owned(),
            };
            QuotaWindowView {
                id: w.id,
                label: w.label,
                pool: w.pool,
                model: w.model,
                used_percent,
                remaining_percent,
                remaining_amount,
                unit,
                expected: w.expected,
                reset: format_reset(w.resets_at, now),
                stale,
                exhausted: w.exhausted,
            }
        })
        .collect();
    (views, balances)
}

impl Home {
    fn usage_spend_rows(
        &self,
        spends: Vec<desktop::Spend>,
        providers: &[desktop::Account],
        tasks: &[(String, String, String, NavigationTarget)],
        local_computer: &str,
    ) -> Vec<crate::usage_projection::UsageSpendRow> {
        orbist_trace::skip!("Maps live spends into shared projection rows with opaque account IDs");
        let records = self.link.records();
        let mut routed_cache =
            std::collections::BTreeMap::<String, Option<execution::Routed>>::new();
        let mut coordinator = self.coordinator();
        let journal = desktop::Journal(&mut coordinator);
        spends
            .into_iter()
            .map(|spend| {
                let routed = routed_cache
                    .entry(spend.charge.clone())
                    .or_insert_with(|| execution::routed(&journal, &spend.charge).ok().flatten())
                    .clone();
                let known = providers
                    .iter()
                    .find(|account| account.sign_in.identity == spend.account);
                let provider =
                    known.map_or_else(String::new, |a| format!("{:?}", a.sign_in.harness));
                let account_id = Self::account_key(&spend.account);
                let account_label =
                    known.map_or_else(|| tr!("Unknown account").to_owned(), |a| a.label.clone());
                let model = routed
                    .as_ref()
                    .and_then(|r| r.model.as_ref())
                    .map_or_else(|| tr!("Unknown model").to_owned(), |m| m.name.clone());
                let computer = routed
                    .as_ref()
                    .map(|r| r.machine.as_str())
                    .filter(|m| !m.is_empty())
                    .map(str::to_owned)
                    .or_else(|| known.and_then(|a| a.holder.clone()))
                    .unwrap_or_else(|| local_computer.to_owned());
                let cost_kind = match spend.cost_kind {
                    Some(desktop::CostKind::Reported) => CostKind::Reported,
                    Some(desktop::CostKind::Estimated) => CostKind::Estimated,
                    None => CostKind::Unknown,
                };
                let billing = crate::usage_projection::classify_billing(
                    known.map(|a| a.sign_in.method),
                    spend.cost_kind.map(|k| match k {
                        desktop::CostKind::Reported => CostKind::Reported,
                        desktop::CostKind::Estimated => CostKind::Estimated,
                    }),
                );
                let token_parts = token_counts(&records, &spend.account, &spend.charge);
                let info = tasks.iter().find(|(id, ..)| id == &spend.charge);
                crate::usage_projection::UsageSpendRow {
                    key: spend.charge.clone(),
                    title: info.map_or_else(|| spend.charge.clone(), |task| task.2.clone()),
                    provider,
                    account_id,
                    account_label,
                    model,
                    computer,
                    work_id: info.map(|task| target_key(task.3)),
                    work_name: info.map(|task| task.1.clone()),
                    tokens: spend.cost,
                    money_micros: spend.money,
                    cost_kind,
                    billing,
                    at_ms: spend.at,
                    token_parts,
                    tone: Tone::Fine,
                }
            })
            .collect()
    }

    fn usage_account_refs(
        &self,
        providers: &[desktop::Account],
        now: u64,
    ) -> Vec<crate::usage_projection::UsageAccountRef> {
        orbist_trace::skip!("Projects independent quota windows per account for Usage & costs");
        providers
            .iter()
            .map(|account| {
                let (windows, balances) = window_views(
                    &desktop::Journal(&mut self.coordinator()),
                    &account.sign_in.identity,
                    now,
                );
                let stale = windows.iter().any(|w| w.stale);
                let id = Self::account_key(&account.sign_in.identity);
                crate::usage_projection::UsageAccountRef {
                    id,
                    label: account.label.clone(),
                    provider: format!("{:?}", account.sign_in.harness),
                    holder: account.holder.clone(),
                    machines: account.machines.clone(),
                    quota: AccountQuotaView {
                        provider: format!("{:?}", account.sign_in.harness),
                        account: account.label.clone(),
                        active: !account.paused,
                        stale,
                        windows,
                        balances,
                    },
                }
            })
            .collect()
    }
}

impl UsageSource for Home {
    fn sample_tasks(&self) -> Vec<(String, String)> {
        orbist_trace::skip!("Offer local task identifiers and short titles");
        self.tasks(&self.targets())
            .into_iter()
            .map(|(id, _, input, _)| {
                let title: String = input
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(48)
                    .collect();
                let label = format!("{id} · {title}");
                (id, label)
            })
            .collect()
    }
    fn sample_tokens(&self, task: &str) -> Option<orbist_system1::TaskSample> {
        orbist_trace::skip!("Read only token totals from a local task sample");
        let orbist_protocol::LocalReply::Output(value) = self
            .link
            .request(LocalRequest::SampleTaskTokens { task: task.into() })
            .ok()?
        else {
            return None;
        };
        serde_json::from_value(value).ok()
    }
    fn usage_filtered(&self, days: u16, filter: UsageFilter) -> UsageBoard {
        orbist_trace::skip!("Read-only usage listing delegated to shared usage_projection");
        let providers = self.accounts();
        let now = now_millis();
        let local_computer = self.coordinator().identity().device_name.clone();
        let raw_spends = report(desktop::spends(&self.coordinator()), "read the usage");
        let targets = self.targets();
        let tasks = self.tasks(&targets);
        let works = targets
            .iter()
            .map(|(name, target)| crate::usage_projection::UsageWorkChoice {
                id: target_key(*target),
                label: name.clone(),
            })
            .collect();
        let spend_rows = self.usage_spend_rows(raw_spends, &providers, &tasks, &local_computer);
        let account_refs = self.usage_account_refs(&providers, now);
        let savings_rows = self.usage_savings_rows(&providers, &targets);
        let offline = self
            .link
            .mirror()
            .view
            .as_ref()
            .and_then(|view| view.cloud.as_deref())
            .is_some_and(|cloud| cloud.network == orbist_protocol::cloud::NetworkMode::Offline);
        let claude_polling = report(
            execution::claude_polling_policy(&desktop::Journal(&mut self.coordinator())),
            "read Claude polling policy",
        );

        let mut projected =
            crate::usage_projection::project_usage(crate::usage_projection::UsageProjectionInput {
                now_ms: now,
                days,
                filter,
                works,
                spends: spend_rows,
                accounts: account_refs,
                savings: savings_rows,
                local_computer,
                format: crate::usage_projection::TokenFormat::Exact,
                reverse_recent: true,
                unknown_work_label: tr!("Other work").to_owned(),
                day_label: date,
            });
        let kept_providers: Vec<desktop::Account> = providers
            .into_iter()
            .filter(|account| {
                let key = Self::account_key(&account.sign_in.identity);
                projected.kept_account_ids.iter().any(|kept| kept == &key)
            })
            .collect();
        let since = (now / DAY).saturating_sub(u64::from(days.max(1)) - 1);
        projected.board.context_days = if filter.is_unfiltered() {
            self.context_days(since)
        } else {
            Vec::new()
        };
        projected.board.shortages = kept_providers
            .iter()
            .filter_map(|account| self.shortage(account))
            .collect();
        projected.board.stale_as_of = self.stale_as_of(&kept_providers);
        projected.board.offline = offline;
        projected.board.claude_polling = Some(claude_polling);
        projected.board
    }

    fn works(&self) -> Vec<String> {
        let mut works = vec![tr!("All").to_owned(), tr!("Global").to_owned()];
        works.extend(
            self.listed_projects()
                .into_iter()
                .map(|project| project.settings.name),
        );
        works
    }
}

impl Home {
    fn task_vault(&self) -> Option<TaskVault> {
        orbist_trace::skip!("Only local computers may inspect vault data");
        self.link
            .mirror()
            .local_data
            .as_deref()
            .map(|data| TaskVault::new(data, "Copy value"))
    }
    fn credential(&self, request: LocalRequest) -> Result<(), String> {
        orbist_trace::skip!("Never enqueue or trace credential requests");
        if self.link.mirror().remote {
            return Err("Use the host computer".into());
        }
        match self.link.request(request)? {
            LocalReply::Done => Ok(()),
            _ => Err("Credential request failed".into()),
        }
    }
}

impl SecretSource for Home {
    fn permissions(&self) -> orbist_protocol::local::PermissionView {
        orbist_trace::skip!("Reads the last permission snapshot for Settings");
        self.link.mirror().permissions.clone()
    }
    fn revoke_always(&self, id: &str) {
        orbist_trace::skip!("Service records the revocation outcome");
        report(
            self.send(&LocalRequest::RevokeAlways { id: id.to_owned() }),
            "revoke grant",
        );
    }

    fn secrets(&self) -> SecretBoard {
        orbist_trace::skip!("Displays local access metadata only");
        let secrets = report(desktop::secrets(&self.coordinator()), "list the secrets");
        let vault = self.task_vault();
        let (status, unlocked) = vault
            .as_ref()
            .map_or(("Use the host computer", false), |vault| {
                *self
                    .vault_status
                    .borrow_mut()
                    .get_or_insert_with(|| vault.status())
            });
        let mut sites = std::collections::BTreeMap::<String, u8>::new();
        for account in self.accounts().into_iter().filter(|a| !a.paused) {
            let count = sites
                .entry(format!("{:?}", account.sign_in.harness))
                .or_default();
            *count = count.saturating_add(1);
        }
        for secret in &secrets {
            if secret.name.starts_with("api-") {
                sites.insert(secret.use_note.clone(), 1);
            }
        }
        let mut reads = vec![0u8; 14];
        let mut scopes = Vec::new();
        if let Some(vault) = &vault {
            for read in report(vault.history(), "read access history")
                .into_iter()
                .rev()
            {
                let age = (now_millis() / 86_400_000).saturating_sub(read.seconds / 86_400);
                if let Ok(day) = usize::try_from(age)
                    && let Some(count) = reads.iter_mut().rev().nth(day)
                {
                    *count = count.saturating_add(1);
                }
                scopes.push(format!("{} · {} · {}", read.name, read.scope, read.seconds));
            }
        }
        SecretBoard {
            keyring: match status {
                "System keyring" | "System keyring locked or unavailable" => {
                    crate::sources::KeyringKind::System
                }
                "Secret Service unavailable · sealed device vault" => {
                    crate::sources::KeyringKind::Sealed
                }
                "Use the host computer" => crate::sources::KeyringKind::Host,
                other => crate::sources::KeyringKind::Legacy(other.to_owned()),
            },
            unlocked,
            secrets: secrets
                .into_iter()
                .map(|secret| Secret {
                    available: unlocked
                        && !secret.protected
                        && vault.as_ref().is_some_and(|vault| {
                            *self
                                .available_secrets
                                .borrow_mut()
                                .entry(secret.name.clone())
                                .or_insert_with(|| vault.contains(&secret.name).unwrap_or(false))
                        }),
                    name: secret.name,
                    use_note: secret.use_note,
                    usage: secret.usage,
                    protected: secret.protected,
                })
                .collect(),
            sites: sites.into_iter().collect(),
            reads,
            scopes,
        }
    }
    fn end_access(&self, name: &str, usage: &str) -> Result<(), String> {
        orbist_trace::skip!("The service records revocation without names");
        self.credential(LocalRequest::RemoveSecret {
            name: name.into(),
            expected_use: Some(usage.into()),
        })?;
        self.available_secrets.borrow_mut().remove(name);
        Ok(())
    }

    fn add_secret(&self, name: &str, value: &str) -> Result<(), String> {
        orbist_trace::skip!("Direct credential submission bypasses the outbox");
        orbist_engine::execution::Scrubber::protect(&secrecy::SecretString::from(value.to_owned()));
        let result = self.credential(LocalRequest::StoreCredential {
            name: name.into(),
            value: orbist_protocol::Credential(value.into()),
        });
        self.check_keyring();
        result
    }
    fn replace_secret(&self, name: &str, usage: &str, value: &str) -> Result<(), String> {
        orbist_trace::skip!("Only a local, confirmed replacement may reach the custodian");
        orbist_engine::execution::Scrubber::protect(&secrecy::SecretString::from(value.to_owned()));
        let result = self.credential(LocalRequest::ReplaceCredential {
            name: name.into(),
            expected_use: usage.into(),
            value: orbist_protocol::Credential(value.into()),
        });
        self.check_keyring();
        result.map_err(|_| {
            tr!("Replacement failed. Check the keyring and review affected uses.").to_owned()
        })
    }
    fn secret_value(&self, name: &str) -> Option<String> {
        orbist_trace::skip!("Explicit local clipboard disclosure");
        if name.starts_with("api-") {
            return None;
        }
        Some(
            self.task_vault()?
                .load(name)
                .ok()??
                .expose_secret()
                .to_owned(),
        )
    }
    fn check_keyring(&self) {
        orbist_trace::skip!("Refresh only local keyring availability");
        self.available_secrets.borrow_mut().clear();
        *self.vault_status.borrow_mut() = self.task_vault().map(|vault| vault.status());
    }
    fn delete_history(&self) {
        orbist_trace::skip!("Vault records the confirmed history deletion");
        if let Some(vault) = self.task_vault() {
            report(vault.clear(), "delete access history");
        }
    }
    fn export_history(&self) -> Result<String, String> {
        orbist_trace::skip!("Do not log the private export path");
        self.task_vault()
            .ok_or("Use the host computer")?
            .export()
            .map(|p| p.display().to_string())
            .map_err(|e| e.to_string())
    }
    fn check_secret(&self, name: &str) -> Result<(), String> {
        orbist_trace::skip!("The service records the child check");
        self.available_secrets.borrow_mut().remove(name);
        self.credential(LocalRequest::CheckSecret { name: name.into() })
            .map_err(|_| tr!("Unavailable").to_owned())
    }
    fn pi_key(&self, provider: &str, key: String) -> Result<(), String> {
        orbist_trace::skip!("Direct key entry bypasses replay and tracing");
        self.credential(LocalRequest::PiKey {
            provider: provider.into(),
            key: orbist_protocol::Credential(key),
        })
    }
    fn custom_endpoint(&self, base: &str, key: String) -> Result<(), String> {
        orbist_trace::skip!("Never log endpoint credentials");
        self.credential(LocalRequest::CustomEndpoint {
            base: base.into(),
            key: orbist_protocol::Credential(key),
        })
    }
}

impl IntegrationSource for Home {
    fn integration_request(&self, request: LocalRequest) -> Result<Option<String>, String> {
        orbist_trace::skip!("The service records settings outcomes without action inputs");
        if self.link.mirror().remote
            || !matches!(
                request,
                LocalRequest::ConfigureIntegration { .. }
                    | LocalRequest::InvokeIntegration { .. }
                    | LocalRequest::SetIntegrationPolicy { .. }
                    | LocalRequest::CheckIntegration { .. }
            )
        {
            return Err(tr!("Connect on the host computer").to_owned());
        }
        match self
            .link
            .request(request)
            .map_err(|err| orbist_engine::execution::Scrubber::machine_text(&err))?
        {
            LocalReply::Done => Ok(None),
            LocalReply::Output(value) => Ok(Some(
                orbist_engine::execution::Scrubber::machine_text(&value.to_string()),
            )),
            _ => Err(tr!("The Orbist service sent an unexpected reply").to_owned()),
        }
    }

    fn integrations(&self) -> Vec<Integration> {
        orbist_trace::skip!("Read-only projection of account and endpoint information");
        let home = self.coordinator();
        let statuses = report(work::integration_statuses(&home), "load integration health");
        report(desktop::integrations(&home), "list the integrations")
            .into_iter()
            .map(|listed| {
                let service = listed.integration;
                let status = statuses.iter().find(|status| {
                    status.name == service.name && status.health != work::Health::Disabled
                });
                let executable_state = service
                    .command
                    .as_deref()
                    .map(|path| orbist_engine::execution::mcp_executable_state(Path::new(path)));
                let executable_available =
                    executable_state.map(|state| state == work::ExecutableState::Available);
                let local_diagnostic = match executable_state {
                    Some(work::ExecutableState::MissingFile) => {
                        Some(work::Diagnostic::MissingExecutable)
                    }
                    Some(work::ExecutableState::NotExecutable) => {
                        Some(work::Diagnostic::MissingDependency)
                    }
                    _ => None,
                };
                let diagnostic = status.and_then(|s| s.diagnostic).or(local_diagnostic);
                let server = match (service.command, service.url) {
                    (Some(command), None) => Server::Coordinator {
                        command,
                        host: self.computer.clone(),
                    },
                    (None, Some(url)) => Server::Addressed { url },
                    _ if service.account.is_some() => Server::Service,
                    _ => Server::Unknown,
                };
                Integration {
                    signed_in: service.account,
                    healthy: listed.enabled
                        && status.is_some_and(|status| status.health == work::Health::Ready)
                        && executable_available.unwrap_or(true),
                    checked: status.is_some(),
                    checked_at: status.map(|s| s.at),
                    paused: !listed.enabled,
                    diagnostic,
                    executable_available,
                    server,
                    actions: service
                        .actions
                        .into_iter()
                        .map(|action| Action {
                            ask: listed.ask.get(&action).copied().unwrap_or(service.external),
                            on: listed.enabled && !listed.disabled_actions.contains(&action),
                            name: action,
                        })
                        .collect(),
                    name: service.name,
                }
            })
            .collect()
    }

    fn set_paused(&self, name: &str, paused: bool) {
        report(
            self.send(&LocalRequest::EnableIntegration {
                name: name.to_owned(),
                enabled: !paused,
            }),
            "pause the integration",
        );
    }

    fn set_action(&self, name: &str, action: &str, on: bool) {
        if self.integration(name).is_some() {
            report(
                self.send(&LocalRequest::EnableAction {
                    name: name.to_owned(),
                    action: action.to_owned(),
                    enabled: on,
                }),
                "change the action",
            );
        }
    }

    fn check_integration(&self, name: &str) {
        orbist_trace::skip!("The coordinator records the probe outcome");
        report(
            self.integration_request(LocalRequest::CheckIntegration {
                name: name.to_owned(),
            }),
            "check integration",
        );
    }

    fn remove_integration(&self, name: &str) {
        report(
            self.send(&LocalRequest::RemoveIntegration {
                name: name.to_owned(),
            }),
            "remove the integration",
        );
    }

    fn identity(&self) -> Identity {
        orbist_trace::skip!("Only count connected accounts for Settings");
        let rows = self.integrations();
        let forge = usize::from(self.forge().connected.is_some());
        let author = report(
            desktop::identity_of(&self.coordinator()),
            "read the commit identity",
        );
        let (name, email) =
            author.map_or_else(Default::default, |author| (author.name, author.email));
        Identity {
            name,
            email,
            signed_in_on: (
                rows.iter().filter(|row| row.signed_in.is_some()).count() + forge,
                rows.len() + forge,
            ),
            saved_integrations: Some(rows.len()),
            notes: 0,
            google_content: String::new(),
        }
    }

    fn forge(&self) -> crate::sources::ForgeBoard {
        orbist_trace::skip!("Live forge projection includes one-time codes");
        let mirror = self.link.mirror();
        let view = mirror.view.as_ref();
        crate::sources::ForgeBoard {
            remote: mirror.remote,
            connected: view.and_then(|view| view.forge.clone()),
            sign_ins: view.map_or_else(Vec::new, |view| view.forge_sign_ins.clone()),
        }
    }
}

impl IntelligenceSource for Home {
    fn account_sign_in(&self, request: crate::sources::SignIn) -> Result<(), String> {
        orbist_trace::skip!("The link records dispatch without sign-in credentials");
        self.link.send_sign_in_without_replay(request)
    }
    fn intelligence(&self) -> IntelligenceBoard {
        orbist_trace::skip!("Live account projection includes sensitive sign-in data");
        let (remote, starting, sign_ins, offline) = {
            let mirror = self.link.mirror();
            let view = mirror.view.as_ref();
            (
                mirror.remote,
                mirror.starting.clone(),
                view.map_or_else(Vec::new, |view| view.sign_ins.clone()),
                view.and_then(|view| view.cloud.as_deref())
                    .is_some_and(|cloud| {
                        cloud.network == orbist_protocol::cloud::NetworkMode::Offline
                    }),
            )
        };
        let claude_polling = report(
            execution::claude_polling_policy(&desktop::Journal(&mut self.coordinator())),
            "read Claude polling policy",
        );
        let accounts = self.accounts();
        let mate_account = accounts
            .iter()
            .find(|account| account.first_mate)
            .map_or_else(String::new, |account| {
                format!("{:?} · {}", account.sign_in.harness, account.label)
            });
        let mate_model = self
            .slots()
            .into_iter()
            .find(|slot| slot.name == MATE_SLOT)
            .map_or_else(String::new, |slot| slot.model.name);
        let now = now_millis();
        let mut latest = None;
        let mut failed = false;
        IntelligenceBoard {
            remote,
            offline,
            claude_polling,
            starting,
            sign_ins,
            provider_modes: accounts
                .iter()
                .map(|a| {
                    let name = format!("{:?}", a.sign_in.harness);
                    let mode = report(
                        execution::provider_mode(
                            &desktop::Journal(&mut self.coordinator()),
                            &name.to_ascii_lowercase(),
                        ),
                        "read provider mode",
                    );
                    (name, mode == "one_active")
                })
                .collect(),
            accounts: {
                let running_map = self.running_tasks_by_account();
                accounts
                    .into_iter()
                    .map(|account| {
                        let running = running_map
                            .get(&account.sign_in.identity)
                            .map_or(&[][..], Vec::as_slice);
                        self.project_account(account, running, now, &mut latest, &mut failed)
                    })
                    .collect()
            },
            as_of: {
                let time = latest.map_or_else(|| tr!("unknown").to_owned(), format_utc_time);
                if failed {
                    tr!("{time} · Refresh failed", time = time)
                } else {
                    time
                }
            },
            mate_model,
            mate_account,
        }
    }

    fn set_provider_mode(&self, provider: &str, one_active: bool) {
        orbist_trace::skip!("The service traces provider setting dispatch");
        report(
            self.send(&LocalRequest::SetProviderMode {
                provider: provider.to_owned(),
                one_active,
            }),
            "set provider mode",
        );
    }
    fn refresh_accounts(&self) {
        orbist_trace::event!("desktop.refresh_accounts");
        report(self.send(&LocalRequest::RefreshQuota), "refresh accounts");
    }

    fn cli_versions(&self) -> Vec<crate::sources::CliVersionRow> {
        orbist_trace::skip!("Read-only projection of per-host CLI version statuses");
        let mut coordinator = self.coordinator();
        let local_name = coordinator.identity().device_name.clone();
        let remote = self.link.mirror().remote;
        let Ok(rows) = desktop::cli_versions::cli_statuses(&mut coordinator) else {
            return Vec::new();
        };
        rows.into_iter()
            .map(|row| {
                let harness = execution::cli_versions::harness_key(row.harness).to_owned();
                let local = !remote && row.host == local_name;
                let hold_state = if local {
                    execution::cli_versions::cli_update_hold_state(
                        &desktop::Journal(&mut coordinator),
                        &row.host,
                        row.harness,
                    )
                    .unwrap_or(execution::cli_versions::CliUpdateHoldState::Inactive)
                } else {
                    execution::cli_versions::CliUpdateHoldState::Inactive
                };
                let updating = hold_state != execution::cli_versions::CliUpdateHoldState::Inactive;
                let update_overdue =
                    hold_state == execution::cli_versions::CliUpdateHoldState::Overdue;
                crate::sources::CliVersionRow {
                    host: row.host,
                    harness,
                    provider: format!("{:?}", row.harness),
                    installed: row.installed,
                    available: row.available,
                    install_method: row.install_method.label().to_owned(),
                    update_available: row.update_available,
                    runnable: row.update_plan.runnable,
                    manual_command: row.update_plan.manual_command,
                    note: row.update_plan.note,
                    active_sessions: row.active_sessions,
                    last_error: row.last_error,
                    login_ok: row.login_ok,
                    models_checked: row.models_checked,
                    quota_checked: row.quota_checked,
                    broken_routes: row.broken_routes,
                    recheck_pending: row.recheck_pending,
                    updating,
                    update_overdue,
                    local,
                }
            })
            .collect()
    }

    fn check_cli_versions(&self) -> Result<(), String> {
        orbist_trace::event!("desktop.check_cli_versions");
        match self.link.request(LocalRequest::CheckCliVersions)? {
            LocalReply::Output(_) | LocalReply::Done => {
                self.settle();
                Ok(())
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("CLI version check failed".into()),
        }
    }

    fn update_cli(&self, host: &str, harness: &str) -> Result<(), String> {
        orbist_trace::event!("desktop.update_cli", "host": host, "harness": harness);
        match self.link.request(LocalRequest::UpdateCli {
            host: host.to_owned(),
            harness: harness.to_owned(),
        })? {
            LocalReply::Output(value) => {
                self.settle();
                if value
                    .get("started")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false)
                {
                    return Ok(());
                }
                let updated = value
                    .get("updated")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                if updated {
                    return Ok(());
                }
                let reason = value
                    .get("status")
                    .and_then(|status| status.get("last_error"))
                    .and_then(serde_json::Value::as_str)
                    .filter(|text| !text.is_empty())
                    .map(str::to_owned);
                match value.get("gate").and_then(serde_json::Value::as_str) {
                    Some("offline") => Err("Network access is disabled in offline mode".into()),
                    Some("manual_only") => Err("Manual update required".into()),
                    _ if value.get("gate").and_then(|g| g.get("busy")).is_some() => {
                        Err("Finish active sessions to update".into())
                    }
                    _ => reason.map_or(Ok(()), Err),
                }
            }
            LocalReply::Done => {
                self.settle();
                Ok(())
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("CLI update failed".into()),
        }
    }

    fn cancel_cli_update(&self, host: &str, harness: &str) -> Result<(), String> {
        orbist_trace::event!("desktop.cancel_cli_update", "host": host, "harness": harness);
        match self.link.request(LocalRequest::CancelCliUpdate {
            host: host.to_owned(),
            harness: harness.to_owned(),
        })? {
            LocalReply::Done | LocalReply::Output(_) => {
                self.settle();
                Ok(())
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Could not cancel CLI update".into()),
        }
    }

    fn recheck_cli(&self, host: &str, harness: &str) -> Result<(), String> {
        orbist_trace::event!("desktop.recheck_cli", "host": host, "harness": harness);
        match self.link.request(LocalRequest::RecheckCli {
            host: host.to_owned(),
            harness: harness.to_owned(),
        })? {
            LocalReply::Output(_) | LocalReply::Done => {
                self.settle();
                Ok(())
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("CLI recheck failed".into()),
        }
    }

    fn refresh_account(&self, id: &str) -> Result<(), String> {
        orbist_trace::event!("desktop.refresh_account");
        let identity = self.account_identity(id)?;
        match self
            .link
            .request(LocalRequest::RefreshAccount { identity })?
        {
            LocalReply::Done => {
                self.settle();
                Ok(())
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Account refresh failed".into()),
        }
    }

    fn reconnect_account(&self, id: &str, device: bool) -> Result<(), String> {
        orbist_trace::event!("desktop.reconnect_account");
        let identity = self.account_identity(id)?;
        match self
            .link
            .request(LocalRequest::ReconnectAccount { identity, device })?
        {
            LocalReply::Output(_) | LocalReply::Done => {
                self.settle();
                Ok(())
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Account reconnect failed".into()),
        }
    }

    fn set_claude_polling(&self, enabled: bool, interval_seconds: u64) -> Result<(), String> {
        orbist_trace::event!(
            "desktop.claude_polling_updated",
            "enabled": enabled,
            "interval_seconds": interval_seconds
        );
        match self.link.request(LocalRequest::SetClaudeUsagePolling {
            enabled,
            interval_seconds,
        })? {
            LocalReply::Done => {
                self.settle();
                Ok(())
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Claude polling update failed".into()),
        }
    }

    fn configure_account(
        &self,
        id: &str,
        setting: orbist_protocol::local::AccountSetting,
        value: String,
    ) -> Result<(), String> {
        orbist_trace::skip!("Service records configuration without input values");
        let identity = self.account_identity(id)?;
        match self.link.request(LocalRequest::ConfigureAccount {
            identity,
            setting,
            value,
        })? {
            LocalReply::Done => {
                self.settle();
                Ok(())
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Account change failed".into()),
        }
    }
    fn change_account(&self, id: &str, change: AccountChange) {
        orbist_trace::skip!("The service records account changes without credentials");
        let Ok(identity) = self.account_identity(id) else {
            return;
        };
        let change = match change {
            AccountChange::Activate => AccountAction::Activate,
            AccountChange::Pause => AccountAction::Pause,
            AccountChange::Disconnect => AccountAction::Disconnect,
            AccountChange::FirstMate => AccountAction::FirstMate,
            AccountChange::AcceptIdentity => AccountAction::AcceptIdentity,
        };
        report(
            self.send(&LocalRequest::ChangeAccount { identity, change }),
            "change the account",
        );
    }
}

impl RunbookSource for Home {
    fn runbooks(&self) -> Vec<Runbook> {
        orbist_trace::skip!("Read-only projection of bundled and saved skills");
        self.skill_items()
            .into_iter()
            .filter(|skill| skill.slug != "orbist-config")
            .map(|skill| Runbook {
                name: skill.name,
                hint: skill.description,
                on: skill.on,
                yours: skill.scope != crate::sources::SkillScope::BuiltIn,
                icon: skill.icon,
                experimental: skill.experimental,
            })
            .collect()
    }

    fn skill_items(&self) -> Vec<crate::sources::SkillItem> {
        orbist_trace::skip!("Read-only listing of unified built-in, personal, and project skills");
        let project = match report(
            work::selected(&self.coordinator(), "local"),
            "read selection",
        ) {
            Some(NavigationTarget::Project(id)) => Some(id.0),
            _ => None,
        };
        let records = match self.link.request(LocalRequest::ListSkills { project }) {
            Ok(LocalReply::Output(value)) => value
                .get("skills")
                .and_then(|v| serde_json::from_value::<Vec<work::SkillRecord>>(v.clone()).ok())
                .unwrap_or_default(),
            _ => report(
                work::list_skills(&self.coordinator(), &self.folder, project),
                "list skills",
            ),
        };
        records
            .into_iter()
            .map(|record| {
                let (scope, origin_label) = match record.origin {
                    work::SkillOrigin::BuiltIn => (crate::sources::SkillScope::BuiltIn, "Built in"),
                    work::SkillOrigin::Personal => {
                        (crate::sources::SkillScope::Personal, "Personal")
                    }
                    work::SkillOrigin::Project => (crate::sources::SkillScope::Project, "Project"),
                    work::SkillOrigin::Plugin => (crate::sources::SkillScope::Plugin, "Plugin"),
                    work::SkillOrigin::MigratedRunbook => {
                        let scope = if record.project.is_some() {
                            crate::sources::SkillScope::Project
                        } else {
                            crate::sources::SkillScope::Personal
                        };
                        (scope, "Migrated from runbook")
                    }
                };
                let icon = work::BUILT_IN
                    .iter()
                    .find(|entry| entry.1 == record.icon)
                    .map_or("runbooks", |entry| entry.1);
                crate::sources::SkillItem {
                    slug: record.slug,
                    name: record.name,
                    description: record.description,
                    body: record.body,
                    on: record.enabled,
                    scope,
                    project: record.project.unwrap_or(0),
                    icon,
                    experimental: record.experimental,
                    origin_label: origin_label.to_owned(),
                    disk_hash: record.disk_hash,
                    sync_error: record.sync_error,
                }
            })
            .collect()
    }

    fn skills_folder(&self) -> String {
        orbist_trace::skip!("Read-only path lookup for personal skills folder");
        work::personal_skills_dir(&self.folder)
            .to_string_lossy()
            .into_owned()
    }

    fn copy_runbook(&self, name: &str) {
        orbist_trace::skip!("Copy is recorded by the coordinator");
        if let Err(err) = self.copy_runbook_result(name) {
            report::<(), _>(Err(err), "copy skill");
        }
    }

    fn copy_runbook_result(&self, name: &str) -> Result<String, String> {
        orbist_trace::skip!("Copy is recorded by the coordinator");
        match self.link.request(LocalRequest::CopySkill {
            name: name.to_owned(),
            project: 0,
        })? {
            LocalReply::Output(value) => value
                .get("skill")
                .and_then(|s| s.get("name"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| tr!("Unavailable").to_owned()),
            LocalReply::Refused { reason } => Err(reason),
            _ => Err(tr!("Unavailable").to_owned()),
        }
    }

    fn toggle_runbook(&self, name: &str) {
        orbist_trace::skip!("Skill switch is recorded by the coordinator");
        if let Some(skill) = self
            .skill_items()
            .into_iter()
            .find(|s| s.name == name || s.slug == work::runbook_to_skill_slug(name))
        {
            report(
                self.toggle_skill(skill.project, &skill.slug, !skill.on),
                "change skill",
            );
        }
    }

    fn toggle_skill(&self, project: u64, slug: &str, enabled: bool) -> Result<(), String> {
        orbist_trace::skip!("Skill toggle is recorded by the coordinator");
        match self.link.request(LocalRequest::ToggleSkill {
            project,
            slug: slug.to_owned(),
            enabled,
        })? {
            LocalReply::Done => Ok(()),
            LocalReply::Refused { reason } => Err(reason),
            _ => Err(tr!("Unavailable").to_owned()),
        }
    }

    fn save_skill(
        &self,
        project: u64,
        name: &str,
        description: &str,
        body: &str,
        enabled: bool,
    ) -> Result<crate::sources::SkillItem, String> {
        orbist_trace::skip!("Delegates to save_skill_checked without expected disk hash");
        self.save_skill_checked(project, None, name, description, body, enabled, None)
    }

    fn save_skill_checked(
        &self,
        project: u64,
        target_slug: Option<&str>,
        name: &str,
        description: &str,
        body: &str,
        enabled: bool,
        expected_disk_hash: Option<&str>,
    ) -> Result<crate::sources::SkillItem, String> {
        orbist_trace::skip!("Skill save is recorded by the coordinator");
        match self.link.request(LocalRequest::SaveSkill {
            project,
            slug: target_slug.map(str::to_owned),
            name: name.to_owned(),
            description: description.to_owned(),
            body: body.to_owned(),
            enabled,
            expected_disk_hash: expected_disk_hash.map(str::to_owned),
        })? {
            LocalReply::Output(value) => {
                let record: work::SkillRecord = value
                    .get("skill")
                    .ok_or_else(|| "Missing saved skill".to_owned())
                    .and_then(|v| serde_json::from_value(v.clone()).map_err(|e| e.to_string()))?;
                Ok(crate::sources::SkillItem {
                    slug: record.slug,
                    name: record.name,
                    description: record.description,
                    body: record.body,
                    on: record.enabled,
                    scope: if record.project.is_some() {
                        crate::sources::SkillScope::Project
                    } else {
                        crate::sources::SkillScope::Personal
                    },
                    project: record.project.unwrap_or(0),
                    icon: "runbooks",
                    experimental: false,
                    origin_label: if record.project.is_some() {
                        "Project".to_owned()
                    } else {
                        "Personal".to_owned()
                    },
                    disk_hash: record.disk_hash,
                    sync_error: record.sync_error,
                })
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Unexpected reply while saving skill".to_owned()),
        }
    }

    fn delete_skill(
        &self,
        project: u64,
        slug: &str,
        expected_disk_hash: Option<&str>,
    ) -> Result<(), String> {
        orbist_trace::skip!("Skill delete is recorded by the coordinator");
        match self.link.request(LocalRequest::DeleteSkill {
            project,
            slug: slug.to_owned(),
            expected_disk_hash: expected_disk_hash.map(str::to_owned),
        })? {
            LocalReply::Done => Ok(()),
            LocalReply::Refused { reason } => Err(reason),
            _ => Err(tr!("Unavailable").to_owned()),
        }
    }

    fn open_skills_folder(&self) -> Result<crate::sources::SkillsFolderOutcome, String> {
        orbist_trace::skip!("Folder opening is handled by the local coordinator");
        match self.link.request(LocalRequest::OpenSkillsFolder)? {
            LocalReply::Output(value) => {
                let path = value
                    .get("path")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let opened = value
                    .get("opened")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let note = match value.get("reason").and_then(serde_json::Value::as_str) {
                    Some("folder_ready") => Some(crate::sources::SkillsFolderNote::Ready),
                    Some("opener_failed") => Some(crate::sources::SkillsFolderNote::OpenerFailed {
                        program: value
                            .get("program")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        error: value
                            .get("error")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                    }),
                    _ => value
                        .get("note")
                        .and_then(serde_json::Value::as_str)
                        .map(|text| crate::sources::SkillsFolderNote::Message(text.to_owned())),
                };
                Ok(crate::sources::SkillsFolderOutcome { path, opened, note })
            }
            LocalReply::Refused { reason } => Err(reason),
            _ => Err("Unexpected reply while opening skills folder".to_owned()),
        }
    }

    fn proposal(&self) -> Option<Vec<Fact>> {
        let proposed = self.proposed()?;
        let project = self
            .listed_projects()
            .into_iter()
            .find(|project| project.id == proposed.project)
            .map_or_else(String::new, |project| project.settings.name);
        Some(vec![
            fact(tr!("Runbook"), &proposed.name),
            fact(tr!("Steps"), &proposed.steps),
            fact(tr!("Scope"), &project),
            fact("Approval", tr!("needed before it applies")),
        ])
    }

    fn approve_proposal(&self, wording: Option<&str>) {
        if let Some(proposed) = self.proposed() {
            report(
                self.send(&LocalRequest::ApproveProposal {
                    name: proposed.name,
                    wording: wording.map(str::to_owned),
                }),
                "approve the runbook",
            );
        }
    }

    fn dismiss_proposal(&self) {
        if let Some(proposed) = self.proposed() {
            report(
                self.send(&LocalRequest::DismissProposal {
                    name: proposed.name,
                }),
                "dismiss the proposal",
            );
        }
    }

    fn suggestions(&self) -> Vec<LiveSuggestion> {
        orbist_trace::skip!("Reads pending advice suggestions from the local view");
        self.link
            .mirror()
            .view
            .as_ref()
            .map_or_else(Vec::new, |view| {
                view.suggestions
                    .iter()
                    .map(|item| LiveSuggestion {
                        project: item.project,
                        kind: item.kind.clone(),
                        subject: item.subject.clone(),
                        evidence: item.evidence.join(", "),
                        scope: format!("project/{}", item.project),
                        receipt: format!(
                            "suggestion-{}-{}-{}",
                            item.project, item.kind, item.subject
                        ),
                    })
                    .collect()
            })
    }

    fn approve_suggestion(
        &self,
        project: u64,
        kind: &str,
        subject: &str,
        wording: Option<&str>,
        personal: bool,
        receipt: &str,
    ) {
        orbist_trace::event!(
            "desktop.suggestion_approve",
            "project": project,
            "kind": kind,
            "personal": personal
        );
        report(
            self.send(&LocalRequest::ApproveSuggestion {
                project,
                kind: kind.to_owned(),
                subject: subject.to_owned(),
                wording: wording.map(str::to_owned),
                personal,
                receipt: receipt.to_owned(),
            }),
            "approve the suggestion",
        );
    }

    fn dismiss_suggestion(&self, project: u64, kind: &str, subject: &str) {
        orbist_trace::event!(
            "desktop.suggestion_dismiss",
            "project": project,
            "kind": kind
        );
        report(
            self.send(&LocalRequest::DismissSuggestion {
                project,
                kind: kind.to_owned(),
                subject: subject.to_owned(),
            }),
            "dismiss the suggestion",
        );
    }

    fn active_preferences(&self) -> Vec<ActivePreference> {
        orbist_trace::skip!("Reads active preferences from the local view");
        self.link
            .mirror()
            .view
            .as_ref()
            .map_or_else(Vec::new, |view| {
                view.preferences
                    .iter()
                    .map(|pref| ActivePreference {
                        receipt: pref.receipt.clone(),
                        text: pref.preference.clone(),
                        personal: pref.personal,
                        project: pref.project,
                    })
                    .collect()
            })
    }

    fn undo_preference(&self, receipt: &str) {
        orbist_trace::event!("desktop.preference_undo");
        report(
            self.send(&LocalRequest::UndoPreference {
                receipt: receipt.to_owned(),
            }),
            "undo the preference",
        );
    }

    fn promote_preference(&self, receipt: &str) {
        orbist_trace::event!("desktop.preference_promote");
        report(
            self.send(&LocalRequest::PromotePreference {
                receipt: receipt.to_owned(),
            }),
            "promote the preference",
        );
    }
}

fn is_older_home_rule_error(err: &str) -> bool {
    orbist_trace::skip!("Detects older homes that cannot decode pinned automation requests");
    let lower = err.to_ascii_lowercase();
    lower.contains("unknown variant")
        || lower.contains("unknown field")
        || lower.contains("unsupported")
}

fn older_home_rule_error(err: String) -> String {
    orbist_trace::skip!("Pure error mapper warning when an older home rejects pinned rule edits");
    if is_older_home_rule_error(&err) {
        tr!("This home is too old to support pinned automation rules. Update the home before saving.")
            .to_owned()
    } else {
        err
    }
}

impl AutomationSource for Home {
    fn create_rule(&self) {
        orbist_trace::skip!("Service records rule creation");
        report(
            self.send(&LocalRequest::EditRule {
                rule: 0,
                edit: RuleEdit::Create,
            }),
            "create automation",
        );
    }
    #[allow(clippy::too_many_arguments)]
    fn create_rule_draft(
        &self,
        request_id: &str,
        name: &str,
        project: Option<u64>,
        draft: &RuleDraft,
        zone: &str,
        placement: &orbist_engine::desktop::RulePlacement,
        fallback_to_auto: bool,
    ) -> Result<usize, String> {
        orbist_trace::skip!("Service records new automation draft and returns its id");
        let (device, harness, account, model) = match placement {
            orbist_engine::desktop::RulePlacement::Auto => (None, None, None, None),
            orbist_engine::desktop::RulePlacement::Pinned {
                device,
                harness,
                account,
                model,
            } => (
                Some(device.clone()),
                Some(harness.clone()),
                account.clone(),
                model.clone(),
            ),
        };
        let reply = self
            .link
            .request(LocalRequest::Keyed {
                key: request_id.to_owned(),
                request: Box::new(LocalRequest::EditRule {
                    rule: 0,
                    edit: RuleEdit::CreateDraft {
                        name: name.to_owned(),
                        project,
                        when: draft.when.clone(),
                        what: draft.what.clone(),
                        only_if: draft.only_if.clone(),
                        minutes: draft.minutes,
                        zone: zone.to_owned(),
                        device,
                        harness,
                        account,
                        model,
                        fallback_to_auto,
                    },
                }),
            })
            .map_err(older_home_rule_error)?;
        match reply {
            LocalReply::Output(value) => {
                let id = value
                    .get("id")
                    .and_then(serde_json::Value::as_u64)
                    .ok_or_else(|| tr!("The Orbist service sent an unexpected reply").to_owned())?;
                self.settle();
                self.kept_rules()
                    .iter()
                    .position(|r| r.id == id)
                    .ok_or_else(|| tr!("The Orbist service sent an unexpected reply").to_owned())
            }
            LocalReply::Refused { reason } => Err(older_home_rule_error(reason)),
            _ => Err(tr!("The Orbist service sent an unexpected reply").to_owned()),
        }
    }
    fn set_rule_placement(
        &self,
        rule: usize,
        placement: &orbist_engine::desktop::RulePlacement,
        fallback_to_auto: bool,
    ) -> Result<(), String> {
        orbist_trace::skip!("Service records rule placement and clears approval");
        let Some(id) = self.kept_rules().into_iter().nth(rule).map(|r| r.id) else {
            return Err("No such rule".to_owned());
        };
        let (device, harness, account, model) = match placement {
            orbist_engine::desktop::RulePlacement::Auto => (None, None, None, None),
            orbist_engine::desktop::RulePlacement::Pinned {
                device,
                harness,
                account,
                model,
            } => (
                Some(device.clone()),
                Some(harness.clone()),
                account.clone(),
                model.clone(),
            ),
        };
        self.link
            .request(LocalRequest::EditRule {
                rule: id,
                edit: RuleEdit::Placement {
                    device,
                    harness,
                    account,
                    model,
                    fallback_to_auto,
                },
            })
            .map_err(older_home_rule_error)?;
        self.settle();
        Ok(())
    }
    fn simulate_rule(
        &self,
        rule: Option<usize>,
        when: &str,
        what: &str,
        only_if: &str,
        zone: &str,
        project: Option<u64>,
        placement: &orbist_engine::desktop::RulePlacement,
        fallback_to_auto: bool,
    ) -> orbist_engine::desktop::RuleSimulation {
        orbist_trace::skip!("Service simulates rule without creating tasks or side effects");
        let rule_id = rule
            .and_then(|idx| self.kept_rules().into_iter().nth(idx))
            .map_or(0, |r| r.id);
        let (device, harness, account, model) = match placement {
            orbist_engine::desktop::RulePlacement::Auto => (None, None, None, None),
            orbist_engine::desktop::RulePlacement::Pinned {
                device,
                harness,
                account,
                model,
            } => (
                Some(device.clone()),
                Some(harness.clone()),
                account.clone(),
                model.clone(),
            ),
        };
        let sim_reply = self.link.request(LocalRequest::SimulateRule {
            rule: rule_id,
            when: Some(when.to_owned()),
            what: Some(what.to_owned()),
            only_if: Some(only_if.to_owned()),
            zone: Some(zone.to_owned()),
            project,
            device,
            harness,
            account,
            model,
            fallback_to_auto,
        });
        if let Ok(LocalReply::Output(val)) = &sim_reply
            && let Ok(sim) = serde_json::from_value(val.clone())
        {
            return sim;
        }
        let (offline_warning, warning_codes) = match sim_reply {
            Err(err) if is_older_home_rule_error(&err) => (older_home_rule_error(err), Vec::new()),
            _ => (
                "Could not contact the service to simulate.".to_owned(),
                vec![orbist_engine::desktop::RuleWarning::SimulationOffline],
            ),
        };
        orbist_engine::desktop::RuleSimulation {
            valid_schedule: false,
            next_runs: Vec::new(),
            declared: crate::sources::sentence(when, what, only_if),
            placement_summary: "Simulation unavailable".to_owned(),
            held_reason: None,
            requires_approval: true,
            warnings: vec![offline_warning],
            reason: None,
            warning_codes,
        }
    }
    fn retry_run(&self, rule: usize, occurrence: &str) -> Result<(), String> {
        orbist_trace::skip!("Service rechecks one held occurrence under the current policy");
        let Some(id) = self.kept_rules().into_iter().nth(rule).map(|r| r.id) else {
            return Err("No such rule".to_owned());
        };
        self.link
            .request(LocalRequest::EditRule {
                rule: id,
                edit: RuleEdit::RetryRun(occurrence.to_owned()),
            })
            .map_err(|message| match message.as_str() {
                "Automation paused" => tr!("Paused").to_owned(),
                "Requires exact-text approval before running" => {
                    tr!("Requires exact-text approval before running").to_owned()
                }
                _ => message,
            })?;
        self.settle();
        Ok(())
    }
    fn rule_history_entries(&self, rule: usize) -> Vec<crate::sources::RuleHistoryEntry> {
        orbist_trace::skip!("Read-only history projection with occurrence IDs and failure status");
        let Some(id) = self.kept_rules().into_iter().nth(rule).map(|r| r.id) else {
            return Vec::new();
        };
        let home = self.coordinator();
        let tasks = report(desktop::runs(&home), "load automation task outcomes");
        report(desktop::rule_runs(&home, id), "load rule history")
            .into_iter()
            .map(|run| {
                let note = run.note.unwrap_or_default();
                let retryable = run.task.is_none() && !run.missed;
                let failed = run.task.as_ref().is_some_and(|task| {
                    tasks
                        .iter()
                        .any(|r| r.task == task.0 && r.state == desktop::RunState::Failed)
                });
                let day = jiff::Timestamp::from_millisecond(i64::try_from(run.at).unwrap_or(0))
                    .map_or_else(
                        |_| run.occurrence.clone(),
                        |t| t.strftime("%Y-%m-%d %H:%M").to_string(),
                    );
                let reason = run
                    .reason
                    .or_else(|| orbist_engine::desktop::RuleReason::parse_legacy(&note));
                crate::sources::RuleHistoryEntry {
                    missed: run.missed,
                    retryable,
                    occurrence: run.occurrence,
                    day,
                    note,
                    failed,
                    reason,
                }
            })
            .collect()
    }
    fn pause_rule(&self, index: usize, paused: bool) {
        orbist_trace::skip!("Runner records per-rule pause");
        self.edit_kept(index, RuleEdit::Pause(paused));
    }
    fn all_paused(&self) -> bool {
        orbist_trace::skip!("Read persisted global pause");
        work::all_paused(&self.coordinator()).unwrap_or(true)
    }
    fn inbox(&self) -> Vec<String> {
        orbist_trace::skip!("Never record outside text");
        report(work::outside_inbox(&self.coordinator()), "load inbox")
            .into_iter()
            .map(|item| {
                let state = if item.accepted {
                    "Awaiting triage"
                } else {
                    "Refused · no active approved intake rule"
                };
                format!(
                    "{} · {:?} · {} · {state} — {}",
                    item.source, item.target, item.kind, item.text
                )
            })
            .collect()
    }
    fn branch(&self, index: usize) -> String {
        orbist_trace::skip!("Read project branch for automation setup");
        let Some(rule) = self.kept_rules().into_iter().nth(index) else {
            return String::new();
        };
        self.listed_projects()
            .iter()
            .find(|p| Some(p.id.0) == rule.project)
            .map_or_else(String::new, |p| {
                format!(
                    "{} · .orbist/rules/{}.txt",
                    desktop::default_branch(&p.folder),
                    rule.id
                )
            })
    }

    fn rules(&self) -> Vec<Rule> {
        let projects = self.listed_projects();
        orbist_trace::skip!("Render saved rules without recording text");
        let held = self.all_paused();
        let rules = self.kept_rules();
        let home = self.coordinator();
        rules
            .into_iter()
            .map(|mut rule| {
                let paused = held || desktop::rule_paused(&home, rule.id).unwrap_or(true);
                if rule.approved.is_some() && !desktop::declaration_matches(&home, &rule) {
                    rule.approved = None;
                }
                let next_run =
                    desktop::next_run(&rule, now_millis()).unwrap_or_else(|| rule.when.clone());
                Rule {
                    project_id: rule.project,
                    project: rule
                        .project
                        .and_then(|id| projects.iter().find(|known| known.id.0 == id))
                        .map_or_else(String::new, |known| known.settings.name.clone()),
                    name: rule.name,
                    when: rule.when,
                    what: rule.what,
                    only_if: rule.only_if,
                    next_run,
                    approved: rule.approved,
                    paused,
                    icon: "clock",
                    minutes: rule.minutes,
                    zone: rule.zone,
                    placement: rule.placement,
                    fallback_to_auto: rule.fallback_to_auto,
                }
            })
            .collect()
    }

    fn pause_all(&self) {
        orbist_trace::skip!("Service records global automation pause");
        report(
            self.send(&LocalRequest::EditRule {
                rule: 0,
                edit: RuleEdit::PauseAll(true),
            }),
            "change automation pause",
        );
    }

    fn resume_all(&self) {
        orbist_trace::skip!("Service records global automation pause");
        report(
            self.send(&LocalRequest::EditRule {
                rule: 0,
                edit: RuleEdit::PauseAll(false),
            }),
            "change automation pause",
        );
    }

    fn approve(&self, rule: usize, declared: &str) -> bool {
        orbist_trace::skip!("Home verifies the private declaration");
        self.kept_rules().get(rule).is_some_and(|saved| {
            saved.declared() == declared
                && self
                    .send(&LocalRequest::EditRule {
                        rule: saved.id,
                        edit: RuleEdit::Approve(declared.into()),
                    })
                    .is_ok()
        })
    }

    fn edit_rule(&self, rule: usize, what: &str) {
        self.edit_kept(rule, RuleEdit::What(what.to_owned()));
    }

    fn save_rule(&self, rule: usize, draft: &RuleDraft) {
        let edit = RuleEdit::Draft {
            when: draft.when.clone(),
            what: draft.what.clone(),
            only_if: draft.only_if.clone(),
            minutes: draft.minutes,
        };
        self.edit_kept(rule, edit);
    }

    fn choose_rule(&self, rule: usize, choice: &RuleChoice) {
        orbist_trace::skip!("Service records rule edits after resolving the selected project ID");
        let edit = match choice {
            RuleChoice::Frequency(frequency) => RuleEdit::Frequency(frequency.clone()),
            RuleChoice::Zone(zone) => RuleEdit::Zone(zone.clone()),
            RuleChoice::Project(id, _) => RuleEdit::Project(Some(*id)),
        };
        self.edit_kept(rule, edit);
    }

    fn delete_rule(&self, rule: usize) {
        if let Some(kept) = self.kept_rules().get(rule) {
            report(
                self.send(&LocalRequest::RemoveRule { rule: kept.id }),
                "delete the rule",
            );
        }
    }

    fn history(&self, rule: usize) -> Vec<(String, String)> {
        orbist_trace::skip!("Read rule run history");
        let Some(saved) = self.kept_rules().into_iter().nth(rule) else {
            return Vec::new();
        };
        report(
            desktop::rule_runs(&self.coordinator(), saved.id),
            "load history",
        )
        .into_iter()
        .rev()
        .map(|run| {
            (
                run.at.to_string(),
                run.task.map_or(run.occurrence, |task| task.0),
            )
        })
        .collect()
    }
    fn notes(&self, rule: usize) -> String {
        orbist_trace::skip!("Private notes read for display");
        let Some(saved) = self.kept_rules().into_iter().nth(rule) else {
            return String::new();
        };
        report(
            desktop::rule_runs(&self.coordinator(), saved.id),
            "load notes",
        )
        .into_iter()
        .rev()
        .filter_map(|run| run.note)
        .collect::<Vec<_>>()
        .join("\n")
    }

    fn processes(&self) -> Vec<Process> {
        orbist_trace::skip!("Read-only projection of registered leftover processes");
        let checks = self.process_checks.borrow();
        report(desktop::jobs(&self.coordinator()), "list the processes")
            .into_iter()
            .map(|job| {
                let name = format!("{} ({})", job.identity.command, job.pid);
                let checked = checks.get(&name).cloned().unwrap_or_default();
                Process {
                    name,
                    checked,
                    computer: self.computer.clone(),
                }
            })
            .collect()
    }

    fn check_process(&self, name: &str) {
        let Some(job) = report(desktop::jobs(&self.coordinator()), "list the processes")
            .into_iter()
            .find(|job| format!("{} ({})", job.identity.command, job.pid) == name)
        else {
            return;
        };
        let cleanup = report(
            self.check_process_scope(&job.scope, job.pid),
            "check the process",
        );
        let terminated = cleanup.terminated.len();
        let unresolved = cleanup.unresolved.len();
        let status = if unresolved > 0 {
            format!("checked just now ({unresolved} unresolved)")
        } else {
            "checked just now".to_owned()
        };
        self.process_checks
            .borrow_mut()
            .insert(name.to_owned(), status);
        self.reload();
        orbist_trace::event!(
            "desktop.process_checked",
            "terminated": terminated,
            "unresolved": unresolved,
        );
    }

    fn remove_process(&self, name: &str) {
        let jobs = report(desktop::jobs(&self.coordinator()), "list the processes");
        orbist_trace::skip!("Coordinator records removal by scope and PID");
        for job in jobs
            .into_iter()
            .filter(|job| format!("{} ({})", job.identity.command, job.pid) == name)
        {
            report(
                self.send(&LocalRequest::RemoveJob {
                    scope: job.scope,
                    pid: job.pid,
                }),
                "remove the process",
            );
        }
    }

    fn heavy_summary(&self) -> Option<HeavySummary> {
        orbist_trace::skip!(
            "Read-only projection of heavy command allowlist, load, and hook state"
        );
        let coordinator = self.coordinator();
        let config = report(work::heavy_config(&coordinator), "read heavy config");
        let last = report(work::last_heavy_status(&coordinator), "read heavy status");
        if config.allowlist.is_empty() && last.is_none() {
            return None;
        }
        let mut probe = work::HostLoadProbe;
        let load = last
            .as_ref()
            .map_or_else(|| work::LoadProbe::sample(&mut probe), |status| status.load);
        Some(HeavySummary {
            allowlist: config.allowlist,
            cpu_percent: load.cpu_percent,
            ram_mib: load.ram_mib,
            last_command: last.as_ref().map(|status| status.command.clone()),
            last_succeeded: last.as_ref().and_then(|status| status.succeeded),
            hook_failure: last.and_then(|status| status.hook_failure),
        })
    }

    fn background_service(&self) -> Option<BackgroundService> {
        orbist_trace::skip!("Read-only projection of macOS background service capabilities");
        let platform = work::Platform::current();
        if platform != work::Platform::MacOs {
            return None;
        }
        let service = match work::service_report(&self.coordinator(), platform) {
            Ok(service) => service,
            Err(error) => {
                orbist_trace::err!("Cannot read background service report: {error}");
                return None;
            }
        };
        Some(BackgroundService {
            supported: service
                .actions
                .contains(&work::ServiceAction::RestartFsevents),
            authorized: service.authorized,
            last_action: service.last_action,
        })
    }

    fn restart_fsevents(&self, confirmed: bool) -> Result<String, String> {
        orbist_trace::skip!("Delegates confirmed fseventsd restart to Home::run_service_action");
        let outcome = self.run_service_action("restart_fsevents", confirmed);
        self.settle();
        outcome
    }
}

impl ObserveSource for Home {
    fn build(&self) -> Build {
        orbist_trace::skip!("Pure build channel classification");
        crate::flows::current_build()
    }

    fn observe_preference(&self) -> bool {
        orbist_trace::skip!("Pure read of saved Observe preference");
        self.prefs.borrow().observe
    }

    fn traces(&self) -> Vec<Trace> {
        orbist_trace::skip!(
            "Reads trace listings for the observe view, and tracing it would only record its own reads"
        );
        let traced = report(desktop::traces(&mut self.coordinator()), "read the traces");
        let records = self.link.records();
        traced
            .into_iter()
            .map(|trace| {
                let turns = self.turns(&trace.task.id.0);
                let routed = trace.routed;
                let stamp = execution::attempt_stamp(&records, &trace.task.id.0)
                    .ok()
                    .flatten();
                Trace {
                    key: trace.task.id.0,
                    provider: stamp
                        .as_ref()
                        .map(|s| s.applied().driver.clone())
                        .or_else(|| routed.as_ref().and_then(|routed| routed.account.clone()))
                        .unwrap_or_default(),
                    model: stamp
                        .as_ref()
                        .filter(|s| !s.applied().model.is_empty())
                        .map(|s| s.applied().model.clone())
                        .or_else(|| {
                            routed
                                .and_then(|routed| routed.model)
                                .map(|model| model.name)
                        })
                        .unwrap_or_default(),
                    duration: super::diagnostics::format_duration(trace.duration_ms),
                    input: trace.task.input,
                    output: trace.evidence.join("\n"),
                    turns,
                    done: trace.finished.then(|| tr!("Finished").to_owned()),
                }
            })
            .collect()
    }

    fn freeze_running(&self) -> bool {
        orbist_trace::skip!("Pure read of freeze recorder UI state");
        self.diagnostics.borrow().freeze_running
    }

    fn freeze_status(&self) -> String {
        orbist_trace::skip!("Pure read of freeze recorder status text");
        self.diagnostics.borrow().freeze_status.clone()
    }

    fn start_freeze(&self) {
        orbist_trace::skip!("Delegates to Home::start_freeze_recording");
        self.start_freeze_recording();
    }

    fn stop_freeze(&self) {
        orbist_trace::skip!("Delegates to Home::stop_freeze_recording");
        self.stop_freeze_recording();
    }

    fn corpus_status(&self) -> String {
        orbist_trace::skip!("Pure read of corpus export status text");
        self.diagnostics.borrow().corpus_status.clone()
    }

    fn export_corpus(&self) {
        orbist_trace::skip!("Delegates to Home::export_diagnostic_corpus");
        self.export_diagnostic_corpus();
    }
}

fn remote_desktops(
    records: &[Record],
    remote: bool,
) -> (Vec<orbist_protocol::DesktopRequest>, Vec<(String, String)>) {
    orbist_trace::skip!("Reads desktop requests and allowed desktops from records already held");
    if remote {
        return (Vec::new(), Vec::new());
    }
    let requests = records
        .iter()
        .filter(|record| record.key.starts_with("remote/request/"))
        .filter_map(|record| serde_json::from_value(record.value.clone()).ok())
        .collect();
    let connections = records
        .iter()
        .filter_map(|record| {
            let fingerprint = record.key.strip_prefix("remote/desktop/")?;
            let desktop = serde_json::from_value::<AllowedDesktop>(record.value.clone()).ok()?;
            Some((fingerprint.to_owned(), format!("{:?}", desktop.role)))
        })
        .collect();
    (requests, connections)
}

#[must_use]
pub(crate) fn tailscale_state(probe: &TailscaleProbe, fallback: Option<&str>) -> TailscaleState {
    orbist_trace::skip!("Pure mapping; the probe thread records Tailscale changes");
    match probe {
        TailscaleProbe::Up(address) if fallback.is_none() => {
            TailscaleState::Joined(address.clone())
        }
        TailscaleProbe::Up(address) => TailscaleState::Unused(address.clone()),
        TailscaleProbe::SignedOut => TailscaleState::SignedOut,
        TailscaleProbe::Missing => TailscaleState::Missing,
        TailscaleProbe::Unreadable => TailscaleState::Unreadable,
        TailscaleProbe::Pending => TailscaleState::Pending,
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::net::IpAddr;

    use orbist_net::{LocalApiError, LocalStatus};
    use orbist_protocol::{NodeKey, PeerIdentity, TailnetId};

    use super::tailscale_state;
    use crate::live::link::{TailscaleProbe, probe_from_status};
    use crate::sources::TailscaleState;

    #[test]
    fn checkpoint_distinguishes_confirmed_events_from_the_tip() -> serde_json::Result<()> {
        let mut fleet = orbist_protocol::fleet::View::default();
        for (json, expected) in [
            (
                r#"{"commit_index":1,"last_confirmed_ms":54720000}"#,
                "15:12, event 1",
            ),
            (
                r#"{"commit_index":1,"last_confirmed_ms":54720000,"tip":5}"#,
                "15:12, event 1 of 5",
            ),
        ] {
            fleet.standby = Some(serde_json::from_str(json)?);
            assert_eq!(super::live_standby("home", &fleet).checkpoint, expected);
        }
        Ok(())
    }

    #[test]
    fn derives_tailscale_state_from_probe_and_fallback() {
        let up = TailscaleProbe::Up("100.64.0.9".to_owned());
        assert_eq!(
            tailscale_state(&up, None),
            TailscaleState::Joined("100.64.0.9".to_owned())
        );
        assert_eq!(
            tailscale_state(&up, Some("loopback fallback")),
            TailscaleState::Unused("100.64.0.9".to_owned())
        );
        assert_eq!(
            tailscale_state(&TailscaleProbe::SignedOut, None),
            TailscaleState::SignedOut
        );
        assert_eq!(
            tailscale_state(&TailscaleProbe::SignedOut, Some("loopback fallback")),
            TailscaleState::SignedOut
        );
        assert_eq!(
            tailscale_state(&TailscaleProbe::Missing, None),
            TailscaleState::Missing
        );
        assert_eq!(
            tailscale_state(&TailscaleProbe::Unreadable, None),
            TailscaleState::Unreadable
        );
        assert_eq!(
            tailscale_state(&TailscaleProbe::default(), None),
            TailscaleState::Pending
        );
    }

    #[test]
    fn classifies_local_api_status_results() {
        let status = LocalStatus {
            identity: PeerIdentity {
                node_key: NodeKey("n1".to_owned()),
                tailnet_id: TailnetId("acme.ts.net".to_owned()),
                device_name: "desk".to_owned(),
            },
            address: IpAddr::from([100, 64, 0, 9]),
        };
        assert_eq!(
            probe_from_status(Ok(status)),
            TailscaleProbe::Up("100.64.0.9".to_owned())
        );
        assert_eq!(
            probe_from_status(Err(LocalApiError::NoAddress)),
            TailscaleProbe::SignedOut
        );
        assert_eq!(
            probe_from_status(Err(LocalApiError::NoTailnet)),
            TailscaleProbe::SignedOut
        );
        assert_eq!(
            probe_from_status(Err(LocalApiError::Io(io::Error::from(
                io::ErrorKind::NotFound,
            )))),
            TailscaleProbe::Missing
        );
        assert_eq!(
            probe_from_status(Err(LocalApiError::Io(io::Error::from(
                io::ErrorKind::ConnectionRefused,
            )))),
            TailscaleProbe::Missing
        );
        assert_eq!(
            probe_from_status(Err(LocalApiError::Io(io::Error::from(
                io::ErrorKind::PermissionDenied,
            )))),
            TailscaleProbe::Unreadable
        );
        assert_eq!(
            probe_from_status(Err(LocalApiError::Status(403))),
            TailscaleProbe::Unreadable
        );
        let Err(decode) = serde_json::from_str::<u8>("x") else {
            return;
        };
        assert_eq!(
            probe_from_status(Err(LocalApiError::Decode(decode))),
            TailscaleProbe::Unreadable
        );
    }
}
