#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use std::{
    fmt::Write as _,
    fs,
    path::Path,
    process::{Command, Output},
};

use orbist_domain::projects::{NavigationTarget, ProjectId};
use orbist_protocol::{
    Capture, Command as AskCommand, CrewStatus, LocalReply, LocalRequest, RequestId, fleet,
};
use serde_json::Value;
use support::{Client, agent, coordinator, scratch};

const QUICK_AGENT: &str = "read line\nprintf '{\"type\":\"result\",\"is_error\":false,\"session_id\":\"s1\",\"result\":\"ok\",\"usage\":{\"input_tokens\":1,\"output_tokens\":2}}\\n'\n";
const CLI: &str = env!("CARGO_BIN_EXE_orbist-headless");

fn cli(state: &Path, args: &[&str]) -> Output {
    Command::new(CLI)
        .args(args)
        .arg("--state")
        .arg(state)
        .output()
        .unwrap()
}

fn git_cli(state: &Path, target: &Value, extra: &[&str], arguments: &[&str]) -> Output {
    let repository = target["repository"].to_string();
    let revision = target["revision"].to_string();
    Command::new(CLI)
        .args(["git", "--project", "1", "--repository", &repository])
        .args(["--revision", &revision])
        .args(extra)
        .arg("--state")
        .arg(state)
        .arg("--")
        .args(arguments)
        .output()
        .unwrap()
}

