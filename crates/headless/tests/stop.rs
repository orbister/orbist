#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

use orbist_domain::projects::NavigationTarget;
use orbist_protocol::{
    Capture, Command, CrewStatus, LocalReply, LocalRequest, RequestId, StopOutcomeKind,
    StopReasonCode,
};
use rustix::process::{Pid, test_kill_process};
use support::{Client, agent, coordinator};

fn ask(client: &mut Client, request: &str, text: &str) -> String {
    let reply = client.call(&LocalRequest::Submit(Command::Ask {
        request: RequestId(request.into()),
        target: NavigationTarget::Global,
        capture: Capture::Typed(text.into()),
    }));
    let LocalReply::Accepted { task } = reply else {
        panic!("expected accepted task, got {reply:?}");
    };
    task
}

fn read_pid(path: &Path) -> Pid {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if let Ok(text) = fs::read_to_string(path)
            && let Ok(raw) = text.trim().parse::<i32>()
            && let Some(pid) = Pid::from_raw(raw)
        {
            return pid;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("pid file {} did not appear in time", path.display());
}

fn process_gone(pid: Pid, patience: Duration) -> bool {
    let deadline = Instant::now() + patience;
    while Instant::now() < deadline {
        if test_kill_process(pid).is_err() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    test_kill_process(pid).is_err()
}

fn sleep_bin() -> &'static str {
    for candidate in ["/usr/bin/sleep", "/bin/sleep"] {
        if Path::new(candidate).exists() {
            return candidate;
        }
    }
    "sleep"
}

fn hanging_agent_script(pid_file: &Path, child_pid_file: &Path, work_file: &Path) -> String {
    format!(
        r#"
echo $$ > '{pid}'
printf 'work in progress' > '{work}'
'{sleep}' 60 &
echo $! > '{child}'
read line
echo '{{"type":"system","subtype":"init","session_id":"stop-test","model":"test-model"}}'
'{sleep}' 60
"#,
        pid = pid_file.display(),
        child = child_pid_file.display(),
        work = work_file.display(),
        sleep = sleep_bin(),
    )
}

#[test]
fn stopping_a_running_task_kills_its_provider_process_and_keeps_work() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let state = dir.join("home");
    let pid_file = dir.join("provider.pid");
    let child_pid_file = dir.join("child.pid");
    let work_file = dir.join("kept.txt");
    let bin = agent(
        dir,
        &hanging_agent_script(&pid_file, &child_pid_file, &work_file),
    );
    let (_service, _) = coordinator(&state, &bin, &[]);
    let mut client = Client::connect(&state);

    let task = ask(&mut client, "stop-proc", "do long work");
    let provider_pid = read_pid(&pid_file);
    let child_pid = read_pid(&child_pid_file);
    assert!(
        test_kill_process(provider_pid).is_ok(),
        "provider should be alive"
    );
    assert!(
        test_kill_process(child_pid).is_ok(),
        "provider child should be alive"
    );

    let view = client.until(|view| {
        view.runs.iter().any(|run| {
            run.task == task && run.status == CrewStatus::Working && run.attempt.is_some()
        })
    });
    let attempt = view
        .runs
        .iter()
        .find(|run| run.task == task)
        .unwrap()
        .attempt
        .clone()
        .unwrap();

    assert_eq!(
        client.call(&LocalRequest::StopAttempt {
            task: task.clone(),
            attempt,
            tree: false,
            confirm_checkpoint: false,
        }),
        LocalReply::Done
    );

    client.until(|view| {
        view.runs
            .iter()
            .any(|run| run.task == task && run.status == CrewStatus::Failed)
    });
    assert!(
        process_gone(provider_pid, Duration::from_secs(10)),
        "stopped provider process {provider_pid:?} must exit"
    );
    assert!(
        process_gone(child_pid, Duration::from_secs(10)),
        "stopped provider child process {child_pid:?} must exit"
    );
    assert_eq!(
        fs::read_to_string(&work_file).unwrap(),
        "work in progress",
        "work created before stop must be kept"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn stop_reaps_adopted_children_and_leaves_unrelated_processes_alive() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let state = dir.join("home");
    let orphan = dir.join("orphan");
    let late = dir.join("late");
    let script = format!(
        r#"
trap '(/usr/bin/setsid /bin/sleep 60 & echo $! > "{late}"); exit 0' TERM
(trap "" TERM; /usr/bin/setsid /bin/sleep 60 & echo $! > "{orphan}")
read line
echo '{{"type":"system","subtype":"init","session_id":"adopted","model":"test-model"}}'
while :; do /bin/sleep 1; done
"#,
        orphan = orphan.display(),
        late = late.display(),
    );
    let bin = agent(dir, &script);
    let (_service, _) = coordinator(&state, &bin, &[]);
    let mut client = Client::connect(&state);
    let independent = std::process::Command::new(sleep_bin())
        .arg("60")
        .spawn()
        .unwrap();
    let independent_pid = Pid::from_child(&independent);
    let _independent = support::Running::from(independent);
    let task = ask(&mut client, "stop-adopted", "long work");
    let adopted = read_pid(&orphan);
    assert!(test_kill_process(adopted).is_ok());
    assert_eq!(client.call(&LocalRequest::Stop { task }), LocalReply::Done);
    let during_stop = read_pid(&late);
    assert!(process_gone(adopted, Duration::from_secs(10)));
    assert!(process_gone(during_stop, Duration::from_secs(10)));
    assert!(test_kill_process(independent_pid).is_ok());
}

#[test]
fn stale_attempt_stop_never_affects_a_newer_attempt() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let state = dir.join("home");
    let pid_file = dir.join("provider.pid");
    let child_pid_file = dir.join("child.pid");
    let work_file = dir.join("kept.txt");
    let bin = agent(
        dir,
        &hanging_agent_script(&pid_file, &child_pid_file, &work_file),
    );
    let (_service, _) = coordinator(&state, &bin, &[]);
    let mut client = Client::connect(&state);

    let task = ask(&mut client, "stale-stop", "run twice");
    let view = client.until(|view| {
        view.runs.iter().any(|run| {
            run.task == task && run.status == CrewStatus::Working && run.attempt.is_some()
        })
    });
    let attempt_1 = view
        .runs
        .iter()
        .find(|run| run.task == task)
        .unwrap()
        .attempt
        .clone()
        .unwrap();
    assert_eq!(
        client.call(&LocalRequest::StopAttempt {
            task: task.clone(),
            attempt: attempt_1.clone(),
            tree: false,
            confirm_checkpoint: false,
        }),
        LocalReply::Done
    );
    client.until(|view| {
        view.runs
            .iter()
            .any(|run| run.task == task && run.status == CrewStatus::Failed)
    });

    drop(fs::remove_file(&pid_file));
    drop(fs::remove_file(&child_pid_file));
    assert_eq!(
        client.call(&LocalRequest::Retry { task: task.clone() }),
        LocalReply::Done
    );
    let pid_2 = read_pid(&pid_file);
    let view = client.until(|view| {
        view.runs.iter().any(|run| {
            run.task == task
                && run.status == CrewStatus::Working
                && run.attempt.as_deref().is_some_and(|id| id != attempt_1)
        })
    });
    let attempt_2 = view
        .runs
        .iter()
        .find(|run| run.task == task)
        .unwrap()
        .attempt
        .clone()
        .unwrap();
    assert_ne!(attempt_1, attempt_2);

    let stale_reply = client.call(&LocalRequest::StopAttempt {
        task: task.clone(),
        attempt: attempt_1,
        tree: false,
        confirm_checkpoint: false,
    });
    assert!(
        matches!(stale_reply, LocalReply::Refused { .. }),
        "stale stop must be refused, got {stale_reply:?}"
    );
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        test_kill_process(pid_2).is_ok(),
        "attempt 2 provider process must still be alive after stale stop"
    );

    assert_eq!(
        client.call(&LocalRequest::StopAttempt {
            task: task.clone(),
            attempt: attempt_2,
            tree: false,
            confirm_checkpoint: false,
        }),
        LocalReply::Done
    );
    client.until(|view| {
        view.runs
            .iter()
            .any(|run| run.task == task && run.status == CrewStatus::Failed)
    });
    assert!(process_gone(pid_2, Duration::from_secs(10)));
}

