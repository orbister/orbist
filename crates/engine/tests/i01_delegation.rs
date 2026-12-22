#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use orbist_domain::{
    plan::{Step, StepState},
    projects::{NavigationTarget, ProjectId},
    tasks::TaskId,
};
use orbist_engine::work::{Unprepared, isolate_copy, prepare_copy};
use orbist_engine::{
    execution,
    work::{self, Outcome, Report, SubmitError, Unusable},
};
use orbist_fleet::Coordinator;
use orbist_policy::{Operation, Permission};
use orbist_protocol::{Capture, Command, NodeKey, PeerIdentity, RequestId};
use orbist_store::Store;
use secrecy::SecretString;
use support::{home, scratch};

const TARGET: NavigationTarget = NavigationTarget::Global;

fn ask(capture: Capture) -> Command {
    Command::Ask {
        request: RequestId("r1".into()),
        target: TARGET,
        capture,
    }
}

#[test]
fn reject_empty_capture() {
    let path = scratch("capture");
    let mut coordinator = home(&path);
    let save = Command::SaveDraft {
        target: TARGET,
        text: "half written".into(),
    };
    work::submit(&mut coordinator, "view", &save).unwrap();
    for (capture, reason) in [
        (Capture::Typed(" \n".into()), Unusable::Empty),
        (Capture::Spoken(String::new()), Unusable::Empty),
        (Capture::Silence, Unusable::Silence),
        (
            Capture::FailedTranscription {
                partial: String::new(),
            },
            Unusable::Transcription,
        ),
    ] {
        assert!(matches!(
            work::submit(&mut coordinator, "view", &ask(capture)),
            Err(SubmitError::Unusable(found)) if found == reason
        ));
        assert_eq!(
            work::draft(&coordinator, TARGET).unwrap().as_deref(),
            Some("half written")
        );
    }
    let partial = Capture::FailedTranscription {
        partial: "fix the".into(),
    };
    work::submit(&mut coordinator, "view", &ask(partial)).unwrap_err();
    drop(coordinator);

    let mut coordinator = home(&path);
    assert_eq!(
        work::draft(&coordinator, TARGET).unwrap().as_deref(),
        Some("fix the")
    );
    assert_eq!(work::tasks(&coordinator, TARGET).unwrap(), []);
    work::submit(
        &mut coordinator,
        "view",
        &ask(Capture::Typed("fix it".into())),
    )
    .unwrap();
    assert_eq!(work::draft(&coordinator, TARGET).unwrap(), None);
    assert_eq!(coordinator.assignments().count(), 0);
}

fn step(name: &str, parents: &[&str]) -> Step {
    Step {
        id: TaskId(name.into()),
        work: format!("run {name}"),
        parents: parents
            .iter()
            .map(|&parent| TaskId(parent.into()))
            .collect(),
        tags: std::collections::BTreeSet::new(),
    }
}

fn finished(name: &str, revision: u64, outcome: Outcome) -> Report {
    Report {
        step: TaskId(name.into()),
        revision,
        outcome,
        outputs: vec![format!("{name}.patch")],
        evidence: vec![format!("{name}.log")],
    }
}

fn reviewed(coordinator: &orbist_fleet::Coordinator) -> Vec<String> {
    work::reviews(coordinator, "crew")
        .unwrap()
        .into_iter()
        .map(|report| report.step.0)
        .collect()
}

#[test]
fn order_reports_for_review() {
    let path = scratch("reports");
    let mut coordinator = home(&path);
    let steps = [step("a", &[]), step("b", &[]), step("c", &["a", "b"])];
    work::open_plan(&mut coordinator, "crew", steps.clone()).unwrap();
    work::report(
        &mut coordinator,
        "crew",
        finished("c", 1, Outcome::Succeeded),
    )
    .unwrap();
    work::report(
        &mut coordinator,
        "crew",
        finished("b", 1, Outcome::Succeeded),
    )
    .unwrap();
    assert_eq!(reviewed(&coordinator), ["b"]);
    drop(coordinator);

    let mut coordinator = home(&path);
    let mut revised = steps.clone();
    revised[0].work = "run a again".into();
    work::revise_plan(&mut coordinator, "crew", revised).unwrap();
    assert!(matches!(
        work::report(
            &mut coordinator,
            "crew",
            finished("a", 1, Outcome::Succeeded)
        ),
        Err(work::CrewError::Outdated)
    ));
    work::report(
        &mut coordinator,
        "crew",
        finished("a", 2, Outcome::Succeeded),
    )
    .unwrap();
    assert_eq!(reviewed(&coordinator), ["b", "a"]);
    work::report(
        &mut coordinator,
        "crew",
        finished("c", 2, Outcome::Succeeded),
    )
    .unwrap();
    assert_eq!(reviewed(&coordinator), ["b", "a", "c"]);
    let handed = work::reviews(&coordinator, "crew").unwrap();
    assert_eq!(handed[2], finished("c", 2, Outcome::Succeeded));
}