fn text(output: &Output) -> String {
    format!(
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn succeeded(output: &Output) -> Value {
    assert!(output.status.success(), "{}", text(output));
    serde_json::from_slice(&output.stdout).unwrap_or(Value::Null)
}

fn cli_json(state: &Path, args: &[&str]) -> Value {
    succeeded(&cli(state, args))
}

fn cli_ok(state: &Path, args: &[&str]) {
    succeeded(&cli(state, args));
}

fn refused(output: &Output, reason: &str) {
    assert!(!output.status.success(), "{}", text(output));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(reason),
        "expected {reason:?}: {}",
        text(output)
    );
}

fn cli_refused(state: &Path, args: &[&str], reason: &str) {
    refused(&cli(state, args), reason);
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

fn landed(client: &mut Client, tasks: &[&str]) {
    client.until(|view| {
        tasks.iter().all(|id| {
            view.runs
                .iter()
                .any(|run| run.task == *id && run.status == CrewStatus::Landed)
        })
    });
}

fn check_commands(state: &Path, task: &str, other: &str) {
    let run = |task: &str, command: &str| {
        cli(
            state,
            &["command", "run", "--task", task, "--command", command],
        )
    };
    refused(&run(task, "echo no"), "the task has no command grant");
    cli_refused(
        state,
        &["command", "allow", "--task", "missing", "--limit", "1"],
        "no such task: missing",
    );
    refused(&run("missing", "echo no"), "no such task: missing");

    cli_ok(state, &["command", "allow", "--task", task, "--limit", "1"]);
    let ran = succeeded(&run(task, "echo ok-262"));
    assert_eq!(ran["succeeded"], true);
    assert!(ran["output"].as_str().unwrap().contains("ok-262"), "{ran}");
    let record = cli_json(state, &["command", "record", "--task", task]);
    assert_eq!(record["granted"], true, "{record}");
    let outputs = record["outputs"].as_array().unwrap();
    assert_eq!(outputs.len(), 1, "{record}");
    assert!(outputs[0].as_str().unwrap().contains("ok-262"), "{record}");
    refused(&run(other, "echo other"), "the task has no command grant");

    cli_ok(state, &["command", "withdraw", "--task", task]);
    let record = cli_json(state, &["command", "record", "--task", task]);
    assert_eq!(record["granted"], false, "{record}");
    refused(
        &run(task, "echo blocked"),
        "the command grant was withdrawn",
    );
}

fn check_history(state: &Path, pinned: &str, expired: &str) {
    cli_ok(state, &["history", "pin", "--task", pinned]);
    cli_ok(state, &["history", "close", "--task", pinned, "--at", "1"]);
    cli_ok(state, &["history", "close", "--task", expired, "--at", "1"]);
    cli_refused(
        state,
        &["history", "retain", "--cutoff", "10"],
        "confirm retention before removing expired tasks",
    );
    let exported = cli_json(state, &["history", "export"]).to_string();
    assert!(exported.contains("drop this expired task"), "{exported}");
    let retained = cli_json(state, &["history", "retain", "--cutoff", "10", "--confirm"]);
    assert_eq!(retained["removed"], serde_json::json!([expired]));

    let exported = cli_json(state, &["history", "export"]).to_string();
    for secret in ["retain-secret-262", "url-secret-262", "alice"] {
        assert!(!exported.contains(secret), "{secret}: {exported}");
    }
    assert!(exported.contains("--token=[masked]"), "{exported}");
    assert!(
        exported.contains("https://[masked]@example.invalid/repo"),
        "{exported}"
    );
    assert!(!exported.contains("drop this expired task"), "{exported}");
    let recalled = cli_json(state, &["lesson", "recall", "--project", "1"]);
    assert_eq!(
        recalled["applicable"],
        serde_json::json!(["check exports before push"])
    );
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
    let other = submit(&mut client, "other", NavigationTarget::Global, "other task");
    landed(
        &mut client,
        &[pinned.as_str(), expired.as_str(), other.as_str()],
    );

    let lesson = "check exports before push";
    cli_ok(
        &state,
        &["lesson", "teach", "--project", "1", "--lesson", lesson],
    );
    let recalled = cli_json(&state, &["lesson", "recall", "--project", "1"]);
    assert_eq!(
        recalled["applicable"],
        serde_json::json!([lesson]),
        "{recalled}"
    );
    assert!(recalled["episodes"].is_array(), "{recalled}");

    check_commands(&state, &pinned, &other);
    check_history(&state, &pinned, &expired);
}

fn check_git_cli(state: &Path, repo: &Path) -> Value {
    let listed = cli_json(state, &["repositories", "--project", "1"]);
    let target = listed["target"].clone();
    assert_eq!(target["project"], 1, "{listed}");
    let repository = usize::try_from(target["repository"].as_u64().unwrap()).unwrap();
    assert_eq!(
        Path::new(listed["repositories"][repository].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        repo.canonicalize().unwrap(),
        "{listed}"
    );

    let head = succeeded(&git_cli(
        state,
        &target,
        &[],
        &["rev-parse", "--abbrev-ref", "HEAD"],
    ));
    assert_eq!(head["output"].as_str().unwrap().trim(), "main");

    let mut outdated = target.clone();
    outdated["revision"] = Value::from(target["revision"].as_u64().unwrap() + 1);
    refused(
        &git_cli(state, &outdated, &[], &["status"]),
        "the selection changed since this action was prepared",
    );

    let planted = repo.join("planted");
    let outside = repo.parent().unwrap().join("outside-262");
    let output = format!("--output={}", outside.display());
    let touch = format!("touch {}", planted.display());
    let upload = format!("--upload-pack={touch}");
    let (output, touch, upload) = (output.as_str(), touch.as_str(), upload.as_str());
    for (arguments, reason) in [
        (
            vec!["-c", "core.pager=touch planted", "status"],
            "is a Git option",
        ),
        (vec!["-C", "/", "status"], "is a Git option"),
        (vec!["--git-dir=/tmp", "status"], "is a Git option"),
        (vec!["--work-tree", "/tmp", "status"], "is a Git option"),
        (vec!["--exec-path=/tmp", "status"], "is a Git option"),
        (
            vec!["--config-env=core.pager=HOME", "log"],
            "is a Git option",
        ),
        (
            vec!["config", "core.sshCommand", "sh"],
            "not an allowed subcommand",
        ),
        (
            vec!["submodule", "foreach", "sh"],
            "not an allowed subcommand",
        ),
        (vec!["fetch", upload, "."], "runs another program"),
        (
            vec!["push", "--receive-pack", touch, "."],
            "runs another program",
        ),
        (vec!["push", "--exec", touch, "."], "runs another program"),
        (vec!["rebase", "-x", touch, "HEAD"], "runs another program"),
        (vec!["log", output], "writes outside the repository"),
    ] {
        refused(&git_cli(state, &target, &[], &arguments), reason);
    }
    assert!(!planted.exists());
    assert!(!outside.exists());

    fs::write(repo.join("README.md"), "# Local edit\n").unwrap();
    refused(
        &git_cli(state, &target, &[], &["reset", "--hard"]),
        "git reset --hard discards uncommitted changes to tracked files; repeat with --confirm",
    );
    refused(
        &git_cli(state, &target, &[], &["checkout", "--", "README.md"]),
        "discards uncommitted changes in the working tree; repeat with --confirm",
    );
    refused(
        &git_cli(state, &target, &[], &["clean", "-f"]),
        "discards untracked files",
    );
    assert_eq!(
        fs::read_to_string(repo.join("README.md")).unwrap(),
        "# Local edit\n"
    );
    succeeded(&git_cli(
        state,
        &target,
        &["--confirm"],
        &["reset", "--hard"],
    ));
    assert_eq!(
        fs::read_to_string(repo.join("README.md")).unwrap(),
        "# Test repo\n"
    );
    target
}

fn check_artifacts(state: &Path, repo: &Path, task: &str) {
    fs::write(repo.join("note.txt"), "artifact body 262\n").unwrap();
    fs::create_dir_all(repo.join("a")).unwrap();
    fs::write(repo.join("a").join("b"), "nested 262\n").unwrap();
    fs::write(repo.join("a_b"), "flat 262\n").unwrap();
    fs::write(repo.join(".env"), "TOKEN=env-secret-262\n").unwrap();
    for name in ["note.txt", "a/b", "a_b"] {
        cli_ok(
            state,
            &["artifact", "share", "--task", task, "--name", name],
        );
    }
    for (name, content) in [
        ("note.txt", "artifact body 262\n"),
        ("a/b", "nested 262\n"),
        ("a_b", "flat 262\n"),
    ] {
        let opened = cli_json(state, &["artifact", "open", "--task", task, "--name", name]);
        assert_eq!(opened["name"], name, "{opened}");
        assert_eq!(opened["content"], content, "{opened}");
    }
    for name in [".env", ".git/config"] {
        cli_refused(
            state,
            &["artifact", "share", "--task", task, "--name", name],
            ".env files and .git are never shared",
        );
    }
}

fn check_spec_publish(state: &Path, client: &mut Client, repo: &Path) {
    assert_eq!(
        client.call(&LocalRequest::SetSpecLocation {
            project: 1,
            path: "docs/spec.md".into(),
        }),
        LocalReply::Done
    );
    let spec = "# Living Spec\nCreated via CLI.\n";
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
            spec,
        ],
    );
    assert_eq!(
        fs::read_to_string(repo.join("docs").join("spec.md")).unwrap(),
        spec
    );
}

fn check_spec(state: &Path, client: &mut Client, task: &str) {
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
        ],
    );
    let view = client.view_after(&LocalRequest::View);
    let trace = view
        .mates
        .iter()
        .flat_map(|mate| &mate.crew)
        .find(|crew| crew.task == task)
        .and_then(|crew| crew.trace.as_ref())
        .unwrap();
    assert!(
        trace
            .criteria
            .iter()
            .any(|item| item == "CLI artifact verified")
    );
    assert!(trace.evidence.iter().any(|item| item == "note.txt matched"));

    assert_eq!(
        client.call(&LocalRequest::Fleet(fleet::Action::Learning {
            enabled: true
        })),
        LocalReply::Done
    );
    for evidence in ["operator review", "second review"] {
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
                evidence,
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
                evidence,
                "--reproducible",
            ],
        );
    }
    let view = client.view_after(&LocalRequest::View);
    for (kind, subject) in [
        ("preference", "keep summaries short"),
        ("guard", "missing confirm flag"),
    ] {
        let found = view
            .suggestions
            .iter()
            .find(|suggestion| suggestion.kind == kind && suggestion.subject == subject)
            .unwrap_or_else(|| panic!("no {kind} suggestion: {:?}", view.suggestions));
        assert_eq!(found.evidence, ["operator review", "second review"]);
    }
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

    assert_eq!(
        client.call(&LocalRequest::SelectRepository {
            project: 1,
            repository: 0,
        }),
        LocalReply::Done
    );
    check_git_cli(&state, &repo);
    check_spec_publish(&state, &mut client, &repo);

    let task = submit(
        &mut client,
        "ctx-task",
        NavigationTarget::Project(ProjectId(1)),
        "share an artifact and record evidence",
    );
    landed(&mut client, &[task.as_str()]);

    check_artifacts(&state, &repo, &task);
    check_spec(&state, &mut client, &task);
}