#[test]
fn stop_all_stops_running_local_tasks_and_reports_outcomes() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let state = dir.join("home");
    let pid_file = dir.join("provider.pid");
    let child_pid_file = dir.join("child.pid");
    let work_file = dir.join("kept.txt");
    let bin = agent(
        dir,
        &hanging_agent_script(&pid_file, &child_pid_file, &work_file),
    );
    let (_service, _) = coordinator(&state, &bin, &[]);
    let mut client = Client::connect(&state);

    let task = ask(&mut client, "stop-all-local", "long local task");
    let provider_pid = read_pid(&pid_file);
    let child_pid = read_pid(&child_pid_file);
    client.until(|view| {
        view.runs
            .iter()
            .any(|run| run.task == task && run.status == CrewStatus::Working)
    });

    let LocalReply::StopReport(report) = client.call(&LocalRequest::StopAll) else {
        panic!("expected StopReport reply");
    };
    let entry = report
        .tasks
        .iter()
        .find(|item| item.task == task)
        .expect("running local task must appear in StopReport");
    assert_eq!(entry.outcome, StopOutcomeKind::StopRequested);
    client.until(|view| {
        view.runs
            .iter()
            .any(|run| run.task == task && run.status == CrewStatus::Failed)
    });
    assert!(process_gone(provider_pid, Duration::from_secs(10)));
    assert!(process_gone(child_pid, Duration::from_secs(10)));
    assert_eq!(fs::read_to_string(&work_file).unwrap(), "work in progress");
}

