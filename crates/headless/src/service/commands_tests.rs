#![allow(clippy::unwrap_used, clippy::panic)]

use std::{fs, path::Path};

use orbist_domain::projects::NavigationTarget;
use orbist_engine::{desktop, execution};
use orbist_fleet::Coordinator;
use orbist_policy::Permission;
use orbist_protocol::{Capture, Command, LocalReply, LocalRequest, RequestId};
use orbist_store::{Change, Record, Scope, Store};
use secrecy::SecretString;
use serde_json::{Value, json};

use super::{
    Service,
    tests::{call, open},
};

const SECRET: &str = "orbist-service-secret-262";

fn submit(home: &mut Coordinator, service: &mut Service, key: &str, text: &str) -> String {
    match call(
        home,
        service,
        LocalRequest::Submit(Command::Ask {
            request: RequestId(key.into()),
            target: NavigationTarget::Global,
            capture: Capture::Typed(text.into()),
        }),
    ) {
        LocalReply::Accepted { task } => task,
        other => panic!("expected an accepted task, got {other:?}"),
    }
}

fn give_run_directory(home: &mut Coordinator, task: &str, directory: &Path) {
    fs::create_dir_all(directory).unwrap();
    fs::write(directory.join("marker"), format!("run of {task}")).unwrap();
    let run = desktop::Run {
        task: task.into(),
        state: desktop::RunState::Working,
        started: 1,
        ended: 0,
        provider: "claude".into(),
        account: String::new(),
        detail: String::new(),
        directory: directory.to_path_buf(),
    };
    home.commit_with(
        None,
        &[Change::Put(Record {
            scope: Scope::Engine,
            key: format!("desktop/run/{task}"),
            updated_at: 0,
            value: json!(run),
        })],
    )
    .unwrap();
}

fn output(reply: LocalReply) -> Value {
    match reply {
        LocalReply::Output(value) => value,
        other => panic!("expected output, got {other:?}"),
    }
}

fn refusal(reply: LocalReply) -> String {
    match reply {
        LocalReply::Refused { reason } => reason,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn run(task: &str, command: &str) -> LocalRequest {
    LocalRequest::RunCommand {
        task: task.into(),
        command: command.into(),
    }
}

fn allow(task: &str) -> LocalRequest {
    LocalRequest::AllowCommands {
        task: task.into(),
        limit: 2,
    }
}

#[test]
fn command_output_and_history_export_mask_registered_secrets() {
    let folder = tempfile::tempdir().unwrap();
    let (mut home, mut service) = open(folder.path());
    execution::Scrubber::protect(&SecretString::from(SECRET.to_owned()));
    let task = submit(
        &mut home,
        &mut service,
        "secret",
        &format!("use {SECRET} here"),
    );
    give_run_directory(&mut home, &task, &folder.path().join("run"));
    assert_eq!(
        call(&mut home, &mut service, allow(&task)),
        LocalReply::Done
    );

    let ran = output(call(
        &mut home,
        &mut service,
        run(&task, &format!("echo {SECRET}; cat marker")),
    ));
    let printed = ran["output"].as_str().unwrap();
    assert!(!printed.contains(SECRET), "{printed}");
    assert!(printed.contains("[masked]"), "{printed}");
    assert!(printed.contains(&format!("run of {task}")), "{printed}");

    let exported = output(call(&mut home, &mut service, LocalRequest::ExportHistory)).to_string();
    assert!(!exported.contains(SECRET), "{exported}");
    assert!(exported.contains("use [masked] here"), "{exported}");
}

#[test]
fn a_command_grant_covers_only_its_task_and_withdrawal_leaves_none() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path();
    let (mut home, mut service) = open(data);
    let granted = submit(&mut home, &mut service, "granted", "granted task");
    let other = submit(&mut home, &mut service, "other", "other task");
    give_run_directory(&mut home, &granted, &data.join("granted"));
    give_run_directory(&mut home, &other, &data.join("other"));

    assert_eq!(
        call(&mut home, &mut service, allow(&granted)),
        LocalReply::Done
    );
    assert!(desktop::task_commands_allowed(data, &granted).unwrap());
    assert!(!desktop::task_commands_allowed(data, &other).unwrap());
    let journal = Store::open(&data.join("commands.redb")).unwrap();
    assert_ne!(
        execution::permission(&journal, "shell.run").unwrap(),
        Permission::Allow
    );
    drop(journal);
    let ran = output(call(&mut home, &mut service, run(&granted, "cat marker")));
    let printed = ran["output"].as_str().unwrap();
    assert!(printed.contains(&format!("run of {granted}")), "{printed}");
    assert_eq!(
        refusal(call(&mut home, &mut service, run(&other, "cat marker"))),
        "the task has no command grant"
    );

    assert_eq!(
        call(
            &mut home,
            &mut service,
            LocalRequest::WithdrawCommands {
                task: granted.clone()
            }
        ),
        LocalReply::Done
    );
    assert!(!desktop::task_commands_allowed(data, &granted).unwrap());
    let record = output(call(
        &mut home,
        &mut service,
        LocalRequest::CommandRecord {
            task: granted.clone(),
        },
    ));
    assert_eq!(record["granted"], false, "{record}");
    assert_eq!(
        refusal(call(&mut home, &mut service, run(&granted, "cat marker"))),
        "the command grant was withdrawn"
    );
}

#[test]
fn commands_need_a_known_task_with_a_run_directory() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path();
    let (mut home, mut service) = open(data);
    let waiting = submit(&mut home, &mut service, "waiting", "no run yet");

    for (task, reason) in [
        ("unknown", "no such task: unknown".to_owned()),
        (
            waiting.as_str(),
            format!("task {waiting} has no run directory"),
        ),
    ] {
        assert_eq!(refusal(call(&mut home, &mut service, allow(task))), reason);
        assert_eq!(
            refusal(call(&mut home, &mut service, run(task, "touch escaped"))),
            reason
        );
        assert!(!desktop::task_commands_allowed(data, task).unwrap());
    }
    assert!(!data.join("escaped").exists());
}
