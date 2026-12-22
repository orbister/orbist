#![allow(clippy::expect_used, clippy::panic)]
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use common::laid_out;
use common::served::Served;
use gpui::TestAppContext;
use orbist_desktop::card::Card;
use orbist_desktop::live::LiveWorkspace;
use orbist_desktop::model::Workspace;
use orbist_desktop::sources::{
    IntegrationSource, IntelligenceSource, ProjectChange, ProjectSource, SignIn,
};
use orbist_engine::desktop;
use orbist_engine::execution::{
    self, Authentication, Harness, Host, Method, Probe, Programs, Scrubber, connect,
};
use orbist_protocol::CardView;

struct SignedIn;

impl Host for SignedIn {
    fn probe(&mut self, _harness: Harness) -> Option<Probe> {
        Some(Probe {
            version: "2".into(),
            methods: vec![Method::Subscription],
        })
    }

    fn authenticate(&mut self, _harness: Harness, _method: Method) -> Authentication {
        Authentication::Identity("team".into())
    }
}

fn fake(root: &Path, name: &str, script: &str) {
    let file = root.join("bin").join(name);
    fs::write(&file, format!("#!/bin/sh\nset -eu\n{script}")).expect("stub");
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).expect("executable");
}

fn write_fake_tools(root: &Path, pr_view_json: &str) {
    fs::create_dir_all(root.join("bin")).expect("bin");
    fake(
        root,
        "claude",
        r#"
[ "${1:-}" = --version ] && echo 9.9 && exit 0
[ "$*" = 'auth status --json' ] && echo '{"loggedIn":true}' && exit 0
read line
echo "line 1" > changed.txt
printf '\000\001\002' > asset.bin
/usr/bin/git add changed.txt asset.bin
/usr/bin/git -c user.name=agent -c user.email=agent@example.org commit -qm "task commit" || exit 1
printf '{"type":"result","is_error":false,"session_id":"s1","result":"committed"}\n'
"#,
    );
    fake(
        root,
        "git",
        r#"
case "$*" in
  *"push "*"https://github.com/test/demo.git "*":refs/heads/orbist/"*)
    /usr/bin/git rev-parse HEAD > "$0.head" ;;
  *) exec /usr/bin/git "$@" ;;
esac
"#,
    );
    let pr_json = pr_view_json.to_owned();
    fake(
        root,
        "gh",
        &format!(
            r#"
case "$*" in
  'auth status --hostname github.com') exit 0 ;;
  'api user --jq .login') echo octocat ;;
  'auth token --hostname github.com') echo fake ;;
  'pr create '*) echo https://github.com/test/demo/pull/77 ;;
  'pr view '*)
    if [ -e "$0.offline" ]; then exit 1; fi
    head=$(cat "$(dirname "$0")/git.head")
    cat <<JSON | sed "s/__HEAD__/$head/g"
{pr_json}
JSON
    ;;
  *) exit 1 ;;
esac
"#
        ),
    );
}

