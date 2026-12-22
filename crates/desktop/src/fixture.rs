use crate::card::{Card, StepState};
use crate::cases::crew_card;
use crate::fixture_settings::FixtureSettings;
use crate::model::{
    CrewState, Crewmate, Event, FirstMate, Notice, PlanStep, PodSize, Provider, Quota,
    ServiceNotice, Speaker, StoreRecovery, Turn, Unsent, Workspace,
};
use crate::sources::SettingsSources;

pub struct FixtureWorkspace {
    first_mates: Vec<FirstMate>,
    quotas: Vec<Quota>,
    needs_first_run: bool,
    pub(crate) desktop_key: Option<String>,
    service: std::cell::RefCell<Option<ServiceNotice>>,
    unsent: std::cell::RefCell<Option<Unsent>>,
    notices: Vec<Notice>,
    pub log: std::cell::RefCell<Vec<String>>,
    store_recovery: Option<StoreRecovery>,
    pub recovery_opened_folder: std::cell::Cell<bool>,
    pub recovery_restored_backup: std::cell::RefCell<Option<String>>,
    pub recovery_exported: std::cell::Cell<bool>,
    pub recovery_retried: std::cell::Cell<bool>,
    deck: Option<Vec<Card>>,
    pub recovery: Option<orbist_protocol::RecoveryView>,
    pub settings_data: FixtureSettings,
}

struct Sample {
    key: &'static str,
    title: &'static str,
    provider: Provider,
    state: CrewState,
    size: PodSize,
    note: &'static str,
    machine: &'static str,
    elapsed: &'static str,
    files: &'static str,
    steps: (u8, u8),
}

impl Sample {
    fn build(&self) -> Crewmate {
        orbist_trace::skip!("Builds fixture Crewmate from static sample data");
        let steps = (0..self.steps.1)
            .map(|index| PlanStep {
                id: format!("{}-{}", self.key, index + 1),
                title: format!("Step {}", index + 1),
                state: StepState::in_plan(index, self.steps.0, self.state == CrewState::Landed),
                parents: Vec::new(),
            })
            .collect();
        Crewmate {
            key: self.key.to_owned(),
            title: self.title.to_owned(),
            provider: self.provider,
            state: self.state,
            size: self.size,
            note: self.note.to_owned(),
            machine: self.machine.to_owned(),
            elapsed: self.elapsed.to_owned(),
            files: self.files.to_owned(),
            steps_done: self.steps.0,
            steps_total: self.steps.1,
            steps,
            dependencies: Vec::new(),
            copy_path: None,
        }
    }
}

const ORBIST_CREW: [Sample; 4] = [
    Sample {
        key: "ORB-24",
        title: "Choose pairing scope",
        provider: Provider::Antigravity,
        state: CrewState::Asking,
        size: PodSize::Medium,
        note: "The first-run flow needs a scope decision before implementation starts.",
        machine: "Studio",
        elapsed: "11 min",
        files: "3 files",
        steps: (1, 3),
    },
    Sample {
        key: "ORB-26",
        title: "Verify checkpoint replay",
        provider: Provider::Codex,
        state: CrewState::Working,
        size: PodSize::ExtraLarge,
        note: "Replaying acknowledged requests and approvals through a coordinator restart. Four of six checks have passed.",
        machine: "Build host",
        elapsed: "8 min",
        files: "7 files",
        steps: (4, 6),
    },
    Sample {
        key: "ORB-27",
        title: "Audit device grants",
        provider: Provider::Claude,
        state: CrewState::Queued,
        size: PodSize::Medium,
        note: "Ready to start after the checkpoint replay frees a build slot.",
        machine: "Awaiting placement",
        elapsed: "—",
        files: "—",
        steps: (0, 3),
    },
    Sample {
        key: "ORB-22",
        title: "Restore tab history",
        provider: Provider::Pi,
        state: CrewState::Landed,
        size: PodSize::Small,
        note: "Saved conversations reopen in the same project after a restart. Three targeted checks passed.",
        machine: "Studio",
        elapsed: "4 min",
        files: "2 files",
        steps: (3, 3),
    },
];

