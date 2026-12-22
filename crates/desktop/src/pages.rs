use crate::flows::{Enrollment, Observe, Profile, Scale, Workload, observe_available};
use crate::locale::LOCALES;
use crate::sources::{
    APP_FONTS, AccountChange, Appearance, CODE_FONTS, DeviceAction, ModelSlot, ProjectChange,
    READING_FONTS, RuleChoice, RuleDraft, STYLES, SettingsSources, System1Config,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, strum_macros::AsRefStr)]
#[strum(serialize_all = "snake_case")]
pub enum SettingsTab {
    #[default]
    General,
    Appearance,
    Keyboard,
    Panels,
    Projects,
    ProjectPage(usize),
    Intelligence,
    Models,
    Routing,
    Limits,
    Usage,
    Runbooks,
    Automation,
    AutomationRule(usize),
    Integrations,
    Secrets,
    Devices,
    PersonalCloud,
    DeviceHealth(usize),
    MachineSetup(usize),
    Observe,
}

pub const PHONE_DIALOG: &str = "Add a phone";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crumb {
    Named(&'static str),
    Detail,
}

impl SettingsTab {
    #[must_use]
    pub const fn group(self) -> Self {
        orbist_trace::skip!("Pure page group lookup");
        match self {
            Self::PersonalCloud | Self::DeviceHealth(_) | Self::MachineSetup(_) => Self::Devices,
            Self::ProjectPage(_) => Self::Projects,
            Self::Models | Self::Routing | Self::Limits => Self::Intelligence,
            Self::AutomationRule(_) => Self::Automation,
            Self::General
            | Self::Appearance
            | Self::Keyboard
            | Self::Panels
            | Self::Projects
            | Self::Intelligence
            | Self::Usage
            | Self::Runbooks
            | Self::Automation
            | Self::Integrations
            | Self::Secrets
            | Self::Devices
            | Self::Observe => self,
        }
    }

    #[must_use]
    pub const fn crumb(self) -> Crumb {
        orbist_trace::skip!("Pure breadcrumb label lookup");
        match self {
            Self::General => Crumb::Named("General"),
            Self::Appearance => Crumb::Named("Appearance"),
            Self::Keyboard => Crumb::Named("Keyboard"),
            Self::Panels => Crumb::Named("Panels"),
            Self::Projects => Crumb::Named("Projects"),
            Self::Intelligence => Crumb::Named("Accounts"),
            Self::Models => Crumb::Named("Token optimization"),
            Self::Routing => Crumb::Named("Routing"),
            Self::Limits => Crumb::Named("Limits & safeguards"),
            Self::Usage => Crumb::Named("Usage & costs"),
            Self::Runbooks => Crumb::Named("Skills"),
            Self::Automation => Crumb::Named("Automation"),
            Self::Integrations => Crumb::Named("Integrations"),
            Self::Secrets => Crumb::Named("Secrets"),
            Self::Devices => Crumb::Named("Devices"),
            Self::PersonalCloud => Crumb::Named("Personal cloud"),
            Self::Observe => Crumb::Named("Observe"),
            Self::ProjectPage(_)
            | Self::AutomationRule(_)
            | Self::DeviceHealth(_)
            | Self::MachineSetup(_) => Crumb::Detail,
        }
    }

    #[must_use]
    pub fn path(self) -> Vec<(Crumb, Self)> {
        orbist_trace::skip!("Pure navigation path derived from the page group");
        let section = self.group();
        let group_crumb = if section == Self::Intelligence && self != section {
            Crumb::Named("Intelligence")
        } else {
            section.crumb()
        };
        let mut path = vec![
            (Crumb::Named("Settings"), Self::General),
            (group_crumb, section),
        ];
        if self != section {
            path.push((self.crumb(), self));
        }
        path
    }

    #[must_use]
    pub fn parent(self) -> Option<Self> {
        orbist_trace::skip!("Pure navigation lookup used by the Escape key");
        let path = self.path();
        if path.len() > 2 {
            path.iter().rev().nth(1).map(|(_, tab)| *tab)
        } else {
            None
        }
    }

    #[must_use]
    pub const fn children(self) -> &'static [Self] {
        orbist_trace::skip!("Pure list of fixed child pages");
        match self {
            Self::Devices => &[Self::PersonalCloud],
            Self::Intelligence => &[Self::Models, Self::Routing, Self::Limits],
            _ => &[],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    ReducedMotion,
    CrewModelNames,
    SideBySide,
    KeepMaximized,
    PauseWhenAway,
    NoticeSound,
    GroupCrew,
    Mute,
    Music,
}

#[derive(Clone, Debug, PartialEq, Eq, strum_macros::AsRefStr)]
#[strum(serialize_all = "snake_case")]
pub enum Intent {
    Update(crate::updates::Action),
    Open(SettingsTab),
    Cloud(crate::cloud::Action),
    ReviewConfiguration(String, crate::configuration::Operation),
    Configuration(String, crate::configuration::Operation),
    Theme(usize),
    CustomTheme(String),
    OpenThemeBuilder(Option<String>),
    CloseThemeBuilder,
    ToggleThemeBase,
    SaveCustomTheme,
    RenameCustomTheme(String),
    DuplicateCustomTheme(String),
    DeleteCustomTheme(String),
    OpenThemesFolder,
    AskEditTheme,
    ResetAppearance,
    CardSize(usize),
    NextFont(usize),
    NextStyle,
    NextLanguage,
    Ask(String),
    NeedsAccount,
    SignIn(crate::sources::SignIn),
    ReadCode(String, gpui::Entity<gpui_component::input::InputState>),
    OpenSignInUrl(String),
    CopySignIn(String),
    Size(u16),
    Toggle(Flag),
    Wash(i8),
    Volume(i8),
    SaveProjectDefaults(bool),
    AddProject,
    Close,
    Project(usize, ProjectChange),
    SetCap(usize),
    RenameProject(usize),
    TagProject(usize),
    WorkspaceCreate,
    WorkspaceSwitch(String),
    AddRepository(usize),
    RemoveRepository(usize, usize),
    MoveRepository(usize, usize),
    SelectRepository(usize, usize),
    SaveSpecPath(usize),
    SaveInstructions(usize),
    CheckDrift(usize),
    ApproveSuggestion {
        project: u64,
        kind: String,
        subject: String,
        personal: bool,
        receipt: String,
    },
    DismissSuggestion {
        project: u64,
        kind: String,
        subject: String,
    },
    UndoPreference(String),
    PromotePreference(String),
    Appearance(usize, [u8; 2]),
    Delivery(usize, usize),
    Autonomy(usize, usize),
    Preset(Workload),
    EditLimit(
        Option<String>,
        &'static str,
        gpui::Entity<gpui_component::input::InputState>,
    ),
    Limit(Option<String>, &'static str, String),
    Discover,
    DecideDesktop(orbist_protocol::DesktopRequest, bool),
    InvitePhone,
    RevokeInvites,
    CopyInvite(String),
    SelectDiscovered(String),
    ManualPairing(
        gpui::Entity<gpui_component::input::InputState>,
        gpui::Entity<gpui_component::input::InputState>,
    ),
    ConfirmManualPairing(String, String),
    Choose(Profile),
    Authorize,
    CancelPairing,
    Revoke,
    PromptRemoveDevice(String),
    ConfirmRemoveDevice(String),
    CancelRemoveDevice,
    RetryMachineSettings(String),
    ResolveSettingConflict {
        node: String,
        key: String,
        keep_ours: bool,
    },
    PreviewImportHome,
    ImportHome,
    ClearImportPreview,
    ImportLocal(bool),
    ToggleImportAck,
    RetryMove,
    CancelHomeMove(String),
    PromptTakeover,
    ConfirmTakeover,
    CancelTakeover,
    PlannedTakeover(String),
    Device(String, DeviceAction),
    RenameDevice(String, gpui::Entity<gpui_component::input::InputState>),
    AddressDevice(String, gpui::Entity<gpui_component::input::InputState>),
    EndConnection(String),
    ProviderMode(String, bool),
    ClaudePolling(bool, u64),
    RefreshAccount(String),
    ReconnectAccount(String),
    InspectModels(String),
    CheckCliVersions,
    UpdateCli(String, String),
    CancelCliUpdate(String, String),
    RecheckCli(String, String),
    RoutingMode(usize),
    RunLimits(Box<orbist_engine::execution::limits::Limits>),
    Menu(String),
    ToggleDeviceDetails,
    Model(ModelSlot, String),
    Reasoning(ModelSlot, usize),
    Summarize(usize),
    System1(System1Config),
    System1SetupProvider(crate::sources::System1ProviderOption),
    System1SaveAndEnable,
    System1CancelSetup,
    System1TestConnection,
    SampleTask(String),
    EditBudget,
    CancelBudget,
    SaveBudget,
    ClearBudget,
    SimKind(usize),
    SimLevel(usize),
    SimStage(usize),
    RunSimulation,
    PromoteRoute(String),
    Fleet(orbist_protocol::fleet::Action),
    Reporting(bool),
    ApproveReporting,
    DeclineReporting,
    StartFreeze,
    StopFreeze,
    ExportCorpus,
    Refresh,
    EditAccount(String, orbist_protocol::local::AccountSetting),
    SaveAccount,
    CancelAccount,
    Account(String, AccountChange),
    PromptDisconnect(String),
    ConfirmDisconnect(String),
    CancelDisconnect,
    Login {
        mode: String,
        account: Option<String>,
    },
    Period(u16),
    ShowCost(bool),
    SavingsSource(usize),
    UsageWork(usize),
    UsageAccount(usize),
    UsageModelFilter(usize),
    UsageComputer(usize),
    UsageTask(Option<usize>),
    SortByCost(bool),
    UsageModel(usize),
    MoreTasks,
    RevokeAlways(String),
    EndAccess(String, String),
    SetAction(String, String, bool),
    EditMcp(String),
    SaveMcp,
    Policy(String, String, bool),
    RunMcp(String, String, bool),
    ConfirmMcp,
    CheckIntegration(String),
    RemoveIntegration(String),
    CopySecret(String),
    SaveSecret,
    ReplaceSecret(String, String),
    CheckKeyring,
    DeleteHistory,
    ExportHistory,
    RunHeavy(gpui::Entity<gpui_component::input::InputState>),
    HeavyRun(String),
    HeavyStop,
    ReviewHistory(bool),
    CheckSecret(String),
    CustomEndpoint(Option<&'static str>),
    ConnectEndpoint,
    Pause(String, bool),
    ShowCommand(String),
    ShowActions(String),
    CyclePanel(String),
    MovePanel(String, bool, bool),
    RemovePanel(String),
    ResetPanels,
    CopyRunbook(String),
    ToggleRunbook(String),
    ViewSkill(String),
    CloseSkillView,
    NewSkill,
    EditSkill(String),
    ReloadSkill(String),
    CancelSkillEdit,
    SaveSkill,
    SkillScope(u64),
    PromptDeleteSkill,
    ConfirmDeleteSkill(u64, String),
    CancelDeleteSkill,
    ToggleSkill(u64, String, bool),
    ValidateSkill,
    PreviewSkill,
    OpenSkillsFolder,
    ValidateProject(usize),
    ProjectRecovery(usize, &'static str),
    ApproveProposal,
    ApproveWording(String),
    DismissProposal,
    CreateRule,
    NewRuleDraft,
    BackFromRuleDraft,
    DiscardRuleDraft,
    KeepRuleDraft,
    SaveRuleDraft,
    SetRuleAuto(usize, bool),
    SetRulePlacement(usize, orbist_engine::desktop::RulePlacement, bool),
    SimulateRule(usize),
    RetryRuleRun(usize, String),
    PauseRule(usize, bool),
    PauseAll,
    ResumeAll,
    SetRule(usize, RuleChoice),
    RuleTab(usize),
    PreviewRule(usize),
    SaveRule(usize),
    TurnOn(usize),
    Store(usize, RuleDraft),
    ShowPreview(String),
    DeleteRule(usize),
    CheckProcess(String),
    RemoveProcess(String),
    PromptFsevents,
    ConfirmFsevents,
    CancelFsevents,
    Approve(usize, String),
    Watch(String, usize),
    PauseWatching,
    General(crate::sources::GeneralChoice),
    PromptPurge,
    ConfirmPurge,
    PromptReset,
    ConfirmReset,
    PromptRemoval(bool),
    ConfirmRemoval(bool),
    CancelDestructive,
    ToggleRecoveryGuide,
    MediaForm(Option<orbist_protocol::MediaKind>),
    SaveSearchService,
    ConfigureSearchService {
        name: String,
        endpoint: String,
        api_key: Option<String>,
    },
    WithdrawMedia(orbist_protocol::MediaKind),
}

pub const RESET_SCOPES: [&str; 6] = [
    "engine",
    "attempts",
    "requests",
    "approvals",
    "effects",
    "checkpoints",
];

pub const RESET_SCOPES_TEXT: &str = "engine, attempts, requests, approvals, effects, checkpoints";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DestructivePrompt {
    Purge { preview: Option<usize> },
    Reset,
    Removal(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakeoverPrompt {
    Hidden,
    Confirm,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub(crate) struct ImportPreview {
    pub warning: String,
    pub files: Vec<String>,
    pub profiles: Vec<String>,
    pub tools: std::collections::BTreeMap<String, String>,
    pub omitted: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct HomeImport {
    pub source: String,
    pub destination: String,
    pub local: bool,
    pub preview: Option<ImportPreview>,
    pub acknowledged: bool,
    pub result: Option<Result<String, String>>,
}

impl HomeImport {
    pub fn clear(&mut self) {
        orbist_trace::skip!("Discard the review without recording private import data");
        self.preview = None;
        self.acknowledged = false;
        self.result = None;
    }

    pub fn ready(&self) -> bool {
        orbist_trace::skip!("Read-only import eligibility check");
        self.preview.is_some() && (!self.local || self.acknowledged)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct System1Setup {
    pub machine: String,
    pub project: Option<String>,
    pub revision: u64,
    pub provider: crate::sources::System1ProviderOption,
    pub pending_config: System1Config,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct PageState {
    pub(crate) import: HomeImport,
    pub settings_error: Option<String>,
    pub history_confirmation: Option<bool>,
    pub account_edit: Option<(String, orbist_protocol::local::AccountSetting)>,
    pub confirm_disconnect: Option<String>,
    pub custom_endpoint: bool,
    pub pi_provider: Option<&'static str>,
    pub vault_notice: Option<String>,
    pub sample_task: Option<(String, Option<orbist_system1::TaskSample>)>,
    pub budget_editing: bool,
    pub budget_error: Option<String>,
    pub system1_setup: Option<System1Setup>,
    pub system1_test: Option<String>,
    pub route_sim: Option<crate::sources::RouteSimulationView>,
    pub route_sim_kind: usize,
    pub route_sim_level: usize,
    pub route_sim_stage: usize,
    pub route_sim_error: Option<String>,
    pub tab: SettingsTab,
    pub cloud: crate::cloud::State,
    pub period: u16,
    pub pending_mcp: Option<(String, String, serde_json::Value)>,
    pub mcp_result: Option<String>,
    pub shown_command: Option<String>,
    pub shown_actions: Option<String>,
    pub shown_models: Option<String>,
    pub observe: Observe,
    pub menu: Option<String>,
    pub confirming_retry: bool,
    pub confirming_discard: bool,
    pub takeover: TakeoverPrompt,
    pub confirming_fsevents: bool,
    pub recovery_guide: bool,
    pub media_form: Option<orbist_protocol::MediaKind>,
    pub destructive: Option<DestructivePrompt>,
    pub usage: UsageView,
    pub rule: RuleView,
    pub showing_device_details: bool,
    pub confirming_remove_device: Option<String>,
    pub selected_discovered: Option<String>,
    pub manual_pairing: Option<(String, String)>,
    pub skill: SkillView,
    pub validated_project: Option<usize>,
    pub draft_project: Option<usize>,
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Default)]
pub struct SkillEditor {
    pub is_new: bool,
    pub project: u64,
    pub original_slug: Option<String>,
    pub loaded_name: String,
    pub enabled: bool,
    pub confirm_delete: bool,
    pub disk_hash: Option<String>,
    pub changed_on_disk: bool,
}

#[derive(Clone, Debug)]
pub struct SkillNotice {
    pub message: String,
    pub is_error: bool,
    pub action_label: Option<String>,
    pub action_slug: Option<String>,
    pub open_editor: bool,
    pub reload: bool,
}

#[derive(Clone, Debug)]
pub struct SkillTestResult {
    pub slug: String,
    pub name: String,
    pub ok: bool,
    pub summary: String,
    pub failed_step: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct SkillView {
    pub viewing: Option<String>,
    pub editing: Option<SkillEditor>,
    pub notice: Option<SkillNotice>,
    pub highlight: Option<String>,
    pub last_preview: Option<orbist_engine::work::SkillPreview>,
    pub last_validation: Option<orbist_engine::work::SkillValidation>,
    pub recent_results: Vec<SkillTestResult>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DraftPhase {
    #[default]
    Editing,
    ConfirmDiscard,
    Saving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftExit {
    Open(SettingsTab),
    CloseSettings,
    Quit,
}

#[derive(Clone, Debug, Default)]
pub struct RuleDraftState {
    pub request_id: String,
    pub project_id: Option<u64>,
    pub phase: DraftPhase,
    pub dirty: bool,
    pub pending_exit: Option<DraftExit>,
    pub error: Option<String>,
    pub what_error: Option<String>,
    pub project: String,
    pub frequency: String,
    pub zone: String,
    pub zone_fallback: bool,
    pub placement: orbist_engine::desktop::RulePlacement,
    pub fallback_to_auto: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RuleView {
    pub tab: usize,
    pub preview: Option<String>,
    pub simulation: Option<orbist_engine::desktop::RuleSimulation>,
    pub draft: Option<RuleDraftState>,
    pub notice: Option<String>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct UsageView {
    pub dollars: bool,
    pub savings_source: usize,
    pub work: usize,
    pub account: usize,
    pub model_filter: usize,
    pub computer: usize,
    pub selected_task: Option<usize>,
    pub costliest: bool,
    pub model: usize,
    pub all: bool,
}

impl PageState {
    pub(crate) fn open(&mut self, tab: SettingsTab, sources: &dyn SettingsSources) {
        self.history_confirmation = None;
        self.account_edit = None;
        self.confirm_disconnect = None;
        self.shown_models = None;
        self.custom_endpoint = false;
        self.vault_notice = None;
        self.budget_editing = false;
        self.budget_error = None;
        self.system1_setup = None;
        self.system1_test = None;
        self.route_sim = None;
        self.route_sim_error = None;
        orbist_trace::skip!(
            "PageState::open is a storage helper and its caller records the resulting transition"
        );
        self.pending_mcp = None;
        self.mcp_result = None;
        self.tab = tab;
        self.settings_error = None;
        self.confirming_fsevents = false;
        self.confirming_remove_device = None;
        self.media_form = None;
        self.rule = RuleView::default();
        self.skill.viewing = None;
        if let Some(editing) = &mut self.skill.editing {
            editing.confirm_delete = false;
        }
        self.cloud.open(tab, sources);
    }
}
impl Default for PageState {
    fn default() -> Self {
        orbist_trace::skip!(
            "<PageState as Default>::default only builds an in-memory value and no transition happens"
        );
        Self {
            tab: SettingsTab::General,
            import: HomeImport::default(),
            settings_error: None,
            history_confirmation: None,
            account_edit: None,
            confirm_disconnect: None,
            custom_endpoint: false,
            pi_provider: None,
            vault_notice: None,
            sample_task: None,
            budget_editing: false,
            budget_error: None,
            system1_setup: None,
            system1_test: None,
            route_sim: None,
            route_sim_kind: 0,
            route_sim_level: 1,
            route_sim_stage: 1,
            route_sim_error: None,
            cloud: crate::cloud::State::default(),
            period: 30,
            pending_mcp: None,
            mcp_result: None,
            shown_command: None,
            shown_actions: None,
            shown_models: None,
            observe: Observe::default(),
            menu: None,
            confirming_retry: false,
            confirming_discard: false,
            takeover: TakeoverPrompt::Hidden,
            confirming_fsevents: false,
            recovery_guide: false,
            media_form: None,
            destructive: None,
            usage: UsageView::default(),
            rule: RuleView::default(),
            showing_device_details: false,
            confirming_remove_device: None,
            selected_discovered: None,
            manual_pairing: None,
            skill: SkillView::default(),
            validated_project: None,
            draft_project: None,
        }
    }
}

#[must_use]
pub fn observe_shown(sources: &dyn SettingsSources) -> bool {
    observe_available(sources.build(), sources.observe_preference())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    Size(Scale),
    ReduceMotion(bool),
}

fn step(value: u8, delta: i8) -> u8 {
    value.saturating_add_signed(delta).min(100)
}

fn change(sources: &dyn SettingsSources, edit: impl FnOnce(&mut Appearance)) {
    let mut appearance = sources.appearance();
    edit(&mut appearance);
    sources.set_appearance(appearance);
}

fn toggle(sources: &dyn SettingsSources, flag: Flag) -> Effect {
    let mut voice = sources.voice();
    match flag {
        Flag::Mute => voice.muted = !voice.muted,
        Flag::Music => voice.music = !voice.music,
        _ => {}
    }
    sources.set_voice(voice);
    change(sources, |appearance| match flag {
        Flag::ReducedMotion => appearance.reduced_motion = !appearance.reduced_motion,
        Flag::CrewModelNames => appearance.crew_model_names = !appearance.crew_model_names,
        Flag::SideBySide => appearance.side_by_side = !appearance.side_by_side,
        Flag::KeepMaximized => appearance.keep_maximized = !appearance.keep_maximized,
        Flag::PauseWhenAway => appearance.pause_when_away = !appearance.pause_when_away,
        Flag::NoticeSound => appearance.notice_sound = !appearance.notice_sound,
        Flag::GroupCrew => appearance.group_crew = !appearance.group_crew,
        Flag::Mute | Flag::Music => {}
    });
    if flag == Flag::ReducedMotion {
        Effect::ReduceMotion(sources.appearance().reduced_motion)
    } else {
        Effect::None
    }
}

fn pairing(sources: &dyn SettingsSources, edit: impl FnOnce(&mut Enrollment)) {
    if let Some(mut enrollment) = sources.devices().enrollment {
        edit(&mut enrollment);
        sources.set_enrollment(Some(enrollment));
    }
}

fn watch(sources: &dyn SettingsSources, state: &mut PageState, key: &str, index: usize) {
    state.observe.paused = false;
    state.observe.switch(key, index);
    if let Some(trace) = sources.traces().into_iter().find(|trace| trace.key == key) {
        for (sequence, turn) in (1_u64..).zip(trace.turns) {
            let line = turn.message;
            state.observe.apply(key, sequence, &line);
        }
    }
}

fn command(intent: &Intent, sources: &dyn SettingsSources) {
    orbist_trace::skip!("Maps a page command to a page-state change with no side effect");
    match intent {
        Intent::RoutingMode(mode) => sources.set_routing_mode(*mode),
        Intent::Model(slot, model) => sources.set_model(*slot, model),
        Intent::Reasoning(slot, reasoning) => sources.set_reasoning(*slot, *reasoning),
        Intent::Summarize(choice) => sources.set_summarize(*choice),
        Intent::Reporting(on) => sources.set_reporting(*on),
        Intent::RevokeAlways(id) => sources.revoke_always(id),
        Intent::ApproveReporting => sources.approve_reporting(),
        Intent::DeclineReporting => sources.decline_reporting(),
        Intent::StartFreeze => sources.start_freeze(),
        Intent::StopFreeze => sources.stop_freeze(),
        Intent::ExportCorpus => sources.export_corpus(),
        Intent::SetAction(name, action, on) => sources.set_action(name, action, *on),
        Intent::CheckIntegration(name) => sources.check_integration(name),
        Intent::RemoveIntegration(name) => sources.remove_integration(name),
        Intent::CheckKeyring => sources.check_keyring(),

        Intent::Pause(name, paused) => sources.set_paused(name, *paused),
        Intent::CyclePanel(name) => sources.cycle_panel(name),
        Intent::ResetPanels => sources.reset_panels(),
        Intent::MovePanel(name, right, bottom) => sources.move_panel(name, *right, *bottom),
        Intent::RemovePanel(name) => sources.remove_panel(name),
        Intent::CopyRunbook(name) => sources.copy_runbook(name),
        Intent::ToggleRunbook(name) => sources.toggle_runbook(name),
        Intent::Approve(rule, declared) => {
            let _exact = sources.approve(*rule, declared);
        }
        Intent::ApproveProposal => sources.approve_proposal(None),
        Intent::ApproveWording(wording) => sources.approve_proposal(Some(wording)),
        Intent::DismissProposal => sources.dismiss_proposal(),
        Intent::CreateRule => sources.create_rule(),
        Intent::PauseRule(index, paused) => sources.pause_rule(*index, *paused),
        Intent::PauseAll => sources.pause_all(),
        Intent::ResumeAll => sources.resume_all(),
        _ => {}
    }
}

fn view(intent: &Intent, state: &mut PageState) {
    orbist_trace::skip!(
        "Updates local settings view filters and disclosures without mutating saved data"
    );
    match intent {
        Intent::Period(days) => state.period = *days,
        Intent::ShowCost(cost) => state.usage.dollars = *cost,
        Intent::SavingsSource(source) => state.usage.savings_source = *source,
        Intent::UsageWork(work) => {
            state.usage.work = *work;
            state.usage.model = 0;
            state.usage.selected_task = None;
        }
        Intent::UsageAccount(account) => {
            state.usage.account = *account;
            state.usage.model = 0;
            state.usage.selected_task = None;
        }
        Intent::UsageModelFilter(model) => {
            state.usage.model_filter = *model;
            state.usage.model = 0;
            state.usage.selected_task = None;
        }
        Intent::UsageComputer(computer) => {
            state.usage.computer = *computer;
            state.usage.model = 0;
            state.usage.selected_task = None;
        }
        Intent::UsageTask(task) => state.usage.selected_task = *task,
        Intent::SortByCost(cost) => state.usage.costliest = *cost,
        Intent::UsageModel(model) => state.usage.model = *model,
        Intent::MoreTasks => state.usage.all = !state.usage.all,
        Intent::ShowCommand(name) => {
            state.shown_command = match state.shown_command.take() {
                Some(shown) if shown == *name => None,
                _ => Some(name.clone()),
            };
        }
        Intent::ShowActions(name) => {
            state.shown_actions = match state.shown_actions.take() {
                Some(shown) if shown == *name => None,
                _ => Some(name.clone()),
            };
        }
        _ => {}
    }
}

fn look(intent: &Intent, sources: &dyn SettingsSources) -> Effect {
    orbist_trace::skip!("Appearance choices trace where the setting is applied");
    match intent {
        Intent::Theme(theme) => change(sources, |appearance| {
            appearance.theme = *theme;
            appearance.custom_theme = None;
        }),
        Intent::CustomTheme(slug) => change(sources, |appearance| {
            appearance.custom_theme = Some(slug.clone());
        }),
        Intent::ResetAppearance => change(sources, crate::sources::Appearance::reset_display),
        Intent::CardSize(size) => change(sources, |appearance| appearance.card_size = *size),
        Intent::NextFont(slot) => change(sources, |appearance| match slot {
            0 => appearance.app_font = (appearance.app_font + 1) % APP_FONTS.len(),
            1 => appearance.reading_font = (appearance.reading_font + 1) % READING_FONTS.len(),
            _ => appearance.code_font = (appearance.code_font + 1) % CODE_FONTS.len(),
        }),
        Intent::NextStyle => change(sources, |appearance| {
            appearance.style = (appearance.style + 1) % STYLES.len();
        }),
        Intent::NextLanguage => change(sources, |appearance| {
            let next = LOCALES
                .iter()
                .position(|(name, _)| *name == appearance.language)
                .map_or(0, |at| (at + 1) % LOCALES.len());
            LOCALES
                .get(next)
                .map_or("English", |&(name, _)| name)
                .clone_into(&mut appearance.language);
            crate::locale::choose(&appearance.language);
        }),
        Intent::Size(size) => {
            change(sources, |appearance| appearance.scale = *size);
            return Effect::Size(Scale::clamped(*size));
        }
        Intent::Toggle(flag) => return toggle(sources, *flag),
        Intent::Wash(delta) => change(sources, |appearance| {
            appearance.wash = step(appearance.wash, *delta);
        }),
        Intent::Volume(delta) => {
            change(sources, |appearance| {
                appearance.volume = step(appearance.volume, *delta);
            });
            let mut voice = sources.voice();
            voice.volume = sources.appearance().volume;
            sources.set_voice(voice);
        }
        _ => {}
    }
    Effect::None
}

fn toggle_menu(intent: &Intent, state: &mut PageState) {
    orbist_trace::skip!("Menu state toggle; the caller records the intent");
    state.menu = match intent {
        Intent::Menu(name) => state
            .menu
            .take()
            .filter(|open| open == name)
            .map_or_else(|| Some(name.clone()), |_| None),
        Intent::ReplaceSecret(..) if state.settings_error.is_some() => state.menu.take(),
        Intent::CopyInvite(_) if state.menu.as_deref() == Some(PHONE_DIALOG) => state.menu.take(),
        _ => None,
    };
}

fn change_project(
    sources: &dyn SettingsSources,
    state: &mut PageState,
    project: usize,
    change: &ProjectChange,
) {
    orbist_trace::skip!("The project change is recorded by the settings source");
    sources.change_project(project, change);
    if *change == ProjectChange::Remove {
        state.tab = SettingsTab::Projects;
    }
}

#[allow(clippy::too_many_lines)]
pub fn apply(intent: &Intent, sources: &dyn SettingsSources, state: &mut PageState) -> Effect {
    orbist_trace::skip!("Pure page-state reducer for view navigation");
    toggle_menu(intent, state);
    if matches!(
        intent,
        Intent::Model(..)
            | Intent::Reasoning(..)
            | Intent::RoutingMode(_)
            | Intent::SimKind(_)
            | Intent::SimStage(_)
            | Intent::SimLevel(_)
            | Intent::RunSimulation
            | Intent::PromoteRoute(_)
    ) {
        state.route_sim = None;
        state.route_sim_error = None;
    }
    match intent {
        Intent::Fleet(action) => state.settings_error = sources.fleet_action(action).err(),
        Intent::System1(config) => {
            state.system1_test = None;
            if config.enabled {
                let board = sources.models();
                if let Some(snapshot) = &board.system1
                    && !snapshot
                        .pending
                        .as_ref()
                        .unwrap_or(&snapshot.effective)
                        .enabled
                    && !board.eligible_providers().any(|p| p.token_present)
                {
                    let Some(provider) = board.eligible_providers().next() else {
                        state.settings_error = Some(tr!("Configure a provider in system1-providers.json on this computer first.").to_owned());
                        return Effect::None;
                    };
                    state.system1_setup = Some(System1Setup {
                        machine: snapshot.machine.clone(),
                        project: snapshot.project.clone(),
                        revision: snapshot.revision,
                        provider: provider.clone(),
                        pending_config: config.clone(),
                        error: None,
                    });
                    state.settings_error = None;
                    return Effect::None;
                }
            }
            if !config.enabled && state.system1_setup.is_some() {
                state.system1_setup = None;
                state.settings_error = None;
                return Effect::None;
            }
            state.settings_error = sources.edit_system1(config).err();
            if state.settings_error.is_none() {
                state.system1_setup = None;
            }
        }
        Intent::System1SetupProvider(provider) => {
            if let Some(setup) = &mut state.system1_setup {
                setup.provider.clone_from(provider);
                setup.error = None;
            }
        }
        Intent::System1CancelSetup => {
            state.system1_setup = None;
            state.settings_error = None;
        }
        Intent::System1TestConnection => {
            state.system1_test = Some(sources.test_system1_local().unwrap_or_else(|error| error));
        }
        Intent::SimKind(index) => {
            state.route_sim_kind = *index;
            state.route_sim_error = None;
        }
        Intent::SimLevel(index) => {
            state.route_sim_level = *index;
            state.route_sim_error = None;
        }
        Intent::SimStage(index) => {
            state.route_sim_stage = *index;
            state.route_sim_error = None;
        }
        Intent::PromoteRoute(account) => {
            state.settings_error = sources.promote_route(account).err();
        }
        Intent::RunSimulation => {
            let kind = crate::sources::SIM_KINDS
                .get(state.route_sim_kind)
                .copied()
                .unwrap_or("Build");
            let level = crate::sources::LEVELS
                .get(state.route_sim_level)
                .copied()
                .unwrap_or("Medium");
            let sim_stage = crate::sources::SIM_STAGES
                .get(state.route_sim_stage)
                .copied()
                .unwrap_or("Build");
            match sources.simulate_route(kind, level, sim_stage) {
                Ok(sim) => {
                    state.route_sim = Some(sim);
                    state.route_sim_error = None;
                }
                Err(error) => {
                    state.route_sim_error = Some(error);
                }
            }
        }
        Intent::SampleTask(task) => {
            state.sample_task = Some((task.clone(), sources.sample_tokens(task)));
        }
        Intent::EditBudget => {
            state.budget_editing = true;
            state.budget_error = None;
        }
        Intent::CancelBudget => {
            state.budget_editing = false;
            state.budget_error = None;
        }
        Intent::ClearBudget => match sources.set_budget("") {
            Ok(()) => {
                state.budget_editing = false;
                state.budget_error = None;
            }
            Err(error) => state.budget_error = Some(error),
        },
        Intent::Cloud(action) => state.cloud.apply(action, sources),
        Intent::Open(tab) => state.open(*tab, sources),
        Intent::Theme(..)
        | Intent::CustomTheme(..)
        | Intent::ResetAppearance
        | Intent::CardSize(..)
        | Intent::NextFont(..)
        | Intent::NextStyle
        | Intent::NextLanguage
        | Intent::Size(..)
        | Intent::Toggle(..)
        | Intent::Wash(..)
        | Intent::Volume(..) => return look(intent, sources),
        Intent::Project(project, change) => change_project(sources, state, *project, change),
        Intent::Appearance(index, pair) => sources.set_project_appearance(*index, *pair),
        Intent::Delivery(project, delivery) => sources.set_delivery(*project, *delivery),
        Intent::Autonomy(project, autonomy) => sources.set_autonomy(*project, *autonomy),
        Intent::Limit(node, key, value) => {
            state.settings_error = sources.set_limit(node.clone(), key, value).err();
        }
        Intent::Preset(preset) => sources.set_preset(*preset),
        Intent::Discover => {
            state.settings_error = sources.discover_devices().err();
        }
        Intent::DecideDesktop(request, allow) => sources.decide_desktop(request, *allow),
        Intent::InvitePhone => {
            sources.invite_phone();
            state.menu = Some(PHONE_DIALOG.to_owned());
        }
        Intent::RevokeInvites => sources.revoke_invites(),
        Intent::ToggleDeviceDetails => state.showing_device_details = !state.showing_device_details,
        Intent::PromptRemoveDevice(key) => {
            let devices = sources.devices().devices;
            if let Some(index) = devices
                .iter()
                .position(|d| d.node.as_ref().map_or(&d.name, |n| &n.0) == key)
            {
                state.open(SettingsTab::DeviceHealth(index), sources);
                if !devices[index].phone {
                    state.settings_error = sources
                        .fleet_action(&orbist_protocol::fleet::Action::PreviewRetirement {
                            worker: orbist_protocol::NodeKey(key.clone()),
                        })
                        .err();
                }
                if state.settings_error.is_none() {
                    state.confirming_remove_device = Some(key.clone());
                }
            }
        }
        Intent::CancelRemoveDevice => {
            if let Some(key) = state.confirming_remove_device.take()
                && sources.fleet().proposals.iter().any(|p| p.id == key)
            {
                state.settings_error = sources
                    .fleet_action(&orbist_protocol::fleet::Action::Cancel { id: key })
                    .err();
            }
        }
        Intent::ConfirmRemoveDevice(key) => {
            if state.confirming_remove_device.as_ref() == Some(key)
                && let SettingsTab::DeviceHealth(index) = state.tab
                && let Some(d) = sources.devices().devices.get(index)
                && d.node.as_ref().map_or(&d.name, |n| &n.0) == key
            {
                if d.phone {
                    state.settings_error = sources
                        .remove_phone(&d.name)
                        .err()
                        .map(|err| err.message_key().to_owned());
                } else if let Some(proposal) = sources.fleet().proposals.iter().find(|p| !p.blocked && matches!(&p.action, orbist_protocol::fleet::Action::Retire {worker} if worker.0 == *key)) {
                    state.settings_error = sources.fleet_action(&proposal.action).err();
                } else {
                    return Effect::None;
                }
                if state.settings_error.is_none() {
                    state.open(SettingsTab::Devices, sources);
                }
            }
        }
        Intent::SelectDiscovered(id) => {
            state.selected_discovered = Some(id.clone());
            state.manual_pairing = None;
            state.settings_error = None;
        }
        Intent::ConfirmManualPairing(address, fingerprint) => {
            let addr = address.trim();
            let fp = fingerprint.trim();
            if addr.is_empty() || !orbist_policy::pairing::is_valid_node_key(fp) {
                state.manual_pairing = None;
                state.settings_error =
                    Some(tr!("Enter both an address and a valid fingerprint.").to_owned());
                return Effect::None;
            }
            state.selected_discovered = None;
            state.manual_pairing = Some((addr.to_owned(), fp.to_owned()));
            state.settings_error = None;
        }
        Intent::Choose(profile) => pairing(sources, |enrollment| enrollment.request(*profile)),
        Intent::Authorize => {
            let board = sources.devices();
            let Some(profile) = board.enrollment.and_then(|item| item.chosen) else {
                return Effect::None;
            };
            let target = if let Some((addr, fp)) = &state.manual_pairing {
                Ok((addr.as_str(), Some(addr.as_str()), fp.as_str()))
            } else {
                match choose_discovered(&board.discovered, state.selected_discovered.as_deref()) {
                    Ok(Some(candidate)) => Ok((
                        candidate.name.as_str(),
                        Some(candidate.address.as_str()),
                        candidate.fingerprint.as_str(),
                    )),
                    Ok(None) | Err(_) => Err(tr!("Confirm the fingerprint on the other computer.")),
                }
            };
            match target {
                Ok((name, addr, fp)) => {
                    if let Err(err) =
                        sources.authorize_pairing(name, profile.into(), addr, Some(fp))
                    {
                        state.settings_error = Some(pairing_reason_text(&err));
                        return Effect::None;
                    }
                    state.settings_error = None;
                }
                Err(reason) => {
                    state.settings_error = Some(reason.to_owned());
                }
            }
        }
        Intent::CancelPairing => {
            if let Some(pair) = sources.devices().pairing
                && let Err(err) = sources.cancel_pairing(&pair.offer_id)
            {
                state.settings_error = Some(pairing_reason_text(&err).clone());
            }
            state.selected_discovered = None;
            state.manual_pairing = None;
            pairing(sources, Enrollment::cancel);
        }
        Intent::Revoke => {
            if let Some(pair) = sources.devices().pairing
                && let Err(err) = sources.revoke_pairing(&pair.device_name)
            {
                state.settings_error = Some(pairing_reason_text(&err).clone());
            }
            state.selected_discovered = None;
            state.manual_pairing = None;
            pairing(sources, Enrollment::revoke);
        }
        Intent::RetryMachineSettings(node) => {
            state.settings_error = sources.retry_machine_settings(node).err();
        }
        Intent::ResolveSettingConflict {
            node,
            key,
            keep_ours,
        } => {
            state.settings_error = sources
                .resolve_setting_conflict(node, key, *keep_ours)
                .err();
        }
        Intent::ClearImportPreview => state.import.clear(),
        Intent::ImportLocal(local) => {
            if state.import.local != *local {
                state.import.clear();
                state.import.local = *local;
            }
        }
        Intent::ToggleImportAck => {
            if state.import.local && state.import.preview.is_some() {
                state.import.acknowledged = !state.import.acknowledged;
            }
        }
        Intent::PreviewImportHome => {
            let import = &mut state.import;
            import.clear();
            match sources
                .preview_import_home(&import.source, import.local)
                .and_then(|value| {
                    serde_json::from_value(value)
                        .map_err(|_| tr!("Invalid import reply").to_owned())
                }) {
                Ok(preview) => import.preview = Some(preview),
                Err(error) => import.result = Some(Err(error)),
            }
        }
        Intent::ImportHome => {
            let import = &mut state.import;
            if import.ready() {
                let result = sources
                    .import_home(
                        &import.source,
                        &import.destination,
                        import.local,
                        import.acknowledged,
                        false,
                    )
                    .and_then(|value| {
                        value["destination"]
                            .as_str()
                            .filter(|_| value["applied"] == true)
                            .map(str::to_owned)
                            .ok_or_else(|| tr!("Invalid import reply").to_owned())
                    });
                if result.is_ok() {
                    import.clear();
                }
                import.result = Some(result);
            }
        }
        Intent::Period(..)
        | Intent::ShowCost(..)
        | Intent::SavingsSource(..)
        | Intent::UsageWork(..)
        | Intent::UsageAccount(..)
        | Intent::UsageModelFilter(..)
        | Intent::UsageComputer(..)
        | Intent::UsageTask(..)
        | Intent::SortByCost(..)
        | Intent::UsageModel(..)
        | Intent::MoreTasks
        | Intent::ShowCommand(..)
        | Intent::ShowActions(..) => view(intent, state),
        Intent::RetryMove => sources.retry_move(),
        Intent::CancelHomeMove(id) => sources.cancel_home_move(id),
        Intent::PromptTakeover => state.takeover = TakeoverPrompt::Confirm,
        Intent::CancelTakeover => state.takeover = TakeoverPrompt::Hidden,
        Intent::ConfirmTakeover => {
            state.takeover = TakeoverPrompt::Hidden;
            state.settings_error = sources.take_over(true).err();
        }
        Intent::PlannedTakeover(target) => {
            state.takeover = TakeoverPrompt::Hidden;
            sources.planned_takeover(target);
        }
        Intent::Device(name, action) => sources.device_action(name, action.clone()),
        Intent::EndConnection(address) => sources.end_connection(address),
        Intent::ProviderMode(provider, one_active) => {
            sources.set_provider_mode(provider, *one_active);
        }
        Intent::Refresh => sources.refresh_accounts(),
        Intent::RefreshAccount(id) => {
            state.settings_error = sources.refresh_account(id).err();
        }
        Intent::ReconnectAccount(id) => {
            state.settings_error = sources.reconnect_account(id, true).err();
        }
        Intent::InspectModels(id) => {
            state.shown_models =
                (state.shown_models.as_deref() != Some(id.as_str())).then(|| id.clone());
        }
        Intent::ClaudePolling(enabled, interval) => {
            state.settings_error = sources.set_claude_polling(*enabled, *interval).err();
        }
        Intent::CheckCliVersions => {
            state.settings_error = sources.check_cli_versions().err();
        }
        Intent::UpdateCli(host, harness) => {
            state.settings_error = sources.update_cli(host, harness).err();
        }
        Intent::CancelCliUpdate(host, harness) => {
            state.settings_error = sources.cancel_cli_update(host, harness).err();
        }
        Intent::RecheckCli(host, harness) => {
            state.settings_error = sources.recheck_cli(host, harness).err();
        }
        Intent::CustomEndpoint(provider) => {
            state.custom_endpoint = !state.custom_endpoint || state.pi_provider != *provider;
            state.pi_provider = *provider;
            state.vault_notice = None;
        }
        Intent::ReviewHistory(export) => state.history_confirmation = Some(*export),
        Intent::DeleteHistory => {
            if state.history_confirmation.take() == Some(false) {
                sources.delete_history();
            }
        }
        Intent::ExportHistory => {
            if state.history_confirmation.take() == Some(true) {
                state.vault_notice = Some(sources.export_history().unwrap_or_else(|error| error));
            }
        }
        Intent::HeavyRun(command) => sources.run_heavy(command),
        Intent::HeavyStop => sources.stop_heavy(),
        Intent::CheckSecret(name) => {
            state.vault_notice = Some(
                sources
                    .check_secret(name)
                    .map_or_else(|error| error, |()| tr!("Secret check passed").into()),
            );
        }
        Intent::SignIn(op) => state.settings_error = sources.account_sign_in(op.clone()).err(),
        Intent::EditAccount(id, setting) => {
            state.account_edit = Some((id.clone(), *setting));
            state.settings_error = None;
        }
        Intent::CancelAccount => {
            state.account_edit = None;
            state.settings_error = None;
        }
        Intent::Account(id, change) => {
            if *change == AccountChange::Disconnect {
                state.confirm_disconnect = Some(id.clone());
            } else {
                sources.change_account(id, *change);
            }
        }
        Intent::PromptDisconnect(id) => {
            state.confirm_disconnect = Some(id.clone());
        }
        Intent::ConfirmDisconnect(id) => {
            state.confirm_disconnect = None;
            sources.change_account(id, AccountChange::Disconnect);
        }
        Intent::CancelDisconnect => {
            state.confirm_disconnect = None;
        }
        Intent::RunLimits(limits) => state.settings_error = sources.set_limits(limits).err(),
        Intent::EndAccess(name, usage) => {
            state.settings_error = sources.end_access(name, usage).err();
        }
        Intent::RoutingMode(..)
        | Intent::Model(..)
        | Intent::Reasoning(..)
        | Intent::Summarize(..)
        | Intent::Reporting(..)
        | Intent::RevokeAlways(..)
        | Intent::ApproveReporting
        | Intent::DeclineReporting
        | Intent::StartFreeze
        | Intent::StopFreeze
        | Intent::ExportCorpus
        | Intent::SetAction(..)
        | Intent::CheckIntegration(..)
        | Intent::RemoveIntegration(..)
        | Intent::CheckKeyring
        | Intent::Pause(..)
        | Intent::CyclePanel(..)
        | Intent::ResetPanels
        | Intent::MovePanel(..)
        | Intent::RemovePanel(..)
        | Intent::CopyRunbook(..)
        | Intent::ToggleRunbook(..)
        | Intent::Approve(..)
        | Intent::ApproveProposal
        | Intent::ApproveWording(..)
        | Intent::DismissProposal
        | Intent::CreateRule
        | Intent::PauseRule(..)
        | Intent::PauseAll
        | Intent::ResumeAll => command(intent, sources),
        Intent::SetRule(rule, choice) => sources.choose_rule(*rule, choice),
        Intent::RuleTab(tab) => state.rule.tab = *tab,
        Intent::Store(rule, draft) => sources.save_rule(*rule, draft),
        Intent::ShowPreview(text) => state.rule.preview = Some(text.clone()),
        Intent::DeleteRule(rule) => {
            sources.delete_rule(*rule);
            state.tab = SettingsTab::Automation;
        }
        Intent::WorkspaceSwitch(workspace) => {
            state.settings_error = sources.switch_workspace(workspace).err();
            state.tab = SettingsTab::Projects;
        }
        Intent::RemoveRepository(project, repository) => {
            state.settings_error = sources.remove_repository(*project, *repository).err();
        }
        Intent::SelectRepository(project, repository) => {
            sources.select_repository(*project, *repository);
        }
        Intent::CheckDrift(project) => {
            state.settings_error = sources.check_drift(*project).err();
        }
        Intent::DismissSuggestion {
            project,
            kind,
            subject,
        } => {
            sources.dismiss_suggestion(*project, kind, subject);
        }
        Intent::UndoPreference(receipt) => sources.undo_preference(receipt),
        Intent::PromotePreference(receipt) => sources.promote_preference(receipt),
        Intent::CheckProcess(name) => sources.check_process(name),
        Intent::RemoveProcess(name) => sources.remove_process(name),
        Intent::PromptFsevents => state.confirming_fsevents = true,
        Intent::CancelFsevents => state.confirming_fsevents = false,
        Intent::ConfirmFsevents => {
            state.confirming_fsevents = false;
            state.settings_error = sources.restart_fsevents(true).err();
        }
        Intent::Watch(key, index) => watch(sources, state, key, *index),
        Intent::PauseWatching => state.observe.paused = !state.observe.paused,
        Intent::MediaForm(kind) => {
            state.media_form = *kind;
        }
        Intent::ConfigureSearchService {
            name,
            endpoint,
            api_key,
        } => {
            let image_model = sources.models().image;
            state.settings_error = sources
                .configure_media_provider(
                    state
                        .media_form
                        .unwrap_or(orbist_protocol::MediaKind::Search),
                    name,
                    if state.media_form == Some(orbist_protocol::MediaKind::Image) {
                        &image_model
                    } else {
                        ""
                    },
                    endpoint,
                    api_key.as_deref(),
                )
                .err();
            if state.settings_error.is_none() {
                state.media_form = None;
            }
        }
        Intent::WithdrawMedia(kind) => {
            state.settings_error = sources.withdraw_media_provider(*kind).err();
        }
        Intent::Menu(_)
        | Intent::WorkspaceCreate
        | Intent::AddRepository(_)
        | Intent::MoveRepository(..)
        | Intent::SaveSpecPath(_)
        | Intent::SaveInstructions(_)
        | Intent::ApproveSuggestion { .. }
        | Intent::Login { .. }
        | Intent::SaveProjectDefaults(_)
        | Intent::AddProject
        | Intent::Close
        | Intent::SetCap(_)
        | Intent::RenameProject(_)
        | Intent::TagProject(_)
        | Intent::EditMcp(..)
        | Intent::SaveMcp
        | Intent::Policy(..)
        | Intent::ViewSkill(_)
        | Intent::CloseSkillView
        | Intent::NewSkill
        | Intent::EditSkill(_)
        | Intent::ReloadSkill(_)
        | Intent::CancelSkillEdit
        | Intent::SaveSkill
        | Intent::SkillScope(_)
        | Intent::PromptDeleteSkill
        | Intent::ConfirmDeleteSkill(..)
        | Intent::CancelDeleteSkill
        | Intent::ToggleSkill(..)
        | Intent::ValidateSkill
        | Intent::PreviewSkill
        | Intent::OpenSkillsFolder
        | Intent::ValidateProject(_)
        | Intent::ProjectRecovery(..)
        | Intent::RunMcp(..)
        | Intent::ConfirmMcp
        | Intent::NeedsAccount
        | Intent::Ask(_)
        | Intent::PreviewRule(_)
        | Intent::SaveRule(_)
        | Intent::TurnOn(_)
        | Intent::NewRuleDraft
        | Intent::BackFromRuleDraft
        | Intent::DiscardRuleDraft
        | Intent::KeepRuleDraft
        | Intent::SaveRuleDraft
        | Intent::SetRuleAuto(..)
        | Intent::SetRulePlacement(..)
        | Intent::SimulateRule(_)
        | Intent::RetryRuleRun(..)
        | Intent::SaveAccount
        | Intent::ConnectEndpoint
        | Intent::CopySecret(_)
        | Intent::ReadCode(..)
        | Intent::EditLimit(..)
        | Intent::RenameDevice(..)
        | Intent::AddressDevice(..)
        | Intent::ManualPairing(..)
        | Intent::RunHeavy(..)
        | Intent::OpenSignInUrl(_)
        | Intent::CopySignIn(_)
        | Intent::CopyInvite(_)
        | Intent::ReviewConfiguration(..)
        | Intent::Configuration(..)
        | Intent::Update(_)
        | Intent::ReplaceSecret(..)
        | Intent::SaveSecret
        | Intent::SaveSearchService
        | Intent::General(_)
        | Intent::PromptPurge
        | Intent::ConfirmPurge
        | Intent::PromptReset
        | Intent::ConfirmReset
        | Intent::PromptRemoval(_)
        | Intent::ConfirmRemoval(_)
        | Intent::CancelDestructive
        | Intent::SaveBudget
        | Intent::System1SaveAndEnable
        | Intent::ToggleRecoveryGuide
        | Intent::OpenThemeBuilder(_)
        | Intent::CloseThemeBuilder
        | Intent::ToggleThemeBase
        | Intent::SaveCustomTheme
        | Intent::RenameCustomTheme(_)
        | Intent::DuplicateCustomTheme(_)
        | Intent::DeleteCustomTheme(_)
        | Intent::OpenThemesFolder
        | Intent::AskEditTheme => {}
    }
    Effect::None
}

pub(crate) fn pairing_reason_text(reason: &str) -> String {
    orbist_trace::skip!("Maps service pairing reason codes to localized UI copy");
    match reason {
        "pairing_fingerprint_required" => tr!("Confirm the fingerprint on the other computer."),
        "pairing_invalid_fingerprint" => tr!("That fingerprint is not a valid node key."),
        "pairing_name_required" => tr!("Choose a computer name before authorizing."),
        "pairing_coordinator_required" => tr!("Start a local coordinator to pair a computer."),
        "pairing_already_paired" => tr!("This computer is already paired."),
        "pairing_offer_inactive" => tr!("Pairing offer no longer active."),
        "pairing_too_many_attempts" => {
            tr!("Ended after too many attempts. Create a new code.")
        }
        "pairing_fingerprint_mismatch" => tr!(
            "The other computer's fingerprint did not match; compare both screens and create a new code."
        ),
        _ => return reason.to_owned(),
    }
    .to_owned()
}

pub(crate) fn choose_discovered<'a>(
    discovered: &'a [orbist_protocol::fleet::DiscoveredDevice],
    selected: Option<&str>,
) -> Result<Option<&'a orbist_protocol::fleet::DiscoveredDevice>, &'static str> {
    orbist_trace::skip!("Pure target selection for pairing authorization across list reorders");
    let fingerprints: Vec<&str> = discovered.iter().map(|d| d.fingerprint.as_str()).collect();
    orbist_policy::pairing::choose_discovered_index(&fingerprints, selected)
        .map(|index| index.map(|idx| &discovered[idx]))
        .map_err(|_| tr!("Confirm the fingerprint on the other computer."))
}

#[cfg(test)]
mod discovery_tests {
    use super::choose_discovered;
    use orbist_protocol::fleet::DiscoveredDevice;

    fn dev(id: &str, name: &str) -> DiscoveredDevice {
        DiscoveredDevice {
            id: id.to_owned(),
            name: name.to_owned(),
            address: "192.168.1.10:47624".to_owned(),
            transport: "LAN".to_owned(),
            fingerprint: id.to_owned(),
        }
    }

    #[test]
    fn requires_explicit_target_when_multiple_discovered_and_survives_reorder() {
        let a = dev("key-aaaaaaaa", "builder");
        let b = dev("key-bbbbbbbb", "builder");
        assert!(choose_discovered(std::slice::from_ref(&a), None).is_err());
        assert!(choose_discovered(&[], Some("key-bbbbbbbb")).is_err());
        assert!(choose_discovered(&[a.clone(), b.clone()], None).is_err());
        assert_eq!(
            choose_discovered(&[a.clone(), b.clone()], Some("key-bbbbbbbb"))
                .ok()
                .flatten()
                .map(|d| d.id.as_str()),
            Some("key-bbbbbbbb")
        );
        assert_eq!(
            choose_discovered(&[b, a], Some("key-bbbbbbbb"))
                .ok()
                .flatten()
                .map(|d| d.id.as_str()),
            Some("key-bbbbbbbb")
        );
        assert!(choose_discovered(&[dev("key-cccccccc", "gamma")], Some("key-bbbbbbbb")).is_err());
    }
}
