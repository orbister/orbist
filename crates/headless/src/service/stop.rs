use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use orbist_domain::stop::{
    FleetStopDisposition, FleetWorkerState, attempt_matches, classify_fleet_stop,
};
use orbist_domain::tasks::AttemptRef;
use orbist_engine::{
    desktop::{self, RunState},
    execution,
};
use orbist_fleet::{Coordinator, Liveness};
use orbist_protocol::{
    LocalReply, NodeKey, StopAllReport, StopOutcomeKind, StopTaskReport, Timestamp,
};

use super::{STOPPED, Service, done, now_millis, refused};
use crate::view;

fn device_name(home: &Coordinator, worker: &NodeKey) -> String {
    orbist_trace::skip!("Read-only device name lookup");
    home.member_name(worker)
        .map_or_else(|| worker.0.clone(), str::to_owned)
}

fn stop_fleet_entry(
    home: &mut Coordinator,
    id: &AttemptRef,
    worker: &NodeKey,
    offered: bool,
    tree: bool,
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
        match desktop::fleet::stop(home, id, tree) {
            Ok(()) => true,
            Err(reason) => {
                error = Some(reason);
                false
            }
        }
    } else {
        false
    };
    let disposition = classify_fleet_stop(worker_state, offered, stop_accepted);
    let (outcome, reason) = match disposition {
        FleetStopDisposition::StoppedBeforeStart => (StopOutcomeKind::Stopped, None),
        FleetStopDisposition::StopRequested => (
            StopOutcomeKind::StopRequested,
            Some(format!("Stop requested on {device}")),
        ),
        FleetStopDisposition::DeviceUnreachable => (
            StopOutcomeKind::Failed,
            Some(format!(
                "Device {device} is unreachable; stop queued for reconnect"
            )),
        ),
        FleetStopDisposition::DeviceRevoked => (
            StopOutcomeKind::Failed,
            Some(format!("Device {device} was revoked")),
        ),
        FleetStopDisposition::DeviceUnknown => (
            StopOutcomeKind::Failed,
            Some(format!("Device {device} is unknown")),
        ),
        FleetStopDisposition::Refused => (
            StopOutcomeKind::Failed,
            Some(error.unwrap_or_else(|| format!("Could not stop task on {device}"))),
        ),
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
        reason,
    }
}

pub(super) fn stop_attempt(
    service: &mut Service,
    home: &mut Coordinator,
    task: &str,
    requested_attempt: Option<&str>,
    tree: bool,
    confirm_checkpoint: bool,
) -> LocalReply {
    let fleet = desktop::fleet::live_attempts(home);
    if let Some((id, worker, offered, _)) = fleet.into_iter().find(|(id, ..)| id.task_id.0 == task)
    {
        if let Some(requested) = requested_attempt
            && !attempt_matches(requested, &id.attempt_id.0)
        {
            orbist_trace::event!("run.stop_stale", "task": task, "requested": requested);
            return refused(&"This attempt is no longer running.");
        }
        let report = stop_fleet_entry(home, &id, &worker, offered, tree, now_millis());
        return match report.outcome {
            StopOutcomeKind::Stopped | StopOutcomeKind::StopRequested => LocalReply::Done,
            StopOutcomeKind::Failed => refused(
                &report
                    .reason
                    .unwrap_or_else(|| format!("Could not stop {task}")),
            ),
        };
    }

    let runs = match desktop::runs(home) {
        Ok(runs) => runs,
        Err(error) => return refused(&error),
    };
    let Some(run) = runs.iter().find(|r| r.task == task) else {
        return refused(&"nothing is running");
    };
    if let Some(requested) = requested_attempt {
        let live = view::attempt_id(home, run).unwrap_or_default();
        if !attempt_matches(requested, &live) {
            orbist_trace::event!("run.stop_stale", "task": task, "requested": requested);
            return refused(&"This attempt is no longer running.");
        }
    }
    orbist_trace::event!("run.stop_requested", "task": task, "state": run.state);
    if confirm_checkpoint
        && matches!(
            run.state,
            RunState::Waiting | RunState::WaitingOnUser | RunState::Working
        )
    {
        let checkpoint = match desktop::checkpoint_result(home, run) {
            Ok(summary) => summary,
            Err(error) => return refused(&error),
        };
        if let Some(at) = checkpoint
            && !service.confirm_stop(task, run.started, at)
        {
            return refused(&format!(
                "Stop {task} again to confirm discarding work from checkpoint {at} in {}",
                run.directory.display()
            ));
        }
    }
    let reply = stop_local_run(service, home, task, run.state);
    if tree && matches!(reply, LocalReply::Done) {
        if let Err(error) = desktop::fleet::stop_local_children(home, task) {
            return refused(&error);
        }
        // Also signal any working local descendant tasks only.
        if let Ok(descendants) = desktop::fleet::child_tasks(home, task)
            && !descendants.is_empty()
            && let Ok(runs) = desktop::runs(home)
        {
            for child in runs {
                if child.state == RunState::Working && descendants.contains(&child.task) {
                    let _ = stop_local_run(service, home, &child.task, child.state);
                }
            }
        }
    }
    reply
}

fn stop_local_run(
    service: &mut Service,
    home: &mut Coordinator,
    task: &str,
    state: RunState,
) -> LocalReply {
    orbist_trace::skip!("Caller stop_attempt records the stop transition for this task");
    match state {
        RunState::Working => match service.stops.get(task) {
            Some(stop) => {
                if let Err(error) = execution::request_stop(&mut desktop::Journal(home), task) {
                    return refused(&error);
                }
                stop.store(true, Ordering::SeqCst);
                service.interrupt_approvals(task);
                LocalReply::Done
            }
            None => refused(&"nothing is running"),
        },
        RunState::Waiting | RunState::WaitingOnUser => done(desktop::settle_run(
            home,
            service.setup(),
            task,
            Err(STOPPED.to_owned().into()),
        )),
        _ => refused(&"nothing is running"),
    }
}

