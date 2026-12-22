use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use orbist_domain::stop::{
    FleetStopDisposition, FleetWorkerState, StopOutcomeCode, TaskStopState, attempt_matches,
    classify_fleet_stop, report_outcome_for_state,
};
use orbist_domain::tasks::AttemptRef;
use orbist_engine::{
    desktop::{self, Run, RunState},
    execution,
};
use orbist_fleet::{Coordinator, Liveness};
use orbist_protocol::{
    AttemptState, LocalReply, NodeKey, StopAllReport, StopOutcomeKind, StopReasonCode,
    StopTaskReport, Timestamp,
};

use super::{STOPPED, Service, now_millis, refused};
use crate::view;

fn device_name(home: &Coordinator, worker: &NodeKey) -> String {
    orbist_trace::skip!("Read-only device name lookup");
    home.member_name(worker)
        .map_or_else(|| worker.0.clone(), str::to_owned)
}

fn is_final_stopped_assignment(state: &AttemptState) -> bool {
    orbist_trace::skip!("Pure check for final stopped fleet assignment state");
    matches!(
        state,
        AttemptState::Failed { reason }
            if reason == Coordinator::STOPPED_BEFORE_START || reason == "cancelled" || reason == STOPPED
    )
}

fn outcome_kind(code: StopOutcomeCode) -> StopOutcomeKind {
    orbist_trace::skip!("Pure mapping from domain stop outcome code to protocol enum");
    match code {
        StopOutcomeCode::Stopped => StopOutcomeKind::Stopped,
        StopOutcomeCode::StopRequested => StopOutcomeKind::StopRequested,
        StopOutcomeCode::Failed => StopOutcomeKind::Failed,
    }
}

fn report_outcome(state: TaskStopState, stop_requested: bool) -> StopOutcomeKind {
    orbist_trace::skip!("Delegate outcome classification to domain report_outcome_for_state");
    outcome_kind(report_outcome_for_state(state, stop_requested))
}

fn fleet_stop_state(state: Option<&AttemptState>) -> TaskStopState {
    orbist_trace::skip!("Map fleet assignment state to canonical domain TaskStopState");
    match state {
        Some(AttemptState::Completed { .. }) => TaskStopState::Landed,
        Some(s @ AttemptState::Failed { .. }) => {
            if is_final_stopped_assignment(s) {
                TaskStopState::StoppedFinal
            } else {
                TaskStopState::FailedOther
            }
        }
        Some(AttemptState::Pending) | None => TaskStopState::Queued,
        Some(AttemptState::Running) => TaskStopState::Working,
    }
}

fn stop_fleet_entry(
    home: &mut Coordinator,
    id: &AttemptRef,
    worker: &NodeKey,
    offered: bool,
    now_ms: u64,
) -> StopTaskReport {
    let device = device_name(home, worker);
    let status = home.status(worker, Timestamp(now_ms));
    let worker_state = match status.as_ref().map(|member| member.liveness) {
        None => FleetWorkerState::Unknown,
        Some(Liveness::Revoked) => FleetWorkerState::Revoked,
        Some(Liveness::Offline) => FleetWorkerState::Offline,
        Some(Liveness::Online) => FleetWorkerState::Online,
    };
    let mut error = None;
    let stop_accepted = if matches!(
        worker_state,
        FleetWorkerState::Online | FleetWorkerState::Offline
    ) {
        match desktop::fleet::stop(home, id, false) {
            Ok(()) => true,
            Err(reason) => {
                error = Some(reason);
                false
            }
        }
    } else {
        false
    };
    let assignment_state = home.assignment(id).map(|a| a.state.clone());
    let finalized = assignment_state
        .as_ref()
        .is_some_and(is_final_stopped_assignment);
    let disposition = classify_fleet_stop(worker_state, offered, stop_accepted, finalized);
    let stop_state = fleet_stop_state(assignment_state.as_ref());
    let (outcome, reason_code, reason) = match assignment_state.as_ref() {
        Some(AttemptState::Completed { .. }) => (
            report_outcome(stop_state, false),
            Some(StopReasonCode::AlreadyLanded),
            Some("Task already landed".to_owned()),
        ),
        Some(state) if state.is_final() && !is_final_stopped_assignment(state) => (
            report_outcome(stop_state, false),
            Some(StopReasonCode::AlreadyFailed),
            Some("Task already failed".to_owned()),
        ),
        _ => match disposition {
            FleetStopDisposition::StoppedBeforeStart => (
                report_outcome(stop_state, true),
                Some(StopReasonCode::StoppedBeforeStart),
                None,
            ),
            FleetStopDisposition::StopRequested => (
                report_outcome(stop_state, true),
                Some(StopReasonCode::StopRequested),
                Some(format!("Stop requested on {device}")),
            ),
            FleetStopDisposition::DeviceUnreachable => (
                report_outcome(stop_state, false),
                Some(StopReasonCode::DeviceUnreachable),
                Some(format!(
                    "Device {device} is unreachable; stop queued for reconnect"
                )),
            ),
            FleetStopDisposition::DeviceRevoked => (
                report_outcome(stop_state, false),
                Some(StopReasonCode::DeviceRevoked),
                Some(format!("Device {device} was revoked")),
            ),
            FleetStopDisposition::DeviceUnknown => (
                report_outcome(stop_state, false),
                Some(StopReasonCode::DeviceUnknown),
                Some(format!("Device {device} is unknown")),
            ),
            FleetStopDisposition::Refused => (
                report_outcome(stop_state, false),
                Some(StopReasonCode::Refused),
                Some(error.unwrap_or_else(|| format!("Could not stop task on {device}"))),
            ),
        },
    };
    orbist_trace::event!(
        "run.stop_fleet",
        "task": &id.task_id.0,
        "attempt": &id.attempt_id.0,
        "device": &device,
        "outcome": match outcome {
            StopOutcomeKind::Stopped => "stopped",
            StopOutcomeKind::StopRequested => "stop_requested",
            StopOutcomeKind::Failed => "failed",
        },
    );
    StopTaskReport {
        task: id.task_id.0.clone(),
        attempt: Some(id.attempt_id.0.clone()),
        device: Some(device),
        outcome,
        reason_code,
        reason,
    }
}

