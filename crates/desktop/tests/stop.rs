#![cfg(unix)]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

mod common;

use std::{
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    os::unix::fs::PermissionsExt,
    path::Path,
    rc::Rc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use common::served::Served;
use common::{assert_seen, click, open_with, overlay, press, primary_key, seen, tab_to};
use gpui::{TestAppContext, VisualTestContext, px, size};
use orbist_desktop::{
    fixture::FixtureWorkspace,
    flows::Scale,
    keys::labelled,
    live::{Home, LiveWorkspace},
    locale,
    model::{CrewState, FirstMate, Quota, Workspace},
    search::search,
    session::Stage,
    sources::SettingsSources,
};
use orbist_domain::tasks::{AttemptId, AttemptRef, TaskId};
use orbist_engine::{desktop, execution::Programs};
use orbist_fleet::Device;
use orbist_net::{MemoryNetwork, Transport as _};
use orbist_protocol::{
    DeviceKey, NodeKey, PeerIdentity, Role, TailnetId, Timestamp,
    workload::{Order, Poll, Profile},
};

fn pid_alive(pid: i32) -> bool {
    #[cfg(target_os = "linux")]
    {
        fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|text| text.rsplit_once(')').map(|(_, rest)| rest.to_owned()))
            .and_then(|rest| rest.split_whitespace().next().map(str::to_owned))
            .is_some_and(|state| state != "Z")
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}

/// Data-only fixture workspace. Never fakes `stop_task`, `stop_all`, `resume_all`,
/// `continue_task`, `task_attempt`, or `task_stop_requested`.
struct StopWorkspace {
    inner: FixtureWorkspace,
    mates: Vec<FirstMate>,
    stop_hold: bool,
    remote: bool,
    checkpoint_tasks: Vec<String>,
    remote_tasks: Vec<(String, String)>,
}

impl StopWorkspace {
    fn new(inner: FixtureWorkspace) -> Self {
        let mates = inner.first_mates().to_vec();
        Self {
            inner,
            mates,
            stop_hold: false,
            remote: false,
            checkpoint_tasks: Vec::new(),
            remote_tasks: Vec::new(),
        }
    }

    fn idle() -> Self {
        let inner = FixtureWorkspace::sample();
        let mut mates = inner.first_mates().to_vec();
        for mate in &mut mates {
            mate.crew.clear();
        }
        Self {
            inner,
            mates,
            stop_hold: false,
            remote: false,
            checkpoint_tasks: Vec::new(),
            remote_tasks: Vec::new(),
        }
    }

    fn with_only_state(state: CrewState) -> Self {
        let inner = FixtureWorkspace::sample();
        let mut mates = inner.first_mates().to_vec();
        for mate in &mut mates {
            for crew in &mut mate.crew {
                crew.state = state;
            }
        }
        Self {
            inner,
            mates,
            stop_hold: false,
            remote: false,
            checkpoint_tasks: Vec::new(),
            remote_tasks: Vec::new(),
        }
    }

    fn with_hold(mut self) -> Self {
        self.stop_hold = true;
        self
    }

    fn as_remote(mut self) -> Self {
        self.remote = true;
        self
    }

    fn with_checkpoint(mut self, task: &str) -> Self {
        self.checkpoint_tasks.push(task.to_owned());
        self
    }

    fn with_remote(mut self, task: &str, device: &str) -> Self {
        self.remote_tasks.push((task.to_owned(), device.to_owned()));
        self
    }
}

impl Workspace for StopWorkspace {
    fn first_mates(&self) -> &[FirstMate] {
        &self.mates
    }

    fn quotas(&self) -> &[Quota] {
        self.inner.quotas()
    }

    fn computer(&self) -> &str {
        self.inner.computer()
    }

    fn needs_first_run(&self) -> bool {
        false
    }

    fn sources(&self) -> &dyn SettingsSources {
        self.inner.sources()
    }

    fn stop_held(&self) -> bool {
        self.stop_hold
    }

    fn is_remote(&self) -> bool {
        self.remote
    }

    fn task_has_checkpoint(&self, task: &str) -> bool {
        self.checkpoint_tasks.iter().any(|t| t == task)
    }

    fn task_device(&self, task: &str) -> Option<&str> {
        self.remote_tasks
            .iter()
            .find(|(t, _)| t == task)
            .map(|(_, d)| d.as_str())
    }
}

fn sleep_bin() -> &'static str {
    for candidate in ["/usr/bin/sleep", "/bin/sleep"] {
        if Path::new(candidate).exists() {
            return candidate;
        }
    }
    "sleep"
}

