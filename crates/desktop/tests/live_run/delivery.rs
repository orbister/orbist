use super::{Served, SignedIn, agent, open};
use orbist_desktop::{
    live::LiveWorkspace,
    model::Workspace,
    sources::{IntegrationSource, IntelligenceSource, ProjectSource, SignIn},
};
use orbist_engine::{
    desktop,
    execution::{self, Harness, Method, Scrubber, connect},
};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::Command,
    rc::Rc,
    time::{Duration, Instant},
};

fn fake(root: &Path, name: &str, script: &str) {
    let file = root.join("bin").join(name);
    fs::write(&file, format!("#!/bin/sh\nset -eu\n{script}")).expect("stub");
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).expect("executable");
}

fn recording_programs(root: &Path) {
    agent(
        root,
        r#"
read line
case "$CLAUDE_CONFIG_DIR" in
  */team|*/another) echo "$CLAUDE_CONFIG_DIR" >> "$0.reviews"; reply=APPROVE ;;
  *) echo checked > task.txt
     /usr/bin/git add task.txt
     /usr/bin/git -c user.name=agent -c user.email=agent@example.org commit -qm change || exit 1
     reply=committed ;;
esac
printf '{"type":"result","is_error":false,"session_id":"s1","result":"%s"}\n' "$reply"
"#,
    );
    fake(
        root,
        "git",
        r#"
case "$*" in
  *"push "*"https://github.com/test/demo.git "*":refs/heads/orbist/"*)
    /usr/bin/git rev-parse HEAD > "$0.head"
    echo "$*" >> "$0.log" ;;
  *) exit 1 ;;
esac
"#,
    );
    fake(
        root,
        "gh",
        r#"
echo "$*" >> "$0.log"
case "$*" in
  'auth status --hostname github.com') exit 0 ;;
  'api user --jq .login')
    if [ -p "$0.gate" ]; then
      touch "$0.claimed"
      read -r permit < "$0.gate"
    fi
    echo octocat ;;
  'auth token --hostname github.com') echo fake ;;
  'pr create '*) echo https://github.com/test/demo/pull/42 ;;
  'pr view '*)
    if [ -e "$0.fail" ]; then exit 1; fi
    head=$(cat "$(dirname "$0")/git.head")
    printf '{"state":"OPEN","headRefOid":"%s","statusCheckRollup":[{"conclusion":"SUCCESS"}]}' "$head" ;;
  'api --method PUT repos/test/demo/pulls/42/merge -f sha='*)
    printf '{"merged":true,"sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}' ;;
  *) exit 1 ;;
esac
"#,
    );
}

fn prepare(root: &Path) -> Served {
    recording_programs(root);
    let repo = root.join("demo");
    fs::create_dir(&repo).expect("project");
    for args in [
        vec!["init", "-q"],
        vec![
            "-c",
            "user.name=test",
            "-c",
            "user.email=a@example.org",
            "commit",
            "-qm",
            "base",
            "--allow-empty",
        ],
        vec![
            "remote",
            "add",
            "origin",
            "https://github.com/test/demo.git",
        ],
    ] {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(&repo)
                .status()
                .expect("git")
                .success()
        );
    }
    let home = open(root);
    home.add_project(&repo.to_string_lossy(), "Deliver a task")
        .expect("add project");
    home.settle();
    home.seed(|engine| {
        connect(
            &mut desktop::Journal(engine),
            &mut SignedIn,
            &Scrubber::new(Vec::new()).expect("scrubber"),
            Harness::Claude,
            Method::Subscription,
        )
        .map(drop)
    })
    .expect("review login");
    home.seed(|engine| execution::reset_allowance(&mut desktop::Journal(engine), "team", 100))
        .expect("review quota");
    let workspace = LiveWorkspace::new(Rc::clone(&home));
    workspace
        .choose_login("project/1", "Pinned:system-claude")
        .expect("author");
    home.settle();
    home
}