const MANAGED: &[(&str, &[&str])] = &[
    (
        "teach",
        &[
            "lesson",
            "teach",
            "--project",
            "1",
            "--lesson",
            "managed lesson",
        ],
    ),
    (
        "allow",
        &["command", "allow", "--task", "t1", "--limit", "9"],
    ),
    ("withdraw", &["command", "withdraw", "--task", "t1"]),
    ("pin", &["history", "pin", "--task", "t1"]),
    ("close", &["history", "close", "--task", "t1", "--at", "1"]),
    (
        "retain",
        &["history", "retain", "--cutoff", "10", "--confirm"],
    ),
    ("export", &["history", "export"]),
    (
        "share",
        &["artifact", "share", "--task", "t1", "--name", "x"],
    ),
    ("open", &["artifact", "open", "--task", "t1", "--name", "x"]),
    ("repositories", &["repositories", "--project", "1"]),
    (
        "publish",
        &[
            "spec",
            "publish",
            "--project",
            "1",
            "--update",
            "u",
            "--content",
            "c",
        ],
    ),
    (
        "correction",
        &[
            "spec",
            "correction",
            "--project",
            "1",
            "--text",
            "t",
            "--evidence",
            "e",
        ],
    ),
    (
        "failure",
        &[
            "spec",
            "failure",
            "--project",
            "1",
            "--text",
            "t",
            "--evidence",
            "e",
            "--reproducible",
        ],
    ),
];

