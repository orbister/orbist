use crate::card::Fact;
use crate::flows::{Build, Configuration, Enrollment, Placement, Project, Voice, Workload};

pub const THEMES: [&str; 6] = [
    "Dark",
    "Light",
    "Tokyo Night",
    "Dracula",
    "Catppuccin Mocha",
    "System",
];
pub const SIZES: [u16; 6] = [80, 90, 100, 110, 125, 150];

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Appearance {
    pub theme: usize,
    #[serde(default)]
    pub custom_theme: Option<String>,
    pub language: String,
    pub scale: u16,
    pub reduced_motion: bool,
    pub wash: u8,
    pub volume: u8,
    pub crew_model_names: bool,
    pub side_by_side: bool,
    pub keep_maximized: bool,
    pub pause_when_away: bool,
    pub notice_sound: bool,
    pub card_size: usize,
    pub group_crew: bool,
    pub app_font: usize,
    pub reading_font: usize,
    pub code_font: usize,
    pub style: usize,
}

impl Appearance {
    pub fn reset_display(&mut self) {
        orbist_trace::skip!("Pure display-preference reset keeping language and sound");
        self.theme = 0;
        self.custom_theme = None;
        self.scale = 100;
        self.reduced_motion = false;
        self.wash = 40;
        self.crew_model_names = true;
        self.side_by_side = true;
        self.keep_maximized = false;
        self.card_size = 0;
        self.group_crew = true;
        self.app_font = 0;
        self.reading_font = 0;
        self.code_font = 0;
        self.style = 0;
    }
}

pub const CARD_SIZES: [&str; 4] = ["Usual", "Wide", "Full", "Maximized"];
pub const APP_FONTS: [&str; 2] = ["Space Grotesk", "System"];
pub const READING_FONTS: [&str; 3] = ["Same as the app font", "Source Serif", "System"];
pub const CODE_FONTS: [&str; 3] = ["JetBrains Mono", "Fira Code", "System mono"];
pub const STYLES: [&str; 3] = ["Orbist", "Deep field", "Rain"];

pub trait AppearanceSource {
    fn appearance(&self) -> Appearance;
    fn set_appearance(&self, appearance: Appearance);
    fn voice(&self) -> Voice;
    fn set_voice(&self, voice: Voice);
    fn themes_dir(&self) -> Option<std::path::PathBuf> {
        orbist_trace::skip!("Uses the default ~/Orbist/themes directory unless overridden");
        None
    }
}