#[test]
fn resume_program_step() {
    let path = scratch("program");
    let mut coordinator = home(&path);
    let steps = [
        step("build", &[]),
        step("publish", &["build"]),
        step("announce", &["publish"]),
        step("tidy", &["build"]),
    ];
    work::open_plan(&mut coordinator, "crew", steps).unwrap();
    let mut ran = Vec::new();
    let progress = work::run_plan(&mut coordinator, "crew", |step| {
        ran.push(step.id.0.clone());
        (step.id.0 != "publish").then_some(Outcome::Succeeded)
    })
    .unwrap();
    assert_eq!(progress, work::Progress::Held(TaskId("publish".into())));
    drop(coordinator);

    let mut coordinator = home(&path);
    let mut resumed = Vec::new();
    let mut execute = |step: &Step| {
        resumed.push(step.id.0.clone());
        Some(Outcome::Succeeded)
    };
    assert_eq!(
        work::run_plan(&mut coordinator, "crew", &mut execute).unwrap(),
        work::Progress::Held(TaskId("publish".into()))
    );
    work::resolve_step(
        &mut coordinator,
        "crew",
        &TaskId("publish".into()),
        Outcome::Failed,
    )
    .unwrap();
    assert_eq!(
        work::run_plan(&mut coordinator, "crew", &mut execute).unwrap(),
        work::Progress::Settled
    );
    assert_eq!(ran, ["build", "publish"]);
    assert_eq!(resumed, ["tidy"]);
    let plan = work::plan(&coordinator, "crew").unwrap();
    let state = |name: &str| plan.state(&TaskId(name.into())).unwrap();
    assert_eq!(state("build"), StepState::Succeeded);
    assert_eq!(state("publish"), StepState::Failed);
    assert_eq!(state("announce"), StepState::Blocked);
    assert_eq!(state("tidy"), StepState::Succeeded);
}

#[test]
fn steering_mail_is_taken_once_and_in_order() {
    let path = support::scratch("steering");
    let mut journal = orbist_store::Store::open(&path.join("orbist.redb")).unwrap();
    let task = orbist_domain::tasks::TaskId("t".to_owned());
    let mail = |sequence, generation, text: &str| orbist_protocol::Steering {
        task: task.clone(),
        sequence,
        generation,
        text: text.to_owned(),
    };
    let mut take = |mail| orbist_engine::work::receive(&mut journal, &mail).unwrap();

    assert_eq!(take(mail(2, 0, "early")), 0);
    assert_eq!(take(mail(1, 0, "one")), 1);
    assert_eq!(take(mail(1, 0, "one")), 1);
    assert_eq!(take(mail(2, 0, "two")), 2);
    assert_eq!(take(mail(5, 1, "after switch")), 5);
    assert_eq!(
        orbist_engine::work::inbox(&journal, &task).unwrap(),
        ["one", "two", "after switch"]
    );
}

#[test]
fn warm_attach_requires_the_checkpointed_identity() {
    let path = support::scratch("turns");
    let mut journal = orbist_store::Store::open(&path.join("orbist.redb")).unwrap();
    let task = orbist_domain::tasks::TaskId("t".to_owned());
    let bound = work::Binding {
        nonce: "n1".into(),
        account: "personal".into(),
        session: "s1".into(),
        workspace: "/work/alpha".into(),
        generation: 1,
    };
    let gap = |reason: &str| work::Attached::Gap(vec![reason.into(), "reconstruct".into()]);
    assert_eq!(
        work::attach(&journal, &task, &bound).unwrap(),
        gap("no checkpoint")
    );
    work::checkpoint_turn(&mut journal, &task, &bound, "draft").unwrap();
    assert_eq!(
        work::attach(&journal, &task, &bound).unwrap(),
        work::Attached::Warm(vec!["draft".into()])
    );
    for changed in [
        work::Binding {
            nonce: "n2".into(),
            ..bound.clone()
        },
        work::Binding {
            account: "work".into(),
            ..bound.clone()
        },
        work::Binding {
            session: "s2".into(),
            ..bound.clone()
        },
        work::Binding {
            workspace: "/work/beta".into(),
            ..bound.clone()
        },
        work::Binding {
            generation: 2,
            ..bound.clone()
        },
    ] {
        assert_eq!(
            work::attach(&journal, &task, &changed).unwrap(),
            gap("identity mismatch")
        );
    }
    assert!(!work::turn_completed(&journal, &task).unwrap());
    work::expire_session(&mut journal, &task).unwrap();
    assert_eq!(
        work::attach(&journal, &task, &bound).unwrap(),
        gap("session expired")
    );
    work::finish_turn(&mut journal, &task).unwrap();
    assert!(work::turn_completed(&journal, &task).unwrap());
}

#[test]
fn teach_and_recall() {
    let path = scratch("teach");
    let mut home = home(&path);
    let (alpha, beta) = (ProjectId(1), ProjectId(2));
    work::teach(&mut home, alpha, "index before search").unwrap();
    work::save_runbook(&mut home, alpha, "release", "tag then publish").unwrap();

    assert_eq!(
        work::applicable(&home, alpha).unwrap(),
        ["index before search", "release: tag then publish"]
    );
    assert_eq!(work::applicable(&home, beta).unwrap(), Vec::<String>::new());

    work::copy_runbook(&mut home, alpha, "release", beta).unwrap();
    work::enable_runbook(&mut home, alpha, "release", false).unwrap();
    assert_eq!(
        work::applicable(&home, alpha).unwrap(),
        ["index before search"]
    );
    assert_eq!(
        work::applicable(&home, beta).unwrap(),
        ["release: tag then publish"]
    );
    assert!(matches!(
        work::copy_runbook(&mut home, alpha, "absent", beta),
        Err(work::MemoryError::Unknown)
    ));
}