fn stop_local_entry(
    service: &mut Service,
    home: &mut Coordinator,
    run: &Run,
    reason_detail: &str,
) -> StopTaskReport {
    let attempt = view::attempt_id(home, run);
    let state = run.to_stop_state();
    match run.state {
        RunState::Working => match service.stops.get(&run.task) {
            Some(stop) => match execution::request_stop(&mut desktop::Journal(home), &run.task) {
                Ok(()) => {
                    stop.store(true, Ordering::SeqCst);
                    service.interrupt_approvals(&run.task);
                    orbist_trace::event!("run.stop_requested", "task": &run.task, "state": run.state);
                    StopTaskReport {
                        task: run.task.clone(),
                        attempt,
                        device: None,
                        outcome: report_outcome(state, true),
                        reason_code: Some(StopReasonCode::Stopping),
                        reason: Some("Stopping".to_owned()),
                    }
                }
                Err(error) => StopTaskReport {
                    task: run.task.clone(),
                    attempt,
                    device: None,
                    outcome: report_outcome(state, false),
                    reason_code: Some(StopReasonCode::Refused),
                    reason: Some(error.to_string()),
                },
            },
            None => StopTaskReport {
                task: run.task.clone(),
                attempt,
                device: None,
                outcome: report_outcome(state, false),
                reason_code: Some(StopReasonCode::NoProcessHandle),
                reason: Some(
                    "No active process handle. Restart the service to recover this task."
                        .to_owned(),
                ),
            },
        },
        RunState::Waiting | RunState::WaitingOnUser => {
            match desktop::stop_run_now(home, run.clone(), reason_detail) {
                Ok(()) => {
                    service.interrupt_approvals(&run.task);
                    orbist_trace::event!("run.stopped_before_start", "task": &run.task, "state": run.state);
                    StopTaskReport {
                        task: run.task.clone(),
                        attempt,
                        device: None,
                        outcome: report_outcome(TaskStopState::StoppedFinal, true),
                        reason_code: Some(StopReasonCode::StoppedBeforeStart),
                        reason: None,
                    }
                }
                Err(error) => StopTaskReport {
                    task: run.task.clone(),
                    attempt,
                    device: None,
                    outcome: report_outcome(state, false),
                    reason_code: Some(StopReasonCode::Refused),
                    reason: Some(error.to_string()),
                },
            }
        }
        RunState::Done => StopTaskReport {
            task: run.task.clone(),
            attempt,
            device: None,
            outcome: report_outcome(TaskStopState::Landed, false),
            reason_code: Some(StopReasonCode::AlreadyLanded),
            reason: Some("Task already landed".to_owned()),
        },
        RunState::Failed if desktop::is_stopped(run) => StopTaskReport {
            task: run.task.clone(),
            attempt,
            device: None,
            outcome: report_outcome(TaskStopState::StoppedFinal, true),
            reason_code: Some(StopReasonCode::StoppedBeforeStart),
            reason: None,
        },
        RunState::Failed => StopTaskReport {
            task: run.task.clone(),
            attempt,
            device: None,
            outcome: report_outcome(TaskStopState::FailedOther, false),
            reason_code: Some(StopReasonCode::AlreadyFailed),
            reason: Some("Task already failed".to_owned()),
        },
    }
}