const FIELDNOTES_CREW: [Sample; 3] = [
    Sample {
        key: "FLD-12",
        title: "Index field notes",
        provider: Provider::Claude,
        state: CrewState::Working,
        size: PodSize::Large,
        note: "Building a local search index from 48 Markdown notes in the project folder.",
        machine: "Build host",
        elapsed: "6 min",
        files: "48 files",
        steps: (2, 3),
    },
    Sample {
        key: "FLD-13",
        title: "Read trail glossary",
        provider: Provider::Codex,
        state: CrewState::Failed,
        size: PodSize::Medium,
        note: "The reference folder is unavailable. The draft stays in the workspace while the folder is restored.",
        machine: "Studio",
        elapsed: "2 min",
        files: "1 file",
        steps: (1, 3),
    },
    Sample {
        key: "FLD-10",
        title: "Sketch note template",
        provider: Provider::Pi,
        state: CrewState::Landed,
        size: PodSize::Small,
        note: "The template is ready for review in templates/site-visit.md.",
        machine: "Studio",
        elapsed: "3 min",
        files: "1 file",
        steps: (3, 3),
    },
];

const BOARD_FAILURE: Sample = Sample {
    key: "ORB-25",
    title: "Release-contract checks",
    provider: Provider::Cursor,
    state: CrewState::Failed,
    size: PodSize::Large,
    note: "The release contract rejected the manifest.",
    machine: "Build host",
    elapsed: "14 min",
    files: "9 files",
    steps: (3, 7),
};

const BOARD_BLOCKED: Sample = Sample {
    key: "ORB-28",
    title: "Publish release summary",
    provider: Provider::Grok,
    state: CrewState::Blocked,
    size: PodSize::Small,
    note: "Waiting on ORB-26",
    machine: "Awaiting placement",
    elapsed: "—",
    files: "—",
    steps: (0, 2),
};

fn turn(speaker: Speaker, text: &str) -> Turn {
    Turn {
        speaker,
        text: text.to_owned(),
    }
}

fn mates() -> Vec<FirstMate> {
    orbist_trace::skip!("Builds sample fixture first mates without mutating state");
    let crew = |samples: &[Sample]| samples.iter().map(Sample::build).collect();
    vec![
        FirstMate {
            appearance: None,
            id: "global".to_owned(),
            name: "Global".to_owned(),
            folder: None,
            branch: None,
            purpose: "Across authorized projects".to_owned(),
            crew: Vec::new(),
            history: vec![
                turn(
                    Speaker::Captain,
                    "What needs my attention across both projects?",
                ),
                turn(
                    Speaker::FirstMate,
                    "Orbist is waiting on the pairing scope. Fieldnotes is indexing the field notes while its glossary source is unavailable.",
                ),
            ],
            recalled: Vec::new(),
        },
        FirstMate {
            appearance: Some([0, 0]),
            id: "orbist".to_owned(),
            name: "Orbist".to_owned(),
            folder: Some("~/work/orbist".to_owned()),
            branch: Some("main".to_owned()),
            purpose: "Build a local-first workspace for delegated work".to_owned(),
            crew: crew(&ORBIST_CREW),
            history: vec![
                turn(
                    Speaker::Captain,
                    "Keep first-run pairing small. Check what continuous operation would require.",
                ),
                turn(
                    Speaker::FirstMate,
                    "Antigravity mapped the pairing tradeoff. Codex is replaying checkpoints on the build host. The pairing scope is ready for your decision.",
                ),
            ],
            recalled: Vec::new(),
        },
        FirstMate {
            appearance: Some([1, 1]),
            id: "fieldnotes".to_owned(),
            name: "Fieldnotes".to_owned(),
            folder: Some("~/work/fieldnotes".to_owned()),
            branch: None,
            purpose: "Make field research searchable".to_owned(),
            crew: crew(&FIELDNOTES_CREW),
            history: vec![
                turn(
                    Speaker::Captain,
                    "Make the field notes searchable. Keep everything in the folder.",
                ),
                turn(
                    Speaker::FirstMate,
                    "Claude is indexing 48 local notes. Pi landed a site-visit template. This folder has no Git repository.",
                ),
            ],
            recalled: Vec::new(),
        },
    ]
}