#[test]
fn migrated_skills_survive_restart_without_reviving_disabled_or_deleted_guidance() {
    let path = scratch("restart-skills");
    let data = path.join("data");
    let project = ProjectId(7);
    let mut first = home(&path);
    work::save_runbook(&mut first, project, "First check", "Read notes").unwrap();
    work::save_runbook(&mut first, project, "First-check", "Read tasks").unwrap();
    work::enable_runbook(&mut first, project, "First-check", false).unwrap();
    work::copy_runbook(&mut first, ProjectId(0), "Delivery judgment", ProjectId(0)).unwrap();
    assert_eq!(
        work::migrate_runbooks(&mut first, &data).unwrap().migrated,
        3
    );
    drop(first);
    let mut second = home(&path);
    let records = work::list_skills(&second, &data, Some(project.0)).unwrap();
    let active = records.iter().find(|s| s.name == "First check").unwrap();
    let disabled = records.iter().find(|s| s.name == "First-check").unwrap();
    assert_ne!(active.slug, disabled.slug);
    assert!(active.enabled);
    assert!(!disabled.enabled);
    let bank =
        work::skill_bank(&second, &data, "local", NavigationTarget::Project(project)).unwrap();
    assert!(bank.iter().any(|s| s.name == active.slug));
    assert!(!bank.iter().any(|s| s.name == disabled.slug));
    assert!(
        !work::skill_bank(&second, &data, "local", TARGET)
            .unwrap()
            .iter()
            .any(|s| s.name == active.slug)
    );
    work::toggle_skill(&mut second, project.0, &active.slug, false).unwrap();
    assert_eq!(
        work::applicable(&second, project).unwrap(),
        Vec::<String>::new()
    );
    let my_delivery_hash = work::list_skills(&second, &data, None)
        .unwrap()
        .into_iter()
        .find(|s| s.slug == "my-delivery-judgment")
        .and_then(|s| s.disk_hash)
        .expect("personal skill disk hash");
    work::delete_skill(
        &mut second,
        &data,
        0,
        "my-delivery-judgment",
        Some(&my_delivery_hash),
    )
    .unwrap();
    drop(second);
    let mut third = home(&path);
    assert_eq!(
        work::migrate_runbooks(&mut third, &data).unwrap().migrated,
        0
    );
    assert!(
        !work::list_skills(&third, &data, None)
            .unwrap()
            .iter()
            .any(|s| s.slug == "my-delivery-judgment")
    );
    assert_eq!(orbist_engine::desktop::runbooks(&third).unwrap().len(), 3);
    work::copy_built_in_skill(&mut third, &data, "Delivery judgment", 0).unwrap();
}

#[test]
fn runbooks_migrate_once_into_skills_and_duplicate_copy_returns_already_exists() {
    let path = scratch("migrate-skills");
    let mut home = home(&path);
    let data = path.join("data");
    let alpha = ProjectId(1);

    work::enable_runbook(&mut home, ProjectId(0), "Rigor levels", false).unwrap();
    work::copy_runbook(&mut home, ProjectId(0), "Delivery judgment", ProjectId(0)).unwrap();
    assert!(matches!(
        work::copy_runbook(&mut home, ProjectId(0), "Delivery judgment", ProjectId(0)),
        Err(work::MemoryError::AlreadyExists(ref name)) if name == "My Delivery judgment"
    ));
    work::save_runbook(&mut home, alpha, "Release notes", "1. Draft changelog").unwrap();

    let migrated = work::migrate_runbooks(&mut home, &data).unwrap().migrated;
    assert!(migrated >= 3);
    assert_eq!(
        work::migrate_runbooks(&mut home, &data).unwrap().migrated,
        0
    );

    let skills = work::list_skills(&home, &data, Some(alpha.0)).unwrap();
    let rigor = skills.iter().find(|s| s.slug == "rigor-levels").unwrap();
    assert!(!rigor.enabled);
    let my_delivery = skills
        .iter()
        .find(|s| s.slug == "my-delivery-judgment")
        .unwrap();
    assert!(my_delivery.enabled);
    let release = skills.iter().find(|s| s.slug == "release-notes").unwrap();
    assert!(release.enabled);
    assert_eq!(release.project, Some(alpha.0));

    assert_eq!(
        work::applicable(&home, alpha).unwrap(),
        ["Release notes: 1. Draft changelog"]
    );

    assert!(
        work::personal_skills_dir(&data)
            .join("my-delivery-judgment")
            .join("SKILL.md")
            .is_file()
    );
    let bank = work::skill_bank(
        &home,
        &data,
        "local",
        orbist_domain::projects::NavigationTarget::Project(alpha),
    )
    .unwrap();
    assert!(bank.iter().any(|s| s.name == "orbist-config"));
    assert!(bank.iter().any(|s| s.name == "my-delivery-judgment"));
    assert!(bank.iter().any(|s| s.name == "release-notes"));
    assert!(!bank.iter().any(|s| s.name == "rigor-levels"));

    assert!(matches!(
        work::copy_built_in_skill(&mut home, &data, "Delivery judgment", 0),
        Err(work::MemoryError::AlreadyExists(ref name)) if name == "My Delivery judgment"
    ));

    let saved = work::save_skill(
        &mut home,
        &data,
        None,
        "Quick triage",
        "Check failing tests",
        "1. Read {{input}}\n2. Summarize",
        true,
    )
    .unwrap();
    work::toggle_skill(&mut home, 0, &saved.slug, false).unwrap();
    let disabled_bank = work::skill_bank(
        &home,
        &data,
        "local",
        orbist_domain::projects::NavigationTarget::Global,
    )
    .unwrap();
    assert!(!disabled_bank.iter().any(|s| s.name == "quick-triage"));
    work::delete_skill(&mut home, &data, 0, &saved.slug, saved.disk_hash.as_deref()).unwrap();
    assert!(
        !work::personal_skills_dir(&data)
            .join(&saved.slug)
            .join("SKILL.md")
            .exists()
    );
}