fn write_hanging_agent(folder: &Path, pid_dir: &Path) {
    fs::create_dir_all(pid_dir).expect("pid dir");
    let bin = folder.join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let program = bin.join("claude");
    let script = format!(
        r#"#!/bin/sh
[ "$1" = --version ] && echo 9.9 && exit 0
[ "$*" = 'auth status --json' ] && echo '{{"loggedIn":true}}' && exit 0
echo $$ > '{pids}/'$$.pid
'{sleep}' 60 &
echo $! > '{pids}/'$$.child
printf 'kept' > '{pids}/'$$.work
read line
echo '{{"type":"system","subtype":"init","session_id":"stop-live","model":"test-model"}}'
'{sleep}' 60
"#,
        pids = pid_dir.display(),
        sleep = sleep_bin(),
    );
    fs::write(&program, script).expect("fake agent");
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("executable");
}

fn open_served(folder: &Path) -> Served {
    let path = format!("{}:/usr/bin:/bin", folder.join("bin").display());
    Served::new(folder, Programs::confined(path, folder))
}

fn read_pids(dir: &Path, ext: &str, expected: usize) -> Vec<i32> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let mut found = Vec::new();
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some(ext)
                    && let Ok(raw) = fs::read_to_string(&path)
                    && let Ok(num) = raw.trim().parse::<i32>()
                    && num > 0
                {
                    found.push(num);
                }
            }
        }
        if found.len() >= expected {
            return found;
        }
        assert!(
            Instant::now() < deadline,
            "expected {expected} *.{ext} files in {}, found {}",
            dir.display(),
            found.len()
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn wait_gone(pids: &[i32], patience: Duration) {
    let deadline = Instant::now() + patience;
    while Instant::now() < deadline {
        if pids.iter().all(|&pid| !pid_alive(pid)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    for &pid in pids {
        assert!(!pid_alive(pid), "process {pid} must exit after Stop");
    }
}

fn refresh_live(
    shell: &gpui::Entity<orbist_desktop::ui::Shell>,
    home: &Rc<Home>,
    cx: &mut VisualTestContext,
) {
    home.settle();
    let workspace = Rc::new(LiveWorkspace::new(Rc::clone(home)));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.replace_workspace(workspace, window, cx);
        });
    });
}

fn wait_live(
    shell: &gpui::Entity<orbist_desktop::ui::Shell>,
    home: &Rc<Home>,
    cx: &mut VisualTestContext,
    pred: impl Fn(&LiveWorkspace) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        refresh_live(shell, home, cx);
        let ws = LiveWorkspace::new(Rc::clone(home));
        if pred(&ws) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for live state"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn open_record(
    shell: &gpui::Entity<orbist_desktop::ui::Shell>,
    cx: &mut VisualTestContext,
    key: &str,
) {
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_stage(Stage::Record(key.to_owned()), window, cx);
        });
    });
}

fn select_crewmate_with_label(
    shell: &gpui::Entity<orbist_desktop::ui::Shell>,
    cx: &mut VisualTestContext,
    label: &str,
) {
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.dismiss(window, cx);
        });
    });
    for _ in 0..10 {
        press(cx, "alt-right");
        if seen(cx, label) {
            return;
        }
    }
    assert_seen(cx, &[label]);
}