fn managed_agent(state: &Path, out: &Path) -> String {
    let quote = |text: &str| format!("'{}'", text.replace('\'', r"'\''"));
    let state = quote(&state.display().to_string());
    let out = out.display().to_string();
    let mut script = String::from("read line\n");
    let mut call = |name: &str, args: String| {
        let file = quote(&format!("{out}/{name}"));
        writeln!(
            script,
            "{} {args} >{file}.out 2>{file}.err; echo $? >{file}.code",
            quote(CLI)
        )
        .unwrap();
    };
    for &(name, args) in MANAGED {
        let args: Vec<String> = args.iter().map(|arg| quote(arg)).collect();
        call(name, format!("{} --state {state}", args.join(" ")));
    }
    call(
        "git",
        format!("git --project 1 --repository 0 --revision 0 --state {state} -- status"),
    );
    writeln!(script, ": >{}", quote(&format!("{out}/done"))).unwrap();
    script.push_str(&QUICK_AGENT["read line\n".len()..]);
    script
}

#[test]
fn managed_runs_are_refused_owner_requests_that_the_owner_can_make() {
    let dir = scratch("feature-cli-managed");
    let state = dir.join("home");
    let out = dir.join("managed");
    fs::create_dir_all(&out).unwrap();
    let bin = agent(&dir, &managed_agent(&state, &out));
    let (_home, _) = coordinator(&state, &bin, &[]);
    let mut client = Client::connect(&state);

    let task = submit(
        &mut client,
        "managed",
        NavigationTarget::Global,
        "try owner requests",
    );
    assert_eq!(task, "t1");
    landed(&mut client, &[task.as_str()]);
    assert!(out.join("done").exists());
    for name in MANAGED.iter().map(|(name, _)| *name).chain(["git"]) {
        let code = fs::read_to_string(out.join(format!("{name}.code"))).unwrap();
        let stderr = fs::read_to_string(out.join(format!("{name}.err"))).unwrap();
        assert_ne!(code.trim(), "0", "{name} ran for a managed run: {stderr}");
        assert!(
            stderr.contains("Agents that Orbist runs cannot do this"),
            "{name}: {stderr}"
        );
    }

    let recalled = cli_json(&state, &["lesson", "recall", "--project", "1"]);
    assert_eq!(recalled["applicable"], serde_json::json!([]), "{recalled}");
    cli_ok(
        &state,
        &[
            "lesson",
            "teach",
            "--project",
            "1",
            "--lesson",
            "owner lesson",
        ],
    );
    let recalled = cli_json(&state, &["lesson", "recall", "--project", "1"]);
    assert_eq!(
        recalled["applicable"],
        serde_json::json!(["owner lesson"]),
        "{recalled}"
    );
    cli_ok(&state, &["history", "pin", "--task", &task]);
    let exported = cli_json(&state, &["history", "export"]).to_string();
    assert!(exported.contains("try owner requests"), "{exported}");
}