fn await_state(home: &Served, mut seen: impl FnMut(&LiveWorkspace) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        home.settle();
        let workspace = LiveWorkspace::new(Rc::clone(home));
        if seen(&workspace) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "{:?}",
            workspace.deck("project/1")
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn act(home: &Served, label: &str, evidence: &str) {
    await_state(home, |w| {
        let Some(card) = w.deck("project/1").into_iter().find(|c| {
            c.id.starts_with("delivery/") && c.actions.first().is_some_and(|a| a.label == label)
        }) else {
            return false;
        };
        assert!(card.lead.contains(evidence), "{}", card.lead);
        w.decide(&card, label, false)
            .expect("local delivery action");
        true
    });
}

fn claim_review(root: &Path) -> (Served, fs::File) {
    let home = prepare(root);
    home.seed(|engine| {
        execution::set_account_metric(&mut desktop::Journal(engine), "team", "cap", "1")
    })
    .expect("one slot");
    home.account_sign_in(SignIn::Forge {
        forge: "github".into(),
        existing: true,
    })
    .expect("choose host");
    await_state(&home, |_| {
        home.forge().connected.as_deref() == Some("octocat")
    });
    assert!(LiveWorkspace::new(Rc::clone(&home)).ask("project/1", "commit change"));
    act(&home, "Open PR", "Revision");
    act(&home, "Check", "pull/42");
    await_state(&home, |w| {
        w.deck("project/1").iter().any(|card| {
            card.id.starts_with("delivery/")
                && card
                    .actions
                    .first()
                    .is_some_and(|a| a.label == "Independent review")
        })
    });
    let gate = root.join("bin/gh.gate");
    assert!(
        Command::new("mkfifo")
            .arg(&gate)
            .status()
            .expect("gate")
            .success()
    );
    let permit = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&gate)
        .expect("open gate");
    act(&home, "Independent review", "pull/42");
    await_state(&home, |_| root.join("bin/gh.claimed").exists());
    (home, permit)
}

#[test]
fn pending_review_reserves_its_only_account_slot_across_restart() {
    use execution::forge::live;
    use orbist_domain::tasks::TaskId;
    let dir = tempfile::tempdir().expect("workspace");
    let (home, mut permit) = claim_review(dir.path());
    drop(home);
    std::io::Write::write_all(&mut permit, b"continue\n").expect("release old worker");
    let reopened = open(dir.path());
    reopened.seed(|engine| {
        let release = live::releases(engine).expect("journal").remove(0);
        assert!(release.pending);
        assert_eq!(release.step, live::Step::Review);
        assert_eq!(release.reviewing, "team");
        execution::reset_allowance(&mut desktop::Journal(engine), "team", 100).expect("fresh");
        let team = desktop::accounts(engine)
            .expect("accounts")
            .into_iter()
            .find(|a| a.sign_in.identity == "team")
            .expect("team");
        assert!(
            desktop::review_available(engine, &team, &release.task, "default")
                .expect("own reservation")
        );
        let other = TaskId("other".into());
        assert!(!desktop::review_available(engine, &team, &other, "default").expect("cap"));
        execution::set_account_metric(&mut desktop::Journal(engine), "team", "cap", "2")
            .expect("another slot");
        assert!(desktop::review_available(engine, &team, &other, "default").expect("free slot"));
    });
    assert!(!dir.path().join("bin/claude.reviews").exists());
}

#[test]
fn settings_budget_interrupts_review_before_the_provider_starts() {
    use orbist_desktop::sources::ModelSource;
    let dir = tempfile::tempdir().expect("workspace");
    let (home, mut permit) = claim_review(dir.path());
    home.seed(|engine| {
        execution::spend_reported_at(
            &mut desktop::Journal(engine),
            "author",
            "t1/prior",
            1,
            1_000_000,
            1,
        )
    })
    .expect("bill author");
    home.set_budget("1").expect("set budget");
    home.settle();
    std::io::Write::write_all(&mut permit, b"continue\n").expect("continue");
    await_state(&home, |w| {
        assert!(
            !dir.path().join("bin/claude.reviews").exists(),
            "review provider started while capped"
        );
        w.deck("project/1")
            .iter()
            .any(|c| c.id.starts_with("budget/"))
    });
    home.seed(|engine| {
        let review = execution::forge::live::releases(engine)
            .expect("releases")
            .remove(0);
        assert!(
            review.approved && !review.pending,
            "approval lost on budget hold"
        );
        assert!(review.hold.starts_with("Budget "), "{}", review.hold);
    });
    fs::remove_file(dir.path().join("bin/gh.gate")).expect("remove gate");
    home.set_budget("").expect("clear budget");
    await_state(&home, |w| {
        w.deck("project/1")
            .iter()
            .any(|c| c.lead.contains("Reviewed by · team"))
    });
}