impl FixtureWorkspace {
    pub fn set_cloud_setup(
        &self,
        sign_in: Vec<orbist_protocol::cloud::Issuer>,
        providers: Vec<orbist_protocol::cloud::ProviderSetup>,
    ) {
        orbist_trace::skip!("Test fixture advertises available apps and provider setup");
        let mut cloud = self.settings_data.cloud.borrow_mut();
        cloud.sign_in = Some(sign_in);
        cloud.provider_setup = providers;
    }

    pub fn set_intelligence_remote(&self, remote: bool) {
        orbist_trace::skip!("Test fixture selects a remote machine context for Accounts");
        self.settings_data.set_intelligence_remote(remote);
    }

    pub fn set_account_running_tasks(&self, id: &str, tasks: Vec<String>) {
        orbist_trace::skip!("Test fixture attaches active tasks to an account");
        self.settings_data.set_account_running_tasks(id, tasks);
    }

    pub fn set_account_identity_changed(&self, id: &str, changed: bool) {
        orbist_trace::skip!("Test fixture toggles identity-changed recovery row");
        self.settings_data.set_account_identity_changed(id, changed);
    }

    pub fn set_account_models_general(&self, id: &str, general: bool) {
        orbist_trace::skip!("Test fixture marks models panel as CLI general list");
        self.settings_data.set_account_models_general(id, general);
    }

    pub fn push_extra_spend(&self, row: crate::usage_projection::UsageSpendRow) {
        orbist_trace::skip!("Test fixture adds an extra usage spend row");
        self.settings_data.push_extra_spend(row);
    }

    pub fn add_duplicate_label_account(&self) {
        orbist_trace::skip!("Test fixture adds a second account sharing the Personal label");
        self.settings_data.add_duplicate_label_account();
    }

    #[must_use]
    pub fn sample() -> Self {
        orbist_trace::skip!("Builds an in-memory fixture workspace without runtime transitions");
        let quota = |provider, used_percent| Quota {
            provider,
            used_percent: Some(used_percent),
        };
        Self {
            first_mates: mates(),
            quotas: vec![
                quota(Provider::Claude, 62),
                quota(Provider::Codex, 35),
                quota(Provider::Antigravity, 88),
            ],
            needs_first_run: false,
            desktop_key: None,
            service: std::cell::RefCell::new(None),
            unsent: std::cell::RefCell::new(None),
            notices: Vec::new(),
            log: std::cell::RefCell::default(),
            store_recovery: None,
            recovery_opened_folder: std::cell::Cell::new(false),
            recovery_restored_backup: std::cell::RefCell::new(None),
            recovery_exported: std::cell::Cell::new(false),
            recovery_retried: std::cell::Cell::new(false),
            recovery: None,
            deck: None,
            settings_data: FixtureSettings::default(),
        }
    }

    #[must_use]
    pub fn every_state() -> Self {
        orbist_trace::skip!("Builds fixture workspace covering every crew state");
        let mut workspace = Self::sample();
        if let Some(orbist) = workspace
            .first_mates
            .iter_mut()
            .find(|mate| mate.id == "orbist")
        {
            orbist.crew.push(BOARD_FAILURE.build());
            orbist.crew.push(BOARD_BLOCKED.build());
        }
        workspace
    }

    #[must_use]
    pub fn crowded() -> Self {
        orbist_trace::skip!("Builds a fixture with long names for layout checks");
        let workspace = Self::every_state();
        {
            let mut board = workspace.settings_data.devices.borrow_mut();
            if let Some(device) = board.devices.get_mut(1) {
                device.name = "m".repeat(60);
                device.accounts = (1..=5)
                    .map(|number| format!("Claude · long-account-name-{number}"))
                    .collect();
            }
        }
        workspace.settings_data.models.borrow_mut().skills = (1..=30)
            .map(|number| format!("skill-with-a-rather-long-name-{number:02} (User)"))
            .collect::<Vec<_>>()
            .join(", ");
        workspace
    }

    #[must_use]
    pub fn without_first_mates(self) -> Self {
        orbist_trace::skip!("Fixture builder for the empty first mates list");
        self.settings_data.devices.borrow_mut().mates.clear();
        self
    }