#[gpui::test]
fn live_stop_from_summary_and_record_kills_real_provider_process_group(cx: &mut TestAppContext) {
    locale::choose("English");
    let folder = tempfile::tempdir().expect("tempdir");
    let pids_dir = folder.path().join("pids");
    write_hanging_agent(folder.path(), &pids_dir);
    let served = open_served(folder.path());
    let home = Rc::clone(&served);
    let (shell, cx) = open_with(cx, Rc::new(LiveWorkspace::new(Rc::clone(&home))));

    let ws = LiveWorkspace::new(Rc::clone(&home));
    assert!(ws.ask("global", "Long summary task"));
    wait_live(&shell, &home, cx, |w| {
        w.first_mates()
            .iter()
            .flat_map(|m| &m.crew)
            .any(|c| c.state == CrewState::Working)
    });
    let crew = LiveWorkspace::new(Rc::clone(&home))
        .first_mates()
        .iter()
        .flat_map(|m| &m.crew)
        .find(|c| c.state == CrewState::Working)
        .unwrap()
        .clone();
    let provider_pids = read_pids(&pids_dir, "pid", 1);
    let child_pids = read_pids(&pids_dir, "child", 1);
    let stop_label = format!("Stop {}", crew.title);
    let stopping_label = format!("Stop requested · {}", crew.title);
    let continue_label = format!("Continue {}", crew.title);

    select_crewmate_with_label(&shell, cx, &stop_label);
    tab_to(cx, &stop_label);
    press(cx, "enter");
    assert_seen(cx, &[stopping_label.as_str()]);

    wait_gone(&provider_pids, Duration::from_secs(10));
    wait_gone(&child_pids, Duration::from_secs(10));
    wait_live(&shell, &home, cx, |w| w.task_stopped(&crew.key));
    assert_seen(cx, &["Stopped", continue_label.as_str()]);

    // Also stop a second real provider task directly from the task record footer.
    let pids_dir2 = folder.path().join("pids2");
    write_hanging_agent(folder.path(), &pids_dir2);
    let ws2 = LiveWorkspace::new(Rc::clone(&home));
    assert!(ws2.ask("global", "Long record task"));
    wait_live(&shell, &home, cx, |w| {
        w.first_mates()
            .iter()
            .flat_map(|m| &m.crew)
            .any(|c| c.key != crew.key && c.state == CrewState::Working)
    });
    let crew2 = LiveWorkspace::new(Rc::clone(&home))
        .first_mates()
        .iter()
        .flat_map(|m| &m.crew)
        .find(|c| c.key != crew.key && c.state == CrewState::Working)
        .unwrap()
        .clone();
    let provider_pids2 = read_pids(&pids_dir2, "pid", 1);
    let child_pids2 = read_pids(&pids_dir2, "child", 1);
    let stop_label2 = format!("Stop {}", crew2.title);
    let continue_label2 = format!("Continue {}", crew2.title);

    open_record(&shell, cx, &crew2.key);
    assert_seen(cx, &[stop_label2.as_str()]);
    tab_to(cx, &stop_label2);
    press(cx, "enter");
    wait_gone(&provider_pids2, Duration::from_secs(10));
    wait_gone(&child_pids2, Duration::from_secs(10));
    wait_live(&shell, &home, cx, |w| w.task_stopped(&crew2.key));
    assert_seen(cx, &["Stopped", continue_label2.as_str()]);
}

#[gpui::test]
fn live_stop_all_stops_two_tasks_holds_work_across_restart_until_resume(cx: &mut TestAppContext) {
    locale::choose("English");
    let folder = tempfile::tempdir().expect("tempdir");
    let pids_dir = folder.path().join("pids");
    write_hanging_agent(folder.path(), &pids_dir);
    let served = open_served(folder.path());
    let home = Rc::clone(&served);
    let (shell, cx) = open_with(cx, Rc::new(LiveWorkspace::new(Rc::clone(&home))));

    let ws = LiveWorkspace::new(Rc::clone(&home));
    assert!(ws.ask("global", "First live task"));
    assert!(ws.ask("global", "Second live task"));
    wait_live(&shell, &home, cx, |w| {
        w.first_mates()
            .iter()
            .flat_map(|m| &m.crew)
            .filter(|c| c.state == CrewState::Working)
            .count()
            >= 2
    });
    let provider_pids = read_pids(&pids_dir, "pid", 2);
    let child_pids = read_pids(&pids_dir, "child", 2);

    press(cx, &primary_key("k"));
    click(cx, "Stop all crewmates");
    assert_seen(
        cx,
        &[
            "Stop all",
            "Work so far is kept.",
            "New work waits until you resume.",
        ],
    );
    click(cx, "Stop all");

    wait_gone(&provider_pids, Duration::from_secs(10));
    wait_gone(&child_pids, Duration::from_secs(10));
    wait_live(&shell, &home, cx, Workspace::stop_held);
    assert_seen(cx, &["All work held after Stop all", "Resume work"]);

    // Queue a new task while held: it MUST remain queued (never start automatically).
    let ws_held = LiveWorkspace::new(Rc::clone(&home));
    assert!(ws_held.ask("global", "Queued while held"));
    wait_live(&shell, &home, cx, |w| {
        w.first_mates()
            .iter()
            .flat_map(|m| &m.crew)
            .any(|c| c.state == CrewState::Queued)
    });

    // Restart the real service right after Stop all: emergency hold MUST persist!
    drop(home);
    drop(served);
    let served2 = open_served(folder.path());
    let home2 = Rc::clone(&served2);
    refresh_live(&shell, &home2, cx);
    assert_seen(cx, &["All work held after Stop all", "Resume work"]);

    // Stop the queued task directly from its record button while held.
    let queued = LiveWorkspace::new(Rc::clone(&home2))
        .first_mates()
        .iter()
        .flat_map(|m| &m.crew)
        .find(|c| c.state == CrewState::Queued)
        .unwrap()
        .clone();
    let queued_stop = format!("Stop {}", queued.title);
    open_record(&shell, cx, &queued.key);
    assert_seen(cx, &[queued_stop.as_str()]);
    click(cx, &queued_stop);
    wait_live(&shell, &home2, cx, |w| w.task_stopped(&queued.key));

    // Press Resume work to clear the emergency hold.
    click(cx, "Resume work");
    wait_live(&shell, &home2, cx, |w| !w.stop_held());
    assert!(!seen(cx, "All work held after Stop all"));
}