pub const DELIVERIES: [&str; 3] = ["As a pull request", "Local merge", "Batched pull request"];
pub const RIGOR: [&str; 3] = ["Quick", "Default", "Careful"];
pub const COST_LIMITS: [&str; 3] = ["Follow app", "Own amount", "No limit"];
pub const AUTONOMY: [&str; 3] = ["Ask first", "Follow app", "Run on its own"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceInfo {
    pub name: String,
    pub projects: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveSuggestion {
    pub project: u64,
    pub kind: String,
    pub subject: String,
    pub evidence: String,
    pub scope: String,
    pub receipt: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivePreference {
    pub receipt: String,
    pub text: String,
    pub personal: bool,
    pub project: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectReadinessIssueKind {
    MissingFolder,
    MissingRepository,
    NoAccounts,
    ExpiredCredentials { accounts: Vec<String> },
    NoEligibleComputer,
    PinnedWorkerUnavailable,
    UnsetCostCap,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectReadinessIssue {
    pub kind: ProjectReadinessIssueKind,
    pub recovery_target: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkillsFolderNote {
    Ready,
    OpenerFailed { program: String, error: String },
    Message(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillsFolderOutcome {
    pub path: String,
    pub opened: bool,
    pub note: Option<SkillsFolderNote>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectReadiness {
    pub ok: bool,
    pub issues: Vec<ProjectReadinessIssue>,
}

#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn evaluate_project_readiness(
    folder_exists: bool,
    repo_count: usize,
    accounts: u8,
    expired_accounts: &[String],
    cost_limit: usize,
    cap: Option<u64>,
    pinned_unavailable: bool,
    eligible_computers: usize,
    local_only: bool,
) -> ProjectReadiness {
    orbist_trace::skip!("Pure project readiness evaluator for UI validation");
    let mut issues = Vec::new();
    if !folder_exists {
        issues.push(ProjectReadinessIssue {
            kind: ProjectReadinessIssueKind::MissingFolder,
            recovery_target: "folder",
        });
    }
    if !local_only && repo_count == 0 {
        issues.push(ProjectReadinessIssue {
            kind: ProjectReadinessIssueKind::MissingRepository,
            recovery_target: "repository",
        });
    }
    if accounts == 0 {
        issues.push(ProjectReadinessIssue {
            kind: ProjectReadinessIssueKind::NoAccounts,
            recovery_target: "accounts",
        });
    }
    if !expired_accounts.is_empty() {
        issues.push(ProjectReadinessIssue {
            kind: ProjectReadinessIssueKind::ExpiredCredentials {
                accounts: expired_accounts.to_vec(),
            },
            recovery_target: "accounts",
        });
    }
    if cost_limit == 1 && cap.is_none() {
        issues.push(ProjectReadinessIssue {
            kind: ProjectReadinessIssueKind::UnsetCostCap,
            recovery_target: "cap",
        });
    }
    if pinned_unavailable {
        issues.push(ProjectReadinessIssue {
            kind: ProjectReadinessIssueKind::PinnedWorkerUnavailable,
            recovery_target: "devices",
        });
    } else if !local_only && eligible_computers == 0 {
        issues.push(ProjectReadinessIssue {
            kind: ProjectReadinessIssueKind::NoEligibleComputer,
            recovery_target: "devices",
        });
    }
    ProjectReadiness {
        ok: issues.is_empty(),
        issues,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectSettings {
    pub project: Project,
    pub instructions: String,
    pub shared_instructions: String,
    pub private_instructions: String,
    pub spec: String,
    pub delivery: usize,
    pub autonomy: usize,
    pub priority: String,
    pub waiting: u8,
    pub working: u8,
    pub rigor: usize,
    pub appearance: [u8; 2],
    pub cost_limit: usize,
    pub cap: Option<u64>,
    pub grants: Vec<String>,
    pub batch: Vec<String>,
    pub id: u64,
    pub accounts: u8,
    pub remote: String,
    pub working_branch: String,
    pub default_branch: String,
    pub selected_repository: usize,
    pub tag_notes: Vec<(String, String)>,
    pub ask_before_tools: bool,
}

impl ProjectSettings {
    #[must_use]
    pub fn tag_note(&self, tag: &str) -> &str {
        self.tag_notes
            .iter()
            .find(|(name, _)| name == tag)
            .map_or("", |(_, note)| note)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectChange {
    Rename(String),
    Tag(String),
    Rigor(usize),
    CostLimit(usize),
    Priority(String),
    SpecPath(String),
    AskBeforeTools(bool),
    Cap(u64),
    Grant(String, bool),
    Remove,
}

pub trait ProjectSource {
    fn projects(&self) -> Vec<ProjectSettings>;
    fn add_project(&self, folder: &str, goal: &str) -> Result<(), String>;
    fn set_project_appearance(&self, project: usize, pair: [u8; 2]);
    fn set_delivery(&self, project: usize, delivery: usize);
    fn set_autonomy(&self, project: usize, autonomy: usize);
    fn change_project(&self, project: usize, change: &ProjectChange);
    fn projects_home(&self) -> String;
    fn set_projects_home(&self, path: &str) -> Result<(), String>;
    fn task_key(&self) -> String;
    fn set_task_key(&self, key: &str);

    fn workspaces(&self) -> Vec<WorkspaceInfo> {
        orbist_trace::skip!("Default single workspace for sources without workspace storage");
        vec![WorkspaceInfo {
            name: "default".to_owned(),
            projects: self.projects().len(),
        }]
    }

    fn active_workspace(&self) -> String {
        orbist_trace::skip!("Default active workspace name");
        "default".to_owned()
    }

    fn create_workspace(&self, _name: &str) -> Result<(), String> {
        orbist_trace::skip!("Fixture sources cannot create workspaces");
        Ok(())
    }

    fn switch_workspace(&self, _name: &str) -> Result<(), String> {
        orbist_trace::skip!("Fixture sources cannot switch workspaces");
        Ok(())
    }

    fn add_repository(&self, _project: usize, _folder: &str) -> Result<(), String> {
        orbist_trace::skip!("Fixture sources cannot add repositories");
        Ok(())
    }

    fn remove_repository(&self, _project: usize, _repository: usize) -> Result<(), String> {
        orbist_trace::skip!("Fixture sources cannot remove repositories");
        Ok(())
    }

    fn move_repository(
        &self,
        _project: usize,
        _repository: usize,
        _destination: &str,
    ) -> Result<(), String> {
        orbist_trace::skip!("Fixture sources cannot move repositories");
        Ok(())
    }

    fn select_repository(&self, _project: usize, _repository: usize) {
        orbist_trace::skip!("Fixture sources do not switch project repositories");
    }

    fn save_instructions(
        &self,
        _project: usize,
        _shared: &str,
        _private: &str,
    ) -> Result<(), String> {
        orbist_trace::skip!("Fixture sources cannot save instructions");
        Ok(())
    }

    fn check_drift(&self, _project: usize) -> Result<(), String> {
        orbist_trace::skip!("Fixture sources cannot check spec drift");
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub node: Option<orbist_protocol::NodeKey>,
    pub name: String,
    pub role: String,
    pub address: String,
    pub status: String,
    pub accounts: Vec<String>,
    pub phone: bool,
    pub restricted: bool,
    pub progress: Option<u8>,
    pub control_unavailable: Option<String>,
    pub route: Option<String>,
    pub last_contact_ms: Option<u64>,
    pub desired_revision: Option<String>,
    pub applied_revision: Option<String>,
    pub drift: bool,
    pub last_verified_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mate {
    pub name: String,
    pub computer: String,
    pub here: bool,
    pub action: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceAction {
    PhoneAuthority(bool),
    Update,
    Restart,
    Rename(String),
    ChangeAddress(String),
    MoveHome,
    AppointStandby,
    AppointWitness,
    RemovePhone,
}

#[derive(Clone, Debug)]
pub struct Standby {
    pub handoff: Option<String>,
    pub can_take_over: bool,
    pub active: String,
    pub checkpoint: String,
    pub gap: Option<String>,
    pub witness: Option<String>,
    pub election: Option<String>,
    pub remedy: Option<String>,
    pub successor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TailscaleState {
    Joined(String),
    Unused(String),
    SignedOut,
    Missing,
    Unreadable,
    Pending,
}

pub type MachineRow = (
    Option<String>,
    String,
    orbist_engine::desktop::machine::Policy,
    orbist_engine::execution::Preset,
);

#[derive(Clone, Debug)]
pub struct DeviceBoard {
    pub policies: Vec<MachineRow>,
    pub devices: Vec<Device>,
    pub standby: Standby,
    pub placement: Placement,
    pub configuration: Configuration,
    pub enrollment: Option<Enrollment>,
    pub moving: Option<(String, u8)>,
    pub refusals: Vec<(String, String)>,
    pub home_move: Option<orbist_protocol::fleet::HomeMoveView>,
    pub mates: Vec<Mate>,
    pub update: Option<(String, String)>,
    pub connections: Vec<(String, String)>,
    pub tailscale: TailscaleState,
    pub requests: Vec<orbist_protocol::DesktopRequest>,
    pub invite: Option<PhoneInvite>,
    pub discovered: Vec<orbist_protocol::fleet::DiscoveredDevice>,
    pub pairing: Option<orbist_protocol::fleet::PairingView>,
    pub configurations: Vec<orbist_protocol::fleet::MachineConfigurationView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneInvite {
    pub link: String,
    pub minutes_left: Option<u64>,
}

pub type DeviceReply = std::sync::mpsc::Receiver<Result<orbist_protocol::LocalReply, String>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeavyGate {
    pub computer: String,
    pub busy: Option<String>,
    pub load: String,
    pub running: Option<(String, u64)>,
    pub last: Option<String>,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneRemovalError {
    AlreadyGone,
    StorageUnavailable,
    StaleGeneration,
    NotAllowed,
    Failed,
}

impl PhoneRemovalError {
    #[must_use]
    pub fn classify(reason: &str) -> Self {
        use orbist_protocol::Refusal;
        orbist_trace::skip!("Pure classification of phone removal refusal strings");
        let reason = reason.trim();
        if reason == "unknown phone" {
            Self::AlreadyGone
        } else if reason == Refusal::StorageUnavailable.to_string() {
            Self::StorageUnavailable
        } else if reason == Refusal::StaleGeneration.to_string() {
            Self::StaleGeneration
        } else if reason == Refusal::OutOfScope.to_string()
            || reason == Refusal::Unauthenticated.to_string()
        {
            Self::NotAllowed
        } else {
            Self::Failed
        }
    }

    #[must_use]
    pub const fn message_key(self) -> &'static str {
        orbist_trace::skip!("Maps a phone removal error to its translation key");
        match self {
            Self::AlreadyGone => "This phone was already removed.",
            Self::StorageUnavailable => "The home could not record removing this phone.",
            Self::StaleGeneration => "This home is no longer current. Refresh and try again.",
            Self::NotAllowed => "This computer is not allowed to remove that phone.",
            Self::Failed => "Could not remove this phone. Try again.",
        }
    }
}

pub trait DeviceSource {
    fn heavy_gate(&self) -> Option<HeavyGate> {
        orbist_trace::skip!("Fixtures and remote views have no local service");
        None
    }
    fn run_heavy(&self, _command: &str) {
        orbist_trace::skip!("Fixtures and remote views have no local service");
    }
    fn stop_heavy(&self) {
        orbist_trace::skip!("Fixtures and remote views have no local service");
    }
    fn device_request(&self, _request: orbist_protocol::LocalRequest) -> Option<DeviceReply> {
        orbist_trace::skip!("Fixture devices have no authenticated service");
        None
    }
    fn set_limit(&self, _node: Option<String>, _key: &str, _value: &str) -> Result<(), String> {
        orbist_trace::skip!("Only live devices support coordinator policy edits");
        Err("No local service".into())
    }
    fn local_configuration(&self) -> Option<crate::configuration::Local> {
        orbist_trace::skip!("Fixtures and non-local views have no coordinator filesystem");
        None
    }
    fn browser_fixture(&self) -> bool {
        orbist_trace::skip!("Only fixtures show sample browser content");
        true
    }
    fn browser(
        &self,
        _task: &str,
        _action: orbist_protocol::local::BrowserAction,
    ) -> Option<Result<orbist_protocol::local::BrowserFrame, String>> {
        orbist_trace::skip!("Fixture workspaces use the reference page");
        None
    }
    fn fleet(&self) -> orbist_protocol::fleet::View;
    fn fleet_action(&self, action: &orbist_protocol::fleet::Action) -> Result<(), String>;
    fn cloud(&self) -> Option<orbist_protocol::cloud::CloudView>;
    fn cloud_request(
        &self,
        request: orbist_protocol::LocalRequest,
    ) -> Result<orbist_protocol::LocalReply, String>;
    fn cloud_details(&self) -> crate::cloud::Details {
        crate::cloud::Details::default()
    }
    fn devices(&self) -> DeviceBoard;
    fn set_preset(&self, preset: Workload);
    fn set_enrollment(&self, enrollment: Option<Enrollment>);
    fn discover_devices(&self) -> Result<Vec<orbist_protocol::fleet::DiscoveredDevice>, String> {
        orbist_trace::skip!("Fixtures have no live discovery daemon");
        self.set_enrollment(Some(Enrollment::default()));
        Ok(Vec::new())
    }
    fn authorize_pairing(
        &self,
        _name: &str,
        _profile: orbist_protocol::cloud::Profile,
        _address: Option<&str>,
        _fingerprint: Option<&str>,
    ) -> Result<orbist_protocol::fleet::PairingView, String> {
        orbist_trace::skip!("Fixtures use in-memory pairing state only");
        Err("Live pairing unavailable in fixture mode".to_owned())
    }
    fn cancel_pairing(&self, _offer_id: &str) -> Result<(), String> {
        orbist_trace::skip!("Fixtures cancel pairing in memory");
        Ok(())
    }
    fn revoke_pairing(&self, _target: &str) -> Result<(), String> {
        orbist_trace::skip!("Fixtures revoke pairing in memory");
        Ok(())
    }
    fn edit_machine_setting(
        &self,
        _node: &str,
        _key: &str,
        _value: &str,
    ) -> Result<orbist_protocol::fleet::MachineConfigurationView, String> {
        orbist_trace::skip!("Fixtures do not mutate backend machine config");
        Err("Live machine configuration unavailable in fixture mode".to_owned())
    }
    fn resolve_setting_conflict(
        &self,
        _node: &str,
        _key: &str,
        _keep_ours: bool,
    ) -> Result<orbist_protocol::fleet::MachineConfigurationView, String> {
        orbist_trace::skip!("Fixtures do not mutate backend machine config");
        Err("Live conflict resolution unavailable in fixture mode".to_owned())
    }
    fn retry_machine_settings(
        &self,
        _node: &str,
    ) -> Result<orbist_protocol::fleet::MachineConfigurationView, String> {
        orbist_trace::skip!("Fixtures do not mutate backend machine config");
        Err("Live machine configuration unavailable in fixture mode".to_owned())
    }
    fn preview_import_home(
        &self,
        _source: &str,
        _local: bool,
    ) -> Result<serde_json::Value, String> {
        orbist_trace::skip!("Fixtures have no filesystem import scanner");
        Err("Live home import unavailable in fixture mode".to_owned())
    }
    fn import_home(
        &self,
        _source: &str,
        _destination: &str,
        _local: bool,
        _acknowledge: bool,
        _open_pr: bool,
    ) -> Result<serde_json::Value, String> {
        orbist_trace::skip!("Fixtures cannot write imported home files");
        Err("Live home import unavailable in fixture mode".to_owned())
    }
    fn retry_move(&self);
    fn cancel_home_move(&self, _id: &str) {
        orbist_trace::skip!("Default action for sources without live fleet controls");
    }
    fn take_over(&self, _confirmed: bool) -> Result<(), String> {
        orbist_trace::skip!("Default action for sources without live fleet controls");
        Ok(())
    }
    fn planned_takeover(&self, _target: &str) {
        orbist_trace::skip!("Default action for sources without live fleet controls");
    }
    fn device_action(&self, name: &str, action: DeviceAction);
    fn remove_phone(&self, name: &str) -> Result<(), PhoneRemovalError> {
        orbist_trace::skip!("Default removal for sources whose device actions cannot fail");
        self.device_action(name, DeviceAction::RemovePhone);
        Ok(())
    }
    fn end_connection(&self, address: &str);
    fn decide_desktop(&self, request: &orbist_protocol::DesktopRequest, allow: bool);
    fn invite_phone(&self);
    fn revoke_invites(&self);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    pub name: String,
    pub preferred: String,
    pub fallback: String,
    pub reasoning: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRoute {
    pub kind: String,
    pub model: String,
    pub reasoning: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecisionTarget {
    Clef,
    Clairic,
    Jev,
    Gemini,
    CheapestSlotted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct System1Config {
    pub enabled: bool,
    pub chain: Vec<DecisionTarget>,
    pub skills: bool,
    pub compress: bool,
    pub prune: bool,
    pub terse: bool,
    pub standalone: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct System1Snapshot {
    pub machine: String,
    pub project: Option<String>,
    pub revision: u64,
    pub applied_revision: u64,
    pub effective: System1Config,
    pub pending: Option<System1Config>,
    pub hooks: Vec<String>,
    pub outage: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct System1Usage {
    pub hooks: Vec<String>,
    pub before: u64,
    pub after: u64,
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub usd_micros: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct System1ProviderOption {
    pub target: DecisionTarget,
    pub label: String,
    pub key_name: String,
    pub token_present: bool,
    pub valid: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteSimulationView {
    pub rule: String,
    pub level: String,
    pub stage: String,
    pub model: Option<String>,
    pub account: Option<String>,
    pub computer: Option<String>,
    pub mode: String,
    pub tier: String,
    pub tier_reason: String,
    pub allowance: String,
    pub rejected: Vec<(String, String)>,
    pub assumption: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelBoard {
    pub limits: orbist_engine::execution::limits::Limits,
    pub system1: Option<System1Snapshot>,
    pub system1_providers: Vec<System1ProviderOption>,
    pub levels: Vec<Level>,
    pub available_models: Vec<String>,
    pub route_order: Vec<(String, String, bool)>,
    pub decisions: String,
    pub decisions_uses: String,
    pub web_search: String,
    pub web_search_uses: u64,
    pub web_search_active: bool,
    pub image: String,
    pub image_uses: u64,
    pub image_active: bool,
    pub routing_mode: usize,
    pub compare: String,
    pub tasks: Vec<TaskRoute>,
    pub ask_above: Option<String>,
    pub summarize: usize,
    pub reporting: bool,
    pub skills: String,
    pub route: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelSlot {
    Level(usize),
    Fallback(usize),
    Task(usize),
    Decisions,
    Image,
    Mate,
}

pub const LEVELS: [&str; 3] = ["Low", "Medium", "High"];
pub const SIM_KINDS: [&str; 4] = ["Build", "Plan", "Research", "Review"];
pub const SIM_STAGES: [&str; 3] = ["Plan", "Build", "Verify"];
pub const ROUTING_MODES: [&str; 3] = ["Active", "Preview", "Upstream"];
pub const REASONING: [&str; 3] = ["Low", "Medium", "High"];
pub const MODELS: [&str; 6] = [
    "claude-haiku-5-5",
    "claude-sonnet-5-5",
    "claude-fable-5",
    "gpt-5.5",
    "gpt-5.5-mini",
    "gemini-3-pro",
];
pub const IMAGE_MODELS: [&str; 2] = ["gpt-image-1", "gemini-3-pro-image"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharingPreview {
    pub destination: String,
    pub payload: String,
    pub never_included: String,
    pub disclosures: Vec<(String, String)>,
}

impl ModelBoard {
    pub(crate) fn eligible_providers(&self) -> impl Iterator<Item = &System1ProviderOption> {
        orbist_trace::skip!(
            "Only configured and valid targets in the selected chain can enable optimization"
        );
        let config = self
            .system1
            .as_ref()
            .map(|s| s.pending.as_ref().unwrap_or(&s.effective));
        self.system1_providers.iter().filter(move |p| {
            p.valid && config.is_some_and(|config| config.chain.contains(&p.target))
        })
    }
}

pub trait ModelSource {
    fn edit_system1(&self, config: &System1Config) -> Result<(), String>;
    fn models(&self) -> ModelBoard;
    fn promote_route(&self, account: &str) -> Result<(), String>;
    fn set_routing_mode(&self, mode: usize);
    fn set_limits(&self, limits: &orbist_engine::execution::limits::Limits) -> Result<(), String>;
    fn set_budget(&self, raw: &str) -> Result<(), String> {
        orbist_trace::skip!("Parse and forward spending budget update to limits storage");
        let parsed =
            orbist_engine::execution::limits::parse_budget_usd(raw).map_err(str::to_owned)?;
        let mut next = self.models().limits;
        next.ask_above_micros = parsed;
        self.set_limits(&next)
    }
    fn save_system1_token(&self, _key_name: &str, _token: &str) -> Result<(), String> {
        orbist_trace::skip!("Default refusal for sources without a System 1 vault");
        Err(tr!("System 1 vault is unavailable on this computer.").to_owned())
    }
    fn test_system1_local(&self) -> Result<String, String> {
        orbist_trace::skip!("Safe local-only check without sending samples to paid services");
        let board = self.models();
        let ready = board.eligible_providers().any(|p| p.token_present);
        if ready {
            Ok(tr!("Key found locally. No sample was sent to any provider.").to_owned())
        } else {
            Ok(tr!("No eligible key saved yet. Local rules stay active.").to_owned())
        }
    }
    fn simulate_route(
        &self,
        _task_kind: &str,
        level: &str,
        stage: &str,
    ) -> Result<RouteSimulationView, String> {
        orbist_trace::skip!("Default simulation stub for sources without a coordinator");
        let (tier, tier_reason) = orbist_engine::execution::tier_explanation(level, false, None);
        Ok(RouteSimulationView {
            rule: tr!("No eligible route").to_owned(),
            level: level.to_owned(),
            stage: stage.to_owned(),
            model: None,
            account: None,
            computer: None,
            mode: ROUTING_MODES[0].to_owned(),
            tier,
            tier_reason,
            allowance: tr!("Unknown").to_owned(),
            rejected: Vec::new(),
            assumption: tr!(
                "Simulated locally using production routing rules; no work launched and zero tokens spent."
            )
            .to_owned(),
        })
    }
    fn set_model(&self, slot: ModelSlot, model: &str);
    fn set_reasoning(&self, slot: ModelSlot, reasoning: usize);
    fn set_summarize(&self, choice: usize);
    fn set_reporting(&self, on: bool);
    fn configure_media_provider(
        &self,
        kind: orbist_protocol::MediaKind,
        name: &str,
        model: &str,
        endpoint: &str,
        api_key: Option<&str>,
    ) -> Result<(), String>;
    fn withdraw_media_provider(&self, kind: orbist_protocol::MediaKind) -> Result<(), String>;
    fn sharing_preview(&self) -> Option<SharingPreview> {
        orbist_trace::skip!("Default no-op preview for sources without live diagnostic sharing");
        None
    }
    fn approve_reporting(&self) {
        orbist_trace::skip!("Default no-op approval for sources without live diagnostic sharing");
    }
    fn decline_reporting(&self) {
        orbist_trace::skip!("Default no-op decline for sources without live diagnostic sharing");
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CostKind {
    #[default]
    Unknown,
    Reported,
    Estimated,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Amount {
    pub tokens: String,
    pub cost: String,
    pub cost_kind: CostKind,
}

impl Amount {
    #[must_use]
    pub fn shown(&self, dollars: bool) -> &str {
        if dollars { &self.cost } else { &self.tokens }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    pub date: String,
    pub amount: Amount,
    pub share: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkShare {
    pub name: String,
    pub share: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSpend {
    pub model: String,
    pub provider: String,
    pub amount: Amount,
    pub share: u8,
    pub parts: [(String, u8); 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Fine,
    Warning,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CostBreakdown {
    pub subscription_tokens: String,
    pub api_tokens: String,
    pub unknown_tokens: String,
    pub reported_api_cost: String,
    pub estimated_api_cost: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaWindowView {
    pub id: String,
    pub label: String,
    pub pool: Option<String>,
    pub model: Option<String>,
    pub used_percent: Option<u8>,
    pub remaining_percent: Option<u8>,
    pub remaining_amount: String,
    pub unit: String,
    pub expected: Option<u8>,
    pub reset: Option<String>,
    pub stale: bool,
    pub exhausted: bool,
}

impl QuotaWindowView {
    #[must_use]
    pub fn behind(&self) -> bool {
        orbist_trace::skip!("Derives pace warning color for one independent quota window");
        self.exhausted
            || matches!(
                (self.used_percent, self.expected),
                (Some(used), Some(expected)) if used > expected.saturating_add(4)
            )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountQuotaView {
    pub provider: String,
    pub account: String,
    pub active: bool,
    pub stale: bool,
    pub windows: Vec<QuotaWindowView>,
    pub balances: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskSpend {
    pub key: String,
    pub title: String,
    pub provider: String,
    pub account: String,
    pub model: String,
    pub computer: String,
    pub amount: Amount,
    pub rank: u32,
    pub tone: Tone,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UsageFilter {
    pub work: usize,
    pub account: usize,
    pub model: usize,
    pub computer: usize,
}

impl UsageFilter {
    pub(crate) fn selected(options: &[String], index: usize) -> Option<&str> {
        orbist_trace::skip!("The first option includes all values");
        options
            .get(index)
            .filter(|_| index != 0)
            .map(String::as_str)
    }

    #[must_use]
    pub fn is_unfiltered(self) -> bool {
        orbist_trace::skip!("Pure check for the default scope");
        self.work == 0 && self.account == 0 && self.model == 0 && self.computer == 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageBoard {
    pub today: Option<Amount>,
    pub last_seven_days: Option<Amount>,
    pub undated: Option<Amount>,
    pub covered_days: u64,
    pub incomplete_dates: bool,
    pub context_days: Vec<String>,
    pub savings: Vec<System1Usage>,
    pub days: u16,
    pub total: Amount,
    pub per_day: Amount,
    pub per_task: Amount,
    pub breakdown: CostBreakdown,
    pub quotas: Vec<AccountQuotaView>,
    pub daily: Vec<Day>,
    pub work: Vec<WorkShare>,
    pub models: Vec<ModelSpend>,
    pub recent: Vec<TaskSpend>,
    pub shortages: Vec<Shortage>,
    pub stale_as_of: Option<String>,
    pub filter_accounts: Vec<String>,
    pub filter_account_ids: Vec<String>,
    pub filter_models: Vec<String>,
    pub filter_computers: Vec<String>,
    pub offline: bool,
    pub claude_polling: Option<orbist_engine::execution::ClaudePollingPolicy>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortage {
    pub affected: String,
    pub shortfall: String,
    pub resets: Option<String>,
    pub remedy: String,
}

pub const PERIODS: [u16; 3] = [7, 30, 90];

pub trait UsageSource {
    fn sample_tasks(&self) -> Vec<(String, String)> {
        orbist_trace::skip!("No task samples without live history");
        Vec::new()
    }
    fn sample_tokens(&self, _task: &str) -> Option<orbist_system1::TaskSample> {
        orbist_trace::skip!("No estimates without authorized schemas");
        None
    }
    fn usage(&self, days: u16, work: usize) -> UsageBoard {
        orbist_trace::skip!("Delegates legacy work-only usage query to four-way filtered usage");
        self.usage_filtered(
            days,
            UsageFilter {
                work,
                ..UsageFilter::default()
            },
        )
    }
    fn usage_filtered(&self, days: u16, filter: UsageFilter) -> UsageBoard;
    fn works(&self) -> Vec<String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Secret {
    pub available: bool,
    pub name: String,
    pub use_note: String,
    pub usage: Option<orbist_engine::desktop::SecretUse>,
    pub protected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyringKind {
    System,
    Sealed,
    Host,
    Legacy(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretBoard {
    pub keyring: KeyringKind,
    pub unlocked: bool,
    pub secrets: Vec<Secret>,
    pub sites: Vec<(String, u8)>,
    pub reads: Vec<u8>,
    pub scopes: Vec<String>,
}

pub trait SecretSource {
    fn permissions(&self) -> orbist_protocol::local::PermissionView {
        orbist_trace::skip!("Offline settings have no service grants");
        orbist_protocol::local::PermissionView::default()
    }
    fn revoke_always(&self, _id: &str) {
        orbist_trace::skip!("Offline settings have no service grants");
    }
    fn secrets(&self) -> SecretBoard;
    fn end_access(&self, name: &str, usage: &str) -> Result<(), String>;
    fn add_secret(&self, name: &str, value: &str) -> Result<(), String>;
    fn replace_secret(&self, name: &str, usage: &str, value: &str) -> Result<(), String>;
    fn secret_value(&self, name: &str) -> Option<String>;
    fn check_keyring(&self);
    fn delete_history(&self);
    fn export_history(&self) -> Result<String, String>;
    fn check_secret(&self, name: &str) -> Result<(), String>;
    fn pi_key(&self, _provider: &str, _key: String) -> Result<(), String> {
        orbist_trace::skip!("Fixture sources have no vault");
        Err("Host vault unavailable".into())
    }
    fn custom_endpoint(&self, base: &str, key: String) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Server {
    Service,
    Coordinator { command: String, host: String },
    Addressed { url: String },
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Integration {
    pub name: String,
    pub signed_in: Option<String>,
    pub healthy: bool,
    pub checked_at: Option<u64>,
    pub checked: bool,
    pub paused: bool,
    pub diagnostic: Option<orbist_engine::work::Diagnostic>,
    pub executable_available: Option<bool>,
    pub server: Server,
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub name: String,
    pub ask: bool,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub email: String,
    pub signed_in_on: (usize, usize),
    pub saved_integrations: Option<usize>,
    pub notes: u32,
    pub google_content: String,
}

pub trait IntegrationSource {
    fn integration_request(
        &self,
        request: orbist_protocol::LocalRequest,
    ) -> Result<Option<String>, String>;
    fn integrations(&self) -> Vec<Integration>;
    fn set_paused(&self, name: &str, paused: bool);
    fn set_action(&self, name: &str, action: &str, on: bool);
    fn check_integration(&self, name: &str);
    fn remove_integration(&self, name: &str);
    fn identity(&self) -> Identity;
    fn forge(&self) -> ForgeBoard;
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Account {
    pub provider: String,
    pub name: String,
    pub plan: String,
    pub method: String,
    pub version: String,
    pub origin: orbist_engine::execution::AccountOrigin,
    pub auth_method: Option<String>,
    pub native_identity_changed: bool,
    pub priority: u32,
    pub cap: Option<u32>,
    pub models: Vec<String>,
    pub models_are_general: bool,
    pub running_tasks: Vec<String>,
    pub holder: Option<String>,
    pub first_mate: bool,
    pub used: Option<u8>,
    pub expected: Option<u8>,
    pub reset: Option<String>,
    pub windows: Vec<QuotaWindowView>,
    pub balances: Vec<String>,
    pub machines: Vec<String>,
    pub active: bool,
    pub paused: bool,
    pub credential_expired: bool,
}

impl Account {
    #[must_use]
    pub fn id(&self) -> String {
        format!("{} · {}", self.provider, self.name)
    }

    #[must_use]
    pub fn behind(&self) -> bool {
        orbist_trace::skip!("Derives the pace color while drawing account rows");
        matches!((self.used,self.expected), (Some(used),Some(expected)) if used > expected.saturating_add(4))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntelligenceBoard {
    pub starting: Option<String>,
    pub sign_ins: Vec<orbist_protocol::AccountSignInView>,
    pub remote: bool,
    pub offline: bool,
    pub claude_polling: orbist_engine::execution::ClaudePollingPolicy,
    pub provider_modes: std::collections::BTreeMap<String, bool>,
    pub accounts: Vec<Account>,
    pub as_of: String,
    pub mate_model: String,
    pub mate_account: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountChange {
    Activate,
    Pause,
    Disconnect,
    FirstMate,
    AcceptIdentity,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignIn {
    Start {
        provider: String,
        device: bool,
        replace: Option<String>,
    },
    Submit(String, String),
    Cancel(String),
    Forge {
        forge: String,
        existing: bool,
    },
    CancelForge(String),
    Disconnect(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForgeBoard {
    pub remote: bool,
    pub connected: Option<String>,
    pub sign_ins: Vec<orbist_protocol::AccountSignInView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct CliVersionRow {
    pub host: String,
    pub harness: String,
    pub provider: String,
    pub installed: Option<String>,
    pub available: Option<String>,
    pub install_method: String,
    pub update_available: bool,
    pub runnable: bool,
    pub manual_command: String,
    pub note: Option<String>,
    pub active_sessions: usize,
    pub last_error: Option<String>,
    pub login_ok: Option<bool>,
    pub models_checked: bool,
    pub quota_checked: bool,
    pub broken_routes: Vec<orbist_engine::execution::cli_versions::BrokenRoute>,
    pub recheck_pending: bool,
    pub updating: bool,
    pub update_overdue: bool,
    pub local: bool,
}

pub trait IntelligenceSource {
    fn account_sign_in(&self, request: SignIn) -> Result<(), String>;
    fn intelligence(&self) -> IntelligenceBoard;
    fn set_provider_mode(&self, provider: &str, one_active: bool);
    fn refresh_accounts(&self);
    fn refresh_account(&self, _id: &str) -> Result<(), String> {
        orbist_trace::skip!("Default delegates to refresh_accounts for fixture sources");
        self.refresh_accounts();
        Ok(())
    }
    fn reconnect_account(&self, _id: &str, _device: bool) -> Result<(), String> {
        orbist_trace::skip!("Only a connected service can reconnect a CLI account");
        Err("Connect to the Orbist service".into())
    }
    fn set_claude_polling(&self, _enabled: bool, _interval_seconds: u64) -> Result<(), String> {
        orbist_trace::skip!("Only a connected service persists Claude polling policy");
        Err("Connect to the Orbist service".into())
    }
    fn cli_versions(&self) -> Vec<CliVersionRow> {
        orbist_trace::skip!("Default empty CLI version list for sources without host probes");
        Vec::new()
    }
    fn check_cli_versions(&self) -> Result<(), String> {
        orbist_trace::skip!("Only a connected service checks host CLI versions");
        Err("Connect to the Orbist service".into())
    }
    fn update_cli(&self, _host: &str, _harness: &str) -> Result<(), String> {
        orbist_trace::skip!("Only a connected service updates host CLIs");
        Err("Connect to the Orbist service".into())
    }
    fn cancel_cli_update(&self, _host: &str, _harness: &str) -> Result<(), String> {
        orbist_trace::skip!("Only a connected service cancels host CLI updates");
        Err("Connect to the Orbist service".into())
    }
    fn recheck_cli(&self, _host: &str, _harness: &str) -> Result<(), String> {
        orbist_trace::skip!("Only a connected service rechecks host CLIs");
        Err("Connect to the Orbist service".into())
    }
    fn configure_account(
        &self,
        _id: &str,
        _setting: orbist_protocol::local::AccountSetting,
        _value: String,
    ) -> Result<(), String> {
        orbist_trace::skip!("Only a connected service persists account settings");
        Err("Connect to the Orbist service".into())
    }
    fn change_account(&self, id: &str, change: AccountChange);
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Shown,
    Collapsed,
    Hidden,
}

impl Visibility {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Shown => "Shown",
            Self::Collapsed => "Collapsed",
            Self::Hidden => "Hidden",
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Shown => Self::Collapsed,
            Self::Collapsed => Self::Hidden,
            Self::Hidden => Self::Shown,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PanelEntry {
    pub name: String,
    pub right: bool,
    pub bottom: bool,
    pub only: Option<String>,
    pub visibility: Visibility,
    pub empty_note: Option<String>,
}

pub struct BatchMember {
    pub project: usize,
    pub name: String,
    pub task: String,
    pub step: orbist_engine::execution::forge::live::Step,
    pub held: bool,
    pub paused: bool,
}

pub trait PanelSource {
    fn batches(&self) -> Vec<BatchMember> {
        orbist_trace::skip!("Fixture workspaces have no delivery journal");
        Vec::new()
    }

    fn panel_entries(&self) -> Vec<PanelEntry>;
    fn panel_visibility(&self, name: &str) -> Visibility {
        self.panel_entries()
            .into_iter()
            .find(|entry| entry.name == name)
            .map_or(Visibility::Hidden, |entry| entry.visibility)
    }
    fn cycle_panel(&self, name: &str);
    fn move_panel(&self, name: &str, right: bool, bottom: bool);
    fn remove_panel(&self, name: &str);
    fn reset_panels(&self);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runbook {
    pub name: String,
    pub hint: String,
    pub on: bool,
    pub yours: bool,
    pub icon: &'static str,
    pub experimental: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillScope {
    BuiltIn,
    Personal,
    Project,
    Plugin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillItem {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub body: String,
    pub on: bool,
    pub scope: SkillScope,
    pub project: u64,
    pub icon: &'static str,
    pub experimental: bool,
    pub origin_label: String,
    pub disk_hash: Option<String>,
    pub sync_error: Option<String>,
}

pub const RUNBOOK_FOLDER: &str = "~/Orbist/runbooks";

pub trait RunbookSource {
    fn runbooks(&self) -> Vec<Runbook>;
    fn skill_items(&self) -> Vec<SkillItem> {
        orbist_trace::skip!("Default projection from legacy runbooks into unified skills");
        self.runbooks()
            .into_iter()
            .map(|book| SkillItem {
                slug: orbist_engine::work::runbook_to_skill_slug(&book.name),
                description: book.hint.clone(),
                body: book.hint,
                name: book.name,
                on: book.on,
                scope: if book.yours {
                    SkillScope::Personal
                } else {
                    SkillScope::BuiltIn
                },
                project: 0,
                icon: book.icon,
                experimental: book.experimental,
                origin_label: if book.yours {
                    "Personal".to_owned()
                } else {
                    "Built in".to_owned()
                },
                disk_hash: None,
                sync_error: None,
            })
            .collect()
    }
    fn skills_folder(&self) -> String {
        orbist_trace::skip!("Default personal skills folder path");
        RUNBOOK_FOLDER.to_owned()
    }
    fn copy_runbook(&self, name: &str);
    fn copy_runbook_result(&self, name: &str) -> Result<String, String> {
        orbist_trace::skip!("Default copy delegates to copy_runbook");
        let copy_name = orbist_engine::work::copy_skill_name(name);
        if self
            .runbooks()
            .iter()
            .any(|book| book.yours && book.name == copy_name)
        {
            return Err(format!("{copy_name} already exists"));
        }
        self.copy_runbook(name);
        Ok(copy_name)
    }
    fn toggle_runbook(&self, name: &str);
    fn toggle_skill(&self, _project: u64, slug: &str, _enabled: bool) -> Result<(), String> {
        orbist_trace::skip!("Default skill toggle delegates to legacy runbook toggle");
        let name = self
            .runbooks()
            .into_iter()
            .find(|b| orbist_engine::work::runbook_to_skill_slug(&b.name) == slug || b.name == slug)
            .map_or_else(|| slug.to_owned(), |b| b.name);
        self.toggle_runbook(&name);
        Ok(())
    }
    fn save_skill(
        &self,
        _project: u64,
        _name: &str,
        _description: &str,
        _body: &str,
        _enabled: bool,
    ) -> Result<SkillItem, String> {
        orbist_trace::skip!("Default source cannot persist skills");
        Err("Skills cannot be saved on this source".to_owned())
    }
    #[allow(clippy::too_many_arguments)]
    fn save_skill_checked(
        &self,
        project: u64,
        _target_slug: Option<&str>,
        name: &str,
        description: &str,
        body: &str,
        enabled: bool,
        _expected_disk_hash: Option<&str>,
    ) -> Result<SkillItem, String> {
        orbist_trace::skip!("Default source delegates checked skill save to save_skill");
        self.save_skill(project, name, description, body, enabled)
    }
    fn delete_skill(
        &self,
        _project: u64,
        _slug: &str,
        _expected_disk_hash: Option<&str>,
    ) -> Result<(), String> {
        orbist_trace::skip!("Default source cannot delete skills");
        Err("Skills cannot be deleted on this source".to_owned())
    }
    fn open_skills_folder(&self) -> Result<SkillsFolderOutcome, String> {
        orbist_trace::skip!("Default source exposes the folder path without spawning");
        Ok(SkillsFolderOutcome {
            path: self.skills_folder(),
            opened: false,
            note: Some(SkillsFolderNote::Ready),
        })
    }
    fn proposal(&self) -> Option<Vec<Fact>>;
    fn approve_proposal(&self, wording: Option<&str>);
    fn dismiss_proposal(&self);

    fn suggestions(&self) -> Vec<LiveSuggestion> {
        orbist_trace::skip!("Fixture sources provide no live advice suggestions");
        Vec::new()
    }

    fn approve_suggestion(
        &self,
        _project: u64,
        _kind: &str,
        _subject: &str,
        _wording: Option<&str>,
        _personal: bool,
        _receipt: &str,
    ) {
        orbist_trace::skip!("Fixture sources cannot approve live suggestions");
    }

    fn dismiss_suggestion(&self, _project: u64, _kind: &str, _subject: &str) {
        orbist_trace::skip!("Fixture sources cannot dismiss live suggestions");
    }

    fn active_preferences(&self) -> Vec<ActivePreference> {
        orbist_trace::skip!("Fixture sources provide no active learned preferences");
        Vec::new()
    }

    fn undo_preference(&self, _receipt: &str) {
        orbist_trace::skip!("Fixture sources cannot undo preferences");
    }

    fn promote_preference(&self, _receipt: &str) {
        orbist_trace::skip!("Fixture sources cannot promote preferences");
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub project_id: Option<u64>,
    pub name: String,
    pub project: String,
    pub when: String,
    pub what: String,
    pub only_if: String,
    pub next_run: String,
    pub approved: Option<String>,
    pub paused: bool,
    pub icon: &'static str,
    pub minutes: u16,
    pub zone: String,
    pub placement: orbist_engine::desktop::RulePlacement,
    pub fallback_to_auto: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleHistoryEntry {
    pub missed: bool,
    pub retryable: bool,
    pub occurrence: String,
    pub day: String,
    pub note: String,
    pub failed: bool,
    pub reason: Option<orbist_engine::desktop::RuleReason>,
}

impl Rule {
    pub(crate) const CHANGED: &str = "Changed, approve again";
    pub(crate) const AUTO_SUMMARY: &str = "Auto (Orbist decides)";
    pub(crate) const PIN_PREFIX: &str = "Pinned to ";

    #[must_use]
    pub fn declared(&self) -> String {
        sentence(&self.when, &self.what, &self.only_if)
    }

    #[must_use]
    pub fn state(&self) -> &'static str {
        orbist_trace::skip!("Approval determines whether a pause applies");
        match &self.approved {
            None => "Draft",
            Some(text) if *text != self.declared() => Self::CHANGED,
            Some(_) if self.paused => "Paused",
            Some(_) => "On",
        }
    }

    #[must_use]
    pub(crate) fn can_turn_on(&self) -> bool {
        orbist_trace::skip!("Only drafts and changed rules need exact-text approval");
        matches!(self.state(), "Draft" | Self::CHANGED)
    }

    #[must_use]
    pub fn schedule(&self) -> (&str, &str) {
        self.when
            .split_once(" at ")
            .unwrap_or((self.when.as_str(), ""))
    }
}

#[must_use]
pub fn format_schedule(frequency: &str, time: &str) -> String {
    orbist_trace::skip!("Format canonical schedule string for parsing and storage");
    if time.is_empty() {
        frequency.to_owned()
    } else {
        format!("{frequency} at {time}")
    }
}

#[must_use]
pub fn sentence(when: &str, what: &str, only_if: &str) -> String {
    if only_if.is_empty() {
        format!("When {when}, {what}")
    } else {
        format!("When {when}, {what} Only if {only_if}.")
    }
}

pub type RuleDevice = (String, String, Vec<(String, Option<String>)>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleDraft {
    pub when: String,
    pub what: String,
    pub only_if: String,
    pub minutes: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleChoice {
    Frequency(String),
    Zone(String),
    Project(u64, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub name: String,
    pub checked: String,
    pub computer: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeavySummary {
    pub allowlist: Vec<String>,
    pub cpu_percent: u8,
    pub ram_mib: u64,
    pub last_command: Option<String>,
    pub last_succeeded: Option<bool>,
    pub hook_failure: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundService {
    pub supported: bool,
    pub authorized: Option<bool>,
    pub last_action: Option<String>,
}

pub const FREQUENCIES: [&str; 5] = [
    "every day",
    "every Monday",
    "every Friday",
    "issue",
    "pull_request",
];

pub trait AutomationSource: DeviceSource {
    fn system_time_zone(&self) -> (String, bool) {
        orbist_trace::skip!("Read this computer's IANA time zone via the engine");
        orbist_engine::desktop::system_time_zone()
    }
    fn create_rule(&self);
    #[allow(clippy::too_many_arguments)]
    fn create_rule_draft(
        &self,
        _request_id: &str,
        _name: &str,
        _project: Option<u64>,
        _draft: &RuleDraft,
        _zone: &str,
        _placement: &orbist_engine::desktop::RulePlacement,
        _fallback_to_auto: bool,
    ) -> Result<usize, String> {
        orbist_trace::skip!("Default draft creation delegates to create_rule");
        self.create_rule();
        Ok(self.rules().len().saturating_sub(1))
    }
    fn set_rule_placement(
        &self,
        _rule: usize,
        _placement: &orbist_engine::desktop::RulePlacement,
        _fallback_to_auto: bool,
    ) -> Result<(), String> {
        orbist_trace::skip!("Default automation source stores no rule placement");
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn simulate_rule(
        &self,
        _rule: Option<usize>,
        when: &str,
        what: &str,
        only_if: &str,
        zone: &str,
        project: Option<u64>,
        placement: &orbist_engine::desktop::RulePlacement,
        fallback_to_auto: bool,
    ) -> orbist_engine::desktop::RuleSimulation {
        use orbist_engine::desktop::{
            PinnedTargetState as State, RulePlacement, RulePlacementInput, decide_rule_placement,
            rule_simulation,
        };
        orbist_trace::skip!("Pure fixture simulation with zero side effects");
        let temp = orbist_engine::desktop::Rule {
            id: 0,
            name: "Draft".to_owned(),
            project,
            when: when.to_owned(),
            what: what.to_owned(),
            only_if: only_if.to_owned(),
            minutes: 30,
            zone: zone.to_owned(),
            approved: None,
            placement: placement.clone(),
            fallback_to_auto,
        };
        let fleet = self.fleet();
        let project_pinned = fleet.projects.iter().any(|p| {
            Some(p.id) == project && p.placement != orbist_protocol::fleet::Placement::Auto
        });
        let target_state = match placement {
            RulePlacement::Auto => State::Ready,
            RulePlacement::Pinned { device, .. } => {
                match fleet.workers.iter().find(|w| &w.id.0 == device) {
                    None => State::Removed,
                    Some(worker)
                        if worker.mode == orbist_protocol::fleet::Participation::Paused =>
                    {
                        State::Paused
                    }
                    Some(worker) if worker.reason.as_deref() == Some("offline") => State::Offline,
                    Some(worker) if worker.reason.as_deref() == Some("quota") => State::OutOfQuota,
                    Some(worker) if worker.free_slots == 0 => State::Workload,
                    Some(_) if !self.rule_pin_fits(project, placement) => State::Unavailable,
                    Some(_) => State::Ready,
                }
            }
        };
        let decision = decide_rule_placement(&RulePlacementInput {
            rule_placement: placement,
            fallback_to_auto,
            project_pinned,
            target_state,
        });
        rule_simulation(&temp, fleet_time(), decision, true)
    }
    fn retry_run(&self, _rule: usize, _occurrence: &str) -> Result<(), String> {
        orbist_trace::skip!("Default automation source cannot retry runs");
        Ok(())
    }
    fn rule_history_entries(&self, rule: usize) -> Vec<RuleHistoryEntry> {
        orbist_trace::skip!("Default projection of history tuples");
        self.history(rule)
            .into_iter()
            .enumerate()
            .map(|(i, (day, note))| {
                let lower = note.to_ascii_lowercase();
                RuleHistoryEntry {
                    missed: false,
                    retryable: lower.contains("wait")
                        || lower.contains("removed")
                        || lower.contains("held"),
                    occurrence: format!("run-{i}"),
                    day,
                    failed: lower.contains("fail"),
                    reason: orbist_engine::desktop::RuleReason::parse_legacy(&note),
                    note,
                }
            })
            .collect()
    }
    fn available_rule_devices(&self, project: Option<u64>) -> Vec<crate::sources::RuleDevice> {
        orbist_trace::skip!("Lists advertised worker agents for the rule project");
        let Some(project) = project else {
            return Vec::new();
        };
        self.fleet()
            .workers
            .into_iter()
            .filter_map(|w| {
                let agents: Vec<_> = w
                    .rule_agents
                    .into_iter()
                    .filter(|(id, _, _)| *id == project)
                    .map(|(_, driver, account)| (driver, Some(account)))
                    .collect();
                (!agents.is_empty()).then_some((w.id.0, w.name, agents))
            })
            .collect()
    }
    fn rule_pin_fits(
        &self,
        project: Option<u64>,
        pin: &orbist_engine::desktop::RulePlacement,
    ) -> bool {
        orbist_trace::skip!("Read advertised profiles for the chosen project");
        let orbist_engine::desktop::RulePlacement::Pinned {
            device,
            harness,
            account,
            ..
        } = pin
        else {
            return true;
        };
        self.available_rule_devices(project)
            .iter()
            .any(|(node, _, agents)| {
                node == device
                    && agents.iter().any(|(driver, login)| {
                        driver == harness && (account.is_none() || account == login)
                    })
            })
    }
    fn pause_rule(&self, index: usize, paused: bool);
    fn all_paused(&self) -> bool {
        orbist_trace::skip!("Read fixture pause state");
        let rules = self.rules();
        !rules.is_empty() && rules.iter().all(|rule| rule.paused)
    }
    fn inbox(&self) -> Vec<String> {
        orbist_trace::skip!("No outside items in sample settings");
        Vec::new()
    }
    fn branch(&self, _index: usize) -> String {
        orbist_trace::skip!("Sample default branch");
        "main".into()
    }

    fn rules(&self) -> Vec<Rule>;
    fn pause_all(&self);
    fn resume_all(&self);
    fn approve(&self, rule: usize, declared: &str) -> bool;
    fn edit_rule(&self, rule: usize, what: &str);
    fn save_rule(&self, rule: usize, draft: &RuleDraft);
    fn choose_rule(&self, rule: usize, choice: &RuleChoice);
    fn delete_rule(&self, rule: usize);
    fn history(&self, rule: usize) -> Vec<(String, String)>;
    fn notes(&self, rule: usize) -> String;
    fn processes(&self) -> Vec<Process>;
    fn check_process(&self, name: &str);
    fn remove_process(&self, name: &str);
    fn heavy_summary(&self) -> Option<HeavySummary> {
        orbist_trace::skip!("Default automation source has no heavy task summary");
        None
    }
    fn background_service(&self) -> Option<BackgroundService> {
        orbist_trace::skip!("Default automation source has no macOS background service report");
        None
    }
    fn restart_fsevents(&self, _confirmed: bool) -> Result<String, String> {
        orbist_trace::skip!("Default automation source cannot restart macOS fseventsd");
        Err("fseventsd is only supported on macOS".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub tool: String,
    pub args: String,
    pub cost: String,
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    pub tokens: String,
    pub share: u8,
    pub message: String,
    pub calls: Vec<Call>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trace {
    pub key: String,
    pub provider: String,
    pub model: String,
    pub duration: String,
    pub input: String,
    pub output: String,
    pub turns: Vec<Turn>,
    pub done: Option<String>,
}

pub trait ObserveSource {
    fn build(&self) -> Build;
    fn observe_preference(&self) -> bool;
    fn traces(&self) -> Vec<Trace>;
    fn freeze_running(&self) -> bool {
        orbist_trace::skip!("Default freeze status for sources without live freeze recording");
        false
    }
    fn freeze_status(&self) -> String {
        orbist_trace::skip!("Default freeze summary for sources without live freeze recording");
        String::new()
    }
    fn start_freeze(&self) {
        orbist_trace::skip!("Default no-op freeze start for non-live sources");
    }
    fn stop_freeze(&self) {
        orbist_trace::skip!("Default no-op freeze stop for non-live sources");
    }
    fn corpus_status(&self) -> String {
        orbist_trace::skip!("Default corpus status for sources without live corpus export");
        String::new()
    }
    fn export_corpus(&self) {
        orbist_trace::skip!("Default no-op corpus export for non-live sources");
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneralToggle {
    pub on: bool,
    pub unsupported: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneralView {
    pub start_at_login: GeneralToggle,
    pub notify: GeneralToggle,
    pub show_in_dock: GeneralToggle,
    pub keep_files: bool,
    pub keep_days: u32,
    pub confirm_before_retry: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeneralChoice {
    StartAtLogin(bool),
    Notify(bool),
    ShowInDock(bool),
    KeepFiles(bool),
    KeepDays(u32),
    ConfirmBeforeRetry(bool),
}

pub const KEEP_DAYS: [u32; 4] = [1, 7, 30, 0];

pub trait GeneralSource {
    fn installed_desktop(&self) -> bool {
        orbist_trace::skip!("A preview cannot remove the installed desktop");
        false
    }
    fn dictation_folder(&self) -> Option<std::path::PathBuf> {
        orbist_trace::skip!("Fixture has no device vault");
        None
    }
    fn general(&self) -> GeneralView;
    fn set_general(&self, choice: GeneralChoice) -> Result<(), String>;
}

pub trait SettingsSources:
    AppearanceSource
    + GeneralSource
    + ProjectSource
    + DeviceSource
    + ModelSource
    + UsageSource
    + SecretSource
    + IntegrationSource
    + IntelligenceSource
    + PanelSource
    + RunbookSource
    + AutomationSource
    + ObserveSource
{
}

impl<T> SettingsSources for T where
    T: AppearanceSource
        + GeneralSource
        + ProjectSource
        + DeviceSource
        + ModelSource
        + UsageSource
        + SecretSource
        + IntegrationSource
        + IntelligenceSource
        + PanelSource
        + RunbookSource
        + AutomationSource
        + ObserveSource
{
}

fn panel(name: &str, right: bool, visibility: Visibility, note: Option<&str>) -> PanelEntry {
    PanelEntry {
        name: name.to_owned(),
        right,
        bottom: false,
        only: None,
        visibility,
        empty_note: note.map(str::to_owned),
    }
}

#[must_use]
pub fn default_panels() -> Vec<PanelEntry> {
    orbist_trace::skip!("Initial panel layout is static");
    vec![
        panel("Activity", false, Visibility::Collapsed, None),
        panel("Tasks", false, Visibility::Collapsed, None),
        panel(
            "Knowledge",
            false,
            Visibility::Collapsed,
            Some("Shows once there is knowledge"),
        ),
        panel("Automation", true, Visibility::Collapsed, None),
        PanelEntry {
            bottom: true,
            ..panel("Batches", true, Visibility::Collapsed, None)
        },
        panel("Crew", true, Visibility::Shown, None),
        PanelEntry {
            bottom: true,
            only: Some("2 projects".to_owned()),
            ..panel(
                "Standup notes",
                true,
                Visibility::Hidden,
                Some("Nothing to show right now"),
            )
        },
    ]
}

pub(crate) fn cycle_panel(panels: &mut [PanelEntry], name: &str) {
    for panel in panels.iter_mut().filter(|panel| panel.name == name) {
        panel.visibility = panel.visibility.next();
    }
}

pub(crate) fn move_panel(panels: &mut Vec<PanelEntry>, name: &str, right: bool, bottom: bool) {
    let Some(at) = panels.iter().position(|panel| panel.name == name) else {
        return;
    };
    let mut moved = panels.remove(at);
    moved.right = right;
    moved.bottom = bottom;
    panels.push(moved);
}

pub(crate) fn worker_exclusions(worker: &orbist_protocol::fleet::Worker, now_ms: u64) -> Vec<&str> {
    orbist_trace::skip!(
        "worker_exclusions is a pure decision or conversion and the caller records the outcome"
    );
    let mut reasons = Vec::new();
    if let Some(reason) = &worker.reason {
        reasons.push(reason.as_str());
    }
    if worker.observed_ms == 0
        || worker.observed_ms > now_ms
        || now_ms - worker.observed_ms > 15_000
    {
        reasons.push(tr!("Readings stale"));
    }
    if worker.mode == orbist_protocol::fleet::Participation::Paused {
        reasons.push(tr!("Paused"));
    }
    if worker.free_slots == 0 {
        reasons.push(tr!("No free slots"));
    }
    reasons
}

pub(crate) fn fleet_time() -> u64 {
    orbist_trace::skip!(
        "fleet_time is a pure decision or conversion and the caller records the outcome"
    );
    #[cfg(feature = "snapshot")]
    if let Some(fixed) = std::env::var("ORBIST_SNAPSHOT_TIME_MS")
        .ok()
        .and_then(|time| time.parse().ok())
    {
        return fixed;
    }
    jiff::Timestamp::now().as_millisecond().unsigned_abs()
}

#[cfg(test)]
mod readiness_tests {
    use super::*;

    #[test]
    fn project_readiness_reports_missing_resources_and_recovery_targets() {
        let ready = evaluate_project_readiness(true, 1, 2, &[], 0, None, false, 1, false);
        assert!(ready.ok);
        assert_eq!(ready.issues, Vec::new());

        let local_ready = evaluate_project_readiness(true, 0, 1, &[], 0, None, false, 0, true);
        assert!(local_ready.ok);

        let broken = evaluate_project_readiness(false, 0, 0, &[], 1, None, true, 0, false);
        assert!(!broken.ok);
        let targets: Vec<&str> = broken.issues.iter().map(|i| i.recovery_target).collect();
        assert_eq!(
            targets,
            ["folder", "repository", "accounts", "cap", "devices"]
        );

        let expired = vec!["Fake · Expired".to_owned()];
        let expired_check =
            evaluate_project_readiness(true, 1, 1, &expired, 0, None, false, 1, false);
        assert!(!expired_check.ok);
        assert_eq!(expired_check.issues.len(), 1);
        assert_eq!(
            expired_check.issues[0].kind,
            ProjectReadinessIssueKind::ExpiredCredentials {
                accounts: vec!["Fake · Expired".to_owned()],
            }
        );
        assert_eq!(expired_check.issues[0].recovery_target, "accounts");

        let no_workers = evaluate_project_readiness(true, 1, 1, &[], 0, None, false, 0, false);
        assert_eq!(no_workers.issues.len(), 1);
        assert_eq!(
            no_workers.issues[0].kind,
            ProjectReadinessIssueKind::NoEligibleComputer
        );
    }
}