pub(super) fn stop_all(service: &mut Service, home: &mut Coordinator) -> LocalReply {
    orbist_trace::event!("run.stop_all_requested");
    let now_ms = now_millis();
    let mut reports = Vec::new();
    let mut seen = BTreeSet::new();

    for (id, worker, offered, _) in desktop::fleet::live_attempts(home) {
        seen.insert(id.task_id.0.clone());
        reports.push(stop_fleet_entry(home, &id, &worker, offered, false, now_ms));
    }

    let runs = match desktop::runs(home) {
        Ok(runs) => runs,
        Err(error) => return refused(&error),
    };
    for run in runs {
        if !matches!(
            run.state,
            RunState::Working | RunState::Waiting | RunState::WaitingOnUser
        ) || !seen.insert(run.task.clone())
        {
            continue;
        }
        let attempt = view::attempt_id(home, &run);
        let report = match run.state {
            RunState::Working => match service.stops.get(&run.task) {
                Some(stop) => match execution::request_stop(&mut desktop::Journal(home), &run.task)
                {
                    Ok(()) => {
                        stop.store(true, Ordering::SeqCst);
                        service.interrupt_approvals(&run.task);
                        orbist_trace::event!("run.stop_requested", "task": &run.task, "state": run.state);
                        StopTaskReport {
                            task: run.task,
                            attempt,
                            device: None,
                            outcome: StopOutcomeKind::StopRequested,
                            reason: Some("Stopping".to_owned()),
                        }
                    }
                    Err(error) => StopTaskReport {
                        task: run.task,
                        attempt,
                        device: None,
                        outcome: StopOutcomeKind::Failed,
                        reason: Some(error.to_string()),
                    },
                },
                None => StopTaskReport {
                    task: run.task,
                    attempt,
                    device: None,
                    outcome: StopOutcomeKind::Failed,
                    reason: Some("No active process handle".to_owned()),
                },
            },
            RunState::Waiting | RunState::WaitingOnUser => {
                match desktop::settle_run(
                    home,
                    service.setup(),
                    &run.task,
                    Err(STOPPED.to_owned().into()),
                ) {
                    Ok(()) => StopTaskReport {
                        task: run.task,
                        attempt,
                        device: None,
                        outcome: StopOutcomeKind::Stopped,
                        reason: None,
                    },
                    Err(error) => StopTaskReport {
                        task: run.task,
                        attempt,
                        device: None,
                        outcome: StopOutcomeKind::Failed,
                        reason: Some(error.to_string()),
                    },
                }
            }
            _ => continue,
        };
        reports.push(report);
    }

    LocalReply::StopReport(StopAllReport { tasks: reports })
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
        DeviceKey, LocalReply, LocalRequest, NodeKey, PeerIdentity, Role, StopOutcomeKind,
        TailnetId, Timestamp,
        workload::{Order, Poll, Profile},
    };
    use orbist_store::{Change, Record, Scope};

    use crate::service::tests::{call, open};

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
            capacity: 2,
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
        home.dispatch_order(order_for(offline_task, "1", &offline_node), &[])
            .unwrap();
        // Real sync delivers FLEET-OFF while dark-box is reachable, then dark-box goes silent.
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
        // Real sync delivers FLEET-ON and marks it offered.
        sync_worker(&mut home, &home_net, &online_net, &mut online_dev, now_ms).await;
        // Dispatch FLEET-QUEUED after last sync so it stays unoffered.
        home.dispatch_order(order_for(queued_task, "1", &online_node), &[])
            .unwrap();

        // Add a running local task with a live stop switch.
        let local_run = desktop::Run {
            task: local_task.to_owned(),
            state: desktop::RunState::Working,
            detail: String::new(),
            account: "acct".to_owned(),
            provider: "claude".to_owned(),
            directory: dir.path().to_path_buf(),
            started: 123,
            ended: 0,
        };
        home.replace_phone(
            "seed",
            &[Change::Put(Record {
                scope: Scope::Engine,
                key: format!("desktop/run/{local_task}"),
                updated_at: 0,
                value: serde_json::to_value(&local_run).unwrap(),
            })],
        )
        .unwrap();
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
        assert_eq!(find(online_task).outcome, StopOutcomeKind::StopRequested);
        assert_eq!(find(online_task).device.as_deref(), Some("online-box"));

        let offline_report = find(offline_task);
        assert_eq!(offline_report.outcome, StopOutcomeKind::Failed);
        assert_eq!(offline_report.device.as_deref(), Some("dark-box"));
        let reason = offline_report.reason.as_deref().unwrap_or_default();
        assert!(
            reason.contains("dark-box") && reason.contains("unreachable"),
            "unreachable device reason must name device and explain why: {reason}"
        );
        // Stop order is STILL queued on coordinator for when dark-box reconnects.
        assert!(
            home.assignment(&AttemptRef {
                task_id: TaskId(offline_task.to_owned()),
                attempt_id: AttemptId("1".to_owned()),
            })
            .and_then(|a| a.execution.as_ref())
            .is_some_and(|exec| exec.stop_requested)
        );

        let local_report = find(local_task);
        assert_eq!(local_report.outcome, StopOutcomeKind::StopRequested);
        assert!(stop_switch.load(Ordering::SeqCst));
    }
}