#[allow(clippy::too_many_lines)]
#[test]
fn stale_stop_never_cancels_a_queued_retry_and_hold_survives_restart() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let state = dir.join("home");
    let pid_file = dir.join("provider.pid");
    let child_pid_file = dir.join("child.pid");
    let work_file = dir.join("kept.txt");
    let bin = agent(
        dir,
        &hanging_agent_script(&pid_file, &child_pid_file, &work_file),
    );
    let (service, _) = coordinator(&state, &bin, &[]);
    let mut client = Client::connect(&state);

    let task = ask(&mut client, "queued-retry-stale", "run and retry");
    let view = client.until(|view| {
        view.runs.iter().any(|run| {
            run.task == task && run.status == CrewStatus::Working && run.attempt.is_some()
        })
    });
    let attempt_1 = view
        .runs
        .iter()
        .find(|run| run.task == task)
        .unwrap()
        .attempt
        .clone()
        .unwrap();
    assert_eq!(
        client.call(&LocalRequest::StopAttempt {
            task: task.clone(),
            attempt: attempt_1.clone(),
            tree: false,
            confirm_checkpoint: false,
        }),
        LocalReply::Done
    );
    client.until(|view| {
        view.runs
            .iter()
            .any(|run| run.task == task && run.status == CrewStatus::Failed && run.stopped)
    });

    let LocalReply::StopReport(_) = client.call(&LocalRequest::StopAll) else {
        panic!("expected StopReport");
    };
    let view = client.until(|view| view.fleet.stop_hold);
    assert!(view.fleet.stop_hold);

    assert_eq!(
        client.call(&LocalRequest::Retry { task: task.clone() }),
        LocalReply::Done
    );
    let view = client.until(|view| {
        view.runs.iter().any(|run| {
            run.task == task
                && run.status == CrewStatus::Queued
                && run.attempt.as_deref().is_some_and(|id| id != attempt_1)
        })
    });
    let retry_attempt = view
        .runs
        .iter()
        .find(|run| run.task == task)
        .unwrap()
        .attempt
        .clone()
        .unwrap();
    assert_ne!(attempt_1, retry_attempt);

    let stale_reply = client.call(&LocalRequest::StopAttempt {
        task: task.clone(),
        attempt: attempt_1,
        tree: false,
        confirm_checkpoint: false,
    });
    assert!(matches!(stale_reply, LocalReply::Refused { .. }));
    let still_queued = client.until(|view| {
        view.runs
            .iter()
            .any(|run| run.task == task && run.status == CrewStatus::Queued)
    });
    assert!(still_queued.fleet.stop_hold);

    drop(client);
    drop(service);
    let (_service2, _) = coordinator(&state, &bin, &[]);
    let mut client2 = Client::connect(&state);
    let after_restart = client2.until(|view| {
        view.fleet.stop_hold
            && view
                .runs
                .iter()
                .any(|run| run.task == task && run.status == CrewStatus::Queued)
    });
    assert!(after_restart.fleet.stop_hold);

    assert_eq!(
        client2.call(&LocalRequest::StopAttempt {
            task: task.clone(),
            attempt: retry_attempt,
            tree: false,
            confirm_checkpoint: false,
        }),
        LocalReply::Done
    );
    let view = client2.until(|view| {
        view.runs
            .iter()
            .any(|run| run.task == task && run.status == CrewStatus::Failed && run.stopped)
    });
    assert!(view.fleet.stop_hold);

    assert_eq!(client2.call(&LocalRequest::ResumeAll), LocalReply::Done);
    client2.until(|view| !view.fleet.stop_hold);
}