#[test]
fn a_spent_hold_is_released_only_by_an_enrolled_sender() {
    let path = scratch("spent");
    let mut home = home(&path);
    let task = TaskId("t".into());
    let stranger = PeerIdentity {
        node_key: NodeKey("node-stranger".into()),
        ..home.identity().clone()
    };
    let owner = home.identity().clone();
    work::hold_spent(&mut home, &task).unwrap();

    let worker = owner.node_key.clone();
    assert!(matches!(
        work::answer_spent(&mut home, &stranger, &task, "continue", &worker),
        Err(work::SpentError::Sender(_))
    ));
    assert_eq!(
        work::answer_spent(&mut home, &owner, &task, "wait", &worker).unwrap(),
        None
    );
    assert_eq!(work::spent_decisions(&home).unwrap(), Vec::<String>::new());
}

struct Broken(u32);

fn command_operation(
    journal: &mut Store,
    home: &Coordinator,
    effect: &str,
    command: &str,
) -> Operation {
    execution::permit(journal, "shell.run", Permission::Allow).unwrap();
    Operation {
        actor: "worker".into(),
        project: "global".into(),
        task: "t".into(),
        attempt: "1".into(),
        step: effect.into(),
        pin: home.identity().node_key.0.clone(),
        selection: "local".into(),
        action: "shell.run".into(),
        command_revision: 1,
        inputs: std::collections::BTreeMap::from([("command".to_owned(), command.to_owned())]),
        data_version: "1".into(),
        scope: effect.into(),
        destination: "local".into(),
        policy_revision: execution::policy_revision(journal, "shell.run").unwrap(),
        config_revision: 1,
        secrets: std::collections::BTreeMap::new(),
    }
}

impl work::Shell for Broken {
    fn run(&mut self, _command: &str, _: work::CommandLimits) -> work::Ran {
        self.0 += 1;
        work::Ran {
            succeeded: false,
            output: "denied for sk-canary-1".into(),
        }
    }
}

#[test]
fn task_command_limits() {
    let path = scratch("limits");
    let mut home = home(&path);
    let mut journal = Store::open(&scratch("limits-journal").join("journal.redb")).unwrap();
    let task = TaskId("t".into());
    let scrubber =
        execution::Scrubber::new([SecretString::from("sk-canary-1".to_owned())]).unwrap();
    let mut shell = Broken(0);
    let peer = home.identity().clone();
    let mut step = 0;
    let mut run = |home: &mut Coordinator, command: &str, shell: &mut Broken| {
        step += 1;
        let effect = format!("step-{step}");
        let operation = command_operation(&mut journal, home, &effect, command);
        let request = execution::Request {
            effect: &effect,
            operation: &operation,
            peer: &peer,
            now: 0,
        };
        work::run_command(home, &mut journal, &scrubber, shell, &request)
    };

    assert!(matches!(
        run(&mut home, "curl", &mut shell),
        Err(work::ToolError::Stopped(work::Stop::Ungranted))
    ));
    work::allow_commands(&mut home, &task, 2).unwrap();
    for _ in 0..2 {
        run(&mut home, "curl sk-canary-1", &mut shell).unwrap();
    }
    for command in ["curl sk-canary-1", "ls"] {
        assert!(matches!(
            run(&mut home, command, &mut shell),
            Err(work::ToolError::Stopped(work::Stop::Repeated))
        ));
    }
    assert_eq!(shell.0, 2);

    work::allow_commands(&mut home, &task, 2).unwrap();
    run(&mut home, "ls", &mut shell).unwrap();
    work::withdraw_commands(&mut home, &task).unwrap();
    assert!(matches!(
        run(&mut home, "ls", &mut shell),
        Err(work::ToolError::Stopped(work::Stop::Withdrawn))
    ));
    assert_eq!(shell.0, 3);

    let record = work::command_record(&home, &task).unwrap();
    assert_eq!(record.stopped, Some(work::Stop::Withdrawn));
    assert_eq!(record.outputs.len(), 3);
    assert!(!format!("{record:?}").contains("canary"));
}

fn git_in(directory: &std::path::Path, arguments: &[&str]) {
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(directory)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
        ])
        .args(arguments)
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn copies_keep_both_edits_and_recover_a_failed_preparation() {
    let root = scratch("copies");
    let repository = root.join("repository");
    std::fs::create_dir_all(&repository).unwrap();
    git_in(&repository, &["init", "-q"]);
    git_in(
        &repository,
        &["commit", "-q", "--allow-empty", "-m", "base"],
    );
    let copies = root.join("copies");
    std::fs::create_dir_all(&copies).unwrap();
    let (first, second) = (TaskId("a".into()), TaskId("b".into()));
    let left = isolate_copy(&repository, &copies, &first).unwrap();
    std::fs::write(left.join("main.rs"), "first").unwrap();

    std::fs::write(copies.join("b"), "occupied").unwrap();
    let mut home = home(&scratch("copies-home"));
    let failed = isolate_copy(&repository, &copies, &second);
    assert_eq!(failed, Err(Unprepared::Failed));
    assert_eq!(prepare_copy(&mut home, &second, failed).unwrap(), None);

    std::fs::remove_file(copies.join("b")).unwrap();
    let retried = isolate_copy(&repository, &copies, &second);
    let right = prepare_copy(&mut home, &second, retried).unwrap().unwrap();
    std::fs::write(right.join("main.rs"), "second").unwrap();
    assert_eq!(isolate_copy(&repository, &copies, &first), Ok(left.clone()));
    assert_eq!(
        std::fs::read_to_string(left.join("main.rs")).unwrap(),
        "first"
    );
    assert_eq!(
        std::fs::read_to_string(right.join("main.rs")).unwrap(),
        "second"
    );
    assert_eq!(
        isolate_copy(&repository, &copies, &TaskId("../escape".into())),
        Err(Unprepared::Failed)
    );
}

