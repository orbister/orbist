use orbist_engine::desktop::SecretUse;
use orbist_protocol::fleet::{self, Action as FleetAction};
use std::cell::RefCell;

use crate::card::Fact;
use crate::flows::{
    Build, Configuration, Constraint, Download, Enrollment, Feedback, Placement, Project, Voice,
    Workload,
};
use crate::sources::{
    Account, AccountChange, AccountQuotaView, Action, Appearance, AppearanceSource,
    AutomationSource, BackgroundService, Call, CostKind, Device, DeviceAction, DeviceBoard,
    DeviceSource, GeneralChoice, GeneralToggle, GeneralView, HeavySummary, Identity, Integration,
    IntegrationSource, IntelligenceBoard, IntelligenceSource, Level, Mate, ModelBoard, ModelSlot,
    ModelSource, ObserveSource, PanelEntry, PanelSource, PhoneInvite, Process, ProjectChange,
    ProjectSettings, ProjectSource, QuotaWindowView, REASONING, Rule, RuleChoice, RuleDraft,
    Runbook, RunbookSource, Secret, SecretBoard, SecretSource, Server, Shortage, SignIn, Standby,
    System1Config, System1Snapshot, TailscaleState, TaskRoute, Tone, Trace, Turn, UsageBoard,
    UsageFilter, UsageSource, cycle_panel, default_panels, move_panel,
};

type SkillsFolderResult = Result<crate::sources::SkillsFolderOutcome, String>;

pub struct FixtureSettings {
    pub fleet: RefCell<fleet::View>,
    pub(crate) cloud: RefCell<orbist_protocol::cloud::CloudView>,
    pub(crate) managed_usage: RefCell<Vec<orbist_protocol::cloud::Usage>>,
    pub(crate) reference: bool,
    general: RefCell<GeneralView>,
    appearance: RefCell<Appearance>,
    themes_dir: RefCell<Option<std::path::PathBuf>>,
    voice: RefCell<Voice>,
    projects: RefCell<Vec<ProjectSettings>>,
    projects_home: RefCell<String>,
    task_key: RefCell<String>,
    pub(crate) devices: RefCell<DeviceBoard>,
    pub models: RefCell<ModelBoard>,
    intelligence: RefCell<IntelligenceBoard>,
    forge: RefCell<crate::sources::ForgeBoard>,
    secrets: RefCell<SecretBoard>,
    pub end_access_error: RefCell<Option<String>>,
    pub create_rule_calls: std::rc::Rc<std::cell::Cell<usize>>,
    pub create_rule_error: std::rc::Rc<RefCell<Option<String>>>,
    pub system_zone: RefCell<Option<Option<String>>>,
    pub remove_phone_error: RefCell<Option<String>>,
    pub import_preview: RefCell<Option<serde_json::Value>>,
    pub device_config_supported: std::cell::Cell<bool>,
    pub open_skills_folder_result: RefCell<Option<SkillsFolderResult>>,
    pub skill_sync_errors: RefCell<std::collections::BTreeMap<String, String>>,
    integrations: RefCell<Vec<Integration>>,
    panels: RefCell<Vec<PanelEntry>>,
    runbooks: RefCell<Vec<Runbook>>,
    rules: RefCell<Vec<Rule>>,
    processes: RefCell<Vec<Process>>,
    pub(crate) heavy: RefCell<Option<HeavySummary>>,
    pub(crate) background_service: RefCell<Option<BackgroundService>>,
    extra_spends: RefCell<Vec<crate::usage_projection::UsageSpendRow>>,
    feedback: RefCell<Feedback>,
    pub build: Build,
}