#[test]
fn stop_all_reports_typed_reason_code_for_running_task() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let state = dir.join("home");
    let pid_file = dir.join("provider.pid");
    let child_pid_file = dir.join("child.pid");
    let work_file = dir.join("kept.txt");
    let bin = agent(
        dir,
        &hanging_agent_script(&pid_file, &child_pid_file, &work_file),
    );
    let (_service, _) = coordinator(&state, &bin, &[]);
    let mut client = Client::connect(&state);

    let task = ask(&mut client, "reason-code", "long task");
    let _ = read_pid(&pid_file);
    client.until(|view| {
        view.runs
            .iter()
            .any(|run| run.task == task && run.status == CrewStatus::Working)
    });
    let LocalReply::StopReport(report) = client.call(&LocalRequest::StopAll) else {
        panic!("expected StopReport");
    };
    let entry = report
        .tasks
        .iter()
        .find(|item| item.task == task)
        .expect("task in StopReport");
    assert_eq!(entry.reason_code, Some(StopReasonCode::Stopping));
    assert_eq!(entry.outcome, StopOutcomeKind::StopRequested);
    client.until(|view| {
        view.runs
            .iter()
            .any(|run| run.task == task && run.status == CrewStatus::Failed && run.stopped)
    });
}

fn managed_stop_client(state: &Path) {
    let other = state.join("other");
    let mut client = Client::connect(state);
    fs::write(state.join("ready"), "").unwrap();
    client.until(|_| other.is_file());
    let other = fs::read_to_string(other).unwrap();
    let replies: Vec<LocalReply> = [
        LocalRequest::StopAll,
        LocalRequest::ResumeAll,
        LocalRequest::StopAttempt {
            task: other.clone(),
            attempt: "1".into(),
            tree: false,
            confirm_checkpoint: false,
        },
        LocalRequest::StopAttempt {
            task: other,
            attempt: "1".into(),
            tree: true,
            confirm_checkpoint: true,
        },
    ]
    .iter()
    .map(|request| client.call(request))
    .collect();
    let output = state.join("replies.tmp");
    fs::write(&output, serde_json::to_vec(&replies).unwrap()).unwrap();
    fs::rename(output, state.join("replies")).unwrap();
}

#[test]
fn managed_runs_cannot_stop_everything_or_another_task() {
    if let Some(state) = std::env::var_os("ORBIST_STOP_CLIENT") {
        managed_stop_client(Path::new(&state));
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let state = dir.join("home");
    let client_cmd = format!(
        "ORBIST_STOP_CLIENT='{}' '{}' --exact managed_runs_cannot_stop_everything_or_another_task </dev/null >/dev/null",
        state.display(),
        std::env::current_exe().unwrap().display()
    );
    let script = format!(
        r#"
read line
if [ ! -f '{ready}' ]; then (unset ORBIST_MANAGED_RUN; {client_cmd}); fi
echo '{{"type":"system","subtype":"init","session_id":"stop-caller","model":"test-model"}}'
'{sleep}' 60
"#,
        ready = state.join("ready").display(),
        sleep = sleep_bin(),
    );
    let bin = agent(dir, &script);
    let (_service, _) = coordinator(&state, &bin, &[]);
    let mut client = Client::connect(&state);

    let own = ask(&mut client, "stop-caller", "managed caller");
    client.until(|_| state.join("ready").is_file());
    let other = ask(&mut client, "stop-other", "other");
    fs::write(state.join("other.tmp"), &other).unwrap();
    fs::rename(state.join("other.tmp"), state.join("other")).unwrap();
    client.until(|_| state.join("replies").is_file());
    let replies: Vec<LocalReply> =
        serde_json::from_slice(&fs::read(state.join("replies")).unwrap()).unwrap();
    assert_eq!(replies.len(), 4);
    assert!(
        replies.iter().all(
            |reply| matches!(reply, LocalReply::Refused { reason } if reason.contains("Orbist app"))
        ),
        "{replies:?}"
    );

    let view = client.until(|view| {
        view.runs.iter().any(|run| {
            run.task == own && run.status == CrewStatus::Working && run.attempt.is_some()
        })
    });
    let attempt = view
        .runs
        .iter()
        .find(|run| run.task == own)
        .unwrap()
        .attempt
        .clone()
        .unwrap();
    assert_eq!(
        client.call(&LocalRequest::StopAttempt {
            task: own.clone(),
            attempt,
            tree: false,
            confirm_checkpoint: false,
        }),
        LocalReply::Done
    );
    client.until(|view| {
        view.runs
            .iter()
            .any(|run| run.task == own && run.status == CrewStatus::Failed)
    });
    let LocalReply::StopReport(report) = client.call(&LocalRequest::StopAll) else {
        panic!("the owner may stop all");
    };
    assert!(
        report.tasks.iter().any(|item| item.task == other),
        "{report:?}"
    );
    assert_eq!(client.call(&LocalRequest::ResumeAll), LocalReply::Done);
}