#[gpui::test]
fn live_stop_parent_with_offline_paired_child_reports_device_and_delivers_on_reconnect(
    cx: &mut TestAppContext,
) {
    locale::choose("English");
    let folder = tempfile::tempdir().expect("tempdir");
    let pids_dir = folder.path().join("pids");
    write_hanging_agent(folder.path(), &pids_dir);
    let served = open_served(folder.path());
    let home = Rc::clone(&served);
    let (shell, cx) = open_with(cx, Rc::new(LiveWorkspace::new(Rc::clone(&home))));

    let ws = LiveWorkspace::new(Rc::clone(&home));
    assert!(ws.ask("global", "Parent with remote child"));
    wait_live(&shell, &home, cx, |w| {
        w.first_mates()
            .iter()
            .flat_map(|m| &m.crew)
            .any(|c| c.state == CrewState::Working)
    });
    let parent = LiveWorkspace::new(Rc::clone(&home))
        .first_mates()
        .iter()
        .flat_map(|m| &m.crew)
        .find(|c| c.state == CrewState::Working)
        .unwrap()
        .clone();
    let parent_pids = read_pids(&pids_dir, "pid", 1);
    let parent_key = parent.key.clone();

    // Seed a real paired worker device that receives a child order while online, then goes offline.
    let rt = std::sync::Arc::new(
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap(),
    );
    let stale_ms = u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap_or(0)
    .saturating_sub(60_000);
    let now_ms = stale_ms.saturating_add(60_000);
    let worker_key = NodeKey("node-dark-box".to_owned());
    let child_id = AttemptRef {
        task_id: TaskId("CHILD-REMOTE".to_owned()),
        attempt_id: AttemptId("1".to_owned()),
    };
    let child_id_seed = child_id.clone();
    let child_id_reconnect = child_id.clone();
    let worker_key_seed = worker_key.clone();
    let worker_key_reconnect = worker_key.clone();
    let parent_key_reconnect = parent_key.clone();
    let parent_key_seed = parent_key.clone();
    let rt_seed = std::sync::Arc::clone(&rt);
    let peer_slot = std::sync::Arc::new(std::sync::Mutex::new(None));
    let peer_slot_seed = std::sync::Arc::clone(&peer_slot);
    served.seed(move |coord| {
        rt_seed.block_on(async move {
            let network = MemoryNetwork::new();
            let home_net = network.bind(
                coord.identity().clone(),
                SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            );
            let worker_net = network.bind(
                PeerIdentity {
                    node_key: worker_key_seed.clone(),
                    tailnet_id: TailnetId("local".to_owned()),
                    device_name: "dark-box".to_owned(),
                },
                SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9),
            );
            let mut dev = Device::new(DeviceKey::generate().unwrap(), Role::Worker);
            let offer = coord
                .issue_offer("dark-box", Role::Worker, Timestamp(stale_ms + 120_000))
                .unwrap();
            dev.accept_offer(offer);
            let profile = Profile {
                project: 1,
                repository: "repo".to_owned(),
                revision: 1,
                driver: "claude".to_owned(),
                account: "acct".to_owned(),
                grants: vec!["read".to_owned()],
            };
            let poll = Poll {
                generation: 0,
                profiles: vec![profile.clone()],
                observed_ms: stale_ms,
                capacity: 2,
                event: None,
                transfer: None,
            };
            let serve = async {
                let mut conn = home_net.accept().await.unwrap();
                drop(orbist_fleet::serve(coord, &mut conn, Timestamp(stale_ms)).await);
            };
            let sync = async {
                let _ = dev.sync_work(&worker_net, Some(&poll)).await.unwrap();
            };
            tokio::join!(serve, sync);

            desktop::fleet::delegate(coord, &parent_key_seed, "CHILD-REMOTE", "deliver").unwrap();
            coord
                .dispatch_order(
                    Order {
                        limits: None,
                        attempt: child_id_seed,
                        origin: parent_key_seed,
                        worker: worker_key_seed,
                        profile: profile.clone(),
                        prompt: "remote work".to_owned(),
                        instructions: Vec::new(),
                        handoff: None,
                    },
                    &[],
                )
                .unwrap();
            let serve2 = async {
                let mut conn = home_net.accept().await.unwrap();
                drop(orbist_fleet::serve(coord, &mut conn, Timestamp(stale_ms)).await);
            };
            let sync2 = async {
                let _ = dev.sync_work(&worker_net, Some(&poll)).await.unwrap();
            };
            tokio::join!(serve2, sync2);
            *peer_slot_seed.lock().unwrap() = Some((home_net, worker_net, dev, profile));
        })
    });

    wait_live(&shell, &home, cx, |w| {
        w.task_pending_children(&parent.key) == 1
    });
    open_record(&shell, cx, &parent.key);
    let stop_label = format!("Stop {}", parent.title);
    click(cx, &stop_label);
    assert_seen(cx, &["Stop 2 tasks?"]);
    click(cx, "Stop 2 tasks");

    wait_gone(&parent_pids, Duration::from_secs(10));
    assert_seen(cx, &["dark-box"]);
    // Reconnect dark-box, sync work, verify stop delivered, send Cancelled, and verify final.
    let (delivered_stops, is_final) = served.seed(move |coord| {
        rt.block_on(async move {
            let (home_net, worker_net, mut dev, profile) =
                peer_slot.lock().unwrap().take().expect("seeded worker");
            let poll = Poll {
                generation: 0,
                profiles: vec![profile.clone()],
                observed_ms: now_ms,
                capacity: 2,
                event: None,
                transfer: None,
            };
            let mut stops = Vec::new();
            {
                let serve = async {
                    let mut conn = home_net.accept().await.unwrap();
                    drop(orbist_fleet::serve(coord, &mut conn, Timestamp(now_ms)).await);
                };
                let sync = async {
                    if let Some(batch) = dev.sync_work(&worker_net, Some(&poll)).await.unwrap() {
                        stops = batch.stops;
                    }
                };
                tokio::join!(serve, sync);
            }
            let cancel_poll = Poll {
                generation: 0,
                profiles: vec![profile],
                observed_ms: now_ms,
                capacity: 2,
                event: Some(orbist_protocol::workload::Event {
                    report: orbist_protocol::workload::Report {
                        scope: orbist_protocol::workload::RunScope {
                            origin: parent_key_reconnect,
                            task: child_id_reconnect.task_id.0.clone(),
                            run: child_id_reconnect.attempt_id.0.clone(),
                            worker: worker_key_reconnect.0,
                        },
                        sequence: 1,
                        status: orbist_protocol::workload::Status::Cancelled,
                        summary: "cancelled".to_owned(),
                    },
                    started: None,
                    tokens: 0,
                }),
                transfer: None,
            };
            let serve_cancel = async {
                let mut conn = home_net.accept().await.unwrap();
                drop(orbist_fleet::serve(coord, &mut conn, Timestamp(now_ms)).await);
            };
            let sync_cancel = async {
                let _ = dev
                    .sync_work(&worker_net, Some(&cancel_poll))
                    .await
                    .unwrap();
            };
            tokio::join!(serve_cancel, sync_cancel);
            let final_state = coord
                .assignment(&child_id_reconnect)
                .is_some_and(|a| a.state.is_final());
            (stops, final_state)
        })
    });
    assert!(
        delivered_stops.contains(&child_id),
        "reconnected dark-box must receive stop order, got {delivered_stops:?}"
    );
    assert!(
        is_final,
        "assignment must become final once reconnected worker reports cancellation"
    );
}