#[test]
fn only_finished_unpinned_idle_copies_are_swept() {
    let root = scratch("sweep");
    let repository = root.join("repository");
    std::fs::create_dir_all(&repository).unwrap();
    git_in(&repository, &["init", "-q", "-b", "main"]);
    git_in(
        &repository,
        &["commit", "-q", "--allow-empty", "-m", "base"],
    );
    let copies = root.join("copies");
    std::fs::create_dir_all(&copies).unwrap();
    let mut home = home(&scratch("sweep-home"));
    let names = ["open", "old", "recent", "pinned"];
    for name in names {
        isolate_copy(&repository, &copies, &TaskId(name.into())).unwrap();
    }
    work::close_task(&mut home, &TaskId("old".into()), 10).unwrap();
    work::close_task(&mut home, &TaskId("recent".into()), 500).unwrap();
    work::close_task(&mut home, &TaskId("pinned".into()), 10).unwrap();
    work::pin_task(&mut home, &TaskId("pinned".into())).unwrap();
    let swept = work::sweep_copies(&home, &copies, 100).unwrap();
    let outcome = |name: &str| swept.iter().find(|s| s.task == name).unwrap().removed;
    assert_eq!(outcome("old"), Ok(()));
    assert_eq!(outcome("open"), Err(work::Kept::NotFinished));
    assert_eq!(outcome("recent"), Err(work::Kept::TooRecent));
    assert_eq!(outcome("pinned"), Err(work::Kept::Pinned));
    assert!(!copies.join("old").exists());
    for name in ["open", "recent", "pinned"] {
        assert!(copies.join(name).exists(), "{name}");
    }
    work::mark_delivered(&mut home, &TaskId("open".into()), 20).unwrap();
    let again = work::sweep_copies(&home, &copies, 100).unwrap();
    assert_eq!(
        again.iter().find(|s| s.task == "open").unwrap().removed,
        Ok(())
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn session_cleanup_stops_registered_process_forgets_session_closes_and_deletes_history() {
    use orbist_engine::desktop::Journal;
    use orbist_engine::execution::{AgentSession, agent_session, keep_session};
    use orbist_fleet::{Identity, Job, Processes, register_job};
    use orbist_protocol::SessionCleanupOptions;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct FakeProcesses {
        running: BTreeMap<u32, Identity>,
        killed: Vec<u32>,
    }

    impl Processes for FakeProcesses {
        fn identity(&self, pid: u32) -> Option<Identity> {
            self.running.get(&pid).cloned()
        }
        fn terminate(&mut self, pid: u32) -> bool {
            self.killed.push(pid);
            self.running.remove(&pid).is_some()
        }
    }

    let mut coord = home(&scratch("cleanup-home"));
    let target = NavigationTarget::Global;
    let make_ask = |req: &str, text: &str| Command::Ask {
        request: RequestId(req.into()),
        target,
        capture: Capture::Typed(text.into()),
    };
    let first = work::submit(&mut coord, "captain", &make_ask("c1", "failed task"))
        .unwrap()
        .unwrap()
        .task;
    let keep = work::submit(&mut coord, "captain", &make_ask("c2", "other task"))
        .unwrap()
        .unwrap()
        .task;

    let session = AgentSession {
        account: "claude".into(),
        mode: "Auto".into(),
        session: "sess-old".into(),
        confirmed: Some("sess-old".into()),
        ..AgentSession::default()
    };
    keep_session(&mut Journal(&mut coord), &first.0, &session).unwrap();

    let id_first = Identity {
        started: 100,
        command: "claude".into(),
    };
    let id_other = Identity {
        started: 200,
        command: "codex".into(),
    };
    register_job(
        &mut Journal(&mut coord),
        &Job {
            pid: 4100,
            identity: id_first.clone(),
            scope: work::task_job_scope(&first.0),
        },
    )
    .unwrap();
    register_job(
        &mut Journal(&mut coord),
        &Job {
            pid: 4200,
            identity: id_other.clone(),
            scope: work::task_job_scope(&keep.0),
        },
    )
    .unwrap();

    let mut procs = FakeProcesses::default();
    procs.running.insert(4100, id_first);
    procs.running.insert(4200, id_other);

    let running_err = work::clean_task_session(
        &mut coord,
        &first,
        work::SessionCleanupInput {
            running: true,
            pinned: false,
            has_dependents: false,
            remote_assigned: false,
            remote_offline: false,
            options: SessionCleanupOptions::default(),
        },
        None,
        None,
        "req-run",
        10,
        &mut procs,
    );
    assert!(running_err.is_err());

    let outcome = work::clean_task_session(
        &mut coord,
        &first,
        work::SessionCleanupInput {
            running: false,
            pinned: false,
            has_dependents: false,
            remote_assigned: false,
            remote_offline: false,
            options: SessionCleanupOptions::default(),
        },
        None,
        None,
        "req-1",
        10,
        &mut procs,
    )
    .unwrap();
    assert_eq!(outcome.stopped_pids, vec![4100]);
    assert!(procs.running.contains_key(&4200));
    assert!(outcome.session_forgotten);
    assert!(outcome.closed);
    assert!(!outcome.history_deleted);
    assert!(
        agent_session(&Journal(&mut coord), &first.0)
            .unwrap()
            .is_none()
    );
    assert_eq!(work::generation(&coord, &first).unwrap(), 1);
    assert!(work::is_closed(&coord, &first).unwrap());
    assert!(
        work::history(&coord, target)
            .unwrap()
            .iter()
            .any(|t| t.task == first)
    );

    assert!(
        work::clean_task_session(
            &mut coord,
            &first,
            work::SessionCleanupInput {
                running: false,
                pinned: false,
                has_dependents: false,
                remote_assigned: false,
                remote_offline: false,
                options: SessionCleanupOptions {
                    delete_history: true,
                    delete_history_confirmed: false,
                    ..SessionCleanupOptions::default()
                },
            },
            None,
            None,
            "req-2",
            20,
            &mut procs,
        )
        .is_err()
    );
    assert!(
        work::clean_task_session(
            &mut coord,
            &first,
            work::SessionCleanupInput {
                running: false,
                pinned: true,
                has_dependents: false,
                remote_assigned: false,
                remote_offline: false,
                options: SessionCleanupOptions {
                    delete_history: true,
                    delete_history_confirmed: true,
                    ..SessionCleanupOptions::default()
                },
            },
            None,
            None,
            "req-3",
            20,
            &mut procs,
        )
        .is_err()
    );

    let deleted = work::clean_task_session(
        &mut coord,
        &first,
        work::SessionCleanupInput {
            running: false,
            pinned: false,
            has_dependents: false,
            remote_assigned: false,
            remote_offline: false,
            options: SessionCleanupOptions {
                delete_history: true,
                delete_history_confirmed: true,
                ..SessionCleanupOptions::default()
            },
        },
        None,
        None,
        "req-4",
        30,
        &mut procs,
    )
    .unwrap();
    assert!(deleted.history_deleted);
    assert!(deleted.deleted_records > 0);
    assert!(
        !work::history(&coord, target)
            .unwrap()
            .iter()
            .any(|t| t.task == first)
    );
    assert!(
        work::history(&coord, target)
            .unwrap()
            .iter()
            .any(|t| t.task == keep)
    );

    let remote_task = work::submit(&mut coord, "captain", &make_ask("c3", "remote failed"))
        .unwrap()
        .unwrap()
        .task;
    let id_remote = Identity {
        started: 300,
        command: "claude".into(),
    };
    register_job(
        &mut Journal(&mut coord),
        &Job {
            pid: 5100,
            identity: id_remote.clone(),
            scope: work::task_job_scope(&remote_task.0),
        },
    )
    .unwrap();
    procs.running.insert(5100, id_remote);

    let queued = work::clean_task_session(
        &mut coord,
        &remote_task,
        work::SessionCleanupInput {
            running: false,
            pinned: false,
            has_dependents: false,
            remote_assigned: true,
            remote_offline: true,
            options: SessionCleanupOptions::default(),
        },
        Some("worker-offline"),
        Some("att-remote-1"),
        "req-remote-1",
        40,
        &mut procs,
    )
    .unwrap();
    assert_eq!(queued.queued_remote.as_deref(), Some("worker-offline"));
    assert!(procs.running.contains_key(&5100));

    let applied_once =
        work::apply_pending_remote_cleanups(&mut coord, "worker-offline", &mut procs, 50).unwrap();
    assert_eq!(applied_once.len(), 1);
    assert_eq!(applied_once[0].1.terminated, vec![5100]);
    assert!(!procs.running.contains_key(&5100));

    let applied_twice =
        work::apply_pending_remote_cleanups(&mut coord, "worker-offline", &mut procs, 60).unwrap();
    assert_eq!(applied_twice, [] as [(String, orbist_fleet::Cleanup); 0]);
}

#[cfg(unix)]
#[test]
fn session_cleanup_terminates_only_exact_registered_process_tree() {
    use orbist_engine::desktop::{HostProcesses, Journal};
    use orbist_fleet::{Job, Processes as _, register_job};
    use orbist_protocol::SessionCleanupOptions;
    use std::os::unix::process::CommandExt as _;
    use std::process::{Command as OsCommand, Stdio};
    use std::time::{Duration, Instant};

    let mut coord = home(&scratch("cleanup-proc-tree"));
    let target = NavigationTarget::Global;
    let task = work::submit(
        &mut coord,
        "captain",
        &Command::Ask {
            request: RequestId("pt-1".into()),
            target,
            capture: Capture::Typed("process tree cleanup".into()),
        },
    )
    .unwrap()
    .unwrap()
    .task;

    let mut leader = OsCommand::new("sh")
        .args(["-c", "sleep 60 & echo $!; wait"])
        .process_group(0)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut sibling = OsCommand::new("sleep")
        .arg("60")
        .process_group(0)
        .spawn()
        .unwrap();

    let mut child_pid_text = String::new();
    {
        use std::io::{BufRead, BufReader};
        let mut reader = BufReader::new(leader.stdout.take().unwrap());
        reader.read_line(&mut child_pid_text).unwrap();
    }
    let child_pid: u32 = child_pid_text.trim().parse().unwrap();
    let leader_pid = leader.id();
    let sibling_pid = sibling.id();

    let identity = HostProcesses.identity(leader_pid).unwrap();
    register_job(
        &mut Journal(&mut coord),
        &Job {
            pid: leader_pid,
            identity,
            scope: work::task_job_scope(&task.0),
        },
    )
    .unwrap();

    let outcome = work::clean_task_session(
        &mut coord,
        &task,
        work::SessionCleanupInput {
            running: false,
            pinned: false,
            has_dependents: false,
            remote_assigned: false,
            remote_offline: false,
            options: SessionCleanupOptions::default(),
        },
        None,
        None,
        "req-tree",
        10,
        &mut HostProcesses,
    )
    .unwrap();
    assert_eq!(outcome.stopped_pids, vec![leader_pid]);

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if leader.try_wait().unwrap().is_some() && HostProcesses.identity(child_pid).is_none() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "expected registered process group leader and child to exit"
        );
        std::thread::sleep(Duration::from_millis(25));
    }

    assert!(
        sibling.try_wait().unwrap().is_none(),
        "unrelated sibling process must remain running"
    );
    assert!(HostProcesses.identity(sibling_pid).is_some());
    drop(sibling.kill());
    drop(sibling.wait());
}