#[test]
fn detached_pr_review_and_sha_guard_are_live_cards() {
    let dir = tempfile::tempdir().expect("workspace");
    let (home, mut permit) = claim_review(dir.path());
    home.seed(|engine| execution::set_use_on(&mut desktop::Journal(engine), "team", &["2"]))
        .expect("revoke before spawn");
    std::io::Write::write_all(&mut permit, b"continue\n").expect("continue");
    await_state(&home, |w| {
        w.deck("project/1")
            .iter()
            .any(|c| c.lead.contains("No eligible independent reviewer"))
    });
    fs::remove_file(dir.path().join("bin/gh.gate")).expect("remove gate");
    assert!(!dir.path().join("bin/claude.reviews").exists());
    home.seed(|engine| execution::set_use_on(&mut desktop::Journal(engine), "team", &["1"]))
        .expect("restore scope");
    act(&home, "Merge", "Reviewed by · team");
    await_state(&home, |w| {
        w.deck("project/1")
            .iter()
            .any(|c| c.lead.contains("Merged · aaaaa"))
    });
    let head = fs::read_to_string(dir.path().join("bin/git.head")).expect("head");
    let pushed = fs::read_to_string(dir.path().join("bin/git.log")).expect("published");
    assert!(pushed.contains(&format!("{}:refs/heads/orbist/", head.trim())));
    let calls = fs::read_to_string(dir.path().join("bin/gh.log")).expect("calls");
    assert_eq!(
        calls
            .matches(&format!("merge -f sha={}", head.trim()))
            .count(),
        1
    );
}

fn local(root: &Path, rigor: usize) -> Served {
    use orbist_desktop::sources::ProjectChange;
    let home = prepare(root);
    home.set_delivery(0, 1);
    home.set_autonomy(0, 2);
    home.change_project(0, &ProjectChange::Rigor(rigor));
    for action in ["check", "review", "merge"] {
        home.change_project(0, &ProjectChange::Grant(action.into(), true));
    }
    home.settle();
    let p = &home.projects()[0];
    assert_eq!(
        (p.delivery, p.autonomy, p.rigor, p.grants.len()),
        (1, 2, rigor, 3)
    );
    home
}

#[test]
fn local_grants_merge_without_prompts_and_hold_deployment_across_restart() {
    let dir = tempfile::tempdir().expect("workspace");
    let home = local(dir.path(), 1);
    assert!(LiveWorkspace::new(Rc::clone(&home)).ask("project/1", "commit change"));
    let waiting = |w: &LiveWorkspace| {
        w.deck("project/1").iter().any(|c| {
            c.lead.contains("Local merge · Deploy")
                && c.lead.contains("Reviewed by · team")
                && c.lead.contains("Release waiting")
        })
    };
    await_state(&home, waiting);
    assert!(dir.path().join("demo/task.txt").is_file());
    drop(home);
    let reopened = open(dir.path());
    await_state(&reopened, waiting);
    assert!(!dir.path().join("bin/git.log").exists());
}

#[test]
fn careful_and_task_override_each_require_manual_merge() {
    for (rigor, text) in [
        (2, "commit change"),
        (1, "commit change, review before merge"),
    ] {
        let dir = tempfile::tempdir().expect("workspace");
        let home = local(dir.path(), rigor);
        assert!(LiveWorkspace::new(Rc::clone(&home)).ask("project/1", text));
        await_state(&home, |w| {
            w.deck("project/1").iter().any(|c| {
                c.lead.contains("Local merge · Merge")
                    && c.lead.contains("Review before merge")
                    && c.lead.contains("Reviewed by · team")
            })
        });
        assert!(!dir.path().join("demo/task.txt").exists());
    }
}