#[gpui::test]
fn every_search_entry_acts_or_is_explicitly_refused(cx: &mut TestAppContext) {
    locale::choose("English");
    let (shell, cx) = open_with(cx, Rc::new(StopWorkspace::new(FixtureWorkspace::sample())));
    cx.simulate_resize(size(px(1440.0), px(900.0)));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.activate("orbist", window, cx);
        });
    });
    let entries: Vec<_> = search(&FixtureWorkspace::sample(), "orbist", "")
        .into_iter()
        .flat_map(|group| group.entries)
        .collect();
    assert_ne!(entries, [] as [orbist_desktop::search::SearchEntry; 0]);
    for entry in entries {
        if entry.refused.is_some() {
            continue;
        }
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.dismiss(window, cx);
                shell.activate("orbist", window, cx);
            });
        });
        press(cx, &primary_key("k"));
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.search_for(&entry.title, window, cx);
            });
        });
        let before_overlay = overlay(&shell, cx);
        let before_stage = shell.read_with(cx, |shell, _| shell.session().stage().clone());
        let before_active = shell.read_with(cx, |shell, _| shell.session().active().to_owned());
        if entry.title == "Stop all crewmates" {
            click(cx, "Stop all crewmates");
            assert_seen(cx, &["Stop all"]);
            press(cx, "escape");
            continue;
        }
        let label = match &entry.keycap {
            Some(keys) => labelled(&entry.title, keys),
            None => entry.title.clone(),
        };
        click(cx, &label);
        let after_overlay = overlay(&shell, cx);
        let after_stage = shell.read_with(cx, |shell, _| shell.session().stage().clone());
        let after_active = shell.read_with(cx, |shell, _| shell.session().active().to_owned());
        assert!(
            after_overlay != before_overlay
                || after_stage != before_stage
                || after_active != before_active,
            "search entry {:?} was a silent no-op",
            entry.title
        );
        press(cx, "escape");
    }
}