fn stop_descendants(
    service: &mut Service,
    home: &mut Coordinator,
    root: &str,
    now_ms: u64,
    seen: &mut BTreeSet<String>,
) -> Vec<StopTaskReport> {
    orbist_trace::skip!("Per-child stop calls record run.stop_fleet or run.stop_requested");
    let Ok(descendants) = desktop::fleet::child_tasks(home, root) else {
        return vec![StopTaskReport {
            task: root.to_owned(),
            attempt: None,
            device: None,
            outcome: StopOutcomeKind::Failed,
            reason_code: Some(StopReasonCode::Refused),
            reason: Some("Could not enumerate child tasks".to_owned()),
        }];
    };
    let mut reports = Vec::new();
    for child in descendants {
        if !seen.insert(child.clone()) {
            continue;
        }
        if let Err(error) = desktop::mark_stop_tree(home, &child) {
            reports.push(StopTaskReport {
                task: child,
                attempt: None,
                device: None,
                outcome: StopOutcomeKind::Failed,
                reason_code: Some(StopReasonCode::Refused),
                reason: Some(error.to_string()),
            });
            continue;
        }
        let fleet_child = desktop::fleet::live_attempts(home)
            .into_iter()
            .find(|(id, ..)| id.task_id.0 == child);
        if let Some((child_id, worker, offered, _)) = fleet_child {
            reports.push(stop_fleet_entry(home, &child_id, &worker, offered, now_ms));
            continue;
        }
        let local_child = desktop::runs(home)
            .ok()
            .and_then(|runs| runs.into_iter().find(|r| r.task == child));
        if let Some(run) = local_child
            && run.state.is_stoppable()
        {
            reports.push(stop_local_entry(
                service,
                home,
                &run,
                "Stopped with its parent task before it started.",
            ));
        }
    }
    reports
}

pub(super) fn stop_attempt(
    service: &mut Service,
    home: &mut Coordinator,
    task: &str,
    requested_attempt: Option<&str>,
    tree: bool,
    ask_checkpoint: bool,
) -> LocalReply {
    let now_ms = now_millis();
    let fleet = desktop::fleet::live_attempts(home);
    if let Some((id, worker, offered, _)) = fleet.into_iter().find(|(id, ..)| id.task_id.0 == task)
    {
        if let Some(requested) = requested_attempt
            && !attempt_matches(requested, &id.attempt_id.0)
        {
            orbist_trace::event!("run.stop_stale", "task": task, "requested": requested);
            return refused(&"This attempt is no longer running.");
        }
        if let Err(error) = desktop::mark_stop_tree(home, task) {
            return refused(&error);
        }
        let root_report = stop_fleet_entry(home, &id, &worker, offered, now_ms);
        if !tree {
            return match root_report.outcome {
                StopOutcomeKind::Stopped | StopOutcomeKind::StopRequested => LocalReply::Done,
                StopOutcomeKind::Failed => refused(
                    &root_report
                        .reason
                        .unwrap_or_else(|| format!("Could not stop {task}")),
                ),
            };
        }
        let mut seen = BTreeSet::from([task.to_owned()]);
        let mut reports = vec![root_report];
        reports.extend(stop_descendants(service, home, task, now_ms, &mut seen));
        return LocalReply::StopReport(StopAllReport { tasks: reports });
    }

    let runs = match desktop::runs(home) {
        Ok(runs) => runs,
        Err(error) => return refused(&error),
    };
    let Some(run) = runs.into_iter().find(|r| r.task == task) else {
        return refused(&"nothing is running");
    };
    if let Some(requested) = requested_attempt {
        let live = view::attempt_id(home, &run).unwrap_or_default();
        if !attempt_matches(requested, &live) {
            orbist_trace::event!("run.stop_stale", "task": task, "requested": requested);
            return refused(&"This attempt is no longer running.");
        }
    }
    if !run.state.is_stoppable() {
        let message = match run.state {
            RunState::Done => "Task already landed.",
            RunState::Failed if desktop::is_stopped(&run) => "Task is already stopped.",
            RunState::Failed => "Task already failed.",
            RunState::Waiting | RunState::WaitingOnUser | RunState::Working => "nothing is running",
        };
        return refused(&message);
    }
    orbist_trace::event!("run.stop_requested", "task": task, "state": run.state);
    if ask_checkpoint {
        let checkpoint = match desktop::checkpoint_result(home, &run) {
            Ok(summary) => summary,
            Err(error) => return refused(&error),
        };
        if let Some(at) = checkpoint
            && (requested_attempt.is_some() || !service.confirm_stop(task, run.started, at))
        {
            if requested_attempt.is_some() {
                return LocalReply::StopReport(StopAllReport {
                    tasks: vec![StopTaskReport {
                        task: task.to_owned(),
                        attempt: view::attempt_id(home, &run),
                        device: None,
                        outcome: report_outcome(run.to_stop_state(), false),
                        reason_code: Some(StopReasonCode::CheckpointConfirmRequired),
                        reason: None,
                    }],
                });
            }
            return refused(&"Stop again to confirm discarding checkpointed work.");
        }
    }
    if let Err(error) = desktop::mark_stop_tree(home, task) {
        return refused(&error);
    }
    let root_report = stop_local_entry(service, home, &run, STOPPED);
    if !tree {
        return match root_report.outcome {
            StopOutcomeKind::Stopped | StopOutcomeKind::StopRequested => LocalReply::Done,
            StopOutcomeKind::Failed => refused(
                &root_report
                    .reason
                    .unwrap_or_else(|| format!("Could not stop {task}")),
            ),
        };
    }
    let mut seen = BTreeSet::from([task.to_owned()]);
    let mut reports = vec![root_report];
    reports.extend(stop_descendants(service, home, task, now_ms, &mut seen));
    LocalReply::StopReport(StopAllReport { tasks: reports })
}