#[test]
fn quick_checks_then_stops_at_missing_merge_grant_and_priced_cap() {
    use orbist_desktop::sources::ProjectChange;
    use orbist_engine::execution::{set_price, spend};
    let dir = tempfile::tempdir().expect("workspace");
    let home = local(dir.path(), 0);
    home.change_project(0, &ProjectChange::Grant("merge".into(), false));
    home.settle();
    assert!(LiveWorkspace::new(Rc::clone(&home)).ask("project/1", "commit change"));
    await_state(&home, |w| {
        w.deck("project/1").iter().any(|c| {
            c.lead.contains("Local merge · Merge")
                && c.lead.contains("Whitespace check passed")
                && !c.lead.contains("Checks passed")
                && !c.lead.contains("Reviewed by")
        })
    });
    home.seed(|engine| {
        let mut j = desktop::Journal(engine);
        set_price(&mut j, "system-claude", 1_000_000).expect("price");
        spend(&mut j, "system-claude", "t1/billed", 10).expect("bill");
    });
    home.change_project(0, &ProjectChange::Cap(10));
    home.settle();
    assert_eq!(home.projects()[0].cap, Some(10));
    assert!(LiveWorkspace::new(Rc::clone(&home)).ask("project/1", "another task"));
    await_state(&home, |w| {
        w.deck("project/1")
            .iter()
            .any(|c| c.id == "held/t2" && c.lead.contains("Project cost limit reached"))
    });
    assert!(!dir.path().join("home/copies/t2").exists());
}

#[test]
fn moved_pr_head_after_verification_blocks_the_merge_call() {
    let dir = tempfile::tempdir().expect("workspace");
    let home = prepare(dir.path());
    home.account_sign_in(SignIn::Forge {
        forge: "github".into(),
        existing: true,
    })
    .expect("choose host");
    await_state(&home, |_| {
        home.forge().connected.as_deref() == Some("octocat")
    });
    assert!(LiveWorkspace::new(Rc::clone(&home)).ask("project/1", "commit change"));
    act(&home, "Open PR", "Revision");
    act(&home, "Check", "pull/42");
    act(&home, "Independent review", "pull/42");
    fs::write(dir.path().join("bin/git.head"), "advanced").expect("external push");
    act(&home, "Merge", "Reviewed by · team");
    await_state(&home, |w| {
        w.deck("project/1")
            .iter()
            .any(|c| c.lead.contains("PR head changed"))
    });
    assert!(
        !fs::read_to_string(dir.path().join("bin/gh.log"))
            .expect("recording")
            .contains("--method PUT")
    );
}

#[test]
fn failed_batch_member_stays_held_while_its_sibling_lands() {
    use orbist_desktop::sources::ProjectChange;
    let dir = tempfile::tempdir().expect("workspace");
    let home = prepare(dir.path());
    home.account_sign_in(SignIn::Forge {
        forge: "github".into(),
        existing: true,
    })
    .expect("choose host");
    await_state(&home, |_| {
        home.forge().connected.as_deref() == Some("octocat")
    });
    home.set_delivery(0, 2);
    home.change_project(0, &ProjectChange::Rigor(0));
    for action in ["pr", "check", "merge", "batch-paused"] {
        home.change_project(0, &ProjectChange::Grant(action.into(), true));
    }
    home.settle();
    fs::write(dir.path().join("bin/gh.fail"), "failed check").expect("check failure");
    assert!(LiveWorkspace::new(Rc::clone(&home)).ask("project/1", "first"));
    await_state(&home, |w| {
        w.deck("project/1")
            .iter()
            .any(|c| c.lead.contains("Batch · Open PR"))
    });
    assert!(!dir.path().join("bin/git.log").exists());
    home.change_project(0, &ProjectChange::Grant("batch-paused".into(), false));
    await_state(&home, |w| {
        w.deck("project/1")
            .iter()
            .any(|c| c.lead.contains("Forge unavailable; checks not reported"))
    });
    fs::remove_file(dir.path().join("bin/gh.fail")).expect("next check green");
    assert!(LiveWorkspace::new(Rc::clone(&home)).ask("project/1", "second"));
    await_state(&home, |w| {
        let deck = w.deck("project/1");
        deck.iter()
            .any(|c| c.lead.contains("Forge unavailable; checks not reported"))
            && deck.iter().any(|c| c.lead.contains("Merged · aaaaa"))
    });
    assert_eq!(home.projects()[0].batch.len(), 2);
}