#[gpui::test]
fn stop_all_stays_listed_with_nothing_is_running_when_idle(cx: &mut TestAppContext) {
    locale::choose("English");
    let (_shell, cx) = open_with(cx, Rc::new(StopWorkspace::idle()));
    press(cx, &primary_key("k"));
    assert_seen(cx, &["Stop all crewmates, Nothing is running"]);
}

#[gpui::test]
fn stop_all_is_enabled_for_queued_blocked_and_asking_tasks_only(cx: &mut TestAppContext) {
    locale::choose("English");
    for state in [CrewState::Queued, CrewState::Blocked, CrewState::Asking] {
        let ws = StopWorkspace::with_only_state(state);
        let groups = search(&ws, "global", "Stop all");
        let entry = groups
            .into_iter()
            .flat_map(|g| g.entries)
            .find(|e| e.title == "Stop all crewmates")
            .expect("Stop all entry present");
        assert!(
            entry.refused.is_none(),
            "Stop all must be enabled when only {state:?} tasks exist, got {:?}",
            entry.refused
        );
        let (_shell, cx) = open_with(cx, Rc::new(ws));
        press(cx, &primary_key("k"));
        assert!(!seen(cx, "Stop all crewmates, Nothing is running"));
        click(cx, "Stop all crewmates");
        assert_seen(cx, &["Stop all"]);
        press(cx, "escape");
    }
}

#[gpui::test]
fn stop_all_only_claims_work_is_kept_when_true(cx: &mut TestAppContext) {
    locale::choose("English");
    let (_shell_safe, cx_safe) =
        open_with(cx, Rc::new(StopWorkspace::new(FixtureWorkspace::sample())));
    press(cx_safe, &primary_key("k"));
    click(cx_safe, "Stop all crewmates");
    assert_seen(cx_safe, &["Work so far is kept."]);

    let (_shell_cp, cx_cp) = open_with(
        cx,
        Rc::new(StopWorkspace::new(FixtureWorkspace::sample()).with_checkpoint("ORB-26")),
    );
    press(cx_cp, &primary_key("k"));
    click(cx_cp, "Stop all crewmates");
    assert!(!seen(cx_cp, "Work so far is kept."));
    assert_seen(
        cx_cp,
        &["Checkpointed work may be discarded and remote tasks stay running until confirmed."],
    );

    let (_shell_remote, cx_remote) = open_with(
        cx,
        Rc::new(StopWorkspace::new(FixtureWorkspace::sample()).with_remote("ORB-26", "dark-box")),
    );
    press(cx_remote, &primary_key("k"));
    click(cx_remote, "Stop all crewmates");
    assert!(!seen(cx_remote, "Work so far is kept."));
}