    #[must_use]
    pub fn with_cards(cards: Vec<Card>) -> Self {
        Self {
            deck: Some(cards),
            ..Self::every_state()
        }
    }

    #[must_use]
    pub fn with_service(self, service: ServiceNotice) -> Self {
        orbist_trace::skip!("Fixture builder for a service notice");
        Self {
            service: std::cell::RefCell::new(Some(service)),
            ..self
        }
    }

    #[must_use]
    pub fn with_unsent(self, unsent: Unsent) -> Self {
        orbist_trace::skip!("Fixture builder for one unsent message");
        Self {
            unsent: std::cell::RefCell::new(Some(unsent)),
            ..self
        }
    }

    #[must_use]
    pub fn with_notices(self, notices: Vec<Notice>) -> Self {
        orbist_trace::skip!("Fixture builder for card notices");
        Self { notices, ..self }
    }

    #[must_use]
    pub fn with_store_recovery(self, recovery: StoreRecovery) -> Self {
        orbist_trace::skip!("Fixture builder for the store recovery screen");
        Self {
            store_recovery: Some(recovery),
            ..self
        }
    }

    #[must_use]
    pub fn with_heavy(self, heavy: crate::sources::HeavySummary) -> Self {
        orbist_trace::skip!("Fixture builder for heavy task summary display");
        *self.settings_data.heavy.borrow_mut() = Some(heavy);
        self
    }

    #[must_use]
    pub fn with_background_service(self, service: crate::sources::BackgroundService) -> Self {
        orbist_trace::skip!("Fixture builder for macOS background service reporting");
        *self.settings_data.background_service.borrow_mut() = Some(service);
        self
    }

    #[must_use]
    pub fn greeting() -> Self {
        let mut workspace = Self::sample();
        for mate in &mut workspace.first_mates {
            mate.crew.clear();
            mate.history.clear();
        }
        workspace
    }

    pub fn crew_mut(&mut self, id: &str) -> Option<&mut Vec<Crewmate>> {
        self.first_mates
            .iter_mut()
            .find(|mate| mate.id == id)
            .map(|mate| &mut mate.crew)
    }

    #[must_use]
    pub fn managed() -> Self {
        crate::fixture_cloud::seeded()
            .map_or_else(|_| Self::sample(), |ledger| Self::managed_with(&ledger))
    }

    #[must_use]
    pub fn managed_with(ledger: &orbist_cloud::Ledger) -> Self {
        let workspace = Self::with_ledger(ledger);
        crate::fixture_cloud::managed(
            &mut workspace.settings_data.cloud.borrow_mut(),
            &workspace.settings_data.managed_usage.borrow(),
        );
        workspace
    }

    #[must_use]
    pub fn with_ledger(ledger: &orbist_cloud::Ledger) -> Self {
        let workspace = Self::sample();
        workspace
            .settings_data
            .managed_usage
            .replace(crate::fixture_cloud::ledger_usage(ledger));
        workspace
    }

    #[must_use]
    pub fn first_run_reference() -> Self {
        let mut workspace = Self::first_run();
        workspace.settings_data.reference = true;
        workspace
    }

    #[must_use]
    pub fn first_run() -> Self {
        Self {
            needs_first_run: true,
            ..Self::sample()
        }
    }
}

impl Workspace for FixtureWorkspace {
    fn recovery(&self, key: &str) -> Option<&orbist_protocol::RecoveryView> {
        self.recovery.as_ref().filter(|_| key == "ORB-26")
    }

    fn service(&self) -> Option<ServiceNotice> {
        orbist_trace::skip!("Reads the fixture service notice");
        self.service.borrow().clone()
    }

    fn retry_service(&self) {
        orbist_trace::skip!("Fixture records the retry and the service comes back");
        self.log.borrow_mut().push("retry".to_owned());
        self.recovery_retried.set(true);
        self.service.take();
    }

    fn unsent(&self) -> Option<Unsent> {
        orbist_trace::skip!("Reads the fixture outbox");
        self.unsent.borrow().clone()
    }

    fn resend(&self, key: &str) {
        orbist_trace::skip!("Fixture records the resend and empties the outbox");
        self.log.borrow_mut().push(format!("resend {key}"));
        self.unsent.take();
    }

