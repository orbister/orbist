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

    let _ = fs::remove_file(&pid_file);
    let _ = fs::remove_file(&child_pid_file);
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

    // Engage emergency hold via StopAll so the queued retry stays queued (not started yet!).
    let LocalReply::StopReport(_) = client.call(&LocalRequest::StopAll) else {
        panic!("expected StopReport");
    };
    let view = client.until(|view| view.fleet.stop_hold);
    assert!(view.fleet.stop_hold);

    // Queue a retry while held: its attempt id MUST differ from attempt_1 immediately!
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

    // Stale stop aimed at attempt_1 MUST NOT cancel the queued retry!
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

    // Restart the service: emergency hold MUST persist and queued retry MUST stay held.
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

    // Stopping the queued task with its REAL attempt id finalizes it as stopped.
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

    // Resume lifts the hold cleanly.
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