pub(super) fn stop_all(service: &mut Service, home: &mut Coordinator) -> LocalReply {
    orbist_trace::event!("run.stop_all_requested");
    if let Err(error) = desktop::set_emergency_hold(home, true) {
        return refused(&error);
    }
    let now_ms = now_millis();
    let mut reports = Vec::new();
    let mut seen = BTreeSet::new();

    for (id, worker, offered, _) in desktop::fleet::live_attempts(home) {
        seen.insert(id.task_id.0.clone());
        if let Err(error) = desktop::mark_stop_tree(home, &id.task_id.0) {
            reports.push(StopTaskReport {
                task: id.task_id.0.clone(),
                attempt: Some(id.attempt_id.0.clone()),
                device: Some(device_name(home, &worker)),
                outcome: StopOutcomeKind::Failed,
                reason_code: Some(StopReasonCode::Refused),
                reason: Some(error.to_string()),
            });
            continue;
        }
        reports.push(stop_fleet_entry(home, &id, &worker, offered, now_ms));
    }

    let runs = match desktop::runs(home) {
        Ok(runs) => runs,
        Err(error) => return refused(&error),
    };
    for run in runs {
        if !run.state.is_stoppable() || !seen.insert(run.task.clone()) {
            continue;
        }
        if let Err(error) = desktop::mark_stop_tree(home, &run.task) {
            reports.push(StopTaskReport {
                task: run.task.clone(),
                attempt: view::attempt_id(home, &run),
                device: None,
                outcome: StopOutcomeKind::Failed,
                reason_code: Some(StopReasonCode::Refused),
                reason: Some(error.to_string()),
            });
            continue;
        }
        reports.push(stop_local_entry(service, home, &run, STOPPED));
    }

    LocalReply::StopReport(StopAllReport { tasks: reports })
}

