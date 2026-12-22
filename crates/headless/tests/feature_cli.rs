#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

use orbist_domain::projects::{NavigationTarget, ProjectId};
use orbist_protocol::{
    Capture, Command as AskCommand, CrewStatus, LocalReply, LocalRequest, RequestId,
};
use serde_json::Value;
use support::{Client, agent, coordinator, scratch};

const QUICK_AGENT: &str = "read line\nprintf '{\"type\":\"result\",\"is_error\":false,\"session_id\":\"s1\",\"result\":\"ok\",\"usage\":{\"input_tokens\":1,\"output_tokens\":2}}\\n'\n";

fn cli(state: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_orbist-headless"))
        .args(args)
        .arg("--state")
        .arg(state)
        .output()
        .unwrap()
}

fn cli_json(state: &Path, args: &[&str]) -> Value {
    let output = cli(state, args);
    assert!(
        output.status.success(),
        "cli {args:?} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn cli_ok(state: &Path, args: &[&str]) {
    let output = cli(state, args);
    assert!(
        output.status.success(),
        "cli {args:?} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn init_repo(path: &Path) {
    fs::create_dir_all(path).unwrap();
    for args in [
        &["init", "-b", "main"][..],
        &["config", "user.email", "test@orbist.invalid"][..],
        &["config", "user.name", "Orbist Test"][..],
    ] {
        let status = Command::new("git")
            .args(args)
            .current_dir(path)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    }
    fs::write(path.join("README.md"), "# Test repo\n").unwrap();
    for args in [&["add", "README.md"][..], &["commit", "-m", "init"][..]] {
        let status = Command::new("git")
            .args(args)
            .current_dir(path)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    }
}

fn submit(client: &mut Client, key: &str, target: NavigationTarget, text: &str) -> String {
    let LocalReply::Accepted { task } = client.call(&LocalRequest::Submit(AskCommand::Ask {
        request: RequestId(key.into()),
        target,
        capture: Capture::Typed(text.into()),
    })) else {
        panic!("expected accepted task for {key}");
    };
    task
}

fn check_commands(state: &Path, task: &str) {
    assert!(
        !cli(
            state,
            &["command", "run", "--task", task, "--command", "echo no"],
        )
        .status
        .success()
    );
    cli_ok(state, &["command", "allow", "--task", task, "--limit", "1"]);
    let ran = cli_json(
        state,
        &["command", "run", "--task", task, "--command", "echo ok-262"],
    );
    assert_eq!(ran["succeeded"], true);
    assert!(ran["output"].as_str().unwrap().contains("ok-262"));
    let record = cli_json(state, &["command", "record", "--task", task]);
    assert_eq!(record["outputs"].as_array().unwrap().len(), 1);
    cli_ok(state, &["command", "withdraw", "--task", task]);
    assert!(
        !cli(
            state,
            &[
                "command",
                "run",
                "--task",
                task,
                "--command",
                "echo blocked",
            ],
        )
        .status
        .success()
    );
}

fn check_history(state: &Path, pinned: &str, expired: &str) {
    cli_ok(state, &["history", "pin", "--task", pinned]);
    cli_ok(state, &["history", "close", "--task", pinned, "--at", "1"]);
    cli_ok(state, &["history", "close", "--task", expired, "--at", "1"]);
    assert!(
        !cli(state, &["history", "retain", "--cutoff", "10"])
            .status
            .success(),
        "retain without --confirm must be refused"
    );
    let retained = cli_json(state, &["history", "retain", "--cutoff", "10", "--confirm"]);
    assert_eq!(retained["removed"], serde_json::json!([expired]));

    let exported = cli_json(state, &["history", "export"]);
    let wire = exported.to_string();
    assert!(!wire.contains("retain-secret-262"), "{wire}");
    assert!(!wire.contains("url-secret-262"), "{wire}");
    assert!(wire.contains("[masked]"), "{wire}");
    assert!(!wire.contains("drop this expired task"), "{wire}");
}

#[test]
fn lessons_commands_history_and_scrubbed_export_work_through_cli() {
    let dir = scratch("feature-cli-core");
    let bin = agent(&dir, QUICK_AGENT);
    let state = dir.join("home");
    let (_home, _) = coordinator(&state, &bin, &[]);
    let mut client = Client::connect(&state);

    let pinned = submit(
        &mut client,
        "keep",
        NavigationTarget::Global,
        "keep --token=retain-secret-262 https://alice:url-secret-262@example.invalid/repo",
    );
    let expired = submit(
        &mut client,
        "drop",
        NavigationTarget::Global,
        "drop this expired task",
    );
    client.until(|view| {
        [&pinned, &expired].iter().all(|id| {
            view.runs
                .iter()
                .any(|run| run.task == **id && run.status == CrewStatus::Landed)
        })
    });

    cli_ok(
        &state,
        &[
            "lesson",
            "teach",
            "--project",
            "1",
            "--lesson",
            "check exports before push",
        ],
    );
    let recalled = cli_json(&state, &["lesson", "recall", "--project", "1"]);
    assert!(recalled["applicable"].is_array(), "{recalled}");
    assert!(recalled["episodes"].is_array(), "{recalled}");

    check_commands(&state, &pinned);
    check_history(&state, &pinned, &expired);
}

fn check_git_cli(state: &Path) {
    let git_out = Command::new(env!("CARGO_BIN_EXE_orbist-headless"))
        .args([
            "git",
            "--project",
            "1",
            "--repository",
            "0",
            "--revision",
            "0",
            "--state",
        ])
        .arg(state)
        .args(["--", "rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .unwrap();
    assert!(
        git_out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&git_out.stderr)
    );
    let git_json: Value = serde_json::from_slice(&git_out.stdout).unwrap();
    assert_eq!(git_json["output"].as_str().unwrap().trim(), "main");

    let outdated_revision = Command::new(env!("CARGO_BIN_EXE_orbist-headless"))
        .args([
            "git",
            "--project",
            "1",
            "--repository",
            "0",
            "--revision",
            "99",
            "--state",
        ])
        .arg(state)
        .args(["--", "status"])
        .output()
        .unwrap();
    assert!(
        !outdated_revision.status.success(),
        "stale GitTarget revision must fail"
    );
}

fn check_artifacts_and_spec(state: &Path, client: &mut Client, repo: &Path, task: &str) {
    let report_path = repo.join("note.txt");
    fs::write(&report_path, "artifact body 262\n").unwrap();
    cli_ok(
        state,
        &["artifact", "share", "--task", task, "--name", "note.txt"],
    );
    let opened = cli_json(
        state,
        &["artifact", "open", "--task", task, "--name", "note.txt"],
    );
    assert_eq!(opened["name"], "note.txt");
    assert_eq!(opened["content"], "artifact body 262\n");

    let spec_file = repo.join("docs").join("spec.md");
    assert_eq!(
        client.call(&LocalRequest::SetSpecLocation {
            project: 1,
            path: "docs/spec.md".into(),
        }),
        LocalReply::Done
    );
    cli_ok(
        state,
        &[
            "spec",
            "publish",
            "--project",
            "1",
            "--update",
            "u-cli-1",
            "--content",
            "# Living Spec\nCreated via CLI.\n",
        ],
    );
    assert_eq!(
        fs::read_to_string(&spec_file).unwrap(),
        "# Living Spec\nCreated via CLI.\n"
    );

    cli_ok(
        state,
        &[
            "spec",
            "evidence",
            "--task",
            task,
            "--criterion",
            "CLI artifact verified",
            "--check",
            "note.txt matched",
            "--finish",
        ],
    );
    cli_ok(
        state,
        &[
            "spec",
            "correction",
            "--project",
            "1",
            "--text",
            "keep summaries short",
            "--evidence",
            "operator review",
        ],
    );
    cli_ok(
        state,
        &[
            "spec",
            "failure",
            "--project",
            "1",
            "--text",
            "missing confirm flag",
            "--evidence",
            "cli test",
            "--reproducible",
        ],
    );
}

#[test]
fn git_artifacts_and_spec_actions_work_through_cli() {
    let dir = scratch("feature-cli-context");
    let bin = agent(&dir, QUICK_AGENT);
    let state = dir.join("home");
    let repo = dir.join("repo");
    init_repo(&repo);
    let (_home, _) = coordinator(&state, &bin, &[]);
    let mut client = Client::connect(&state);

    assert_eq!(
        client.call(&LocalRequest::AddProject {
            folder: repo.to_string_lossy().into_owned(),
            goal: "Verify CLI context commands".into(),
        }),
        LocalReply::Done
    );
    assert_eq!(
        client.call(&LocalRequest::AddRepository {
            project: 1,
            folder: repo.to_string_lossy().into_owned(),
        }),
        LocalReply::Done
    );

    check_git_cli(&state);

    let task = submit(
        &mut client,
        "ctx-task",
        NavigationTarget::Project(ProjectId(1)),
        "share an artifact and record evidence",
    );
    client.until(|view| {
        view.runs
            .iter()
            .any(|run| run.task == task && run.status == CrewStatus::Landed)
    });

    check_artifacts_and_spec(&state, &mut client, &repo, &task);
}