    fn discard(&self, key: &str) {
        orbist_trace::skip!("Fixture records the discard and empties the outbox");
        self.log.borrow_mut().push(format!("discard {key}"));
        self.unsent.take();
    }

    fn notices(&self) -> Vec<Notice> {
        orbist_trace::skip!("Reads fixture card notices");
        self.notices.clone()
    }

    fn follow(&self, notice: &str) -> Option<(String, String)> {
        orbist_trace::skip!("Fixture records the followed notice");
        self.log.borrow_mut().push(format!("follow {notice}"));
        None
    }

    fn store_recovery(&self) -> Option<StoreRecovery> {
        orbist_trace::skip!("Reads fixture store recovery state without mutating data");
        self.store_recovery.clone()
    }

    fn open_recovery_folder(&self) -> Result<(), String> {
        orbist_trace::skip!("Records folder open in fixture workspace");
        self.recovery_opened_folder.set(true);
        Ok(())
    }

    fn restore_recovery_backup(
        &self,
        selected: &crate::model::RecoveryBackup,
    ) -> Result<String, String> {
        orbist_trace::skip!("Simulates confirmed backup restore in fixture workspace");
        let Some(recovery) = self.store_recovery.as_ref() else {
            return Err("No recovery in progress.".to_owned());
        };
        if !recovery.backups.contains(selected) {
            return Err("Backup is not valid or compatible.".to_owned());
        }
        *self.recovery_restored_backup.borrow_mut() = Some(selected.path.clone());
        Ok(format!("{}.before-restore", recovery.preserved))
    }

    fn export_recovery_readable(&self) -> Result<(String, usize, usize), String> {
        orbist_trace::skip!("Simulates readable export in fixture workspace");
        let Some(recovery) = self.store_recovery.as_ref() else {
            return Err("No recovery in progress.".to_owned());
        };
        if recovery.readable_records == 0 {
            return Err("No readable records are available.".to_owned());
        }
        self.recovery_exported.set(true);
        Ok((
            format!("{}/orbist-export.json", recovery.data_dir),
            recovery.readable_records,
            1,
        ))
    }

    fn knowledge_used(&self, _key: &str) -> usize {
        2
    }

    fn save_artifact(&self, _mate: &str, name: &str) -> Result<std::path::PathBuf, String> {
        Ok(std::path::Path::new("Downloads").join(name))
    }

    fn activity(&self, mate: &str) -> Vec<Event> {
        if mate != "orbist" {
            return Vec::new();
        }
        [
            ("ORB-22", "landed, ready to review", "2h", CrewState::Landed),
            ("ORB-26", "started step 5 of 9", "41m", CrewState::Working),
            ("ORB-24", "asked a question", "9m", CrewState::Asking),
        ]
        .map(|(key, text, age, state)| Event {
            key: key.to_owned(),
            text: text.to_owned(),
            age: age.to_owned(),
            state,
        })
        .to_vec()
    }

    fn task_tags(&self, key: &str) -> Vec<String> {
        let tag = match key {
            "ORB-24" | "FLD-10" => "ui",
            "ORB-26" | "FLD-12" => "infra",
            "ORB-27" => "ios",
            "ORB-22" => "release",
            _ => return Vec::new(),
        };
        vec![tag.to_owned()]
    }

    fn picture_details(&self, name: &str) -> Option<String> {
        (name == "widget.png").then(|| "1600 × 1000 · 184 KB".to_owned())
    }

    fn first_mates(&self) -> &[FirstMate] {
        &self.first_mates
    }

    fn quotas(&self) -> &[Quota] {
        &self.quotas
    }

    fn computer(&self) -> &'static str {
        "this computer"
    }

    fn desktop_key(&self) -> Option<String> {
        self.desktop_key.clone()
    }

    fn needs_first_run(&self) -> bool {
        self.needs_first_run
    }

    fn sources(&self) -> &dyn SettingsSources {
        &self.settings_data
    }

    fn deck(&self, id: &str) -> Vec<Card> {
        self.deck
            .clone()
            .unwrap_or_else(|| self.cards(id).into_iter().map(crew_card).collect())
    }
}