pub(super) fn resume_all(home: &mut Coordinator) -> LocalReply {
    orbist_trace::event!("run.resume_all_requested");
    match desktop::set_emergency_hold(home, false) {
        Ok(()) => LocalReply::Done,
        Err(error) => refused(&error),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use std::{
        net::{IpAddr, Ipv4Addr, SocketAddr},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };

    use orbist_domain::tasks::{AttemptId, AttemptRef, TaskId};
    use orbist_engine::desktop;
    use orbist_fleet::Device;
    use orbist_net::{MemoryNetwork, Transport as _};
    use orbist_protocol::{
        Capture, Command, DeviceKey, LocalReply, LocalRequest, NodeKey, PeerIdentity, RequestId,
        Role, StopOutcomeKind, StopReasonCode, TailnetId, Timestamp,
        workload::{Order, Poll, Profile},
    };
    use orbist_store::{Change, Record, Scope};

    use super::is_final_stopped_assignment;
    use crate::{
        service::tests::{call, open},
        view,
    };

    fn addr(port: u16) -> SocketAddr {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
    }

    fn identity(name: &str) -> PeerIdentity {
        PeerIdentity {
            node_key: NodeKey(format!("node-{name}")),
            tailnet_id: TailnetId("local".to_owned()),
            device_name: name.to_owned(),
        }
    }

    fn profile() -> Profile {
        Profile {
            project: 1,
            repository: "repo".to_owned(),
            revision: 1,
            driver: "claude".to_owned(),
            account: "acct".to_owned(),
            grants: vec!["read".to_owned()],
        }
    }

    fn order_for(task: &str, attempt: &str, worker: &NodeKey) -> Order {
        Order {
            limits: None,
            attempt: AttemptRef {
                task_id: TaskId(task.to_owned()),
                attempt_id: AttemptId(attempt.to_owned()),
            },
            origin: "origin-1".to_owned(),
            worker: worker.clone(),
            profile: profile(),
            prompt: "do work".to_owned(),
            instructions: Vec::new(),
            handoff: None,
        }
    }

    fn put_run(home: &mut orbist_fleet::Coordinator, run: &desktop::Run) {
        home.replace_phone(
            "seed",
            &[Change::Put(Record {
                scope: Scope::Engine,
                key: format!("desktop/run/{}", run.task),
                updated_at: 0,
                value: serde_json::to_value(run).unwrap(),
            })],
        )
        .unwrap();
    }

    fn make_run(dir: &std::path::Path, task: &str, state: desktop::RunState) -> desktop::Run {
        desktop::Run {
            task: task.to_owned(),
            state,
            detail: String::new(),
            account: "acct".to_owned(),
            provider: "claude".to_owned(),
            directory: dir.to_path_buf(),
            started: 123,
            ended: 0,
            stopped: false,
        }
    }

    async fn pair_and_sync(
        home: &mut orbist_fleet::Coordinator,
        network: &MemoryNetwork,
        home_net: &orbist_net::MemoryTransport,
        name: &str,
        port: u16,
        now_ms: u64,
    ) -> (orbist_net::MemoryTransport, Device, NodeKey) {
        let worker_net = network.bind(identity(name), addr(port));
        let mut device = Device::new(DeviceKey::generate().unwrap(), Role::Worker);
        let offer = home
            .issue_offer(name, Role::Worker, Timestamp(now_ms + 60_000))
            .unwrap();
        device.accept_offer(offer);
        sync_worker(home, home_net, &worker_net, &mut device, now_ms).await;
        let node = worker_net.local_identity().node_key.clone();
        (worker_net, device, node)
    }

    async fn sync_worker(
        home: &mut orbist_fleet::Coordinator,
        home_net: &orbist_net::MemoryTransport,
        worker_net: &orbist_net::MemoryTransport,
        device: &mut Device,
        now_ms: u64,
    ) {
        let poll = Poll {
            generation: 0,
            profiles: vec![profile()],
            observed_ms: now_ms,
            capacity: 4,
            event: None,
            transfer: None,
        };
        let serve_home = async {
            let mut connection = home_net.accept().await.unwrap();
            drop(orbist_fleet::serve(home, &mut connection, Timestamp(now_ms)).await);
        };
        let sync_dev = async {
            let _ = device.sync_work(worker_net, Some(&poll)).await.unwrap();
        };
        tokio::join!(serve_home, sync_dev);
    }

    #[allow(clippy::too_many_lines)]
    #[tokio::test]
    async fn stop_all_with_online_and_unreachable_paired_devices_reports_truthfully() {
        let dir = tempfile::tempdir().unwrap();
        let (mut home, mut service) = open(dir.path());
        let now_ms = super::now_millis();
        let network = MemoryNetwork::new();
        let home_net = network.bind(home.identity().clone(), addr(0));

        let stale_ms = now_ms.saturating_sub(60_000);
        let (offline_net, mut offline_dev, offline_node) =
            pair_and_sync(&mut home, &network, &home_net, "dark-box", 3, stale_ms).await;

        let queued_task = "FLEET-QUEUED";
        let online_task = "FLEET-ON";
        let offline_task = "FLEET-OFF";
        let local_task = "LOCAL-1";
        let waiting_task = "LOCAL-WAIT";
        let asking_task = "LOCAL-ASK";
        home.dispatch_order(order_for(offline_task, "1", &offline_node), &[])
            .unwrap();
        sync_worker(
            &mut home,
            &home_net,
            &offline_net,
            &mut offline_dev,
            stale_ms,
        )
        .await;

        let (online_net, mut online_dev, online_node) =
            pair_and_sync(&mut home, &network, &home_net, "online-box", 2, now_ms).await;
        home.dispatch_order(order_for(online_task, "1", &online_node), &[])
            .unwrap();
        sync_worker(&mut home, &home_net, &online_net, &mut online_dev, now_ms).await;
        home.dispatch_order(order_for(queued_task, "1", &online_node), &[])
            .unwrap();

        put_run(
            &mut home,
            &make_run(dir.path(), local_task, desktop::RunState::Working),
        );
        put_run(
            &mut home,
            &make_run(dir.path(), waiting_task, desktop::RunState::Waiting),
        );
        put_run(
            &mut home,
            &make_run(dir.path(), asking_task, desktop::RunState::WaitingOnUser),
        );
        let stop_switch = Arc::new(AtomicBool::new(false));
        service
            .stops
            .insert(local_task.to_owned(), Arc::clone(&stop_switch));

        let LocalReply::StopReport(report) = call(&mut home, &mut service, LocalRequest::StopAll)
        else {
            panic!("expected StopReport");
        };

        let find = |task: &str| {
            report
                .tasks
                .iter()
                .find(|item| item.task == task)
                .unwrap_or_else(|| panic!("missing {task} in {:?}", report.tasks))
        };
        assert_eq!(find(queued_task).outcome, StopOutcomeKind::Stopped);
        assert_eq!(
            find(queued_task).reason_code,
            Some(StopReasonCode::StoppedBeforeStart)
        );
        assert!(
            home.assignment(&AttemptRef {
                task_id: TaskId(queued_task.to_owned()),
                attempt_id: AttemptId("1".to_owned()),
            })
            .is_some_and(|a| a.state.is_final()),
            "unoffered queued fleet assignment must be finalized"
        );
        assert_eq!(find(online_task).outcome, StopOutcomeKind::StopRequested);
        assert_eq!(
            find(online_task).reason_code,
            Some(StopReasonCode::StopRequested)
        );
        assert_eq!(find(online_task).device.as_deref(), Some("online-box"));

        let offline_report = find(offline_task);
        assert_eq!(offline_report.outcome, StopOutcomeKind::Failed);
        assert_eq!(
            offline_report.reason_code,
            Some(StopReasonCode::DeviceUnreachable)
        );
        assert_eq!(offline_report.device.as_deref(), Some("dark-box"));
        let reason = offline_report.reason.as_deref().unwrap_or_default();
        assert!(
            reason.contains("dark-box") && reason.contains("unreachable"),
            "unreachable device reason must name device and explain why: {reason}"
        );
        assert!(
            home.assignment(&AttemptRef {
                task_id: TaskId(offline_task.to_owned()),
                attempt_id: AttemptId("1".to_owned()),
            })
            .and_then(|a| a.execution.as_ref())
            .is_some_and(|exec| exec.stop_requested)
        );

        assert_eq!(find(local_task).outcome, StopOutcomeKind::StopRequested);
        assert!(stop_switch.load(Ordering::SeqCst));
        assert_eq!(find(waiting_task).outcome, StopOutcomeKind::Stopped);
        assert_eq!(find(asking_task).outcome, StopOutcomeKind::Stopped);
        assert!(desktop::emergency_hold(&home));
        assert!(
            desktop::prepare_runs(&mut home, service.setup())
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            call(&mut home, &mut service, LocalRequest::ResumeAll),
            LocalReply::Done
        );
        assert!(!desktop::emergency_hold(&home));

        let offline_attempt = AttemptRef {
            task_id: TaskId(offline_task.to_owned()),
            attempt_id: AttemptId("1".to_owned()),
        };
        let reconnect_poll = Poll {
            generation: 0,
            profiles: vec![profile()],
            observed_ms: now_ms,
            capacity: 4,
            event: None,
            transfer: None,
        };
        let mut received_stops = Vec::new();
        {
            let serve_home = async {
                let mut connection = home_net.accept().await.unwrap();
                drop(orbist_fleet::serve(&mut home, &mut connection, Timestamp(now_ms)).await);
            };
            let sync_dev = async {
                if let Some(batch) = offline_dev
                    .sync_work(&offline_net, Some(&reconnect_poll))
                    .await
                    .unwrap()
                {
                    received_stops = batch.stops;
                }
            };
            tokio::join!(serve_home, sync_dev);
        }
        assert!(
            received_stops.contains(&offline_attempt),
            "reconnected worker must receive queued stop order, got {received_stops:?}"
        );
        let cancel_event = orbist_protocol::workload::Event {
            report: orbist_remote::control::Report {
                scope: orbist_remote::control::RunScope {
                    origin: "origin-1".to_owned(),
                    task: offline_attempt.task_id.0.clone(),
                    run: offline_attempt.attempt_id.0.clone(),
                    worker: offline_node.0.clone(),
                },
                sequence: 1,
                status: orbist_remote::control::Status::Cancelled,
                summary: "cancelled".to_owned(),
            },
            started: None,
            tokens: 0,
        };
        let cancel_poll = Poll {
            generation: 0,
            profiles: vec![profile()],
            observed_ms: now_ms,
            capacity: 4,
            event: Some(cancel_event),
            transfer: None,
        };
        let serve_cancel = async {
            let mut connection = home_net.accept().await.unwrap();
            drop(orbist_fleet::serve(&mut home, &mut connection, Timestamp(now_ms)).await);
        };
        let sync_cancel = async {
            let _ = offline_dev
                .sync_work(&offline_net, Some(&cancel_poll))
                .await
                .unwrap();
        };
        tokio::join!(serve_cancel, sync_cancel);
        assert!(
            home.assignment(&offline_attempt)
                .is_some_and(|a| is_final_stopped_assignment(&a.state)),
            "assignment must be final after worker reports cancellation on reconnect"
        );
    }

    #[allow(clippy::too_many_lines)]
    #[tokio::test]
    async fn stopping_parent_stops_entire_tree_across_devices_and_reports_every_failure() {
        let dir = tempfile::tempdir().unwrap();
        let (mut home, mut service) = open(dir.path());
        let now_ms = super::now_millis();
        let network = MemoryNetwork::new();
        let home_net = network.bind(home.identity().clone(), addr(0));

        let stale_ms = now_ms.saturating_sub(60_000);
        let (offline_net, mut offline_dev, offline_node) =
            pair_and_sync(&mut home, &network, &home_net, "dark-worker", 13, stale_ms).await;

        let LocalReply::Accepted { task: parent } = call(
            &mut home,
            &mut service,
            LocalRequest::Submit(Command::Ask {
                request: RequestId("tree-parent".into()),
                target: orbist_domain::projects::NavigationTarget::Global,
                capture: Capture::Typed("parent".into()),
            }),
        ) else {
            panic!("expected accepted parent");
        };
        let child_online = "CHILD-ONLINE";
        let child_offline = "CHILD-OFFLINE";
        let child_local = "CHILD-LOCAL";
        let child_late = "CHILD-LATE";
        for child in [child_online, child_offline, child_local] {
            desktop::fleet::delegate(&mut home, &parent, child, "deliver").unwrap();
        }
        home.dispatch_order(order_for(child_offline, "1", &offline_node), &[])
            .unwrap();
        sync_worker(
            &mut home,
            &home_net,
            &offline_net,
            &mut offline_dev,
            stale_ms,
        )
        .await;
        let (online_net, mut online_dev, online_node) =
            pair_and_sync(&mut home, &network, &home_net, "live-worker", 12, now_ms).await;
        home.dispatch_order(order_for(child_online, "1", &online_node), &[])
            .unwrap();
        sync_worker(&mut home, &home_net, &online_net, &mut online_dev, now_ms).await;

        put_run(
            &mut home,
            &make_run(dir.path(), &parent, desktop::RunState::Working),
        );
        let parent_stop = Arc::new(AtomicBool::new(false));
        service
            .stops
            .insert(parent.clone(), Arc::clone(&parent_stop));

        put_run(
            &mut home,
            &make_run(dir.path(), child_local, desktop::RunState::Working),
        );
        let local_child_stop = Arc::new(AtomicBool::new(false));
        service
            .stops
            .insert(child_local.to_owned(), Arc::clone(&local_child_stop));

        let parent_run = desktop::runs(&home)
            .unwrap()
            .into_iter()
            .find(|r| r.task == parent)
            .unwrap();
        let parent_attempt = view::attempt_id(&home, &parent_run).unwrap();
        let LocalReply::StopReport(report) = call(
            &mut home,
            &mut service,
            LocalRequest::StopAttempt {
                task: parent.clone(),
                attempt: parent_attempt,
                tree: true,
                confirm_checkpoint: false,
            },
        ) else {
            panic!("expected StopReport for tree stop");
        };
        let find = |task: &str| {
            report
                .tasks
                .iter()
                .find(|item| item.task == task)
                .unwrap_or_else(|| panic!("missing {task} in {:?}", report.tasks))
        };
        assert_eq!(find(&parent).outcome, StopOutcomeKind::StopRequested);
        assert!(parent_stop.load(Ordering::SeqCst));
        assert_eq!(find(child_local).outcome, StopOutcomeKind::StopRequested);
        assert!(local_child_stop.load(Ordering::SeqCst));
        assert_eq!(find(child_online).outcome, StopOutcomeKind::StopRequested);
        assert_eq!(find(child_online).device.as_deref(), Some("live-worker"));
        assert_eq!(find(child_offline).outcome, StopOutcomeKind::Failed);
        assert_eq!(find(child_offline).device.as_deref(), Some("dark-worker"));
        assert_eq!(
            find(child_offline).reason_code,
            Some(StopReasonCode::DeviceUnreachable)
        );

        desktop::fleet::delegate(&mut home, &parent, child_late, "late").unwrap();
        let late_run = desktop::runs(&home)
            .unwrap()
            .into_iter()
            .find(|r| r.task == child_late)
            .expect("late child run must be recorded");
        assert!(desktop::is_stopped(&late_run));
    }

    #[test]
    fn single_stop_attempt_refuses_starting_tool_calls() {
        let dir = tempfile::tempdir().unwrap();
        let (mut home, mut service) = open(dir.path());
        let LocalReply::Accepted { task } = call(
            &mut home,
            &mut service,
            LocalRequest::Submit(Command::Ask {
                request: RequestId("single-stop-delegate".into()),
                target: orbist_domain::projects::NavigationTarget::Global,
                capture: Capture::Typed("parent".into()),
            }),
        ) else {
            panic!("expected accepted task");
        };
        put_run(
            &mut home,
            &make_run(dir.path(), &task, desktop::RunState::Working),
        );
        let stop_switch = Arc::new(AtomicBool::new(false));
        service.stops.insert(task.clone(), Arc::clone(&stop_switch));
        let run = desktop::runs(&home)
            .unwrap()
            .into_iter()
            .find(|r| r.task == task)
            .unwrap();
        let attempt = crate::view::attempt_id(&home, &run).unwrap();

        assert_eq!(
            call(
                &mut home,
                &mut service,
                LocalRequest::StopAttempt {
                    task: task.clone(),
                    attempt,
                    tree: false,
                    confirm_checkpoint: false,
                }
            ),
            LocalReply::Done
        );
        assert!(stop_switch.load(Ordering::SeqCst));
        assert!(desktop::is_stop_requested(&mut home, &task).unwrap());

        for (tool, args) in [
            (
                "task_create",
                serde_json::json!({"text": "child", "criteria": "No automated check"}),
            ),
            (
                "crew_launch",
                serde_json::json!({"task": task, "criteria": "No automated check"}),
            ),
            (
                "task_assign",
                serde_json::json!({"task": task, "worker": "node-1"}),
            ),
        ] {
            let result = crate::tools::act(&mut home, &task, tool, args);
            assert!(
                result.is_err(),
                "{tool} must be refused after single StopAttempt, got {result:?}"
            );
            assert!(
                result.unwrap_err().contains("Stop requested"),
                "{tool} must explain that stop was requested"
            );
        }
    }

    #[allow(clippy::too_many_lines)]
    #[test]
    fn stopping_waiting_task_removes_approval_and_question_and_refuses_late_replies() {
        let dir = tempfile::tempdir().unwrap();
        let (mut home, mut service) = open(dir.path());
        let task = "TASK-APPROVAL";
        put_run(
            &mut home,
            &make_run(dir.path(), task, desktop::RunState::WaitingOnUser),
        );
        orbist_engine::work::block(&mut home, task, "Pick an option?").unwrap();
        let approval_id = format!("{task}/a1");
        let approval_val = serde_json::json!({
            "approval": {
                "id": approval_id,
                "task": task,
                "summary": "run command",
                "risk": "high",
                "command": "echo ok",
                "operation": {
                    "actor": "desk",
                    "project": "global",
                    "task": task,
                    "attempt": "1",
                    "step": "1",
                    "pin": "desk",
                    "selection": "",
                    "action": "shell",
                    "command_revision": 1,
                    "inputs": {},
                    "data_version": "1",
                    "scope": "global",
                    "destination": "local",
                    "policy_revision": 0,
                    "config_revision": 0,
                    "secrets": {}
                }
            },
            "allowed": null
        });
        home.commit_with(
            None,
            &[Change::Put(Record {
                scope: Scope::Engine,
                key: format!("desktop/approval/{approval_id}"),
                updated_at: 0,
                value: approval_val,
            })],
        )
        .unwrap();
        let run = desktop::runs(&home)
            .unwrap()
            .into_iter()
            .find(|r| r.task == task)
            .unwrap();
        let attempt = crate::view::attempt_id(&home, &run).unwrap();
        assert_eq!(desktop::pending_approvals(&home).unwrap().len(), 1);
        assert_eq!(orbist_engine::work::blocked(&home, task).unwrap().len(), 1);

        assert_eq!(
            call(
                &mut home,
                &mut service,
                LocalRequest::StopAttempt {
                    task: task.to_owned(),
                    attempt,
                    tree: false,
                    confirm_checkpoint: false,
                }
            ),
            LocalReply::Done
        );
        assert_eq!(
            desktop::pending_approvals(&home).unwrap(),
            [] as [orbist_engine::desktop::Approval; 0]
        );
        assert_eq!(
            orbist_engine::work::blocked(&home, task).unwrap(),
            [] as [String; 0]
        );

        let late_approve = call(
            &mut home,
            &mut service,
            LocalRequest::Approve {
                approval: approval_id,
                allow: true,
                lifetime: orbist_protocol::local::ApprovalLifetime::Once,
            },
        );
        assert!(
            matches!(late_approve, LocalReply::Refused { .. }),
            "late approval must be refused, got {late_approve:?}"
        );
        let late_answer = call(
            &mut home,
            &mut service,
            LocalRequest::Answer {
                task: task.to_owned(),
                question: "Pick an option?".to_owned(),
                answer: "A".to_owned(),
            },
        );
        assert!(
            matches!(late_answer, LocalReply::Refused { .. }),
            "late answer must be refused, got {late_answer:?}"
        );
    }

    #[test]
    fn checkpoint_stop_returns_typed_reason_without_path_and_confirms() {
        let dir = tempfile::tempdir().unwrap();
        let work_dir = dir.path().join("secret-folder-name");
        std::fs::create_dir_all(&work_dir).unwrap();
        let (mut home, mut service) = open(dir.path());
        let task = "TASK-CP";
        put_run(
            &mut home,
            &make_run(&work_dir, task, desktop::RunState::Working),
        );
        let stop_switch = Arc::new(AtomicBool::new(false));
        service
            .stops
            .insert(task.to_owned(), Arc::clone(&stop_switch));
        let evidence = orbist_fleet::TurnEvidence {
            attempt: orbist_domain::tasks::AttemptId(task.to_owned()),
            objective: "checkpoint test".to_owned(),
            acceptance: Vec::new(),
            provider_session: None,
            completed: vec!["step-1".to_owned()],
            tool_results: Vec::new(),
            artifacts: Vec::new(),
        };
        orbist_fleet::capture(&work_dir, evidence, &mut desktop::Journal(&mut home), 42).unwrap();
        let run = desktop::runs(&home)
            .unwrap()
            .into_iter()
            .find(|r| r.task == task)
            .unwrap();
        let attempt = crate::view::attempt_id(&home, &run).unwrap();

        let request = LocalRequest::StopAttempt {
            task: task.to_owned(),
            attempt: attempt.clone(),
            tree: false,
            confirm_checkpoint: false,
        };
        let first = call(&mut home, &mut service, request.clone());
        assert_eq!(call(&mut home, &mut service, request), first);
        let LocalReply::StopReport(report) = first else {
            panic!("expected typed StopReport for checkpoint prompt, got {first:?}");
        };
        let item = report.tasks.first().unwrap();
        assert_eq!(
            item.reason_code,
            Some(StopReasonCode::CheckpointConfirmRequired)
        );
        assert_eq!(item.outcome, StopOutcomeKind::Failed);
        assert!(
            item.reason
                .as_deref()
                .is_none_or(|r| !r.contains("secret-folder-name")),
            "checkpoint prompt must not leak raw folder path: {:?}",
            item.reason
        );
        assert!(!stop_switch.load(Ordering::SeqCst));

        let second = call(
            &mut home,
            &mut service,
            LocalRequest::StopAttempt {
                task: task.to_owned(),
                attempt,
                tree: false,
                confirm_checkpoint: true,
            },
        );
        assert_eq!(second, LocalReply::Done);
        assert!(stop_switch.load(Ordering::SeqCst));
    }
}