fn owned(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn tagged(mut settings: ProjectSettings) -> ProjectSettings {
    for (tag, note) in [
        ("bug", "Something that used to work and is broken now"),
        (
            "feature",
            "Something people can do that they could not before",
        ),
    ] {
        settings.project.tag(tag);
        settings.tag_notes.push((tag.to_owned(), note.to_owned()));
    }
    settings
}

fn project(
    id: u64,
    folder: &str,
    goal: &str,
    repositories: &[&str],
    counts: (u8, u8),
) -> ProjectSettings {
    orbist_trace::skip!("project only builds view elements from current state and changes nothing");
    ProjectSettings {
        project: Project::new(folder, goal, repositories),
        instructions: "AGENTS.md".to_owned(),
        shared_instructions: String::new(),
        private_instructions: String::new(),
        spec: "docs/product.md".to_owned(),
        delivery: 0,
        autonomy: 1,
        priority: "Normal".to_owned(),
        waiting: counts.0,
        working: counts.1,
        rigor: 1,
        appearance: [0, 0],
        cost_limit: 0,
        cap: None,
        grants: Vec::new(),
        batch: Vec::new(),
        id,
        accounts: 2,
        remote: repositories.first().map_or_else(String::new, |repository| {
            format!("github.com/octo-example/{repository}")
        }),
        working_branch: "orbist/work".to_owned(),
        default_branch: "main".to_owned(),
        selected_repository: 0,
        tag_notes: Vec::new(),
        ask_before_tools: false,
    }
}

fn device(name: &str, role: &str, address: &str, status: &str, accounts: &[&str]) -> Device {
    orbist_trace::skip!("Fixture device constructor for preview data");
    Device {
        node: None,
        name: name.to_owned(),
        role: role.to_owned(),
        address: address.to_owned(),
        status: status.to_owned(),
        accounts: owned(accounts),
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

fn mate(name: &str, computer: &str, here: bool, action: &str) -> Mate {
    Mate {
        name: name.to_owned(),
        computer: computer.to_owned(),
        here,
        action: action.to_owned(),
    }
}

fn computers() -> Vec<Device> {
    let desktop = device(
        "octo-desktop",
        "this computer",
        "localhost",
        "Up to date",
        &["Claude · Personal", "Codex · Work"],
    );
    let studio = device("studio-mac", "", "studio.local", "Up to date", &[]);
    let mut server = device(
        "home-server",
        "",
        "100.64.0.7",
        "Updating 42%",
        &["Claude · Personal"],
    );
    server.progress = Some(42);
    let mut laptop = device("laptop", "", "100.64.0.12", "added 2w ago", &[]);
    laptop.restricted = true;
    let mut phone = device("iPhone", "phone", "paired", "Up to date", &[]);
    phone.phone = true;
    vec![desktop, studio, server, laptop, phone]
}

fn refusal_rows(refusals: &[Constraint]) -> Vec<(String, String)> {
    orbist_trace::skip!("Builds sample device explanations");
    refusals
        .iter()
        .map(|constraint| {
            let (name, reason) = constraint.refusal();
            (name.to_owned(), reason.to_owned())
        })
        .collect()
}

fn devices() -> DeviceBoard {
    orbist_trace::skip!("Builds sample devices");
    orbist_trace::skip!("Fixture data for previews");
    let mut configuration = Configuration::machine_default("Studio");
    configuration.override_in_project("Harness", "codex");
    let pair = |one: &str, two: &str| (one.to_owned(), two.to_owned());
    DeviceBoard {
        policies: Vec::new(),
        devices: computers(),
        standby: Standby {
            handoff: None,
            can_take_over: false,
            active: "this computer".to_owned(),
            checkpoint: "14:02, event 812".to_owned(),
            gap: Some("home-server is 3 events behind".to_owned()),
            witness: Some("laptop, voting only".to_owned()),
            election: Some("blocked: only one vote is reachable".to_owned()),
            remedy: Some("Wake home-server, or keep this computer on".to_owned()),
            successor: None,
        },
        placement: Placement {
            recommended: Workload::Balanced,
            chosen: None,
        },
        configuration,
        enrollment: None,
        moving: Some(("home-server".to_owned(), 60)),
        refusals: refusal_rows(&[Constraint::Availability, Constraint::Quota]),
        home_move: None,
        mates: vec![
            mate("Studio first mate", "this computer", true, "Leave"),
            mate("Home first mate", "home-server", false, "Take over"),
            mate("Travel first mate", "laptop", false, "Switch"),
        ],
        update: Some(pair("home-server", "0.8.20")),
        connections: vec![
            pair("100.64.0.21:7421", "added 3d ago"),
            pair("office-nuc.tail.ts.net", "added 2w ago"),
        ],
        tailscale: TailscaleState::Joined("100.64.0.3".to_owned()),
        requests: Vec::new(),
        invite: None,
        discovered: Vec::new(),
        pairing: None,
        configurations: Vec::new(),
    }
}

fn integration(
    name: &str,
    signed_in: Option<&str>,
    server: Server,
    actions: &[(&str, bool, bool)],
) -> Integration {
    orbist_trace::skip!("Fixture integration row for previews");
    let executable_available = matches!(server, Server::Coordinator { .. }).then_some(true);
    Integration {
        name: name.to_owned(),
        signed_in: signed_in.map(str::to_owned),
        healthy: true,
        checked_at: None,
        checked: true,
        paused: false,
        diagnostic: None,
        executable_available,
        server,
        actions: actions
            .iter()
            .map(|&(name, ask, on)| Action {
                name: name.to_owned(),
                ask,
                on,
            })
            .collect(),
    }
}

fn integrations() -> Vec<Integration> {
    orbist_trace::skip!("Synthetic integration health for Settings previews");
    let mut slack = integration(
        "Slack",
        Some("#crew"),
        Server::Service,
        &[
            ("Read channels", false, true),
            ("Post messages", true, false),
            ("Read threads", false, true),
        ],
    );
    slack.healthy = false;
    slack.diagnostic = Some(orbist_engine::work::Diagnostic::AuthExpired);
    vec![
        integration(
            "GitHub",
            Some("octo-example"),
            Server::Service,
            &[
                ("Read repositories", false, true),
                ("Open pull requests", true, true),
                ("Merge pull requests", true, true),
                ("Create issues", true, false),
                ("Delete branches", true, false),
            ],
        ),
        integration(
            "Google",
            Some("octo@example.com"),
            Server::Service,
            &[
                ("Read mail", false, true),
                ("Send mail", true, false),
                ("Read calendar", false, true),
                ("Change calendar", true, false),
            ],
        ),
        slack,
        integration(
            "mcp-files",
            None,
            Server::Coordinator {
                command: "./tools/mcp-files --API_TOKEN=abc123".to_owned(),
                host: "home-server".to_owned(),
            },
            &[("List files", false, true), ("Write files", true, true)],
        ),
        integration(
            "Team search",
            None,
            Server::Addressed {
                url: "mcp.example.invalid".to_owned(),
            },
            &[("Search", false, true)],
        ),
        integration("Old computer tool", None, Server::Unknown, &[]),
    ]
}

use orbist_engine::work::BUILT_IN;

const YOURS: [(&str, &str, &str, bool, bool); 2] = [
    (
        "Release checklist",
        "bars",
        "Steps before every release of the app",
        true,
        false,
    ),
    (
        "Weekly tidy",
        "trash",
        "Close stale branches and old drafts",
        false,
        false,
    ),
];

fn runbooks() -> Vec<Runbook> {
    BUILT_IN
        .iter()
        .map(|entry| (entry, false))
        .chain(YOURS.iter().map(|entry| (entry, true)))
        .map(|(&(name, icon, hint, on, experimental), yours)| Runbook {
            name: name.to_owned(),
            hint: hint.to_owned(),
            on,
            yours,
            icon,
            experimental,
        })
        .collect()
}

struct Entry {
    name: &'static str,
    project: &'static str,
    icon: &'static str,
    when: &'static str,
    what: &'static str,
    next_run: &'static str,
}

fn rule(entry: &Entry, approved: bool) -> Rule {
    orbist_trace::skip!("Builds an in-memory fixture automation rule");
    let mut rule = Rule {
        project_id: (entry.project == "orbist").then_some(2),
        name: entry.name.to_owned(),
        project: entry.project.to_owned(),
        when: entry.when.to_owned(),
        what: entry.what.to_owned(),
        only_if: String::new(),
        next_run: entry.next_run.to_owned(),
        approved: None,
        paused: false,
        icon: entry.icon,
        minutes: 30,
        zone: "Europe/Berlin".to_owned(),
        placement: orbist_engine::desktop::RulePlacement::Auto,
        fallback_to_auto: false,
    };
    if approved {
        rule.approved = Some(rule.declared());
    }
    rule
}

fn rules() -> Vec<Rule> {
    let morning = Entry {
        name: "Morning review",
        project: "orbist",
        icon: "clock",
        when: "every day at 08:30",
        what: "Look over what landed overnight, then tell me what needs me first.",
        next_run: "in 3h · 08:30",
    };
    let sweep = Entry {
        name: "Dependency sweep",
        project: "orbist",
        icon: "calendar",
        when: "every Monday at 09:00",
        what: "Update dependencies and open one pull request.",
        next_run: "Mon 09:00",
    };
    let email = Entry {
        name: "New email from a customer",
        project: "support-site",
        icon: "bolt",
        when: "a customer writes",
        what: "Read the message and draft an answer.",
        next_run: "when it happens",
    };
    let release = Entry {
        name: "Release day check",
        project: "mobile-app",
        icon: "check-circle",
        when: "every Friday at 16:00",
        what: "Run the release checklist.",
        next_run: "Fri 16:00",
    };
    let changelog = Entry {
        name: "Weekly changelog",
        project: "docs",
        icon: "calendar",
        when: "every Friday at 15:00",
        what: "Write the changelog from what merged.",
        next_run: "Fri 15:00",
    };
    let mut release = rule(&release, true);
    release.paused = true;
    vec![
        rule(&morning, false),
        rule(&sweep, true),
        rule(&email, true),
        release,
        rule(&changelog, false),
    ]
}

fn processes() -> Vec<Process> {
    let process = |name: &str, checked: &str, computer: &str| Process {
        name: name.to_owned(),
        checked: checked.to_owned(),
        computer: computer.to_owned(),
    };
    vec![
        process("Dev server on port 3000", "checked 2m ago", "this computer"),
        process("Build watcher", "checked 14m ago", "studio-mac"),
    ]
}

fn feedback() -> Feedback {
    let mut feedback = Feedback::default();
    feedback.correct("use sentence case");
    feedback.correct("use sentence case");
    feedback
}

impl FixtureSettings {
    pub fn lock_keyring(&self) {
        orbist_trace::skip!("Simulate unavailable storage without changing the real vault");
        self.secrets.borrow_mut().unlocked = false;
    }

    pub fn set_refusals(&self, refusals: &[Constraint]) {
        orbist_trace::skip!("Sets example refusal messages");
        self.devices.borrow_mut().refusals = refusal_rows(refusals);
    }

    pub(crate) fn set_intelligence_remote(&self, remote: bool) {
        orbist_trace::skip!("Toggles remote scope on the in-memory fixture board");
        self.intelligence.borrow_mut().remote = remote;
    }

    pub(crate) fn set_account_running_tasks(&self, id: &str, tasks: Vec<String>) {
        orbist_trace::skip!("Test helper attaching active tasks to a fixture account");
        if let Some(account) = self
            .intelligence
            .borrow_mut()
            .accounts
            .iter_mut()
            .find(|account| account.id() == id)
        {
            account.running_tasks = tasks;
        }
    }

    pub(crate) fn set_account_identity_changed(&self, id: &str, changed: bool) {
        orbist_trace::skip!(
            "Snapshot helper toggling identity-changed warning on a fixture account"
        );
        if let Some(account) = self
            .intelligence
            .borrow_mut()
            .accounts
            .iter_mut()
            .find(|account| account.id() == id)
        {
            account.native_identity_changed = changed;
        }
    }

    pub(crate) fn set_account_models_general(&self, id: &str, general: bool) {
        orbist_trace::skip!("Snapshot helper marking an account model list as CLI general");
        if let Some(account) = self
            .intelligence
            .borrow_mut()
            .accounts
            .iter_mut()
            .find(|account| account.id() == id)
        {
            account.models_are_general = general;
        }
    }

    pub(crate) fn push_extra_spend(&self, row: crate::usage_projection::UsageSpendRow) {
        orbist_trace::skip!("Snapshot helper supplying additional usage data rows");
        self.extra_spends.borrow_mut().push(row);
    }

    pub(crate) fn add_duplicate_label_account(&self) {
        orbist_trace::skip!("Snapshot helper adding a second account with the same Personal label");
        let mut board = self.intelligence.borrow_mut();
        let mut dup = sample_account(
            "Claude",
            "Personal",
            "Pro",
            (25, 30),
            Some("4h 05m"),
            &["home-server"],
        );
        dup.active = false;
        board.accounts.push(dup);
        self.extra_spends
            .borrow_mut()
            .push(crate::usage_projection::UsageSpendRow {
                key: "FM3K-130".to_owned(),
                title: "Duplicate label spend".to_owned(),
                provider: "Claude".to_owned(),
                account_id: "claude-personal-2".to_owned(),
                account_label: "Personal".to_owned(),
                model: "claude-sonnet-5-5".to_owned(),
                computer: "home-server".to_owned(),
                work_id: Some("orbist".to_owned()),
                work_name: Some("orbist".to_owned()),
                tokens: 120_000,
                money_micros: None,
                cost_kind: CostKind::Unknown,
                billing: crate::usage_projection::BillingKind::Unknown,
                at_ms: Some(FIXTURE_NOW_DAY.saturating_mul(crate::usage_projection::DAY_MS)),
                token_parts: [60_000, 12_000, 40_000, 8_000],
                tone: Tone::Fine,
            });
    }

    pub fn set_device_config_supported(&self, supported: bool) {
        orbist_trace::skip!("Toggles fixture local device configuration support for tests");
        self.device_config_supported.set(supported);
    }

    pub fn expire_account(&self, provider: &str, name: &str) {
        orbist_trace::skip!("Marks a fixture provider account credential expired for tests");
        for account in &mut self.intelligence.borrow_mut().accounts {
            if account.provider == provider && account.name == name {
                account.credential_expired = true;
            }
        }
    }
    pub fn clear_accounts(&self) {
        orbist_trace::skip!("Removes fixture accounts to test offline no-account flows");
        self.intelligence.borrow_mut().accounts.clear();
    }

    pub fn set_open_skills_folder_result(&self, result: Option<SkillsFolderResult>) {
        orbist_trace::skip!("Injects fixture skills folder opener outcome for tests");
        *self.open_skills_folder_result.borrow_mut() = result;
    }

    pub fn edit_personal_skill_externally(&self, name: &str, new_hint: &str) {
        orbist_trace::skip!("Simulates an external SKILL.md edit for conflict testing");
        let slug = orbist_engine::work::runbook_to_skill_slug(name);
        for book in self.runbooks.borrow_mut().iter_mut() {
            if book.yours && orbist_engine::work::runbook_to_skill_slug(&book.name) == slug {
                new_hint.clone_into(&mut book.hint);
            }
        }
    }
}

fn fleet_view() -> fleet::View {
    orbist_trace::skip!(
        "fleet_view only builds view elements from current state and changes nothing"
    );
    fleet::View {
        projects: (1..=3)
            .map(|id| fleet::Project {
                id,
                living_spec: true,
                placement: if id == 1 {
                    fleet::Placement::Here
                } else {
                    fleet::Placement::Auto
                },
                local_only: id == 1,
            })
            .collect(),
        workers: vec![fleet::Worker {
            id: orbist_protocol::NodeKey("studio-mac".into()),
            name: "studio-mac".into(),
            mode: fleet::Participation::Automatic,
            projects: vec![2],
            rule_agents: vec![
                (1, "claude".into(), "work".into()),
                (1, "codex".into(), "work".into()),
                (2, "claude".into(), "work".into()),
                (2, "codex".into(), "work".into()),
            ],
            last_contact_ms: crate::sources::fleet_time(),
            observed_ms: crate::sources::fleet_time(),
            free_slots: 2,
            reason: None,
        }],
        ..fleet::View::default()
    }
}

fn preview_general() -> GeneralView {
    orbist_trace::skip!("Preview defaults only");
    GeneralView {
        start_at_login: GeneralToggle {
            on: false,
            unsupported: None,
        },
        notify: GeneralToggle {
            on: true,
            unsupported: None,
        },
        show_in_dock: GeneralToggle {
            on: false,
            unsupported: Some(tr!("Mac only").to_owned()),
        },
        keep_files: true,
        keep_days: 0,
        confirm_before_retry: true,
    }
}

fn default_appearance() -> Appearance {
    orbist_trace::skip!("Default fixture appearance values");
    Appearance {
        theme: 0,
        custom_theme: None,
        language: "English".to_owned(),
        scale: 100,
        reduced_motion: false,
        wash: 40,
        volume: 60,
        crew_model_names: true,
        side_by_side: true,
        keep_maximized: false,
        pause_when_away: true,
        notice_sound: true,
        card_size: 0,
        group_crew: true,
        app_font: 0,
        reading_font: 0,
        code_font: 0,
        style: 0,
    }
}

fn default_secrets() -> SecretBoard {
    orbist_trace::skip!("Builds sample secret metadata without values");
    let secret = |name: &str, usage: SecretUse, protected| Secret {
        use_note: match &usage {
            SecretUse::Unused => "not in use".into(),
            SecretUse::Task { harness, task } => format!("{harness} may use it for {task}"),
        },
        usage: Some(usage),
        available: true,
        name: name.to_owned(),
        protected,
    };
    SecretBoard {
        keyring: crate::sources::KeyringKind::System,
        unlocked: true,
        secrets: vec![
            secret(
                "NPM_TOKEN",
                SecretUse::Task {
                    harness: "codex".into(),
                    task: "FM3K-121".into(),
                },
                false,
            ),
            secret(
                "STRIPE_TEST_KEY",
                SecretUse::Task {
                    harness: "codex".into(),
                    task: "FM3K-112".into(),
                },
                false,
            ),
            secret(
                "SENTRY_DSN",
                SecretUse::Task {
                    harness: "claude".into(),
                    task: "FM3K-108".into(),
                },
                false,
            ),
            secret("OPENAI_API_KEY", SecretUse::Unused, false),
            secret("DEPLOY_SSH_KEY", SecretUse::Unused, true),
            secret("PROD_DB_URL", SecretUse::Unused, true),
        ],
        sites: vec![("linear.app".to_owned(), 2), ("vercel.com".to_owned(), 3)],
        scopes: Vec::new(),
        reads: vec![8, 3, 14, 6, 4, 19, 11, 2, 7, 16, 5, 9, 4, 13],
    }
}

impl Default for FixtureSettings {
    fn default() -> Self {
        orbist_trace::skip!("Fixture defaults only");
        Self {
            general: RefCell::new(preview_general()),
            appearance: RefCell::new(default_appearance()),
            themes_dir: RefCell::new(None),
            voice: RefCell::new(Voice {
                download: Download::Ready,
                muted: false,
                music: false,
                volume: 60,
            }),
            projects_home: RefCell::new("~/work".into()),
            task_key: RefCell::new("INF".to_owned()),
            fleet: RefCell::new(fleet_view()),
            projects: RefCell::new(vec![
                project(
                    1,
                    "~/work/fieldnotes",
                    "Make field research searchable",
                    &[],
                    (0, 1),
                ),
                project(
                    2,
                    "~/work/orbist",
                    "A local-first workspace",
                    &["orbist"],
                    (1, 1),
                ),
                tagged(project(
                    3,
                    "~/work/apps",
                    "Two apps, one goal",
                    &["ios", "web"],
                    (0, 0),
                )),
            ]),
            devices: RefCell::new(devices()),
            cloud: RefCell::new(crate::fixture_cloud::sample()),
            managed_usage: RefCell::new(crate::fixture_cloud::seeded().map_or_else(
                |_| Vec::new(),
                |ledger| crate::fixture_cloud::ledger_usage(&ledger),
            )),
            reference: false,
            models: RefCell::new(models()),
            intelligence: RefCell::new(intelligence()),
            forge: RefCell::default(),
            secrets: RefCell::new(default_secrets()),
            end_access_error: RefCell::new(None),
            create_rule_calls: std::rc::Rc::new(std::cell::Cell::new(0)),
            create_rule_error: std::rc::Rc::new(RefCell::new(None)),
            system_zone: RefCell::new(None),
            remove_phone_error: RefCell::new(None),
            import_preview: RefCell::new(None),
            device_config_supported: std::cell::Cell::new(true),
            open_skills_folder_result: RefCell::new(None),
            skill_sync_errors: RefCell::new(std::collections::BTreeMap::new()),
            integrations: RefCell::new(integrations()),
            panels: RefCell::new(default_panels()),
            runbooks: RefCell::new(runbooks()),
            rules: RefCell::new(rules()),
            processes: RefCell::new(processes()),
            heavy: RefCell::new(None),
            background_service: RefCell::new(None),
            extra_spends: RefCell::new(Vec::new()),
            feedback: RefCell::new(feedback()),
            build: if cfg!(debug_assertions) {
                Build::Development
            } else {
                Build::Normal
            },
        }
    }
}

impl AppearanceSource for FixtureSettings {
    fn appearance(&self) -> Appearance {
        self.appearance.borrow().clone()
    }
    fn set_appearance(&self, appearance: Appearance) {
        *self.appearance.borrow_mut() = appearance;
    }
    fn voice(&self) -> Voice {
        self.voice.borrow().clone()
    }
    fn set_voice(&self, voice: Voice) {
        *self.voice.borrow_mut() = voice;
    }
    fn themes_dir(&self) -> Option<std::path::PathBuf> {
        orbist_trace::skip!("Returns the fixture's isolated themes directory if configured");
        self.themes_dir.borrow().clone()
    }
}

impl FixtureSettings {
    pub fn set_themes_dir(&self, dir: std::path::PathBuf) {
        orbist_trace::skip!("Points fixture theme loading at an isolated directory");
        *self.themes_dir.borrow_mut() = Some(dir);
    }
}

impl ProjectSource for FixtureSettings {
    fn projects(&self) -> Vec<ProjectSettings> {
        self.projects.borrow().clone()
    }
    fn add_project(&self, folder: &str, goal: &str) -> Result<(), String> {
        orbist_trace::skip!(
            "<FixtureSettings as ProjectSource>::add_project only builds view elements from current state and changes nothing"
        );
        let mut fleet = self.fleet.borrow_mut();
        let id = fleet.projects.last().map_or(1, |p| p.id + 1);
        fleet.projects.push(fleet::Project {
            id,
            living_spec: true,
            placement: fleet::Placement::Here,
            local_only: true,
        });
        self.projects
            .borrow_mut()
            .push(project(id, folder, goal, &[], (0, 0)));
        Ok(())
    }
    fn add_repository(&self, project: usize, folder: &str) -> Result<(), String> {
        orbist_trace::skip!("Adds an in-memory repository entry for fixture tests");
        let name = folder.rsplit('/').next().unwrap_or(folder).trim();
        if name.is_empty() {
            return Err("Repository folder is required".to_owned());
        }
        let mut projects = self.projects.borrow_mut();
        let Some(settings) = projects.get_mut(project) else {
            return Ok(());
        };
        if !settings.project.repositories.iter().any(|r| r == name) {
            settings.project.repositories.push(name.to_owned());
        }
        if settings.remote.is_empty() {
            settings.remote = format!("github.com/octo-example/{name}");
        }
        Ok(())
    }
    fn set_project_appearance(&self, index: usize, pair: [u8; 2]) {
        orbist_trace::skip!("Project settings service records appearance edits");
        if let Some(p) = self.projects.borrow_mut().get_mut(index) {
            p.appearance = pair;
        }
    }
    fn set_delivery(&self, index: usize, delivery: usize) {
        if let Some(project) = self.projects.borrow_mut().get_mut(index) {
            project.delivery = delivery;
        }
    }
    fn projects_home(&self) -> String {
        orbist_trace::skip!("Preview folder preference");
        self.projects_home.borrow().clone()
    }
    fn set_projects_home(&self, path: &str) -> Result<(), String> {
        orbist_trace::skip!("Preview folder stays in memory");
        path.clone_into(&mut self.projects_home.borrow_mut());
        Ok(())
    }
    fn task_key(&self) -> String {
        self.task_key.borrow().clone()
    }
    fn set_task_key(&self, key: &str) {
        key.clone_into(&mut self.task_key.borrow_mut());
    }
    fn change_project(&self, index: usize, change: &ProjectChange) {
        orbist_trace::skip!(
            "<FixtureSettings as ProjectSource>::change_project only builds view elements from current state and changes nothing"
        );
        let mut projects = self.projects.borrow_mut();
        if *change == ProjectChange::Remove {
            if index < projects.len() {
                let removed = projects.remove(index);
                self.fleet
                    .borrow_mut()
                    .projects
                    .retain(|p| p.id != removed.id);
            }
            return;
        }
        let Some(settings) = projects.get_mut(index) else {
            return;
        };
        match change {
            ProjectChange::Rename(name) => settings.project.rename(name),
            ProjectChange::Tag(tag) => settings.project.tag(tag),
            ProjectChange::Cap(cap) => {
                settings.cap = Some(*cap);
                settings.cost_limit = 1;
            }
            ProjectChange::Grant(action, on) => {
                settings.grants.retain(|a| a != action);
                if *on {
                    settings.grants.push(action.clone());
                }
            }
            ProjectChange::Rigor(rigor) => settings.rigor = *rigor,
            ProjectChange::CostLimit(limit) => settings.cost_limit = *limit,
            ProjectChange::Priority(priority) => priority.clone_into(&mut settings.priority),
            ProjectChange::SpecPath(path) => path.clone_into(&mut settings.spec),
            ProjectChange::AskBeforeTools(enabled) => settings.ask_before_tools = *enabled,
            ProjectChange::Remove => {}
        }
    }
    fn select_repository(&self, project: usize, repository: usize) {
        orbist_trace::skip!("Selects a fixture repository row");
        if let Some(settings) = self.projects.borrow_mut().get_mut(project) {
            settings.selected_repository = repository;
        }
    }
    fn set_autonomy(&self, index: usize, autonomy: usize) {
        if let Some(project) = self.projects.borrow_mut().get_mut(index) {
            project.autonomy = autonomy;
        }
    }
}

fn preview_move(
    view: &mut fleet::View,
    attempt: &orbist_domain::tasks::AttemptRef,
    worker: &orbist_protocol::NodeKey,
) -> Option<()> {
    orbist_trace::skip!(
        "preview_move only builds view elements from current state and changes nothing"
    );
    let source = view
        .attempts
        .iter()
        .find(|a| a.id == *attempt && a.movable && a.worker != *worker)?;
    let project = view
        .projects
        .iter()
        .find(|p| p.id == source.project && !p.local_only)?;
    let target = view.workers.iter().find(|w| {
        w.id == *worker
            && w.projects.contains(&project.id)
            && crate::sources::worker_exclusions(w, crate::sources::fleet_time()).is_empty()
    })?;
    let id = format!(
        "{}:{}:{}",
        attempt.task_id.0, attempt.attempt_id.0, worker.0
    );
    view.proposals.retain(|p| p.id != id);
    view.proposals.push(fleet::Proposal {
        id: id.clone(),
        title: attempt.task_id.0.clone(),
        detail: target.name.clone(),
        blocked: false,
        action: FleetAction::ConfirmMove { id },
    });
    Some(())
}

fn preview_retirement_proposal(view: &mut fleet::View, worker: &orbist_protocol::NodeKey) {
    orbist_trace::skip!(
        "preview_retirement_proposal only builds view elements from current state and changes nothing"
    );
    let name = view
        .workers
        .iter()
        .find(|w| w.id == *worker)
        .map_or_else(|| worker.0.clone(), |w| w.name.clone());
    if view.proposals.iter().any(|p| p.id == worker.0) {
        return;
    }
    view.proposals.push(fleet::Proposal {
        id: worker.0.clone(),
        title: name,
        detail: tr!("No active tasks").into(),
        blocked: false,
        action: FleetAction::Retire {
            worker: worker.clone(),
        },
    });
}

impl FixtureSettings {
    pub fn seed_pairing(&self, pairing: Option<orbist_protocol::fleet::PairingView>) {
        orbist_trace::skip!("Seeds static pairing preview state for fixture containment tests");
        self.devices.borrow_mut().pairing = pairing;
    }
}

impl DeviceSource for FixtureSettings {
    fn device_request(
        &self,
        request: orbist_protocol::LocalRequest,
    ) -> Option<crate::sources::DeviceReply> {
        orbist_trace::skip!("Returns a local fixture device configuration for previews");
        if !self.device_config_supported.get() {
            return None;
        }
        let orbist_protocol::LocalRequest::DeviceConfig { device: None } = request else {
            return None;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let revision = orbist_protocol::control::DeviceSettings::default();
        let view = serde_json::json!({
            "target": null,
            "references": {},
            "settings": {
                "Permission": {"value": "Inherit", "winner": "Default", "policy_limit": null, "desired": null},
                "Preset": {"value": "Balanced", "winner": "Default", "policy_limit": null, "desired": null},
                "Cap": {"value": "2", "winner": "Default", "policy_limit": null, "desired": null},
                "Routing": {"value": "Automatic", "winner": "Default", "policy_limit": null, "desired": null},
                "Reference": {"value": "Automatic", "winner": "Default", "policy_limit": null, "desired": null},
                "Mcp": {"value": "Configured", "winner": "Default", "policy_limit": null, "desired": null},
                "Diagnostics": {"value": "Normal", "winner": "Default", "policy_limit": null, "desired": null},
            },
            "revision": revision,
        });
        drop(tx.send(Ok(orbist_protocol::LocalReply::Output(view))));
        Some(rx)
    }

    fn fleet(&self) -> fleet::View {
        orbist_trace::skip!(
            "<FixtureSettings as DeviceSource>::fleet only builds view elements from current state and changes nothing"
        );
        self.fleet.borrow().clone()
    }

    fn fleet_action(&self, action: &FleetAction) -> Result<(), String> {
        orbist_trace::skip!(
            "<FixtureSettings as DeviceSource>::fleet_action only builds view elements from current state and changes nothing"
        );
        let mut view = self.fleet.borrow_mut();
        let refused = || tr!("This choice is no longer available").to_owned();
        match action {
            FleetAction::Learning { enabled } => view.learning = *enabled,
            FleetAction::LivingSpec { project, enabled } => {
                view.projects
                    .iter_mut()
                    .find(|p| p.id == *project)
                    .ok_or_else(refused)?
                    .living_spec = *enabled;
            }
            FleetAction::Place { project, placement } => {
                if let fleet::Placement::Worker(id) = placement
                    && !view.workers.iter().any(|w| {
                        w.id == *id
                            && w.projects.contains(project)
                            && crate::sources::worker_exclusions(w, crate::sources::fleet_time())
                                .is_empty()
                    })
                {
                    return Err(refused());
                }
                let p = view
                    .projects
                    .iter_mut()
                    .find(|p| p.id == *project)
                    .ok_or_else(refused)?;
                if p.local_only && *placement != fleet::Placement::Here {
                    return Err(refused());
                }
                p.placement.clone_from(placement);
            }
            FleetAction::Participate { worker, mode } => {
                view.workers
                    .iter_mut()
                    .find(|w| w.id == *worker)
                    .ok_or_else(refused)?
                    .mode = *mode;
            }
            FleetAction::Stop { attempt } | FleetAction::StopTree { attempt } => {
                let source = view
                    .attempts
                    .iter_mut()
                    .find(|a| a.id == *attempt && a.active)
                    .ok_or_else(refused)?;
                tr!("Stop requested").clone_into(&mut source.state);
                source.active = false;
                source.movable = false;
                view.proposals.retain(|p| {
                    !matches!(p.action, FleetAction::ConfirmMove { .. })
                        || p.title != attempt.task_id.0
                });
            }
            FleetAction::PreviewMove { attempt, worker } => {
                preview_move(&mut view, attempt, worker).ok_or_else(refused)?;
            }
            FleetAction::TestConnection { worker } => {
                view.probes
                    .insert(worker.clone(), fleet::ProbeState::Connected);
            }
            FleetAction::PreviewRetirement { worker } => {
                preview_retirement_proposal(&mut view, worker);
            }
            FleetAction::AbortRetirement { worker } => {
                view.proposals.retain(|p| p.id != worker.0);
            }
            FleetAction::EmergencyRevoke { worker, .. } => {
                view.proposals.retain(|p| p.id != worker.0);
                view.workers.retain(|w| w.id != *worker);
                self.devices
                    .borrow_mut()
                    .devices
                    .retain(|d| d.name != worker.0);
            }
            FleetAction::Cancel { id } | FleetAction::ReviewHost { id, allow: false } => {
                view.proposals.retain(|p| p.id != *id);
            }
            FleetAction::ConfirmMove { .. }
            | FleetAction::Retire { .. }
            | FleetAction::ReviewHost { allow: true, .. } => {
                let index = view
                    .proposals
                    .iter()
                    .position(|p| !p.blocked && p.action == *action)
                    .ok_or_else(refused)?;
                view.proposals.remove(index);
                if let FleetAction::Retire { worker } = action {
                    view.workers.retain(|w| w.id != *worker);
                    self.devices
                        .borrow_mut()
                        .devices
                        .retain(|d| d.name != worker.0);
                }
            }
        }
        Ok(())
    }

    fn cloud(&self) -> Option<orbist_protocol::cloud::CloudView> {
        Some(self.cloud.borrow().clone())
    }
    fn cloud_request(
        &self,
        request: orbist_protocol::LocalRequest,
    ) -> Result<orbist_protocol::LocalReply, String> {
        crate::fixture_cloud::request(
            &mut self.cloud.borrow_mut(),
            &self.managed_usage.borrow(),
            request,
        )
    }
    fn cloud_details(&self) -> crate::cloud::Details {
        crate::fixture_cloud::details(self.reference)
    }
    fn decide_desktop(&self, request: &orbist_protocol::DesktopRequest, _: bool) {
        self.devices
            .borrow_mut()
            .requests
            .retain(|item| item != request);
    }

    fn invite_phone(&self) {
        self.devices.borrow_mut().invite = Some(PhoneInvite {
            link: "orbist://join?as=view&at=100.64.0.1:47624&key=fixture-pin&code=fixture-code"
                .to_owned(),
            minutes_left: Some(10),
        });
    }

    fn revoke_invites(&self) {
        self.devices.borrow_mut().invite = None;
    }

    fn devices(&self) -> DeviceBoard {
        orbist_trace::skip!("Resolve fixture display text in the current preview language");
        let mut board = self.devices.borrow().clone();
        for (mate, (project, action)) in board.mates.iter_mut().zip([
            ("Studio", tr!("Leave")),
            ("Home", tr!("Take over")),
            ("Travel", tr!("Switch")),
        ]) {
            mate.name = tr!("{a0} first mate", a0 = project);
            action.clone_into(&mut mate.action);
            if mate.here {
                mate.computer = tr!("this computer").into();
            }
        }
        for device in &mut board.devices {
            for account in &mut device.accounts {
                if let Some((provider, profile)) = account.split_once(" · ") {
                    let translated = match profile {
                        "Personal" => tr!("Personal"),
                        "Work" => tr!("Work"),
                        _ => continue,
                    };
                    *account = format!("{provider} · {translated}");
                }
            }
            if device.status == "Up to date" {
                device.status = tr!("Up to date").into();
            } else if device.progress == Some(42) {
                device.status = tr!("Updating {percent}%", percent = 42);
            } else if device.name == "laptop" {
                device.status = tr!("Offline").into();
            }
            if device.phone {
                device.role = tr!("Phone").into();
                device.address = tr!("Connected").into();
            } else if device.name == "octo-desktop" {
                device.role = tr!("this computer").into();
            }
        }
        board
    }
    fn set_preset(&self, preset: Workload) {
        self.devices.borrow_mut().placement.choose(preset);
    }
    fn set_enrollment(&self, enrollment: Option<Enrollment>) {
        self.devices.borrow_mut().enrollment = enrollment;
    }
    fn preview_import_home(
        &self,
        _source: &str,
        _local: bool,
    ) -> Result<serde_json::Value, String> {
        orbist_trace::skip!("Fixture import preview returns an injected preview when configured");
        self.import_preview
            .borrow()
            .clone()
            .ok_or_else(|| "Live home import unavailable in fixture mode".to_owned())
    }
    fn remove_phone(&self, name: &str) -> Result<(), crate::sources::PhoneRemovalError> {
        use crate::sources::PhoneRemovalError;
        orbist_trace::skip!("Fixture phone removal classifies an injected error when configured");
        if let Some(reason) = self.remove_phone_error.borrow().clone() {
            return Err(PhoneRemovalError::classify(&reason));
        }
        let exists = self
            .devices
            .borrow()
            .devices
            .iter()
            .any(|device| device.phone && device.name == name);
        if !exists {
            return Err(PhoneRemovalError::AlreadyGone);
        }
        self.device_action(name, DeviceAction::RemovePhone);
        Ok(())
    }
    fn device_action(&self, name: &str, action: DeviceAction) {
        orbist_trace::skip!("Fixture device action mutates in-memory preview state only");
        let mut board = self.devices.borrow_mut();
        match action {
            DeviceAction::RemovePhone => board
                .devices
                .retain(|device| !device.phone || device.name != name),
            DeviceAction::Update | DeviceAction::Restart => {
                for device in &mut board.devices {
                    if device.name == name {
                        let status = if action == DeviceAction::Update {
                            "Updating 0%"
                        } else {
                            "Restarting"
                        };
                        status.clone_into(&mut device.status);
                        device.progress = (action == DeviceAction::Update).then_some(0);
                    }
                }
            }
            DeviceAction::Rename(new_name) => {
                for device in &mut board.devices {
                    if device.name == name {
                        device.name.clone_from(&new_name);
                    }
                }
            }
            DeviceAction::ChangeAddress(address) => {
                for device in &mut board.devices {
                    if device.name == name {
                        device.address.clone_from(&address);
                    }
                }
            }
            DeviceAction::PhoneAuthority(_)
            | DeviceAction::MoveHome
            | DeviceAction::AppointStandby
            | DeviceAction::AppointWitness => {}
        }
    }
    fn end_connection(&self, address: &str) {
        self.devices
            .borrow_mut()
            .connections
            .retain(|(known, _)| known != address);
    }
    fn retry_move(&self) {
        if let Some((_, progress)) = &mut self.devices.borrow_mut().moving {
            *progress = 100;
        }
    }
}

fn models() -> ModelBoard {
    use crate::sources::DecisionTarget::{CheapestSlotted, Clairic, Clef, Jev};
    orbist_trace::skip!("models only builds view elements from current state and changes nothing");
    let level = |name: &str, preferred: &str, fallback: &str, reasoning: &str| Level {
        name: name.to_owned(),
        preferred: preferred.to_owned(),
        fallback: fallback.to_owned(),
        reasoning: reasoning.to_owned(),
    };
    let task = |kind: &str, model: &str, reasoning: &str| TaskRoute {
        kind: kind.to_owned(),
        model: model.to_owned(),
        reasoning: reasoning.to_owned(),
    };
    let route = |label: &str, value: &str| (label.to_owned(), value.to_owned());
    ModelBoard {
        limits: orbist_engine::execution::limits::Limits::default(),
        system1: Some(System1Snapshot {
            machine: "studio-mac".into(),
            project: None,
            revision: 4,
            applied_revision: 4,
            effective: System1Config {
                enabled: false,
                chain: vec![Clef, Clairic, Jev, CheapestSlotted],
                skills: true,
                compress: true,
                prune: true,
                terse: false,
                standalone: true,
            },
            pending: None,
            hooks: owned(&["Claude", "Codex", "OpenCode"]),
            outage: false,
        }),
        system1_providers: vec![
            crate::sources::System1ProviderOption {
                target: Clef,
                label: "Cloudflare Clef".to_owned(),
                key_name: "cloudflare".to_owned(),
                token_present: true,
                valid: true,
            },
            crate::sources::System1ProviderOption {
                target: Jev,
                label: "OpenRouter TypeSafe Jev".to_owned(),
                key_name: "openrouter".to_owned(),
                token_present: false,
                valid: true,
            },
        ],
        levels: vec![
            level("low", "claude-haiku-5-5", "gpt-5.5-mini", "Low"),
            level("medium", "claude-sonnet-5-5", "gpt-5.5", "Medium"),
            level("high", "gpt-5.5", "claude-sonnet-5-5", "High"),
        ],
        route_order: vec![
            ("work".into(), "work · claude-sonnet-5-5".into(), true),
            ("personal".into(), "personal · gpt-5.5".into(), true),
        ],
        available_models: owned(&[
            "claude-haiku-5-5",
            "claude-sonnet-5-5",
            "claude-fable-5",
            "gpt-5.5",
            "gpt-5.5-mini",
            "gemini-3-pro",
        ]),
        decisions: "claude-haiku-5-5".to_owned(),
        decisions_uses: "10 uses, such as reviewing crew actions".to_owned(),
        web_search: "Built in".to_owned(),
        web_search_uses: 0,
        web_search_active: false,
        image: "gpt-image-1".to_owned(),
        image_uses: 0,
        image_active: false,
        routing_mode: 0,
        compare: "Cost and speed".to_owned(),
        tasks: vec![
            task("Plan", "claude-fable-5", "High"),
            task("Build", "claude-sonnet-5-5", "Medium"),
            task("Fix", "gpt-5.5", "Medium"),
            task("Research", "gpt-5.5", "High"),
            task("Review", "claude-fable-5", "High"),
        ],
        ask_above: Some("5.00".to_owned()),
        summarize: 0,
        reporting: true,
        skills: "research-notes (User), release-checklist (Project)".to_owned(),
        route: vec![
            route("Chosen", "claude-sonnet-5-5 on the work account"),
            route("Skipped", "personal account: policy forbids this project"),
            route("Waiting", "the work account resets in 2h 10m"),
            route("Allowance", "about 40% left, estimated"),
        ],
    }
}

fn format_fixture_simulation(
    task_kind: &str,
    level: &str,
    stage: &str,
    mode_name: String,
    outcome: Option<(&str, &str)>,
) -> crate::sources::RouteSimulationView {
    orbist_trace::skip!("Formats fixture route simulation output");
    let (tier, tier_reason) = orbist_engine::execution::tier_explanation(level, false, None);
    let assumption = tr!(
        "Simulated locally using production routing rules; no work launched and zero tokens spent."
    )
    .to_owned();
    if let Some((model, account)) = outcome {
        crate::sources::RouteSimulationView {
            rule: format!("{task_kind} · {level} · {stage}"),
            level: level.to_owned(),
            stage: stage.to_owned(),
            model: (model != "unassigned").then(|| model.to_owned()),
            account: Some(account.to_owned()),
            computer: Some("studio-mac".to_owned()),
            mode: mode_name,
            tier,
            tier_reason,
            allowance: "Known (40%, estimated)".to_owned(),
            rejected: vec![(
                "personal".to_owned(),
                "Policy forbids this project".to_owned(),
            )],
            assumption,
        }
    } else {
        crate::sources::RouteSimulationView {
            rule: tr!("No eligible route").to_owned(),
            level: level.to_owned(),
            stage: stage.to_owned(),
            model: None,
            account: None,
            computer: None,
            mode: mode_name,
            tier,
            tier_reason,
            allowance: tr!("Unavailable").to_owned(),
            rejected: vec![],
            assumption,
        }
    }
}

impl ModelSource for FixtureSettings {
    fn edit_system1(&self, config: &System1Config) -> Result<(), String> {
        orbist_trace::skip!(
            "<FixtureSettings as ModelSource>::edit_system1 only builds view elements from current state and changes nothing"
        );
        if let Some(s) = &mut self.models.borrow_mut().system1 {
            s.revision += 1;
            s.pending = Some(config.clone());
        }
        Ok(())
    }
    fn models(&self) -> ModelBoard {
        self.models.borrow().clone()
    }
    fn set_limits(&self, limits: &orbist_engine::execution::limits::Limits) -> Result<(), String> {
        orbist_trace::skip!("Update the interactive preview only");
        self.models.borrow_mut().limits.clone_from(limits);
        Ok(())
    }
    fn set_budget(&self, raw: &str) -> Result<(), String> {
        orbist_trace::skip!("Update the preview spending threshold");
        let parsed =
            orbist_engine::execution::limits::parse_budget_usd(raw).map_err(str::to_owned)?;
        let mut board = self.models.borrow_mut();
        board.limits.ask_above_micros = parsed;
        board.ask_above = parsed.map(orbist_engine::execution::limits::format_budget_usd);
        Ok(())
    }
    fn simulate_route(
        &self,
        task_kind: &str,
        level: &str,
        stage: &str,
    ) -> Result<crate::sources::RouteSimulationView, String> {
        use orbist_routing::routes::{
            self, Kind, Level, Mode, Rotation, Route, Rule, Stage, Table,
        };
        orbist_trace::skip!("Fixture route simulation using real routes::execute");
        let board = self.models.borrow();
        let chosen = board
            .levels
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case(level));
        let model = chosen
            .map(|l| l.preferred.as_str())
            .filter(|m| !m.is_empty() && *m != "Unassigned")
            .unwrap_or("unassigned");
        let kind_v = if task_kind.eq_ignore_ascii_case("review") {
            Kind::Review
        } else {
            Kind::Implementation
        };
        let level_v = match level.to_ascii_lowercase().as_str() {
            "low" => Level::Low,
            "medium" => Level::Medium,
            _ => Level::High,
        };
        let stage_v = match stage.to_ascii_lowercase().as_str() {
            "plan" => Stage::Plan,
            "verify" => Stage::Verify,
            _ => Stage::Build,
        };
        let mode_v = match board.routing_mode {
            0 => Mode::Active,
            1 => Mode::Preview,
            _ => Mode::Upstream,
        };
        let table = Table {
            rules: vec![Rule {
                kind: kind_v,
                level: Some(level_v),
                stage: Some(stage_v),
                pool: vec![Route {
                    model,
                    account: "work",
                }],
            }],
            decision: Route {
                model,
                account: "work",
            },
        };
        let req = routes::Job {
            kind: kind_v,
            level: level_v,
            stage: stage_v,
            author: None,
        };
        let outcome = (model != "unassigned" && !board.available_models.is_empty())
            .then(|| {
                routes::execute(
                    &table,
                    &mut Rotation::default(),
                    &req,
                    mode_v,
                    Route {
                        model,
                        account: "work",
                    },
                )
            })
            .flatten();
        let mode_name = crate::sources::ROUTING_MODES
            .get(board.routing_mode)
            .copied()
            .unwrap_or("Active")
            .to_owned();
        Ok(format_fixture_simulation(
            task_kind,
            level,
            stage,
            mode_name,
            outcome.map(|o| (o.executes.model, o.executes.account)),
        ))
    }
    fn promote_route(&self, account: &str) -> Result<(), String> {
        orbist_trace::skip!("Reorder fixture rules only");
        let mut board = self.models.borrow_mut();
        if let Some(at) = board
            .route_order
            .iter()
            .position(|(id, _, _)| id == account)
            && at > 0
        {
            board.route_order.swap(at - 1, at);
        }
        Ok(())
    }

    fn set_routing_mode(&self, mode: usize) {
        self.models.borrow_mut().routing_mode = mode;
    }
    fn set_model(&self, slot: ModelSlot, model: &str) {
        orbist_trace::skip!("Update only the selected model slot in the fixture");
        let mut board = self.models.borrow_mut();
        let target = match slot {
            ModelSlot::Level(index) => board.levels.get_mut(index).map(|row| &mut row.preferred),
            ModelSlot::Fallback(index) => board.levels.get_mut(index).map(|row| &mut row.fallback),
            ModelSlot::Task(index) => board.tasks.get_mut(index).map(|row| &mut row.model),
            ModelSlot::Decisions => Some(&mut board.decisions),
            ModelSlot::Image => Some(&mut board.image),
            ModelSlot::Mate => None,
        };
        if let Some(target) = target {
            model.clone_into(target);
        } else if slot == ModelSlot::Mate {
            model.clone_into(&mut self.intelligence.borrow_mut().mate_model);
        }
    }
    fn set_reasoning(&self, slot: ModelSlot, reasoning: usize) {
        let name = REASONING.get(reasoning).copied().unwrap_or("Medium");
        let mut board = self.models.borrow_mut();
        let target = match slot {
            ModelSlot::Level(index) => board.levels.get_mut(index).map(|row| &mut row.reasoning),
            ModelSlot::Task(index) => board.tasks.get_mut(index).map(|row| &mut row.reasoning),
            _ => None,
        };
        if let Some(target) = target {
            name.clone_into(target);
        }
    }
    fn set_summarize(&self, choice: usize) {
        self.models.borrow_mut().summarize = choice;
    }
    fn set_reporting(&self, on: bool) {
        self.models.borrow_mut().reporting = on;
    }

    fn configure_media_provider(
        &self,
        kind: orbist_protocol::MediaKind,
        name: &str,
        model: &str,
        _endpoint: &str,
        _api_key: Option<&str>,
    ) -> Result<(), String> {
        orbist_trace::skip!("FixtureSettings only updates in-memory fixture state");
        let name = name.trim();
        if name.is_empty() {
            return Err("provider name is required".to_owned());
        }
        let mut board = self.models.borrow_mut();
        match kind {
            orbist_protocol::MediaKind::Search => {
                name.clone_into(&mut board.web_search);
                board.web_search_active = true;
            }
            orbist_protocol::MediaKind::Image => {
                board.image = if model.trim().is_empty() {
                    name.to_owned()
                } else {
                    model.trim().to_owned()
                };
                board.image_active = true;
            }
        }
        Ok(())
    }

    fn withdraw_media_provider(&self, kind: orbist_protocol::MediaKind) -> Result<(), String> {
        orbist_trace::skip!("FixtureSettings only updates in-memory fixture state");
        let mut board = self.models.borrow_mut();
        match kind {
            orbist_protocol::MediaKind::Search => {
                "Withdrawn".clone_into(&mut board.web_search);
                board.web_search_active = false;
            }
            orbist_protocol::MediaKind::Image => {
                "Withdrawn".clone_into(&mut board.image);
                board.image_active = false;
            }
        }
        Ok(())
    }
}

const WORKS: [&str; 4] = ["All", "First mate", "orbist", "docs-site"];
const FIXTURE_NOW_DAY: u64 = 20_000;

fn fixture_day_label(day: u64) -> String {
    orbist_trace::skip!("Format a synthetic calendar day in the sample usage chart");
    let ago = FIXTURE_NOW_DAY.saturating_sub(day);
    let d = 14_i32 - i32::try_from(ago).unwrap_or(0);
    match d {
        1.. => format!("12-{d:02}"),
        -29..=0 => format!("11-{:02}", 30 + d),
        -60..=-30 => format!("10-{:02}", 61 + d),
        _ => format!("09-{:02}", 91 + d),
    }
}

fn fixture_account_id(provider: &str, name: &str) -> String {
    orbist_trace::skip!("Pure stable fixture account key");
    format!("{provider} · {name}")
}

fn fixture_savings_rows() -> Vec<crate::usage_projection::UsageSavingsRow> {
    orbist_trace::skip!("Static fixture System 1 savings rows for shared projection");
    let row = |days_ago: u64, hooks: &[&str], saved: u64, input, output, usd_micros| {
        crate::usage_projection::UsageSavingsRow {
            hooks: owned(hooks),
            work_id: None,
            account_id: None,
            computer: None,
            at_ms: Some((FIXTURE_NOW_DAY - days_ago) * crate::usage_projection::DAY_MS),
            before: saved + 40,
            after: 40,
            input,
            output,
            usd_micros,
        }
    };
    vec![
        row(0, &[], 1_600_000, Some(180_000), Some(10_000), Some(30_000)),
        row(0, &["Claude"], 80, Some(10), Some(2), Some(10_000)),
        row(10, &[], 4_000_000, Some(550_000), Some(0), Some(88_000)),
        row(
            10,
            &["Codex", "OpenCode"],
            1_199_920,
            Some(149_988),
            Some(0),
            Some(14_000),
        ),
        row(45, &[], 12_000_000, Some(160_000), Some(0), Some(25_000)),
        row(45, &["Claude"], 100, None, None, None),
    ]
}

#[allow(clippy::too_many_arguments)]
fn fixture_spend_row(
    key: &str,
    title: &str,
    provider: &str,
    (account, model, computer): (&str, &str, &str),
    work: &'static str,
    tokens: u64,
    cost_micros: u64,
    reported: bool,
    days_ago: u64,
    tone: Tone,
) -> crate::usage_projection::UsageSpendRow {
    orbist_trace::skip!("Constructs a static fixture spend row for shared usage_projection");
    let billing = crate::usage_projection::classify_billing(
        Some(if reported {
            orbist_engine::execution::Method::Key
        } else {
            orbist_engine::execution::Method::Subscription
        }),
        Some(if reported {
            CostKind::Reported
        } else {
            CostKind::Estimated
        }),
    );
    crate::usage_projection::UsageSpendRow {
        key: key.to_owned(),
        title: title.to_owned(),
        provider: provider.to_owned(),
        account_id: fixture_account_id(provider, account),
        account_label: account.to_owned(),
        model: model.to_owned(),
        computer: computer.to_owned(),
        work_id: Some(work.to_owned()),
        work_name: Some(work.to_owned()),
        tokens,
        money_micros: Some(cost_micros),
        cost_kind: if reported {
            CostKind::Reported
        } else {
            CostKind::Estimated
        },
        billing,
        at_ms: Some(
            FIXTURE_NOW_DAY
                .saturating_sub(days_ago)
                .saturating_mul(crate::usage_projection::DAY_MS),
        ),
        token_parts: [tokens / 2, tokens / 10, tokens / 3, tokens / 15],
        tone,
    }
}

fn fixture_spend_rows() -> Vec<crate::usage_projection::UsageSpendRow> {
    orbist_trace::skip!("Static sample spend rows with project, account, model, and date data");
    vec![
        fixture_spend_row(
            "FM3K-112",
            tr!("Fit routing on one row"),
            "Codex",
            ("Work", "gpt-5.5-codex", "this computer"),
            "orbist",
            307_000,
            1_840_000,
            false,
            0,
            Tone::Fine,
        ),
        fixture_spend_row(
            "FM3K-108",
            tr!("Compact record routing"),
            "Claude",
            ("Personal", "claude-sonnet-5-5", "this computer"),
            "First mate",
            475_000,
            2_400_000,
            true,
            1,
            Tone::Fine,
        ),
        fixture_spend_row(
            "FM3K-097",
            tr!("Fix session copy symlinks"),
            "Cursor",
            ("Pro", "composer-2", "home-server"),
            "orbist",
            77_000,
            310_000,
            false,
            2,
            Tone::Failed,
        ),
        fixture_spend_row(
            "FM3K-121",
            tr!("Codex output truncation"),
            "Codex",
            ("Studio", "gpt-5.5-codex", "studio-mac"),
            "orbist",
            981_000,
            620_000,
            true,
            0,
            Tone::Warning,
        ),
        fixture_spend_row(
            "FM3K-104",
            tr!("Linked tool usage"),
            "Claude",
            ("Team seat", "claude-sonnet-5-5", "studio-mac"),
            "First mate",
            184_000,
            950_000,
            false,
            3,
            Tone::Fine,
        ),
        fixture_spend_row(
            "FM3K-099",
            "Trim the onboarding copy",
            "Antigravity",
            ("Personal", "gemini-3-pro", "this computer"),
            "docs-site",
            96_000,
            220_000,
            false,
            4,
            Tone::Fine,
        ),
        fixture_spend_row(
            "FM3K-093",
            "Add the export button",
            "Claude",
            ("Personal", "claude-sonnet-5-5", "home-server"),
            "docs-site",
            140_000,
            700_000,
            false,
            10,
            Tone::Fine,
        ),
    ]
}

fn relocalize_account(account: &mut Account) {
    orbist_trace::skip!("Re-translates dynamic fixture account strings for the active locale");
    if account.provider == "Pi" && account.plan.starts_with("credit ") {
        account.plan = tr!("credit {amount}", amount = "$18");
    }
    account.balances = account
        .balances
        .iter()
        .map(|line| {
            line.strip_suffix(" credits")
                .or_else(|| line.strip_suffix(" Guthabeneinheiten"))
                .map_or_else(|| line.clone(), |num| format!("{num} {}", tr!("credits")))
        })
        .collect();
    if let Some(reset) = &account.reset
        && let Some(rest) = reset.strip_prefix("in ")
    {
        account.reset = Some(tr!("in {time}", time = rest));
    }
    for win in &mut account.windows {
        if let Some(used) = win.used_percent {
            win.remaining_amount = tr!("{used}% used", used = used);
        }
        if let Some(reset) = &win.reset
            && let Some(rest) = reset.strip_prefix("in ")
        {
            win.reset = Some(tr!("in {time}", time = rest));
        }
    }
}

impl UsageSource for FixtureSettings {
    fn works(&self) -> Vec<String> {
        orbist_trace::skip!("Translate the fixture scope without renaming projects");
        let mut works = owned(&WORKS);
        tr!("All").clone_into(&mut works[0]);
        works
    }

    fn usage_filtered(&self, days: u16, filter: UsageFilter) -> UsageBoard {
        orbist_trace::skip!("Supplies static fixture data to shared usage_projection");
        let mut board_accounts = self.intelligence.borrow().accounts.clone();
        for account in &mut board_accounts {
            relocalize_account(account);
        }
        let account_refs = board_accounts
            .into_iter()
            .map(|account| crate::usage_projection::UsageAccountRef {
                id: fixture_account_id(&account.provider, &account.name),
                label: account.name.clone(),
                provider: account.provider.clone(),
                holder: account.holder.clone(),
                machines: account.machines.clone(),
                quota: AccountQuotaView {
                    provider: account.provider,
                    account: account.name,
                    active: account.active,
                    stale: account.paused,
                    windows: account.windows,
                    balances: account.balances,
                },
            })
            .collect();
        let works = WORKS[1..]
            .iter()
            .map(|name| crate::usage_projection::UsageWorkChoice {
                id: (*name).to_owned(),
                label: (*name).to_owned(),
            })
            .collect();
        let savings = if filter.is_unfiltered() {
            fixture_savings_rows()
        } else {
            Vec::new()
        };
        let mut spends = fixture_spend_rows();
        spends.extend(self.extra_spends.borrow().iter().cloned());
        let mut projected =
            crate::usage_projection::project_usage(crate::usage_projection::UsageProjectionInput {
                now_ms: FIXTURE_NOW_DAY.saturating_mul(crate::usage_projection::DAY_MS),
                days,
                filter,
                works,
                spends,
                accounts: account_refs,
                savings,
                local_computer: "this computer".to_owned(),
                format: crate::usage_projection::TokenFormat::Compact,
                reverse_recent: false,
                unknown_work_label: tr!("Other work").to_owned(),
                day_label: fixture_day_label,
            });
        projected.board.shortages = if projected
            .board
            .quotas
            .iter()
            .any(|q| q.provider == "Claude")
        {
            vec![Shortage {
                affected: tr!("FM3K-118 and FM3K-120").to_owned(),
                shortfall: tr!("Claude allowance, about 30 minutes early").to_owned(),
                resets: None,
                remedy: tr!("move to Codex or wait").to_owned(),
            }]
        } else {
            Vec::new()
        };
        projected.board.claude_polling = Some(self.intelligence.borrow().claude_polling);
        projected.board.offline = self.intelligence.borrow().offline;
        projected.board
    }
}

impl SecretSource for FixtureSettings {
    fn secrets(&self) -> SecretBoard {
        orbist_trace::skip!("Return simulated reference availability without credentials");
        let mut board = self.secrets.borrow().clone();
        if !board.unlocked {
            for entry in &mut board.secrets {
                entry.available = false;
            }
        }
        board
    }
    fn end_access(&self, name: &str, usage: &str) -> Result<(), String> {
        orbist_trace::skip!("Update fixture metadata without touching credentials");
        if let Some(error) = self.end_access_error.borrow().clone() {
            return Err(error);
        }
        for secret in &mut self.secrets.borrow_mut().secrets {
            if secret.name == name && !secret.protected && secret.use_note == usage {
                secret.usage = Some(SecretUse::Unused);
                "not in use".clone_into(&mut secret.use_note);
                return Ok(());
            }
        }
        Err(tr!("Unavailable").to_owned())
    }
    fn add_secret(&self, name: &str, _: &str) -> Result<(), String> {
        orbist_trace::skip!("Preview saves only the display name");
        let mut board = self.secrets.borrow_mut();
        if board.secrets.iter().all(|secret| secret.name != name) {
            board.secrets.push(Secret {
                available: true,
                name: name.to_owned(),
                usage: Some(SecretUse::Unused),
                use_note: "not in use".to_owned(),
                protected: false,
            });
        }
        Ok(())
    }
    fn replace_secret(&self, name: &str, usage: &str, _: &str) -> Result<(), String> {
        orbist_trace::skip!("The preview never retains credentials");
        let board = self.secrets.borrow();
        if board.unlocked
            && board
                .secrets
                .iter()
                .any(|entry| !entry.protected && entry.name == name && entry.use_note == usage)
        {
            Ok(())
        } else {
            Err(tr!("Unavailable").to_owned())
        }
    }
    fn secret_value(&self, name: &str) -> Option<String> {
        self.secrets
            .borrow()
            .secrets
            .iter()
            .any(|secret| secret.name == name)
            .then(|| "fixture-value".to_owned())
    }
    fn check_keyring(&self) {
        self.secrets.borrow_mut().unlocked = true;
    }
    fn export_history(&self) -> Result<String, String> {
        orbist_trace::skip!("Fixture has no local vault");
        Err("Preview only".into())
    }
    fn check_secret(&self, _: &str) -> Result<(), String> {
        orbist_trace::skip!("Preview never launches children");
        Err("Preview only".into())
    }
    fn custom_endpoint(&self, _: &str, _: String) -> Result<(), String> {
        orbist_trace::skip!("Preview never transmits credentials");
        Err("Preview only".into())
    }
    fn delete_history(&self) {
        self.secrets.borrow_mut().reads.clear();
    }
}

impl IntegrationSource for FixtureSettings {
    fn integration_request(
        &self,
        _request: orbist_protocol::LocalRequest,
    ) -> Result<Option<String>, String> {
        orbist_trace::skip!("Preview cannot start host programs");
        Err(tr!("Connect on the host computer").to_owned())
    }
    fn integrations(&self) -> Vec<Integration> {
        self.integrations.borrow().clone()
    }
    fn set_action(&self, name: &str, action: &str, on: bool) {
        for integration in self.integrations.borrow_mut().iter_mut() {
            if integration.name == name {
                for entry in &mut integration.actions {
                    if entry.name == action {
                        entry.on = on;
                    }
                }
            }
        }
    }
    fn check_integration(&self, name: &str) {
        for integration in self.integrations.borrow_mut().iter_mut() {
            if integration.name == name {
                integration.healthy = true;
            }
        }
    }
    fn remove_integration(&self, name: &str) {
        self.integrations
            .borrow_mut()
            .retain(|integration| integration.name != name);
    }
    fn identity(&self) -> Identity {
        orbist_trace::skip!("Fixture identity projection with no saved integrations");
        Identity {
            name: "octo-example".to_owned(),
            email: "octo@example.com".to_owned(),
            signed_in_on: (2, 3),
            saved_integrations: None,
            notes: 12,
            google_content: "1.2 GB".to_owned(),
        }
    }
    fn forge(&self) -> crate::sources::ForgeBoard {
        orbist_trace::skip!("Fixture forge projection with no live sign-in");
        self.forge.borrow().clone()
    }
    fn set_paused(&self, name: &str, paused: bool) {
        for integration in self.integrations.borrow_mut().iter_mut() {
            if integration.name == name {
                integration.paused = paused;
            }
        }
    }
}

fn fixture_window(
    id: &str,
    label: &str,
    pool: &str,
    model: Option<&str>,
    used: u8,
    expected: Option<u8>,
    reset: Option<&str>,
) -> QuotaWindowView {
    orbist_trace::skip!("Static fixture window for the interactive preview");
    let remaining = 100_u8.saturating_sub(used);
    QuotaWindowView {
        id: id.to_owned(),
        label: label.to_owned(),
        pool: Some(pool.to_owned()),
        model: model.map(str::to_owned),
        used_percent: Some(used),
        remaining_percent: Some(remaining),
        remaining_amount: format!("{used}% used"),
        unit: "%".to_owned(),
        expected,
        reset: reset.map(|time| tr!("in {time}", time = time)),
        stale: false,
        exhausted: remaining == 0,
    }
}

fn fixture_account_windows(
    provider: &str,
    used: u8,
    expected: u8,
    reset: Option<&str>,
) -> Vec<QuotaWindowView> {
    orbist_trace::skip!("Builds static sample quota windows per provider");
    match provider {
        "Claude" => vec![
            fixture_window(
                "session",
                "5-hour session",
                "claude",
                None,
                used,
                Some(expected),
                reset,
            ),
            fixture_window(
                "weekly",
                "Weekly",
                "claude",
                None,
                used.saturating_add(14).min(100),
                Some(50),
                Some("3d 12h"),
            ),
            fixture_window(
                "weekly:fable",
                "Fable weekly",
                "claude",
                Some("fable"),
                used.saturating_add(24).min(100),
                Some(50),
                Some("3d 12h"),
            ),
        ],
        "Codex" => vec![
            fixture_window(
                "session",
                "5-hour session",
                "codex",
                None,
                used,
                Some(expected),
                reset,
            ),
            fixture_window(
                "weekly",
                "Weekly",
                "codex",
                None,
                used.saturating_add(20).min(100),
                Some(45),
                Some("4d 6h"),
            ),
        ],
        "Antigravity" => vec![
            fixture_window(
                "gemini-weekly",
                "Gemini weekly",
                "gemini",
                None,
                used,
                Some(expected),
                reset,
            ),
            fixture_window(
                "claude-5h",
                "Claude 5-hour",
                "claude",
                None,
                22,
                Some(40),
                Some("2h 40m"),
            ),
        ],
        _ => Vec::new(),
    }
}

fn sample_account(
    provider: &str,
    name: &str,
    plan: &str,
    (used, expected): (u8, u8),
    reset: Option<&str>,
    machines: &[&str],
) -> Account {
    orbist_trace::skip!("Builds one static sample account with windows and extra balance");
    let supports_windows = matches!(provider, "Claude" | "Codex" | "Antigravity");
    let balances = match provider {
        "Claude" if name == "Personal" => vec!["USD 12.40 / 50.00".to_owned()],
        "Codex" if name == "Work" => vec![format!("14.50 {}", tr!("credits"))],
        _ => Vec::new(),
    };
    Account {
        provider: provider.to_owned(),
        name: name.to_owned(),
        plan: plan.to_owned(),
        method: "Subscription".into(),
        version: "2".into(),
        origin: orbist_engine::execution::AccountOrigin::Saved,
        auth_method: None,
        native_identity_changed: false,
        priority: 0,
        cap: None,
        models: Vec::new(),
        models_are_general: false,
        running_tasks: Vec::new(),
        holder: machines.first().map(|s| (*s).to_owned()),
        first_mate: false,
        used: supports_windows.then_some(used),
        expected: supports_windows.then_some(expected),
        reset: supports_windows
            .then_some(reset)
            .flatten()
            .map(|time| tr!("in {time}", time = time)),
        windows: fixture_account_windows(provider, used, expected, reset),
        balances,
        machines: owned(machines),
        active: false,
        paused: false,
        credential_expired: false,
    }
}

fn apply_fixture_metadata(accounts: &mut [Account]) {
    orbist_trace::skip!("Static preview account identities and routing policy");
    for (index, entry) in accounts.iter_mut().enumerate() {
        entry.active = index == 0 || index == 5;
        entry.paused = index == 4;
        match (entry.provider.as_str(), entry.name.as_str()) {
            ("Claude", "Personal") => {
                entry.first_mate = true;
                entry.priority = 2;
                entry.cap = Some(3);
                entry.models = owned(&["claude-sonnet-5-5", "claude-opus-4-6"]);
            }
            ("Codex", "Work") => {
                entry.origin = orbist_engine::execution::AccountOrigin::Saved;
                entry.priority = 1;
                entry.cap = Some(2);
                entry.models = owned(&["gpt-5.5", "gpt-5.4-mini"]);
            }
            ("Codex", "Studio") => {
                entry.origin = orbist_engine::execution::AccountOrigin::Native;
                entry.models = owned(&["gpt-5.5"]);
            }
            ("Antigravity", "Personal") => {
                entry.auth_method = Some("oauth_personal".to_owned());
                entry.models = owned(&["gemini-2.5-pro", "claude-sonnet-4-5"]);
            }
            _ => {}
        }
    }
}

fn intelligence() -> IntelligenceBoard {
    orbist_trace::skip!("Builds static sample accounts");
    let account = sample_account;
    let mut accounts = vec![
        account(
            "Claude",
            "Personal",
            "Max 20x",
            (48, 44),
            Some("3h 10m"),
            &["this computer", "home-server"],
        ),
        account(
            "Codex",
            "Work",
            "Pro",
            (31, 52),
            Some("1d 4h"),
            &["this computer"],
        ),
        account(
            "Antigravity",
            "Personal",
            "AI Pro",
            (74, 40),
            Some("2d"),
            &["this computer"],
        ),
        account(
            "Cursor",
            "Pro",
            "Grok Build",
            (55, 55),
            Some("9d"),
            &["this computer"],
        ),
        account(
            "Pi",
            "OpenRouter",
            &tr!("credit {amount}", amount = "$18"),
            (22, 30),
            None,
            &["this computer"],
        ),
        account(
            "Claude",
            "Team seat",
            "Team",
            (63, 41),
            Some("5h 20m"),
            &["studio-mac"],
        ),
        account(
            "Codex",
            "Studio",
            "Plus",
            (12, 20),
            Some("3d"),
            &["studio-mac"],
        ),
    ];
    apply_fixture_metadata(&mut accounts);
    IntelligenceBoard {
        remote: false,
        offline: false,
        claude_polling: orbist_engine::execution::ClaudePollingPolicy::default(),
        starting: None,
        sign_ins: Vec::new(),
        provider_modes: accounts
            .iter()
            .map(|a| (a.provider.clone(), false))
            .collect(),
        accounts,
        as_of: "09:40".to_owned(),
        mate_model: "claude-sonnet-5-5".to_owned(),
        mate_account: "Claude · Personal".to_owned(),
    }
}

impl FixtureSettings {
    fn forge_sign_in(&self, request: &SignIn) -> bool {
        orbist_trace::skip!("Simulated forge sign-in never contacts a forge");
        let mut board = self.forge.borrow_mut();
        match request {
            SignIn::Forge { forge, existing } => {
                let signed = *existing;
                board.sign_ins = vec![orbist_protocol::AccountSignInView {
                    session: format!("{forge}-1"),
                    provider: forge.clone(),
                    account: if signed {
                        "octo-example".to_owned()
                    } else {
                        String::new()
                    },
                    state: if signed {
                        orbist_protocol::AccountSignInState::SignedIn
                    } else {
                        orbist_protocol::AccountSignInState::Waiting
                    },
                    url: (!signed).then(|| "https://github.com/login/device".to_owned()),
                    device_code: (!signed).then(|| "DEMO-1234".to_owned()),
                    needs_code: false,
                    detail: String::new(),
                    recovery: String::new(),
                    install: String::new(),
                    existing: !signed,
                    reason: String::new(),
                }];
                if signed {
                    board.connected = Some("octo-example".to_owned());
                }
            }
            SignIn::CancelForge(session) => {
                board.sign_ins.retain(|login| &login.session != session);
            }
            SignIn::Disconnect(_) => {
                board.connected = None;
                board.sign_ins.clear();
            }
            SignIn::Start { .. } | SignIn::Submit(..) | SignIn::Cancel(_) => return false,
        }
        true
    }
}

impl IntelligenceSource for FixtureSettings {
    fn account_sign_in(&self, request: SignIn) -> Result<(), String> {
        orbist_trace::skip!("Simulated sign-in never contacts a provider");
        if self.forge_sign_in(&request) {
            return Ok(());
        }
        let mut board = self.intelligence.borrow_mut();
        match request {
            SignIn::Start {
                provider,
                replace,
                device,
            } => {
                board
                    .sign_ins
                    .retain(|login| Some(&login.session) != replace.as_ref());
                let account = format!("{provider}-{}", board.sign_ins.len() + 1);
                let claude = provider == "claude";
                board.sign_ins.push(orbist_protocol::AccountSignInView {
                    session: account.clone(),
                    account,
                    needs_code: claude,
                    provider,
                    url: (device && !claude)
                        .then(|| "https://auth.openai.com/codex/device".to_owned()),
                    device_code: device.then(|| "DEMO-1234".to_owned()),
                    state: orbist_protocol::AccountSignInState::Waiting,
                    detail: String::new(),
                    recovery: "claude auth login --claudeai".to_owned(),
                    install: String::new(),
                    existing: false,
                    reason: if claude {
                        "link_missing".to_owned()
                    } else {
                        String::new()
                    },
                });
            }
            SignIn::Cancel(session) => board.sign_ins.retain(|login| login.session != session),
            SignIn::Submit(session, _) => {
                if let Some(login) = board
                    .sign_ins
                    .iter_mut()
                    .find(|login| login.session == session)
                {
                    login.needs_code = false;
                    login.state = orbist_protocol::AccountSignInState::SignedIn;
                }
            }
            SignIn::Forge { .. } | SignIn::CancelForge(_) | SignIn::Disconnect(_) => {}
        }
        Ok(())
    }
    fn intelligence(&self) -> IntelligenceBoard {
        orbist_trace::skip!("Returns in-memory fixture intelligence board");
        let mut board = self.intelligence.borrow().clone();
        for account in &mut board.accounts {
            relocalize_account(account);
        }
        board
    }
    fn set_provider_mode(&self, provider: &str, one_active: bool) {
        orbist_trace::skip!("Updates the sample provider control");
        self.intelligence
            .borrow_mut()
            .provider_modes
            .insert(provider.to_owned(), one_active);
    }
    fn cli_versions(&self) -> Vec<crate::sources::CliVersionRow> {
        orbist_trace::skip!("Static per-host CLI inventory for the settings preview");
        let local = crate::sources::CliVersionRow {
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
            active_sessions: 1,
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
        let remote = crate::sources::CliVersionRow {
            host: "studio-mac".into(),
            harness: "codex".into(),
            provider: "Codex".into(),
            installed: Some("0.142.0".into()),
            available: Some("0.143.0".into()),
            install_method: "Homebrew".into(),
            runnable: false,
            manual_command: "brew upgrade --cask codex".into(),
            active_sessions: 0,
            local: false,
            ..local.clone()
        };
        vec![local, remote]
    }
    fn refresh_accounts(&self) {
        orbist_trace::skip!("Refresh delivers the fixture sign-in view");
        let mut board = self.intelligence.borrow_mut();
        board.starting = None;
        "just now".clone_into(&mut board.as_of);
    }
    fn refresh_account(&self, id: &str) -> Result<(), String> {
        orbist_trace::skip!("Refreshes a single fixture account");
        let mut board = self.intelligence.borrow_mut();
        if !board.accounts.iter().any(|account| account.id() == id) {
            return Err("Account disconnected".into());
        }
        "just now".clone_into(&mut board.as_of);
        Ok(())
    }
    fn reconnect_account(&self, id: &str, device: bool) -> Result<(), String> {
        orbist_trace::skip!("Starts a simulated reconnect for a fixture account");
        let mut board = self.intelligence.borrow_mut();
        let Some(account) = board.accounts.iter().find(|account| account.id() == id) else {
            return Err("Account disconnected".into());
        };
        let provider = account.provider.to_ascii_lowercase();
        let account_name = account.name.clone();
        let session = format!("reconnect-{}", board.sign_ins.len() + 1);
        board.sign_ins.push(orbist_protocol::AccountSignInView {
            session,
            provider: provider.clone(),
            account: account_name,
            needs_code: provider == "claude",
            url: (device && provider != "claude")
                .then(|| "https://auth.openai.com/codex/device".to_owned()),
            device_code: device.then(|| "RECO-1234".to_owned()),
            state: orbist_protocol::AccountSignInState::Waiting,
            detail: String::new(),
            recovery: String::new(),
            install: String::new(),
            existing: true,
            reason: String::new(),
        });
        Ok(())
    }
    fn set_claude_polling(&self, enabled: bool, interval_seconds: u64) -> Result<(), String> {
        orbist_trace::skip!("Stores simulated Claude usage polling policy");
        let mut board = self.intelligence.borrow_mut();
        board.claude_polling = orbist_engine::execution::ClaudePollingPolicy {
            enabled,
            interval_seconds: orbist_engine::execution::clamp_claude_interval(interval_seconds),
        };
        Ok(())
    }
    fn configure_account(
        &self,
        id: &str,
        setting: orbist_protocol::local::AccountSetting,
        value: String,
    ) -> Result<(), String> {
        use orbist_protocol::local::AccountSetting as Field;
        orbist_trace::skip!("Applies fixture account setting edits in memory");
        let mut board = self.intelligence.borrow_mut();
        let Some(account) = board.accounts.iter_mut().find(|account| account.id() == id) else {
            return Err("Account disconnected".into());
        };
        match setting {
            Field::Priority => {
                account.priority = value
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| "Enter a whole number 0 or greater")?;
                Ok(())
            }
            Field::Cap if value.trim() == "off" => {
                account.cap = None;
                Ok(())
            }
            Field::Cap => {
                account.cap = Some(
                    value
                        .trim()
                        .parse::<u32>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or("Enter a positive whole number")?,
                );
                Ok(())
            }
            _ => Ok(()),
        }
    }
    fn change_account(&self, id: &str, change: AccountChange) {
        orbist_trace::skip!("Preview account edits stay in memory");
        let mut board = self.intelligence.borrow_mut();
        let Some(found) = board.accounts.iter().position(|account| account.id() == id) else {
            return;
        };
        match change {
            AccountChange::Activate => {
                let machine = board.accounts[found].machines.first().cloned();
                for account in &mut board.accounts {
                    if account.machines.first() == machine.as_ref() {
                        account.active = account.id() == id;
                    }
                }
            }
            AccountChange::Pause => {
                board.accounts[found].paused = !board.accounts[found].paused;
            }
            AccountChange::Disconnect => {
                board.accounts.remove(found);
            }
            AccountChange::FirstMate => id.clone_into(&mut board.mate_account),
            AccountChange::AcceptIdentity => {
                board.accounts[found].native_identity_changed = false;
            }
        }
    }
}

impl PanelSource for FixtureSettings {
    fn panel_entries(&self) -> Vec<PanelEntry> {
        self.panels.borrow().clone()
    }
    fn cycle_panel(&self, name: &str) {
        cycle_panel(&mut self.panels.borrow_mut(), name);
    }
    fn move_panel(&self, name: &str, right: bool, bottom: bool) {
        move_panel(&mut self.panels.borrow_mut(), name, right, bottom);
    }
    fn remove_panel(&self, name: &str) {
        self.panels.borrow_mut().retain(|panel| panel.name != name);
    }
    fn reset_panels(&self) {
        *self.panels.borrow_mut() = default_panels();
    }
}

impl RunbookSource for FixtureSettings {
    fn runbooks(&self) -> Vec<Runbook> {
        self.runbooks.borrow().clone()
    }
    fn skill_items(&self) -> Vec<crate::sources::SkillItem> {
        orbist_trace::skip!(
            "Projects fixture runbooks into skills with disk hashes and sync errors"
        );
        let errors = self.skill_sync_errors.borrow();
        self.runbooks()
            .into_iter()
            .map(|book| {
                let slug = orbist_engine::work::runbook_to_skill_slug(&book.name);
                let disk_hash = book
                    .yours
                    .then(|| orbist_engine::work::skill_content_hash(&book.hint));
                let sync_error = errors.get(&slug).cloned();
                crate::sources::SkillItem {
                    slug,
                    description: book.hint.clone(),
                    body: book.hint,
                    name: book.name,
                    on: book.on,
                    scope: if book.yours {
                        crate::sources::SkillScope::Personal
                    } else {
                        crate::sources::SkillScope::BuiltIn
                    },
                    project: 0,
                    icon: book.icon,
                    experimental: book.experimental,
                    origin_label: if book.yours {
                        "Personal".to_owned()
                    } else {
                        "Built in".to_owned()
                    },
                    disk_hash,
                    sync_error,
                }
            })
            .collect()
    }

    fn skills_folder(&self) -> String {
        orbist_trace::skip!("Fixture personal skills folder path");
        "~/.local/state/orbist/skills".to_owned()
    }
    fn open_skills_folder(&self) -> Result<crate::sources::SkillsFolderOutcome, String> {
        orbist_trace::skip!("Returns injected fixture folder outcome or default ready notice");
        if let Some(result) = self.open_skills_folder_result.borrow().clone() {
            return result;
        }
        Ok(crate::sources::SkillsFolderOutcome {
            path: self.skills_folder(),
            opened: false,
            note: Some(crate::sources::SkillsFolderNote::Ready),
        })
    }
    fn copy_runbook(&self, name: &str) {
        orbist_trace::skip!("Preview copies are confined to the fixture");
        drop(self.copy_runbook_result(name));
    }
    fn copy_runbook_result(&self, name: &str) -> Result<String, String> {
        orbist_trace::skip!("Preview copies check for duplicates and stay in memory");
        let mut books = self.runbooks.borrow_mut();
        let copy_name = orbist_engine::work::copy_skill_name(name);
        if books.iter().any(|b| b.yours && b.name == copy_name) {
            return Err(format!("{copy_name} already exists"));
        }
        let target_slug = orbist_engine::work::runbook_to_skill_slug(name);
        let Some(mut book) = books
            .iter()
            .find(|b| {
                !b.yours
                    && (b.name == name
                        || orbist_engine::work::runbook_to_skill_slug(&b.name) == target_slug)
            })
            .cloned()
        else {
            return Err("No such skill".to_owned());
        };
        book.yours = true;
        book.name.clone_from(&copy_name);
        books.push(book);
        Ok(copy_name)
    }

    fn toggle_runbook(&self, name: &str) {
        orbist_trace::skip!("In-memory fixture toggle for skill/runbook");
        let slug = orbist_engine::work::runbook_to_skill_slug(name);
        for runbook in self.runbooks.borrow_mut().iter_mut() {
            if runbook.name == name
                || orbist_engine::work::runbook_to_skill_slug(&runbook.name) == slug
            {
                runbook.on = !runbook.on;
            }
        }
    }

    fn toggle_skill(&self, _project: u64, slug: &str, enabled: bool) -> Result<(), String> {
        orbist_trace::skip!("Fixture skill toggle updates in-memory state");
        for runbook in self.runbooks.borrow_mut().iter_mut() {
            if orbist_engine::work::runbook_to_skill_slug(&runbook.name) == slug
                || runbook.name == slug
            {
                runbook.on = enabled;
            }
        }
        Ok(())
    }

    fn save_skill(
        &self,
        project: u64,
        name: &str,
        description: &str,
        body: &str,
        enabled: bool,
    ) -> Result<crate::sources::SkillItem, String> {
        orbist_trace::skip!("Delegates fixture skill save to checked save");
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
        orbist_trace::skip!("Fixture skill save validates and updates in-memory list");
        let validation = orbist_engine::work::validate_skill(name, description, body);
        if !validation.ok {
            return Err(validation
                .errors
                .into_iter()
                .map(|e| e.message)
                .collect::<Vec<_>>()
                .join("; "));
        }
        let trimmed = name.trim().to_owned();
        let hint = if description.trim().is_empty() {
            body.lines().next().unwrap_or_default().trim().to_owned()
        } else {
            description.trim().to_owned()
        };
        let lookup_slug = if expected_disk_hash.is_some() {
            target_slug.unwrap_or(&validation.slug).to_owned()
        } else {
            validation.slug.clone()
        };
        let mut books = self.runbooks.borrow_mut();
        if let Some(existing) = books
            .iter_mut()
            .find(|b| b.yours && orbist_engine::work::runbook_to_skill_slug(&b.name) == lookup_slug)
        {
            if project == 0 {
                match expected_disk_hash {
                    None => return Err(format!("{trimmed} already exists")),
                    Some(expected)
                        if orbist_engine::work::skill_content_hash(&existing.hint) != expected =>
                    {
                        return Err(format!("changed_on_disk:{trimmed}"));
                    }
                    Some(_) => {}
                }
            }
            existing.name.clone_from(&trimmed);
            existing.hint.clone_from(&hint);
            existing.on = enabled;
        } else if expected_disk_hash.is_some() && project == 0 {
            return Err(format!("changed_on_disk:{trimmed}"));
        } else {
            books.push(Runbook {
                name: trimmed.clone(),
                hint: hint.clone(),
                on: enabled,
                yours: true,
                icon: "runbooks",
                experimental: false,
            });
        }
        let disk_hash = (project == 0).then(|| orbist_engine::work::skill_content_hash(&hint));
        Ok(crate::sources::SkillItem {
            slug: lookup_slug,
            name: trimmed,
            description: hint,
            body: body.to_owned(),
            on: enabled,
            scope: if project == 0 {
                crate::sources::SkillScope::Personal
            } else {
                crate::sources::SkillScope::Project
            },
            project,
            icon: "runbooks",
            experimental: false,
            origin_label: if project == 0 {
                "Personal".to_owned()
            } else {
                "Project".to_owned()
            },
            disk_hash,
            sync_error: None,
        })
    }

    fn delete_skill(
        &self,
        project: u64,
        slug: &str,
        expected_disk_hash: Option<&str>,
    ) -> Result<(), String> {
        orbist_trace::skip!("Fixture skill delete checks hash and removes from in-memory list");
        let mut books = self.runbooks.borrow_mut();
        if project == 0
            && let Some(existing) = books
                .iter()
                .find(|b| b.yours && orbist_engine::work::runbook_to_skill_slug(&b.name) == slug)
            && expected_disk_hash
                != Some(orbist_engine::work::skill_content_hash(&existing.hint).as_str())
        {
            return Err(format!("changed_on_disk:{slug}"));
        }
        books.retain(|b| !b.yours || orbist_engine::work::runbook_to_skill_slug(&b.name) != slug);
        Ok(())
    }
    fn proposal(&self) -> Option<Vec<Fact>> {
        self.feedback.borrow().proposal()
    }
    fn approve_proposal(&self, wording: Option<&str>) {
        let rule = self
            .feedback
            .borrow()
            .proposal()
            .and_then(|rows| rows.into_iter().next());
        if let Some(rule) = rule {
            self.runbooks.borrow_mut().push(Runbook {
                name: wording.map_or(rule.value, str::to_owned),
                hint: "Added from your corrections".to_owned(),
                on: true,
                yours: true,
                icon: "book",
                experimental: false,
            });
            self.feedback.borrow_mut().dismissed = true;
        }
    }
    fn dismiss_proposal(&self) {
        self.feedback.borrow_mut().dismissed = true;
    }
}

impl AutomationSource for FixtureSettings {
    fn system_time_zone(&self) -> (String, bool) {
        orbist_trace::skip!("Fixture supplies raw system zone data to engine resolver");
        match self.system_zone.borrow().as_ref() {
            Some(raw) => orbist_engine::desktop::resolve_default_time_zone(raw.as_deref()),
            None => orbist_engine::desktop::system_time_zone(),
        }
    }
    fn rules(&self) -> Vec<Rule> {
        self.rules.borrow().clone()
    }
    fn create_rule(&self) {
        orbist_trace::skip!("In-memory automation sample");
        let mut rules = self.rules.borrow_mut();
        if let Some(mut draft) = rules.first().cloned() {
            draft.name = "New automation".into();
            draft.approved = None;
            draft.what.clear();
            rules.push(draft);
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn create_rule_draft(
        &self,
        _request_id: &str,
        name: &str,
        project: Option<u64>,
        draft: &RuleDraft,
        zone: &str,
        placement: &orbist_engine::desktop::RulePlacement,
        fallback_to_auto: bool,
    ) -> Result<usize, String> {
        orbist_trace::skip!("In-memory automation draft creation");
        self.create_rule_calls.set(self.create_rule_calls.get() + 1);
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Name is required".to_owned());
        }
        if let Some(error) = self.create_rule_error.borrow_mut().take() {
            return Err(error);
        }
        let mut rules = self.rules.borrow_mut();
        rules.push(Rule {
            name: trimmed.to_owned(),
            project_id: project,
            project: self
                .projects
                .borrow()
                .iter()
                .find(|p| Some(p.id) == project)
                .map_or_default(|p| p.project.name.clone()),
            when: draft.when.clone(),
            what: draft.what.clone(),
            only_if: draft.only_if.clone(),
            next_run: draft.when.clone(),
            approved: None,
            paused: false,
            icon: "clock",
            minutes: draft.minutes,
            zone: zone.to_owned(),
            placement: placement.clone(),
            fallback_to_auto,
        });
        Ok(rules.len() - 1)
    }
    fn set_rule_placement(
        &self,
        index: usize,
        placement: &orbist_engine::desktop::RulePlacement,
        fallback_to_auto: bool,
    ) -> Result<(), String> {
        orbist_trace::skip!("In-memory rule placement update clears approval");
        let mut rules = self.rules.borrow_mut();
        let Some(rule) = rules.get_mut(index) else {
            return Err("No such rule".to_owned());
        };
        if rule.placement != *placement || rule.fallback_to_auto != fallback_to_auto {
            rule.placement = placement.clone();
            rule.fallback_to_auto = fallback_to_auto;
            rule.approved = None;
        }
        Ok(())
    }
    fn pause_rule(&self, index: usize, paused: bool) {
        orbist_trace::skip!("In-memory pause sample");
        if let Some(rule) = self.rules.borrow_mut().get_mut(index) {
            rule.paused = paused;
        }
    }
    fn pause_all(&self) {
        for rule in self.rules.borrow_mut().iter_mut() {
            rule.paused = true;
        }
    }
    fn resume_all(&self) {
        for rule in self.rules.borrow_mut().iter_mut() {
            rule.paused = false;
        }
    }
    fn approve(&self, index: usize, declared: &str) -> bool {
        let mut rules = self.rules.borrow_mut();
        let Some(rule) = rules.get_mut(index) else {
            return false;
        };
        let exact = rule.declared() == declared;
        if exact {
            rule.approved = Some(declared.to_owned());
            rule.paused = false;
        }
        exact
    }
    fn edit_rule(&self, index: usize, what: &str) {
        if let Some(rule) = self.rules.borrow_mut().get_mut(index) {
            what.clone_into(&mut rule.what);
        }
    }
    fn save_rule(&self, index: usize, draft: &RuleDraft) {
        if let Some(rule) = self.rules.borrow_mut().get_mut(index) {
            draft.when.clone_into(&mut rule.when);
            draft.what.clone_into(&mut rule.what);
            draft.only_if.clone_into(&mut rule.only_if);
            rule.minutes = draft.minutes;
        }
    }
    fn choose_rule(&self, index: usize, choice: &RuleChoice) {
        orbist_trace::skip!("Fixture form edits are in memory only");
        if let Some(rule) = self.rules.borrow_mut().get_mut(index) {
            match choice {
                RuleChoice::Frequency(frequency) => {
                    let time = rule.schedule().1.to_owned();
                    rule.when = format!("{frequency} at {time}");
                }
                RuleChoice::Zone(zone) => zone.clone_into(&mut rule.zone),
                RuleChoice::Project(id, project) => {
                    rule.project_id = Some(*id);
                    project.clone_into(&mut rule.project);
                    rule.approved = None;
                    if !self.rule_pin_fits(Some(*id), &rule.placement) {
                        rule.placement = orbist_engine::desktop::RulePlacement::Auto;
                        rule.fallback_to_auto = false;
                    }
                }
            }
        }
    }
    fn delete_rule(&self, index: usize) {
        let mut rules = self.rules.borrow_mut();
        if index < rules.len() {
            rules.remove(index);
        }
    }
    fn history(&self, index: usize) -> Vec<(String, String)> {
        orbist_trace::skip!("Fixture history includes a held occurrence for retry");
        match self.rules.borrow().get(index) {
            Some(rule) if rule.name == "Dependency sweep" => vec![(
                "Dec 14".to_owned(),
                "Waiting for studio-mac: offline".to_owned(),
            )],
            Some(rule) if rule.approved.is_some() => vec![
                ("Dec 14".to_owned(), "Ran, opened one card".to_owned()),
                ("Dec 13".to_owned(), "Skipped, nothing new".to_owned()),
            ],
            _ => Vec::new(),
        }
    }
    fn notes(&self, _: usize) -> String {
        "Your first mate keeps what it learned from earlier runs here.".to_owned()
    }
    fn processes(&self) -> Vec<Process> {
        self.processes.borrow().clone()
    }
    fn check_process(&self, name: &str) {
        for process in self.processes.borrow_mut().iter_mut() {
            if process.name == name {
                "checked just now".clone_into(&mut process.checked);
            }
        }
    }
    fn remove_process(&self, name: &str) {
        self.processes
            .borrow_mut()
            .retain(|process| process.name != name);
    }
    fn heavy_summary(&self) -> Option<HeavySummary> {
        orbist_trace::skip!("Read-only fixture heavy summary");
        self.heavy.borrow().clone()
    }
    fn background_service(&self) -> Option<BackgroundService> {
        orbist_trace::skip!("Read-only fixture background service report");
        self.background_service.borrow().clone()
    }
    fn restart_fsevents(&self, confirmed: bool) -> Result<String, String> {
        orbist_trace::skip!("Fixture macOS fseventsd restart simulation");
        if !confirmed {
            return Err("confirmation required".to_owned());
        }
        let mut service = self.background_service.borrow_mut();
        match service.as_mut() {
            Some(report) if report.supported => {
                report.authorized = Some(true);
                let outcome = "fseventsd restarted".to_owned();
                report.last_action = Some(outcome.clone());
                Ok(outcome)
            }
            _ => Err("fseventsd restart is unsupported on this computer".to_owned()),
        }
    }
}

type Step = (&'static str, &'static str, &'static str, bool);

fn turn(tokens: &str, share: u8, message: &str, calls: &[Step]) -> Turn {
    Turn {
        tokens: tokens.to_owned(),
        share,
        message: message.to_owned(),
        calls: calls
            .iter()
            .map(|&(tool, args, cost, failed)| Call {
                tool: tool.to_owned(),
                args: args.to_owned(),
                cost: cost.to_owned(),
                failed,
            })
            .collect(),
    }
}

fn trace(key: &str, provider: &str, model: &str, duration: &str, turns: Vec<Turn>) -> Trace {
    Trace {
        key: key.to_owned(),
        provider: provider.to_owned(),
        model: model.to_owned(),
        duration: duration.to_owned(),
        input: "41k".to_owned(),
        output: "9.8k".to_owned(),
        turns,
        done: None,
    }
}

fn traces() -> Vec<Trace> {
    let mut first = trace(
        "FM3K-112",
        "Codex",
        "gpt-5.5-codex",
        "14m 20s",
        vec![
            turn(
                "4.1k / 0.9k",
                20,
                "Read the task and the failing test",
                &[
                    ("read_file", "src/core/pi/modelRuntime.ts", "1.2k", false),
                    ("grep", "SessionFactory src/", "0.8k", false),
                ],
            ),
            turn(
                "9.6k / 2.4k",
                60,
                "Plan the change in three steps",
                &[
                    (
                        "edit_file",
                        "src/renderer/tasks/Row.tsx +18 -4",
                        "0.9k",
                        false,
                    ),
                    ("bash", "pnpm test row.test.ts · exit 1", "2.0k", true),
                ],
            ),
            turn(
                "7.0k / 1.7k",
                44,
                "Fix the failing assertion",
                &[
                    ("edit_file", "tests/row.test.ts +2 -2", "0.4k", false),
                    ("bash", "pnpm test row.test.ts · exit 0", "1.1k", false),
                ],
            ),
        ],
    );
    first.done = Some("Done · landed on the shelf".to_owned());
    let second = trace(
        "FM3K-108",
        "Claude",
        "claude-sonnet-5-5",
        "9m 02s",
        vec![turn("2.2k / 0.4k", 14, "Fix the failing assertion", &[])],
    );
    let mut all = vec![first, second];
    for (key, provider, model, duration) in [
        ("FM3K-097", "Cursor", "composer-2", "3m 41s"),
        ("FM3K-121", "Codex", "gpt-5.5-codex", "22m 10s"),
        ("FM3K-104", "Claude", "claude-sonnet-5-5", "6m 33s"),
        ("FM3K-099", "Antigravity", "gemini-3-pro", "4m 18s"),
        ("first mate", "Claude", "claude-opus", "1h 02m"),
    ] {
        all.push(trace(key, provider, model, duration, Vec::new()));
    }
    all
}

impl crate::sources::GeneralSource for FixtureSettings {
    fn general(&self) -> GeneralView {
        orbist_trace::skip!("Read only the preview preferences");
        self.general.borrow().clone()
    }
    fn set_general(&self, choice: GeneralChoice) -> Result<(), String> {
        orbist_trace::skip!("Preview changes stay in memory");
        let mut view = self.general.borrow_mut();
        match choice {
            GeneralChoice::StartAtLogin(on) => view.start_at_login.on = on,
            GeneralChoice::Notify(on) => view.notify.on = on,
            GeneralChoice::ShowInDock(_) => return Err(tr!("Mac only").to_owned()),
            GeneralChoice::KeepFiles(on) => view.keep_files = on,
            GeneralChoice::KeepDays(days) => view.keep_days = days,
            GeneralChoice::ConfirmBeforeRetry(on) => view.confirm_before_retry = on,
        }
        Ok(())
    }
}

impl ObserveSource for FixtureSettings {
    fn build(&self) -> Build {
        self.build
    }
    fn observe_preference(&self) -> bool {
        true
    }
    fn traces(&self) -> Vec<Trace> {
        traces()
    }
}