#[test]
#[allow(clippy::too_many_lines)]
fn session_cleanup_remote_dispatch_exact_keys_and_fresh_retry() {
    use orbist_engine::desktop::{self, Journal};
    use orbist_engine::execution::{AgentSession, agent_session, keep_session};
    use orbist_fleet::{Identity, Job, Processes, register_job};
    use orbist_protocol::{DeviceControl, NodeKey, SessionCleanupOptions};
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct FakeProcesses {
        running: BTreeMap<u32, Identity>,
        killed: Vec<u32>,
    }

    impl Processes for FakeProcesses {
        fn identity(&self, pid: u32) -> Option<Identity> {
            self.running.get(&pid).cloned()
        }
        fn terminate(&mut self, pid: u32) -> bool {
            self.killed.push(pid);
            self.running.remove(&pid).is_some()
        }
    }

    let mut coord = home(&scratch("cleanup-remote-exact"));
    let target = NavigationTarget::Global;
    let make_ask = |req: &str, text: &str| Command::Ask {
        request: RequestId(req.into()),
        target,
        capture: Capture::Typed(text.into()),
    };
    let task_a = work::submit(&mut coord, "captain", &make_ask("r1", "task a"))
        .unwrap()
        .unwrap()
        .task;
    let task_b = work::submit(&mut coord, "captain", &make_ask("r2", "task b"))
        .unwrap()
        .unwrap()
        .task;

    keep_session(
        &mut Journal(&mut coord),
        &task_a.0,
        &AgentSession {
            account: "claude".into(),
            mode: "Auto".into(),
            session: "sess-a".into(),
            confirmed: Some("sess-a".into()),
            ..AgentSession::default()
        },
    )
    .unwrap();

    let mut procs = FakeProcesses::default();
    let bad_id = work::clean_task_session(
        &mut coord,
        &TaskId("bad/id".into()),
        work::SessionCleanupInput {
            running: false,
            pinned: false,
            has_dependents: false,
            remote_assigned: false,
            remote_offline: false,
            options: SessionCleanupOptions::default(),
        },
        None,
        None,
        "req-bad",
        1,
        &mut procs,
    );
    assert!(bad_id.is_err());

    let cleaned = work::clean_task_session(
        &mut coord,
        &task_a,
        work::SessionCleanupInput {
            running: false,
            pinned: false,
            has_dependents: false,
            remote_assigned: false,
            remote_offline: false,
            options: SessionCleanupOptions::default(),
        },
        None,
        None,
        "req-fresh",
        10,
        &mut procs,
    )
    .unwrap();
    assert!(cleaned.closed);
    assert!(cleaned.session_forgotten);
    assert!(work::is_closed(&coord, &task_a).unwrap());
    assert!(
        work::history(&coord, target)
            .unwrap()
            .iter()
            .any(|t| t.task == task_a)
    );
    assert!(
        agent_session(&Journal(&mut coord), &task_a.0)
            .unwrap()
            .is_none()
    );

    desktop::queue_run(&mut coord, &task_a.0).unwrap();
    assert!(!work::is_closed(&coord, &task_a).unwrap());
    assert!(
        agent_session(&Journal(&mut coord), &task_a.0)
            .unwrap()
            .is_none()
    );
    assert_eq!(work::generation(&coord, &task_a).unwrap(), 1);

    let worker = NodeKey("worker-remote-1".into());
    let local_id = Identity {
        started: 777,
        command: "local-unrelated".into(),
    };
    register_job(
        &mut Journal(&mut coord),
        &Job {
            pid: 7777,
            identity: local_id.clone(),
            scope: work::task_job_scope(&task_b.0),
        },
    )
    .unwrap();
    procs.running.insert(7777, local_id);

    let queued = work::clean_task_session(
        &mut coord,
        &task_b,
        work::SessionCleanupInput {
            running: false,
            pinned: false,
            has_dependents: false,
            remote_assigned: true,
            remote_offline: true,
            options: SessionCleanupOptions::default(),
        },
        Some(&worker.0),
        Some("att-b-1"),
        "req-remote-once",
        20,
        &mut procs,
    )
    .unwrap();
    assert_eq!(queued.queued_remote.as_deref(), Some("worker-remote-1"));
    assert!(
        procs.killed.is_empty(),
        "remote cleanup must never terminate local processes on coordinator"
    );

    let settled_before = work::dispatch_pending_remote_cleanups(&mut coord, &worker, 30).unwrap();
    assert_eq!(settled_before, [] as [String; 0]);
    let ordered = coord.control(&worker).unwrap().unwrap();
    assert_eq!(
        ordered.order.action,
        DeviceControl::CleanSession {
            task: task_b.0.clone(),
            stop_process: true,
            forget_session: true,
            attempt: Some("att-b-1".into()),
        }
    );
    assert_eq!(ordered.state, orbist_fleet::ControlState::Waiting);

    let preview_missing =
        work::preview_task_deletion(&coord, &TaskId("nonexistent".into()), false, None, false)
            .unwrap();
    assert_eq!(preview_missing.records, 0);
}