fn bounds_check(
    cx: &mut VisualTestContext,
    viewport: (f32, f32),
    what: &str,
    labels: &[&str],
) -> Vec<String> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let slack = px(1.0);
    let view_right = px(viewport.0) + slack;
    let view_bottom = px(viewport.1) + slack;
    let mut found = Vec::new();
    let mut problems = Vec::new();
    for label in labels {
        let selector: &'static str = Box::leak((*label).to_owned().into_boxed_str());
        let Some(bounds) = cx.debug_bounds(selector) else {
            problems.push(format!("{what}: missing bounds for {label:?}"));
            continue;
        };
        if bounds.left() < -slack
            || bounds.top() < -slack
            || bounds.right() > view_right
            || bounds.bottom() > view_bottom
        {
            problems.push(format!("{what}: {label:?} leaves viewport {bounds:?}"));
        }
        found.push((*label, bounds));
    }
    for i in 0..found.len() {
        for j in (i + 1)..found.len() {
            let (la, ba) = found[i];
            let (lb, bb) = found[j];
            let overlaps = ba.left() + slack < bb.right()
                && bb.left() + slack < ba.right()
                && ba.top() + slack < bb.bottom()
                && bb.top() + slack < ba.bottom();
            if overlaps {
                problems.push(format!("{what}: {la:?} overlaps {lb:?}"));
            }
        }
    }
    problems
}

#[gpui::test]
fn stop_ui_stays_contained_at_100_and_150_in_en_de_ar(cx: &mut TestAppContext) {
    let sample = FixtureWorkspace::sample();
    let crew = sample
        .first_mates()
        .iter()
        .flat_map(|m| &m.crew)
        .find(|c| c.key == "ORB-26")
        .unwrap()
        .clone();
    let (shell, cx) = open_with(cx, Rc::new(StopWorkspace::new(sample)));
    let mut problems = Vec::new();
    for language in ["English", "Deutsch", "العربية"] {
        locale::choose(language);
        let stop_all_entry = locale::shown("Stop all crewmates");
        let stop_all_confirm = locale::shown("Stop all");
        let cancel = locale::shown("Cancel");
        let drop_task = locale::shown("Drop task");
        let title_str = crew.title.as_str();
        let stop_title = locale::fill(locale::shown("Stop {key}"), &[("key", &title_str)]);
        for scale in [Scale::Percent(100), Scale::Percent(150)] {
            cx.update(|window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.set_scale(scale, window, cx);
                });
            });
            for (width, height) in [(1440.0, 900.0), (1000.0, 700.0)] {
                cx.simulate_resize(size(px(width), px(height)));
                // Check crew summary Stop button containment.
                cx.update(|window, cx| {
                    shell.update(cx, |shell, cx| {
                        shell.activate("orbist", window, cx);
                        shell.dismiss(window, cx);
                    });
                });
                select_crewmate_with_label(&shell, cx, stop_title.as_str());
                problems.extend(bounds_check(
                    cx,
                    (width, height),
                    &format!("summary {language} {scale:?} {width}x{height}"),
                    &[stop_title.as_str()],
                ));
                // Check task record Stop button containment.
                open_record(&shell, cx, "ORB-26");
                problems.extend(bounds_check(
                    cx,
                    (width, height),
                    &format!("record {language} {scale:?} {width}x{height}"),
                    &[drop_task, stop_title.as_str()],
                ));
                // Check Stop all confirmation dialog containment.
                press(cx, &primary_key("k"));
                click(cx, stop_all_entry);
                problems.extend(bounds_check(
                    cx,
                    (width, height),
                    &format!("stop-all-confirm {language} {scale:?} {width}x{height}"),
                    &[cancel, stop_all_confirm],
                ));
                press(cx, "escape");
            }
        }
    }
    locale::choose("English");
    assert!(problems.is_empty(), "{problems:#?}");
}