fn setup_git_and_gh(
    root: &Path,
    pr_view_json: &str,
    local_branch: &str,
    delivery_mode: usize,
) -> Served {
    write_fake_tools(root, pr_view_json);
    let repo = root.join("demo");
    fs::create_dir(&repo).expect("repo");
    for args in [
        vec!["init", "-q", "-b", local_branch],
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
    let path = format!("{}:/usr/bin:/bin", root.join("bin").display());
    let home = Served::new(root, Programs::confined(path, root));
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
    .expect("connect");
    home.seed(|engine| execution::reset_allowance(&mut desktop::Journal(engine), "team", 100))
        .expect("quota");
    home.set_delivery(0, delivery_mode);
    home.settle();
    let ws = LiveWorkspace::new(Rc::clone(&home));
    ws.choose_login("project/1", "Pinned:system-claude")
        .expect("author");
    home.settle();
    if delivery_mode != 1 {
        home.account_sign_in(SignIn::Forge {
            forge: "github".into(),
            existing: true,
        })
        .expect("choose host");
        await_state(&home, |_| {
            home.forge().connected.as_deref() == Some("octocat")
        });
    }
    home
}

fn await_state(home: &Served, mut ready: impl FnMut(&LiveWorkspace) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        home.settle();
        let ws = LiveWorkspace::new(Rc::clone(home));
        if ready(&ws) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let ws = LiveWorkspace::new(Rc::clone(home));
    panic!(
        "timed out waiting for live delivery state: {:?}",
        ws.deck("project/1")
    );
}

fn drawn_texts(cx: &mut gpui::VisualTestContext) -> Vec<String> {
    laid_out(cx)
        .into_iter()
        .map(|(label, _)| label.strip_prefix("text:").unwrap_or(&label).to_owned())
        .collect()
}

fn wire_roundtrip_delivery(home: &Served) -> CardView {
    home.seed(|engine| {
        let release = execution::forge::live::releases(engine)
            .expect("releases")
            .into_iter()
            .next()
            .expect("release");
        let cards = desktop::task_cards(engine, &release.task, None).expect("task_cards");
        let raw = cards
            .into_iter()
            .find(|card| card.id.starts_with("delivery/"))
            .expect("delivery card");
        let wire = serde_json::to_string(&raw).expect("serialize");
        serde_json::from_str(&wire).expect("deserialize")
    })
}

fn decide_latest(home: &Served, card: &Card, action: &str) -> Result<(), String> {
    home.settle();
    LiveWorkspace::new(Rc::clone(home)).decide(card, action, false)
}

fn drive_pr_check(home: &Served, root: &Path, offline: bool) -> Card {
    assert!(LiveWorkspace::new(Rc::clone(home)).ask("project/1", "ship real change"));
    await_state(home, |w| {
        w.deck("project/1").iter().any(|c| {
            c.id.starts_with("delivery/") && c.actions.first().is_some_and(|a| a.label == "Open PR")
        })
    });
    let pre = wire_roundtrip_delivery(home);
    let pre_card = orbist_desktop::live::render_card(&pre, "ship real change", "project/1");
    assert!(
        !pre_card.title.contains("local-feature-branch"),
        "PR mode leaked local branch: {}",
        pre_card.title
    );
    decide_latest(home, &pre_card, "Open PR").expect("open pr");
    await_state(home, |w| {
        w.deck("project/1").iter().any(|c| {
            c.id.starts_with("delivery/") && c.actions.first().is_some_and(|a| a.label == "Check")
        })
    });
    if offline {
        fs::write(root.join("bin/gh.offline"), b"1").expect("offline marker");
    }
    let check_view = wire_roundtrip_delivery(home);
    let check_card =
        orbist_desktop::live::render_card(&check_view, "ship real change", "project/1");
    let before_version = check_view.update.clone();
    decide_latest(home, &check_card, "Check").expect("check");
    await_state(home, |w| {
        w.deck("project/1").iter().any(|c| {
            c.id.starts_with("delivery/")
                && !c.lead.contains("In progress or awaiting reconciliation")
        }) && wire_roundtrip_delivery(home).update != before_version
    });
    let after = wire_roundtrip_delivery(home);
    orbist_desktop::live::render_card(&after, "ship real change", "project/1")
}

#[gpui::test]
fn pr_live_scenarios_match_recorded_checks_and_pr_base(cx: &mut TestAppContext) {
    let cases = [
        (
            "all-passed-feature-branch",
            r#"{"state":"OPEN","baseRefName":"release/pr-base","headRefOid":"__HEAD__","files":[{"path":"changed.txt","additions":1,"deletions":0},{"path":"asset.bin","additions":0,"deletions":0}],"statusCheckRollup":[{"name":"ci-linux","conclusion":"SUCCESS"}]}"#,
            false,
            vec!["release/pr-base", "1 passed"],
            vec!["local-feature-branch", "Checks passed"],
            false,
        ),
        (
            "forge-offline",
            "{}",
            true,
            vec![
                "Not reported",
                "Held: Forge unavailable; checks not reported",
            ],
            vec!["local-feature-branch", "1 passed"],
            true,
        ),
        (
            "no-checks",
            r#"{"state":"OPEN","baseRefName":"main","headRefOid":"__HEAD__","statusCheckRollup":[]}"#,
            false,
            vec!["No checks", "Held: No checks reported on PR"],
            vec!["1 passed"],
            true,
        ),
        (
            "pending",
            r#"{"state":"OPEN","baseRefName":"main","headRefOid":"__HEAD__","statusCheckRollup":[{"name":"ci-macos","state":"PENDING"}]}"#,
            false,
            vec!["1 pending", "Held: PR checks pending or unknown"],
            vec!["1 passed"],
            true,
        ),
        (
            "failed",
            r#"{"state":"OPEN","baseRefName":"main","headRefOid":"__HEAD__","statusCheckRollup":[{"name":"ci-linux","conclusion":"FAILURE"}]}"#,
            false,
            vec![
                "1 failed",
                "Failed: ci-linux",
                "Held: PR checks failed or cancelled",
            ],
            vec!["1 passed"],
            true,
        ),
        (
            "skipped",
            r#"{"state":"OPEN","baseRefName":"main","headRefOid":"__HEAD__","statusCheckRollup":[{"name":"docs","conclusion":"SKIPPED"}]}"#,
            false,
            vec!["1 skipped", "Held: No passing checks recorded"],
            vec!["1 passed"],
            true,
        ),
        (
            "head-moved",
            r#"{"state":"OPEN","baseRefName":"main","headRefOid":"deadbeefdeadbeefdeadbeefdeadbeefdeadbeef","statusCheckRollup":[{"name":"ci-linux","conclusion":"SUCCESS"}]}"#,
            false,
            vec!["Not reported", "Held: PR head changed"],
            vec!["1 passed"],
            true,
        ),
    ];

    for (name, pr_json, offline, must_see, must_not_see, demoted_if_merge) in cases {
        let dir = tempfile::tempdir().expect("dir");
        let home = setup_git_and_gh(dir.path(), pr_json, "local-feature-branch", 0);
        let card = drive_pr_check(&home, dir.path(), offline);
        if demoted_if_merge {
            assert!(
                card.primary_action().map(|a| a.label.as_str()) != Some("Merge"),
                "{name}: Merge must not be primary"
            );
            assert!(
                card.actions.iter().any(|a| a.label == "Check again"),
                "{name}: held card must offer Check again, got {:?}",
                card.actions
            );
        }
        let (_, vcx) = common::open_cards(cx, vec![card]);
        let texts = drawn_texts(vcx);
        for needle in must_see {
            assert!(
                texts.iter().any(|t| t.contains(needle)),
                "{name}: expected {needle:?} in {texts:?}"
            );
        }
        for forbidden in must_not_see {
            assert!(
                !texts.iter().any(|t| t.contains(forbidden)),
                "{name}: forbidden {forbidden:?} found in {texts:?}"
            );
        }
    }
}

#[gpui::test]
fn pr_live_reaches_merge_step_and_demotes_when_head_moves(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("dir");
    let pr_json = r#"{"state":"OPEN","baseRefName":"release/pr-base","headRefOid":"__HEAD__","changedFiles":2,"files":[{"path":"changed.txt","additions":1,"deletions":0},{"path":"asset.bin","additions":0,"deletions":0}],"statusCheckRollup":[{"name":"ci-linux","conclusion":"SUCCESS"}]}"#;
    let home = setup_git_and_gh(dir.path(), pr_json, "local-feature-branch", 0);
    home.change_project(0, &ProjectChange::Rigor(0));
    home.settle();

    let merge_card = drive_pr_check(&home, dir.path(), false);
    assert_eq!(
        merge_card.primary_action().map(|a| a.label.as_str()),
        Some("Merge"),
        "all-passed PR at real Merge step must make Merge primary"
    );
    let head_sha = fs::read_to_string(dir.path().join("bin/git.head"))
        .expect("head")
        .trim()
        .to_owned();
    let (_, vcx) = common::open_cards(cx, vec![merge_card.clone()]);
    let texts = drawn_texts(vcx);
    for needle in [
        "release/pr-base",
        "1 passed",
        "Files: 2",
        "Lines: +1 -0",
        head_sha.as_str(),
        "agent <agent@example.org>",
    ] {
        assert!(
            texts.iter().any(|t| t.contains(needle)),
            "missing {needle:?} in {texts:?}"
        );
    }
    assert!(!texts.iter().any(|t| t.contains("local-feature-branch")));
    assert!(!texts.iter().any(|t| t.contains("Checks passed")));

    fs::write(
        dir.path().join("bin/git.head"),
        "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef\n",
    )
    .expect("move head");
    let before_update = wire_roundtrip_delivery(&home).update;
    decide_latest(&home, &merge_card, "Merge").expect("merge attempt");
    await_state(&home, |w| {
        w.deck("project/1").iter().any(|c| {
            c.id.starts_with("delivery/")
                && !c.lead.contains("In progress or awaiting reconciliation")
        }) && wire_roundtrip_delivery(&home).update != before_update
    });
    let held_view = wire_roundtrip_delivery(&home);
    let held_card = orbist_desktop::live::render_card(&held_view, "ship real change", "project/1");
    assert_eq!(
        held_card.primary_action(),
        None,
        "Merge must not be primary once PR head moves"
    );
    assert!(
        held_card.actions.iter().any(|a| a.label == "Check again"),
        "held card must offer Check again"
    );
    let (_, vcx_held) = common::open_cards(cx, vec![held_card.clone()]);
    let held_texts = drawn_texts(vcx_held);
    assert!(
        held_texts
            .iter()
            .any(|t| t.contains("Held: PR head changed")),
        "held_texts={held_texts:?}"
    );
    assert!(!held_texts.iter().any(|t| t.contains("1 passed")));

    decide_latest(&home, &held_card, "Merge").expect("queued merge request");
    home.settle();
    let refusal = LiveWorkspace::new(Rc::clone(&home))
        .failure()
        .expect("service refusal for held merge");
    assert!(
        refusal.text.ends_with("Merge is held: PR head changed"),
        "{refusal:?}"
    );
    home.seed(|engine| {
        let release = execution::forge::live::releases(engine)
            .expect("releases")
            .into_iter()
            .next()
            .expect("release");
        assert_eq!(release.hold, "PR head changed");
        assert!(!release.approved);
        assert_eq!(release.step, execution::forge::live::Step::Merge);
        assert!(release.checks.is_none());
    });

    fs::write(dir.path().join("bin/git.head"), format!("{head_sha}\n")).expect("restore head");
    decide_latest(&home, &held_card, "Check again").expect("check again");
    await_state(&home, |w| {
        w.deck("project/1").iter().any(|c| {
            c.id.starts_with("delivery/") && c.primary_action().is_some_and(|a| a.label == "Merge")
        })
    });
    let rechecked = wire_roundtrip_delivery(&home);
    let rechecked_meta = rechecked.merge.as_ref().expect("rechecked meta");
    assert!(rechecked_meta.hold.is_none());
    assert_eq!(rechecked_meta.checks.as_ref().map(|c| c.passed), Some(1));
}

#[test]
fn unreadable_release_keeps_other_task_cards_and_shows_held_card() {
    let dir = tempfile::tempdir().expect("dir");
    let home = setup_git_and_gh(dir.path(), "{}", "main", 1);
    home.seed(|engine| {
        let healthy = orbist_engine::execution::forge::live::Release {
            task: orbist_domain::tasks::TaskId("t-healthy".to_owned()),
            project: orbist_domain::projects::ProjectId(1),
            mode: 1,
            head: "11112222".to_owned(),
            base: "00001111".to_owned(),
            target_branch: "main".to_owned(),
            task_title: "Healthy task".to_owned(),
            author: "team".to_owned(),
            commit_author: "Ada <ada@example.org>".to_owned(),
            repo: String::new(),
            login: String::new(),
            pr: String::new(),
            reviewer: String::new(),
            review_revision: String::new(),
            reviewing: String::new(),
            merged: String::new(),
            checks: None,
            files: None,
            whitespace_ok: Some(true),
            step: orbist_engine::execution::forge::live::Step::Merge,
            pending: false,
            approved: false,
            hold: String::new(),
            manual_merge: false,
            rigor: 0,
            version: 2,
        };
        let good = orbist_store::Change::Put(orbist_store::Record {
            scope: orbist_store::Scope::Engine,
            key: format!("forge/release/{}", healthy.task.0),
            updated_at: 0,
            value: serde_json::to_value(&healthy).expect("serialize healthy"),
        });
        let task = orbist_domain::tasks::TaskId("t-corrupt".to_owned());
        let bad = orbist_store::Change::Put(orbist_store::Record {
            scope: orbist_store::Scope::Engine,
            key: format!("forge/release/{}", task.0),
            updated_at: 0,
            value: serde_json::json!("not-a-release-struct"),
        });
        engine.commit_with(None, &[good, bad]).expect("commit");

        let cards = desktop::task_cards(engine, &task, None).expect("task_cards must not fail");
        let delivery = cards
            .iter()
            .find(|c| c.id == "delivery/t-corrupt")
            .expect("incomplete delivery card");
        let rendered = orbist_desktop::live::render_card(delivery, "Corrupt task", "t-corrupt");
        assert_eq!(rendered.primary_action(), None);
        assert!(
            rendered
                .spoken()
                .join("\n")
                .contains("Delivery record could not be read")
        );

        let healthy_cards = desktop::task_cards(engine, &healthy.task, None)
            .expect("healthy task_cards must succeed");
        let healthy_delivery = healthy_cards
            .iter()
            .find(|c| c.id == "delivery/t-healthy")
            .expect("healthy delivery card");
        assert_eq!(
            healthy_delivery
                .merge
                .as_ref()
                .and_then(|m| m.whitespace_ok),
            Some(true)
        );

        let listed = execution::forge::live::releases(engine).expect("releases must not fail");
        assert!(listed.iter().any(|r| r.task.0 == "t-healthy"));
        let (ok, bad_keys) = execution::forge::live::releases_partitioned(engine)
            .expect("releases_partitioned must not fail");
        assert!(ok.iter().any(|r| r.task.0 == "t-healthy"));
        assert!(bad_keys.iter().any(|k| k == "forge/release/t-corrupt"));
    });
}

#[gpui::test]
fn local_merge_keeps_local_branch_and_does_not_inflate_ci_checks(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("dir");
    let home = setup_git_and_gh(dir.path(), "{}", "local-main", 1);
    home.change_project(0, &ProjectChange::Rigor(0));
    home.settle();
    assert!(LiveWorkspace::new(Rc::clone(&home)).ask("project/1", "local change"));
    await_state(&home, |w| {
        w.deck("project/1").iter().any(|c| {
            c.id.starts_with("delivery/") && c.actions.first().is_some_and(|a| a.label == "Check")
        })
    });
    let check_view = wire_roundtrip_delivery(&home);
    let check_card = orbist_desktop::live::render_card(&check_view, "local change", "project/1");
    assert_eq!(check_card.title, "Merge \"local change\" into local-main?");
    assert_eq!(
        check_card.primary_action().map(|a| a.label.as_str()),
        Some("Check")
    );
    decide_latest(&home, &check_card, "Check").expect("check");
    await_state(&home, |w| {
        w.deck("project/1").iter().any(|c| {
            c.id.starts_with("delivery/") && c.actions.first().is_some_and(|a| a.label == "Merge")
        })
    });
    let merge_view = wire_roundtrip_delivery(&home);
    let merge_meta = merge_view.merge.as_ref().expect("merge meta");
    assert!(merge_meta.local_merge);
    assert_eq!(merge_meta.whitespace_ok, Some(true));
    assert!(merge_meta.checks.is_none());
    let rendered = orbist_desktop::live::render_card(&merge_view, "local change", "project/1");
    assert_eq!(
        rendered.primary_action().map(|a| a.label.as_str()),
        Some("Merge"),
        "local merge with passing git diff --check must make Merge primary"
    );
    let (_, vcx) = common::open_cards(cx, vec![rendered]);
    let texts = drawn_texts(vcx);
    assert!(texts.iter().any(|t| t == "local-main"), "texts={texts:?}");
    assert!(
        texts.iter().any(|t| t == "Whitespace check passed"),
        "texts={texts:?}"
    );
    assert!(!texts.iter().any(|t| t.contains("Checks passed")));
    assert!(!texts.iter().any(|t| t == "CHECKS"));
}