#[test]
#[allow(clippy::too_many_lines)]
fn session_cleanup_preserves_unresolved_jobs_on_unsupported_identity_and_protects_pinned_notes_and_checkpoints()
 {
    use orbist_engine::desktop::{self, Journal};
    use orbist_fleet::{Identity, Job, Processes, register_job};
    use orbist_protocol::SessionCleanupOptions;
    use orbist_store::{Change, Scope};

    struct UnsupportedProcesses;
    impl Processes for UnsupportedProcesses {
        fn supports_identity(&self) -> bool {
            false
        }
        fn identity(&self, _pid: u32) -> Option<Identity> {
            None
        }
        fn terminate(&mut self, _pid: u32) -> bool {
            panic!("must not terminate without identity verification")
        }
    }

    let mut coord = home(&scratch("cleanup-edge-guards"));
    let target = NavigationTarget::Global;
    let make_ask = |req: &str, text: &str| Command::Ask {
        request: RequestId(req.into()),
        target,
        capture: Capture::Typed(text.into()),
    };
    let task_unverified = work::submit(&mut coord, "captain", &make_ask("e1", "unverified proc"))
        .unwrap()
        .unwrap()
        .task;
    let task_cp = work::submit(&mut coord, "captain", &make_ask("e2", "checkpointed task"))
        .unwrap()
        .unwrap()
        .task;
    let task_other = work::submit(&mut coord, "captain", &make_ask("e3", "unrelated task"))
        .unwrap()
        .unwrap()
        .task;

    register_job(
        &mut Journal(&mut coord),
        &Job {
            pid: 9901,
            identity: Identity {
                started: 123,
                command: "agent".into(),
            },
            scope: work::task_job_scope(&task_unverified.0),
        },
    )
    .unwrap();
    let mut unsupported = UnsupportedProcesses;
    let outcome = work::clean_task_session(
        &mut coord,
        &task_unverified,
        work::SessionCleanupInput {
            running: false,
            pinned: false,
            has_dependents: false,
            remote_assigned: false,
            remote_offline: false,
            options: SessionCleanupOptions::default(),
        },
        None,
        None,
        "req-unsup",
        10,
        &mut unsupported,
    )
    .unwrap();
    assert_eq!(outcome.unresolved_pids, vec![9901]);
    assert_eq!(outcome.stopped_pids, [] as [u32; 0]);
    assert!(
        desktop::jobs(&coord)
            .unwrap()
            .iter()
            .any(|job| job.pid == 9901 && job.scope == work::task_job_scope(&task_unverified.0)),
        "unresolved job record must be preserved when host identity is unsupported"
    );

    let note = orbist_protocol::PinnedNoteView {
        id: "note-cp".into(),
        task: task_cp.0.clone(),
        mate: "global".into(),
        title: "Pinned".into(),
        summary: "keep me".into(),
        links: Vec::new(),
        files: Vec::new(),
        pr: None,
    };
    desktop::pin_note(&mut coord, &note).unwrap();
    assert!(work::is_pinned_for_cleanup(&coord, &task_cp).unwrap());
    let preview_pinned = work::preview_task_deletion(&coord, &task_cp, false, None, false).unwrap();
    assert!(preview_pinned.pinned);

    desktop::unpin_note(&mut coord, &note.id).unwrap();
    assert!(!work::is_pinned_for_cleanup(&coord, &task_cp).unwrap());
    coord
        .commit_with(
            None,
            &[
                Change::Put(orbist_store::Record {
                    scope: Scope::Checkpoints,
                    key: task_cp.0.clone(),
                    updated_at: 1,
                    value: serde_json::json!({"captured_at": 1}),
                }),
                Change::Put(orbist_store::Record {
                    scope: Scope::Checkpoints,
                    key: format!("{}@00000000000000000001", task_cp.0),
                    updated_at: 1,
                    value: serde_json::json!({"captured_at": 1}),
                }),
                Change::Put(orbist_store::Record {
                    scope: Scope::Checkpoints,
                    key: task_other.0.clone(),
                    updated_at: 1,
                    value: serde_json::json!({"captured_at": 1}),
                }),
            ],
        )
        .unwrap();
    let preview_cp = work::preview_task_deletion(&coord, &task_cp, false, None, false).unwrap();
    assert_eq!(preview_cp.checkpoints, 2);

    let deleted = work::clean_task_session(
        &mut coord,
        &task_cp,
        work::SessionCleanupInput {
            running: false,
            pinned: false,
            has_dependents: false,
            remote_assigned: false,
            remote_offline: false,
            options: SessionCleanupOptions {
                stop_process: false,
                forget_session: true,
                close_task: false,
                delete_history: true,
                delete_history_confirmed: true,
            },
        },
        None,
        None,
        "req-del-cp",
        20,
        &mut unsupported,
    )
    .unwrap();
    assert!(deleted.history_deleted);
    let remaining_cps: Vec<String> = coord
        .records(Scope::Checkpoints)
        .unwrap()
        .into_iter()
        .map(|r| r.key)
        .collect();
    assert_eq!(remaining_cps, vec![task_other.0]);
}