#[gpui::test]
fn hold_banner_and_report_stay_contained_at_100_and_150_in_en_de_ar(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().expect("tempdir");
    let pids_dir = folder.path().join("pids");
    write_hanging_agent(folder.path(), &pids_dir);
    let served = open_served(folder.path());
    let home = Rc::clone(&served);
    let (shell, cx) = open_with(cx, Rc::new(LiveWorkspace::new(Rc::clone(&home))));
    let ws = LiveWorkspace::new(Rc::clone(&home));
    assert!(ws.ask("global", "Contained hold task"));
    wait_live(&shell, &home, cx, |w| {
        w.first_mates()
            .iter()
            .flat_map(|m| &m.crew)
            .any(|c| c.state == CrewState::Working)
    });
    let _ = read_pids(&pids_dir, "pid", 1);
    press(cx, &primary_key("k"));
    click(cx, "Stop all crewmates");
    click(cx, "Stop all");
    wait_live(&shell, &home, cx, Workspace::stop_held);

    let mut problems = Vec::new();
    for language in ["English", "Deutsch", "العربية"] {
        locale::choose(language);
        let dismiss = locale::shown("Dismiss");
        let resume = locale::shown("Resume work");
        for scale in [Scale::Percent(100), Scale::Percent(150)] {
            cx.update(|window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.set_scale(scale, window, cx);
                });
            });
            for (width, height) in [(1440.0, 900.0), (1000.0, 700.0)] {
                cx.simulate_resize(size(px(width), px(height)));
                problems.extend(bounds_check(
                    cx,
                    (width, height),
                    &format!("stop-all-report {language} {scale:?} {width}x{height}"),
                    &[resume, dismiss],
                ));
            }
        }
    }
    locale::choose("English");
    assert!(problems.is_empty(), "{problems:#?}");
}

#[gpui::test]
fn paired_desktop_hold_banner_shows_where_to_resume_instead_of_failing_button(
    cx: &mut TestAppContext,
) {
    locale::choose("English");
    let ws = StopWorkspace::new(FixtureWorkspace::sample())
        .with_hold()
        .as_remote();
    let (_shell, cx) = open_with(cx, Rc::new(ws));
    assert_seen(
        cx,
        &[
            "All work held after Stop all",
            "Resume work on the home computer.",
        ],
    );
    assert!(!seen(cx, "Resume work"));
}

#[gpui::test]
fn live_checkpoint_confirm_stop_and_keep_running(cx: &mut TestAppContext) {
    locale::choose("English");
    let folder = tempfile::tempdir().expect("tempdir");
    let pids_dir = folder.path().join("pids");
    write_hanging_agent(folder.path(), &pids_dir);
    let served = open_served(folder.path());
    let home = Rc::clone(&served);
    let (shell, cx) = open_with(cx, Rc::new(LiveWorkspace::new(Rc::clone(&home))));
    let ws = LiveWorkspace::new(Rc::clone(&home));
    assert!(ws.ask("global", "Checkpoint task"));
    wait_live(&shell, &home, cx, |w| {
        w.first_mates()
            .iter()
            .flat_map(|m| &m.crew)
            .any(|c| c.state == CrewState::Working)
    });
    let task = LiveWorkspace::new(Rc::clone(&home))
        .first_mates()
        .iter()
        .flat_map(|m| &m.crew)
        .find(|c| c.state == CrewState::Working)
        .unwrap()
        .clone();
    let pids = read_pids(&pids_dir, "pid", 1);
    let task_key = task.key.clone();
    let cp_dir = folder.path().join("checkpoint-work-dir");
    std::fs::create_dir_all(&cp_dir).unwrap();
    served.seed(move |coord| {
        let evidence = orbist_fleet::TurnEvidence {
            attempt: AttemptId(task_key),
            objective: "checkpoint test".to_owned(),
            acceptance: Vec::new(),
            provider_session: None,
            completed: vec!["step-1".to_owned()],
            tool_results: Vec::new(),
            artifacts: Vec::new(),
        };
        orbist_fleet::capture(&cp_dir, evidence, &mut desktop::Journal(coord), 42).unwrap();
    });
    refresh_live(&shell, &home, cx);

    open_record(&shell, cx, &task.key);
    let stop_label = format!("Stop {}", task.title);
    click(cx, &stop_label);
    assert_seen(
        cx,
        &[
            "Stop again to confirm discarding checkpointed work.",
            "Keep running",
        ],
    );
    assert!(!seen(cx, "checkpoint-work-dir"));

    // Keep running dismisses the question and leaves the task alive.
    click(cx, "Keep running");
    assert_seen(cx, &[stop_label.as_str()]);
    assert!(!seen(cx, "Stop again to confirm discarding checkpointed work."));
    assert!(
        LiveWorkspace::new(Rc::clone(&home))
            .first_mates()
            .iter()
            .flat_map(|m| &m.crew)
            .any(|c| c.key == task.key && c.state == CrewState::Working)
    );

    // Press Stop again and confirm discarding checkpointed work.
    click(cx, &stop_label);
    assert_seen(cx, &["Stop again to confirm discarding checkpointed work."]);
    click(cx, "Stop");
    wait_gone(&pids, Duration::from_secs(10));
    wait_live(&shell, &home, cx, |w| w.task_stopped(&task.key));
}