#[test]
fn interrupted_claim_cannot_repeat_an_external_write() {
    use orbist_engine::execution::forge::live;
    let dir = tempfile::tempdir().expect("workspace");
    let home = prepare(dir.path());
    home.account_sign_in(SignIn::Forge {
        forge: "github".into(),
        existing: true,
    })
    .expect("choose host");
    await_state(&home, |_| {
        home.forge().connected.as_deref() == Some("octocat")
    });
    assert!(LiveWorkspace::new(Rc::clone(&home)).ask("project/1", "change"));
    await_state(&home, |w| {
        w.deck("project/1")
            .iter()
            .any(|c| c.lead.contains("Open PR"))
    });
    assert!(!dir.path().join("bin/git.log").exists());
    home.seed(|engine| {
        let mut release = live::releases(engine).expect("journal").remove(0);
        release.pending = true;
        release.save(engine).expect("intent");
    });
    drop(home);
    let home = open(dir.path());
    home.change_project(
        0,
        &orbist_desktop::sources::ProjectChange::Grant("pr".into(), true),
    );
    await_state(&home, |w| {
        w.deck("project/1")
            .iter()
            .any(|c| c.lead.contains("awaiting reconciliation"))
    });
    assert!(!dir.path().join("bin/git.log").exists());
}

#[test]
fn private_patch_skips_another_projects_account_even_when_retrying() {
    use execution::{Authentication, Host, Probe};
    struct Restricted;
    impl Host for Restricted {
        fn probe(&mut self, harness: Harness) -> Option<Probe> {
            SignedIn.probe(harness)
        }
        fn authenticate(&mut self, _: Harness, _: Method) -> Authentication {
            Authentication::Identity("another".into())
        }
    }
    let dir = tempfile::tempdir().expect("workspace");
    let home = local(dir.path(), 1);
    let log = dir.path().join("bin/claude.reviews");
    home.seed(|engine| {
        let mut journal = desktop::Journal(engine);
        connect(
            &mut journal,
            &mut Restricted,
            &Scrubber::new(Vec::new()).expect("scrubber"),
            Harness::Claude,
            Method::Subscription,
        )
        .expect("restricted login");
        execution::reset_allowance(&mut journal, "another", 100).expect("fresh");
        execution::set_use_on(&mut journal, "another", &["2"]).expect("restricted to project two");
    });
    home.seed(|engine| execution::set_use_on(&mut desktop::Journal(engine), "team", &["2"]))
        .expect("another project");
    assert!(LiveWorkspace::new(Rc::clone(&home)).ask("project/1", "commit change"));
    await_state(&home, |w| {
        w.deck("project/1")
            .iter()
            .any(|c| c.lead.contains("No eligible independent reviewer"))
    });
    assert!(!log.exists());
    home.seed(|engine| {
        let mut journal = desktop::Journal(engine);
        execution::set_use_on(&mut journal, "team", &["1"]).expect("allow project");
        let team = desktop::accounts(engine)
            .expect("accounts")
            .into_iter()
            .find(|a| a.sign_in.identity == "team")
            .expect("reviewer");
        let task = execution::forge::live::releases(engine).expect("delivery")[0]
            .task
            .clone();
        for (key, value) in [("reserve", "interactive"), ("cooldown", "on"), ("cap", "0")] {
            execution::set_account_metric(&mut desktop::Journal(engine), "team", key, value)
                .expect("limit");
            assert!(
                !desktop::review_available(engine, &team, &task, "default").expect("admission"),
                "{key}"
            );
            execution::set_account_metric(&mut desktop::Journal(engine), "team", key, "off")
                .expect("clear");
        }
        execution::mark_stale(&mut desktop::Journal(engine), "team").expect("stale");
        assert!(!desktop::review_available(engine, &team, &task, "default").expect("stale quota"));
        execution::reset_allowance(&mut desktop::Journal(engine), "team", 50).expect("refresh");
    });
    await_state(&home, |w| {
        w.deck("project/1")
            .iter()
            .any(|c| c.lead.contains("Reviewed by · team"))
    });
    let launches = fs::read_to_string(log).expect("reviewer launched");
    assert_eq!(launches.lines().count(), 1);
    assert!(launches.trim().ends_with("/team"));
}

#[test]
fn delegated_launch_and_first_mate_keep_separate_bindings() {
    check_delegation(true);
}

#[test]
fn unbound_crewmate_uses_auto_without_inheriting_first_mate_binding() {
    check_delegation(false);
}

