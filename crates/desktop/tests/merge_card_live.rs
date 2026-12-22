#![allow(clippy::expect_used)]
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use common::served::Served;
use common::{laid_out, open_with, press, primary_key};
use gpui::TestAppContext;
use orbist_desktop::card::Card;
use orbist_desktop::live::LiveWorkspace;
use orbist_desktop::model::Workspace;
use orbist_desktop::sources::SignIn;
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

fn setup_git_and_gh(
    root: &Path,
    pr_view_json: &str,
    local_branch: &str,
    delivery_mode: usize,
) -> Served {
    fs::create_dir_all(root.join("bin")).expect("bin");
    fake(
        root,
        "claude",
        r#"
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
    let home = Served::new(root, Programs::confined(root.join("bin"), root));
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
        });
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
        .filter_map(|(label, _)| label.strip_prefix("text:").map(str::to_owned))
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

fn drive_pr_check(home: &Served, root: &Path, offline: bool) -> Card {
    let ws = LiveWorkspace::new(Rc::clone(home));
    assert!(ws.ask("project/1", "ship real change"));
    await_state(home, |w| {
        w.deck("project/1").iter().any(|c| {
            c.id.starts_with("delivery/") && c.actions.first().is_some_and(|a| a.label == "Open PR")
        })
    });
    // Before PR is opened, PR mode must NOT leak the local feature branch into the title.
    let pre = wire_roundtrip_delivery(home);
    let pre_card = orbist_desktop::live::render_card(&pre, "ship real change", "project/1");
    assert!(
        !pre_card.title.contains("local-feature-branch"),
        "PR mode leaked local branch: {}",
        pre_card.title
    );
    ws.decide(&pre_card, "Open PR", false).expect("open pr");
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
    ws.decide(&check_card, "Check", false).expect("check");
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
            r#"{}"#,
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

#[test]
fn unreadable_release_keeps_other_task_cards_and_shows_held_card() {
    let dir = tempfile::tempdir().expect("dir");
    let home = setup_git_and_gh(dir.path(), r#"{}"#, "main", 1);
    home.seed(|engine| {
        let task = orbist_domain::tasks::TaskId("t-corrupt".to_owned());
        let bad = orbist_engine::journal::put(
            format!("forge/release/{}", task.0),
            &"not-a-release-struct",
        )
        .expect("put");
        engine.commit_with(None, &[bad]).expect("commit");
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
    });
}

#[gpui::test]
fn local_merge_keeps_local_branch_and_does_not_inflate_ci_checks(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("dir");
    let home = setup_git_and_gh(dir.path(), r#"{}"#, "local-main", 1);
    let ws = Rc::new(LiveWorkspace::new(Rc::clone(&home)));
    assert!(ws.ask("project/1", "local change"));
    await_state(&home, |w| {
        w.deck("project/1")
            .iter()
            .any(|c| c.id.starts_with("delivery/"))
    });
    let card_view = wire_roundtrip_delivery(&home);
    let rendered = orbist_desktop::live::render_card(&card_view, "local change", "project/1");
    assert_eq!(rendered.title, "Merge \"local change\" into local-main?");
    assert_eq!(
        rendered.primary_action().map(|a| a.label.as_str()),
        Some("Check")
    );
    let (_, vcx) = open_with(cx, ws);
    press(vcx, &primary_key("j"));
    vcx.run_until_parked();
    let texts = drawn_texts(vcx);
    assert!(texts.iter().any(|t| t == "local-main"), "texts={texts:?}");
    assert!(texts.iter().any(|t| t == "Not reported"), "texts={texts:?}");
}