fn check_delegation(bound: bool) {
    use orbist_domain::projects::NavigationTarget;
    use orbist_engine::work;
    use orbist_protocol::{Capture, Command as Ask, RequestId};

    let dir = tempfile::tempdir().expect("workspace");
    let home = prepare(dir.path());
    agent(dir.path(), super::ANSWERS);
    let workspace = LiveWorkspace::new(Rc::clone(&home));
    workspace
        .choose_login("project/1", "Auto")
        .expect("automatic");
    home.settle();
    home.seed(move |engine| {
        let mut roles = vec![("first-mate", "system-claude")];
        if bound {
            roles.push(("crewmate", "team"));
            execution::set_account_metric(
                &mut desktop::Journal(engine),
                "team",
                "reserve",
                "interactive",
            )
            .expect("explicit crew pin only");
        }
        for (role, account) in roles {
            execution::bind_role(
                &mut desktop::Journal(engine),
                &format!("1/{role}"),
                &execution::RoleBinding {
                    driver: "claude".into(),
                    account: account.into(),
                    model: String::new(),
                },
            )
            .expect("role");
        }
        let submit = |home: &mut _, id: &str| {
            work::submit(
                home,
                "local",
                &Ask::Ask {
                    request: RequestId(id.into()),
                    target: NavigationTarget::Project(orbist_domain::projects::ProjectId(1)),
                    capture: Capture::Typed(id.into()),
                },
            )
            .expect("submit")
            .expect("task")
            .task
            .0
        };
        let parent = submit(engine, "parent");
        let child = submit(engine, "child");
        desktop::fleet::delegate(engine, &parent, &child, "Check file").expect("delegate");
        desktop::queue_run(engine, &parent).expect("parent");
        desktop::queue_run(engine, &child).expect("child");
    });
    await_state(&home, |_| {
        home.seed(|engine| {
            let runs = desktop::runs(engine).expect("runs");
            runs.iter()
                .any(|r| r.task == "t1" && r.account == "system-claude")
                && runs.iter().any(|r| {
                    r.task == "t2" && r.account == "team" && r.state == desktop::RunState::Done
                })
        })
    });
}

#[test]
fn two_workspaces_charge_one_provider_once_per_run_across_restart() {
    use orbist_engine::work;
    let dir = tempfile::tempdir().expect("workspace");
    agent(dir.path(), super::ANSWERS);
    let home = open(dir.path());
    home.seed(|engine| {
        work::create_workspace(engine, "Beta").expect("workspace");
        let mut journal = desktop::Journal(engine);
        execution::set_account_metric(&mut journal, "system-claude", "workspaces", "default,beta")
            .expect("share");
        execution::reset_allowance(&mut journal, "system-claude", 3).expect("quota");
    });
    for (workspace, task) in [("default", "t1"), ("beta", "t2")] {
        home.seed(move |engine| work::switch_workspace(engine, workspace).expect("switch"));
        assert!(LiveWorkspace::new(Rc::clone(&home)).ask("global", "answer"));
        await_state(&home, |_| {
            home.seed(move |engine| {
                desktop::runs(engine)
                    .expect("runs")
                    .iter()
                    .any(|r| r.task == task && r.state == desktop::RunState::Done)
            })
        });
    }
    drop(home);
    let home = open(dir.path());
    home.seed(|engine| {
        desktop::queue_run(engine, "t2").expect("resume");
    });
    await_state(&home, |_| {
        home.seed(|engine| {
            desktop::runs(engine)
                .expect("runs")
                .iter()
                .any(|r| r.task == "t2" && r.state == desktop::RunState::Done)
        })
    });
    home.seed(|engine| {
        let journal = desktop::Journal(engine);
        let charges = execution::charges(&journal, "system-claude").expect("charges");
        let shared: Vec<_> = charges
            .iter()
            .filter(|id| id.starts_with("[\"shared\""))
            .collect();
        assert_eq!(shared.len(), 2);
        assert!(charges.contains(&r#"["shared","default","t1"]"#.into()));
        assert!(charges.contains(&r#"["shared","beta","t2"]"#.into()));
        assert!(matches!(
            execution::allowance(&journal, "system-claude").expect("quota"),
            execution::Allowance::Fresh(1) | execution::Allowance::Stale(1)
        ));
    });
}
