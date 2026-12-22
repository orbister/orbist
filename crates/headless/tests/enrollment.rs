#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    cell::RefCell,
    collections::BTreeSet,
    fs,
    io::{BufRead, BufReader},
    net::{SocketAddr, TcpListener},
    path::Path,
    process::{Child, Command, Output, Stdio},
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    time::{Duration, Instant},
};

#[path = "support/ports.rs"]
mod ports;

use ports::{EPHEMERAL_START, free_address};

const PATIENCE: Duration = Duration::from_secs(45);

struct Running {
    child: Child,
    lines: Option<Receiver<String>>,
    skipped: RefCell<Vec<String>>,
    readers: Vec<std::thread::JoinHandle<()>>,
}

impl Running {
    fn line_starting(&self, prefix: &str) -> String {
        let mut skipped = self.skipped.borrow_mut();
        if let Some(at) = skipped.iter().position(|line| line.starts_with(prefix)) {
            return skipped.remove(at)[prefix.len()..].to_owned();
        }
        let deadline = Instant::now() + PATIENCE;
        loop {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .unwrap_or_else(|| {
                    panic!(
                        "pid {} did not emit {prefix:?} within {PATIENCE:?}",
                        self.child.id()
                    )
                });
            let line = self
                .lines
                .as_ref()
                .unwrap()
                .recv_timeout(remaining)
                .unwrap_or_else(|error| {
                    panic!(
                        "pid {} waiting for {prefix:?} ({PATIENCE:?} limit): {error}",
                        self.child.id()
                    )
                });
            if let Some(rest) = line.strip_prefix(prefix) {
                return rest.to_owned();
            }
            skipped.push(line);
        }
    }
}

fn generation(running: &Running, state: &str) -> u64 {
    running
        .line_starting(&format!("{state} generation "))
        .parse()
        .unwrap()
}

impl Drop for Running {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
        self.lines.take();
        for reader in self.readers.drain(..) {
            reader.join().ok();
        }
    }
}

fn headless() -> Command {
    Command::new(env!("CARGO_BIN_EXE_orbist-headless"))
}

fn coordinator(state: &Path, offers: &[&str]) -> Running {
    let programs = state.with_extension("programs");
    fs::create_dir_all(&programs).unwrap();
    let mut command = headless();
    command
        .args(["coordinator", "--node", "loopback", "--name", "desk"])
        .args(["--tailnet", "acme", "--port", "0", "--state"])
        .arg(state)
        .arg("--confine-programs")
        .arg(programs);
    for offer in offers {
        command.args(["--offer", offer]);
    }
    start(command)
}

fn start(command: Command) -> Running {
    start_with_stderr(command, None)
}

fn start_with_stderr(mut command: Command, label: Option<&str>) -> Running {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let output = child.stdout.take().unwrap();
    let errors = child.stderr.take().unwrap();
    let pid = child.id();
    let label = label.map(str::to_owned);
    let mut running = monitor(child, output);
    running.readers.push(std::thread::spawn(move || {
        for line in BufReader::new(errors).lines().map_while(Result::ok) {
            if let Some(name) = &label {
                eprintln!("[{name} {pid}] {line}");
            }
        }
    }));
    running
}

fn monitor(child: Child, stream: impl std::io::Read + Send + 'static) -> Running {
    let output = BufReader::new(stream);
    let (sender, lines) = channel();
    let reader = std::thread::spawn(move || {
        for line in output.lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    Running {
        child,
        lines: Some(lines),
        skipped: RefCell::default(),
        readers: vec![reader],
    }
}

fn join(state: &Path, name: &str, token: &str) -> Output {
    headless()
        .args(["worker", "--node", "loopback", "--name", name])
        .args(["--tailnet", "acme", "--once", "--join", token, "--state"])
        .arg(state)
        .arg("--confine-programs")
        .arg(state)
        .output()
        .unwrap()
}

#[test]
fn a_worker_process_enrolls_with_a_coordinator_process() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    let home = coordinator(&dir.join("home"), &["box=worker"]);
    let token = home.line_starting("offer box ");
    home.line_starting("listening ");

    let joined = join(&dir.join("box"), "box", &token);
    assert!(joined.status.success(), "{joined:?}");
    assert!(String::from_utf8_lossy(&joined.stdout).contains("enrolled"));
    assert_eq!(home.line_starting("session box: "), "ok");

    let second = headless()
        .args(["coordinator", "--node", "loopback", "--name", "desk"])
        .args(["--tailnet", "acme", "--port", "0", "--state"])
        .arg(dir.join("home"))
        .output()
        .unwrap();
    assert!(!second.status.success());
    assert!(String::from_utf8_lossy(&second.stderr).contains("another process"));

    let stolen = join(&dir.join("thief"), "thief", &token);
    assert!(!stolen.status.success());
    assert!(String::from_utf8_lossy(&stolen.stderr).contains("already used"));
}

fn member(command: &str, state: &Path, name: &str, port: &str, flags: &[String]) -> Running {
    let programs = state.with_extension("programs");
    fs::create_dir_all(&programs).unwrap();
    let mut process = headless();
    process
        .env("ORBIST_TEST_HEARTBEAT_MS", "1000")
        .args([command, "--node", "loopback", "--name", name])
        .args(["--tailnet", "acme", "--port", port, "--state"])
        .arg(state)
        .arg("--confine-programs")
        .arg(programs)
        .args(flags);
    start_with_stderr(process, Some(name))
}

#[test]
fn a_standby_process_takes_over_when_the_coordinator_dies() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    let [desk, spare, judge] = [free_address(), free_address(), free_address()];
    let port = |address: &str| address.rsplit(':').next().unwrap().to_owned();
    let flags = |home: String, peer: String| ["--home".to_owned(), home, "--peer".to_owned(), peer];
    let standby = member(
        "standby",
        &dir.join("spare"),
        "spare",
        &port(&spare),
        &flags(format!("desk={desk}"), format!("judge={judge}")),
    );
    standby.line_starting("listening ");
    let witness = member(
        "witness",
        &dir.join("judge"),
        "judge",
        &port(&judge),
        &flags(format!("desk={desk}"), format!("spare={spare}")),
    );
    witness.line_starting("listening ");
    let home = member(
        "coordinator",
        &dir.join("desk"),
        "desk",
        &port(&desk),
        &[
            "--standby".to_owned(),
            format!("spare={spare}"),
            "--witness".to_owned(),
            format!("judge={judge}"),
            "--offer".to_owned(),
            "box=worker".to_owned(),
        ],
    );
    home.line_starting("replicated");
    home.line_starting("listening ");
    drop(home);
    assert!(generation(&standby, "leading") > 1);
}

fn three_voters(dir: &Path) -> (impl Fn() -> Running + '_, [Running; 2]) {
    let [desk, spare, third] = [free_address(), free_address(), free_address()];
    let port = |address: &str| address.rsplit(':').next().unwrap().to_owned();
    let followers = [
        ("spare", &spare, format!("third={third}")),
        ("third", &third, format!("spare={spare}")),
    ]
    .map(|(name, address, peer)| {
        let flags = [
            "--home".to_owned(),
            format!("desk={desk}"),
            "--peer".to_owned(),
            peer,
        ];
        let follower = member("standby", &dir.join(name), name, &port(address), &flags);
        follower.line_starting("listening ");
        follower
    });
    let flags = [
        "--standby".to_owned(),
        format!("spare={spare}"),
        "--standby".to_owned(),
        format!("third={third}"),
        "--offer".to_owned(),
        "box=worker".to_owned(),
    ];
    let start_home = move || {
        member(
            "coordinator",
            &dir.join("desk"),
            "desk",
            &port(&desk),
            &flags,
        )
    };
    (start_home, followers)
}

#[test]
fn a_worker_keeps_its_session_on_the_standby_that_takes_over() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    let (start_home, followers) = three_voters(dir);
    let home = start_home();
    home.line_starting("replicated");
    let token = home.line_starting("offer box ");
    home.line_starting("listening ");
    let mut worker = headless();
    worker
        .env("ORBIST_TEST_HEARTBEAT_MS", "1000")
        .args(["worker", "--node", "loopback", "--name", "box"])
        .args(["--tailnet", "acme", "--join", &token, "--state"])
        .arg(dir.join("box"))
        .arg("--confine-programs")
        .arg(dir.join("third.programs"));
    let worker = start(worker);
    worker.line_starting("enrolled");
    assert_eq!(home.line_starting("session box: "), "ok");

    drop(home);
    let [spare, third] = followers;
    let leader_generation = generation(&spare, "leading");
    assert!(leader_generation > 1);
    let returned = start_home();
    assert!(generation(&returned, "following") >= leader_generation);
    spare.line_starting("listening ");
    for _ in 0..2 {
        assert_eq!(spare.line_starting("session box: "), "ok");
    }
    drop((worker, third));
}

#[cfg(unix)]
mod support;

#[cfg(unix)]
fn leave_orphan(path: &Path) {
    use orbist_fleet::{Link, Replica, ReplicaError, Topology};
    use orbist_store::{Change, Scope, Store};

    let topology = Topology {
        data_voters: vec!["desk".into()],
        witness: None,
    };
    let mut offline = Replica::open("desk", Store::open(path).unwrap(), topology).unwrap();
    let orphan = Change::Delete {
        scope: Scope::Requests,
        key: "orphaned-write".into(),
    };
    assert!(matches!(
        offline.submit(&[orphan], &mut [] as &mut [Link]),
        Err(ReplicaError::Unreplicated)
    ));
}

#[cfg(unix)]
fn counting_agent(state: &Path) -> std::path::PathBuf {
    let bin = support::agent(
        state,
        r#"
read line
echo started >> "$0.starts"
echo '{"type":"result","is_error":false,"session_id":"s1","result":"complete","usage":{"input_tokens":3,"output_tokens":4}}'
"#,
    );
    fs::rename(bin, state.with_extension("programs")).unwrap();
    state.with_extension("programs").join("claude.starts")
}

#[cfg(unix)]
#[test]
fn rejoining_home_refuses_writes_and_recovers_only_the_successors_runs() {
    use orbist_domain::projects::NavigationTarget;
    use orbist_protocol::{Capture, Command as Intent, LocalReply, LocalRequest, RequestId};
    use orbist_store::{Scope, Store};
    use support::Client;

    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    let old = dir.join("desk");
    let next = dir.join("spare");
    let old_starts = counting_agent(&old);
    let next_starts = counting_agent(&next);
    let (start_home, [standby, voter]) = three_voters(dir);
    let home = start_home();
    let token = home.line_starting("offer box ");
    home.line_starting("replicated");
    home.line_starting("listening ");
    drop(home);
    let path = old.join("orbist.redb");
    leave_orphan(&path);

    let term = generation(&standby, "leading");
    assert!(term > 1);
    standby.line_starting("listening ");
    let ask = |id: &str| {
        LocalRequest::Submit(Intent::Ask {
            request: RequestId(id.into()),
            target: NavigationTarget::Global,
            capture: Capture::Typed(id.into()),
        })
    };
    let mut leader = Client::connect(&next);
    let run = |client: &mut Client, id| {
        let LocalReply::Accepted { task } = client.call(&ask(id)) else {
            panic!("ask refused")
        };
        let deadline = Instant::now() + PATIENCE;
        loop {
            let view = client.view_after(&LocalRequest::View);
            if view.runs.iter().any(|r| r.task == task && r.ended > 0) {
                break task;
            }
            assert!(
                Instant::now() < deadline,
                "timed out after {PATIENCE:?} waiting for task {task:?} to finish: {view:?}"
            );
        }
    };
    let first = run(&mut leader, "before-return");
    let returned = start_home();
    assert_eq!(generation(&returned, "following"), term);
    returned.line_starting("listening ");
    let mut follower = Client::connect(&old);
    let refused = follower.call(&ask("do-not-run"));
    assert!(
        matches!(&refused, LocalReply::Refused { reason } if reason.contains("spare")),
        "{refused:?}"
    );
    let denied = join(&dir.join("box"), "box", &token);
    assert!(!denied.status.success());
    assert!(
        String::from_utf8_lossy(&denied.stderr).contains("spare"),
        "{denied:?}"
    );
    let second = run(&mut leader, "after-return");
    assert_eq!(fs::read_to_string(next_starts).unwrap().lines().count(), 2);
    assert!(!old_starts.exists());
    drop(standby);
    assert!(generation(&returned, "leading") > term);
    returned.line_starting("listening ");
    let mut promoted = Client::connect(&old);
    let view = promoted.view_after(&LocalRequest::View);
    assert_eq!(view.runs.len(), 2);
    for task in [first, second] {
        assert!(view.runs.iter().any(|r| r.task == task && r.ended > 0));
    }
    run(&mut promoted, "promoted");
    assert_eq!(fs::read_to_string(old_starts).unwrap(), "started\n");
    drop((returned, voter));
    let log = |path: &Path| Store::open(path).unwrap().records(Scope::Log).unwrap();
    let recovered = log(&path);
    assert!(recovered.starts_with(&log(&next.join("orbist.redb"))));
    assert!(
        recovered
            .iter()
            .all(|r| !r.value.to_string().contains("orphaned-write"))
    );
}

#[test]
fn a_restarted_old_coordinator_rejoins_as_a_follower() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    let [desk, spare, judge] = [free_address(), free_address(), free_address()];
    let port = |address: &str| address.rsplit(':').next().unwrap().to_owned();
    let flags = |home: String, peer: String| ["--home".to_owned(), home, "--peer".to_owned(), peer];
    let standby = member(
        "standby",
        &dir.join("spare"),
        "spare",
        &port(&spare),
        &flags(format!("desk={desk}"), format!("judge={judge}")),
    );
    let witness = member(
        "witness",
        &dir.join("judge"),
        "judge",
        &port(&judge),
        &flags(format!("desk={desk}"), format!("spare={spare}")),
    );
    standby.line_starting("listening ");
    witness.line_starting("listening ");
    let coordinator_flags = [
        "--standby".to_owned(),
        format!("spare={spare}"),
        "--witness".to_owned(),
        format!("judge={judge}"),
    ];
    let start_desk = || {
        member(
            "coordinator",
            &dir.join("desk"),
            "desk",
            &port(&desk),
            &coordinator_flags,
        )
    };
    let home = start_desk();
    home.line_starting("replicated");
    home.line_starting("listening ");
    drop(home);
    let taken = generation(&standby, "leading");
    assert!(taken > 1);
    standby.line_starting("listening ");
    let returned = start_desk();
    let followed = generation(&returned, "following");
    assert!(followed >= taken, "{followed} < {taken}");
    drop(standby);
    assert!(generation(&returned, "leading") > followed);
}

#[cfg(unix)]
fn signal(running: &Running, signal: rustix::process::Signal) {
    let pid = rustix::process::Pid::from_raw(i32::try_from(running.child.id()).unwrap()).unwrap();
    rustix::process::kill_process(pid, signal).unwrap();
}

#[cfg(unix)]
fn assert_no_transition(running: &Running, prefix: &str, since: u64) {
    let current = |line: &str| {
        line.strip_prefix(prefix)
            .and_then(|generation| generation.parse::<u64>().ok())
            .is_some_and(|generation| generation >= since)
    };
    if let Some(line) = running.skipped.borrow().iter().find(|line| current(line)) {
        panic!("unexpected {line:?}");
    }
    for line in running.lines.as_ref().unwrap().try_iter() {
        assert!(!current(&line), "unexpected {line:?}");
    }
}

#[cfg(unix)]
#[test]
fn a_suspended_home_wakes_as_a_follower_and_never_takes_authority_back() {
    use orbist_protocol::{LocalReply, LocalRequest};
    use rustix::process::Signal;
    use support::Client;

    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    let [desk, spare, judge] = [free_address(), free_address(), free_address()];
    let port = |address: &str| address.rsplit(':').next().unwrap().to_owned();
    let flags = |home: String, peer: String| ["--home".to_owned(), home, "--peer".to_owned(), peer];
    let standby = member(
        "standby",
        &dir.join("spare"),
        "spare",
        &port(&spare),
        &flags(format!("desk={desk}"), format!("judge={judge}")),
    );
    let witness = member(
        "witness",
        &dir.join("judge"),
        "judge",
        &port(&judge),
        &flags(format!("desk={desk}"), format!("spare={spare}")),
    );
    standby.line_starting("listening ");
    witness.line_starting("listening ");
    let home = member(
        "coordinator",
        &dir.join("desk"),
        "desk",
        &port(&desk),
        &[
            "--standby".to_owned(),
            format!("spare={spare}"),
            "--witness".to_owned(),
            format!("judge={judge}"),
        ],
    );
    home.line_starting("replicated");
    home.line_starting("listening ");
    eprintln!("desk View before suspension");
    Client::connect(&dir.join("desk")).view_after(&LocalRequest::View);

    signal(&home, Signal::STOP);
    let taken = generation(&standby, "leading");
    assert!(taken > 1);
    signal(&home, Signal::CONT);
    standby.line_starting("listening ");
    eprintln!("spare Status after election");
    assert!(matches!(
        Client::connect(&dir.join("spare")).call(&LocalRequest::Status),
        LocalReply::Status(_)
    ));

    let followed = generation(&home, "following");
    assert!(followed >= taken, "{followed} < {taken}");
    home.line_starting("listening ");
    let refused_on_return = |client: &mut Client| {
        eprintln!("desk View after resume");
        let reply = client.call(&LocalRequest::View);
        assert!(
            matches!(&reply, LocalReply::Refused { reason } if reason.contains("spare")),
            "{reply:?}"
        );
    };
    let mut returned = Client::connect(&dir.join("desk"));
    refused_on_return(&mut returned);
    let notes = dir.join("notes");
    fs::create_dir(&notes).unwrap();
    let mut leader = Client::connect(&dir.join("spare"));
    let add = LocalRequest::AddProject {
        folder: notes.to_string_lossy().into_owned(),
        goal: "Keep notes".into(),
    };
    assert_eq!(leader.call(&add), LocalReply::Done);
    leader.view_after(&LocalRequest::View);
    refused_on_return(&mut Client::connect(&dir.join("desk")));
    assert_no_transition(&home, "leading generation ", taken);
    assert_no_transition(&standby, "following generation ", taken);
    eprintln!("desk Shutdown");
    assert_eq!(
        Client::connect(&dir.join("desk")).call(&LocalRequest::Shutdown),
        LocalReply::Done
    );
    drop((home, standby, witness));
}

#[cfg(not(unix))]
#[test]
#[ignore = "pausing a process needs SIGSTOP and SIGCONT, which Windows lacks; the restart rejoin test covers the returning home"]
fn a_suspended_home_wakes_as_a_follower_and_never_takes_authority_back() {}

#[test]
fn a_reserved_port_is_never_handed_out_again_while_members_start() {
    let mut seen = BTreeSet::new();
    std::thread::scope(|scope| {
        let running = Arc::new(());
        for _ in 0..16 {
            let active = Arc::downgrade(&running);
            scope.spawn(move || {
                while active.strong_count() != 0 {
                    headless().arg("--version").output().unwrap();
                }
            });
        }
        let outcomes: Vec<_> = (0..1500)
            .map(|_| {
                let address: SocketAddr = free_address().parse().unwrap();
                (address, TcpListener::bind(address).map(drop))
            })
            .collect();
        drop(running);
        for (address, bound) in outcomes {
            assert!(address.port() < EPHEMERAL_START, "{address}");
            assert!(seen.insert(address.port()), "{address}");
            assert!(bound.is_ok(), "{address}: {bound:?}");
        }
    });
}

fn keyed_home(dir: &Path) -> anyhow::Result<(Running, String)> {
    let worker = orbist_headless::desktop_key(&dir.join("box"))?;
    let mut command = headless();
    command
        .args(["coordinator", "--node", "lan", "--name", "desk"])
        .args(["--bind", "127.0.0.1", "--port", "0", "--state"])
        .arg(dir.join("home"))
        .arg("--confine-programs")
        .arg(dir)
        .arg("--pin")
        .arg(format!("box={worker}"))
        .args(["--offer", "box=worker"]);
    let home = start(command);
    let token = home.line_starting("offer box ");
    home.line_starting("listening ");
    Ok((home, token))
}

fn keyed_worker(dir: &Path, node: &str, token: &str) -> Command {
    let mut command = tokenless_worker(dir, node);
    command.args(["--join", token]);
    command
}

fn tokenless_worker(dir: &Path, node: &str) -> Command {
    let mut command = headless();
    command
        .args(["worker", "--node", node, "--name", "box", "--once"])
        .arg("--state")
        .arg(dir)
        .arg("--confine-programs")
        .arg(dir);
    command
}

#[test]
fn lan_enrollment_pins_both_keys_before_spending_the_offer() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let (_home, token) = keyed_home(dir.path())?;
    let mut offer: orbist_protocol::PairingOffer = token.parse()?;
    assert_eq!(
        offer.home.identity.node_key.0,
        orbist_headless::desktop_key(&dir.path().join("home"))?
    );
    let impostor = dir.path().join("impostor");
    let worker = dir.path().join("box");
    offer.home.identity.node_key.0 = orbist_headless::desktop_key(&impostor)?;
    assert!(
        !keyed_worker(&worker, "lan", &offer.to_token()?)
            .output()?
            .status
            .success()
    );
    assert!(
        !keyed_worker(&impostor, "lan", &token)
            .output()?
            .status
            .success()
    );
    let joined = keyed_worker(&worker, "lan", &token).output()?;
    assert!(joined.status.success(), "{joined:?}");
    Ok(())
}

#[test]
fn a_worker_the_coordinator_has_not_pinned_is_told_how_to_get_pinned() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let (_home, token) = keyed_home(dir.path())?;
    let stranger = dir.path().join("stranger");
    let refused = keyed_worker(&stranger, "lan", &token).output()?;
    assert!(!refused.status.success());
    let said = String::from_utf8_lossy(&refused.stderr).into_owned()
        + &String::from_utf8_lossy(&refused.stdout);
    assert!(!said.contains("connection closed"), "{said}");
    assert!(said.contains("not pinned or trusted"), "{said}");
    assert!(said.contains("--pin"), "{said}");
    assert!(said.contains("remote-key"), "{said}");
    Ok(())
}

#[cfg(unix)]
#[test]
fn ssh_enrollment_checks_the_host_key_before_pairing() -> anyhow::Result<()> {
    let sshd = Path::new("/usr/sbin/sshd");
    let Ok(user) = std::env::var("USER") else {
        return Ok(());
    };
    if !sshd.exists() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for name in ["host", "client"] {
        let status = Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(root.join(name))
            .status()?;
        assert!(status.success());
    }
    let address = free_address();
    let port = address.parse::<SocketAddr>()?.port();
    let config = root.join("sshd_config");
    let directory = root.display();
    fs::write(
        &config,
        format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {directory}/host\n\
             AuthorizedKeysFile {directory}/client.pub\nStrictModes no\nUsePAM no\n\
             PasswordAuthentication no\nPidFile {directory}/sshd.pid\n"
        ),
    )?;
    let mut command = Command::new(sshd);
    command.args(["-D", "-e", "-f"]).arg(config);
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let errors = child.stderr.take().unwrap();
    let server = monitor(child, errors);
    server.line_starting(&format!("Server listening on 127.0.0.1 port {port}."));
    let (_home, token) = keyed_home(root)?;
    for name in ["client", "host"] {
        let key = russh::keys::load_secret_key(root.join(name), None)?;
        let pin = key.public_key().fingerprint(russh::keys::HashAlg::Sha256);
        let joined = keyed_worker(&root.join("box"), "ssh", &token)
            .args(["--ssh", &address, "--ssh-user", &user, "--ssh-key"])
            .arg(root.join("client"))
            .arg("--ssh-host-key")
            .arg(pin.to_string())
            .output()?;
        assert_eq!(joined.status.success(), name == "host", "{joined:?}");
    }
    Ok(())
}

#[test]
fn keyed_offers_require_a_unique_member_fingerprint() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let pin = orbist_headless::desktop_key(&dir.path().join("box"))?;
    let worker = format!("box={pin}");
    let alias = format!("other={pin}");
    for (args, reason) in [
        (
            vec![],
            "missing --pin for box: on box run `orbist --headless remote-key --state DIR`",
        ),
        (vec!["--pin", "box=bad"], "invalid or repeated fingerprint"),
        (
            vec!["--pin", &worker, "--pin", &alias],
            "invalid or repeated fingerprint",
        ),
    ] {
        let output = headless()
            .args(["coordinator", "--node", "lan", "--name", "desk"])
            .args(["--offer", "box=worker", "--port", "0", "--state"])
            .arg(dir.path().join("home"))
            .args(args)
            .output()?;
        assert!(!output.status.success());
        assert!(String::from_utf8(output.stderr)?.contains(reason));
    }
    Ok(())
}

fn piped(mut command: Command, input: &str) -> anyhow::Result<Output> {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child.stdin.take().unwrap().write_all(input.as_bytes())?;
    Ok(child.wait_with_output()?)
}

fn warnings(output: &Output) -> usize {
    String::from_utf8_lossy(&output.stderr)
        .matches("--join TOKEN is visible")
        .count()
}

#[test]
fn a_lan_coordinator_prints_a_tokenless_join_command_for_a_private_token_file() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let (home, token) = keyed_home(dir.path())?;
    let line = home.line_starting("join box: ");
    for needle in ["worker", "--node lan", "--name box", "--join -"] {
        assert!(line.contains(needle), "{line}");
    }
    assert!(!line.contains(&token), "{line}");
    assert!(!line.contains("--bind"), "{line}");
    let worker = dir.path().join("box");

    let file = dir.path().join("token");
    std::fs::write(&file, format!("{token}\n"))?;
    #[cfg(unix)]
    std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    let joined = tokenless_worker(&worker, "lan")
        .arg("--join-file")
        .arg(&file)
        .output()?;
    assert!(joined.status.success(), "{joined:?}");
    assert_eq!(warnings(&joined), 0, "{joined:?}");
    Ok(())
}

#[test]
fn a_lan_worker_reads_a_piped_token_from_stdin() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let (_home, token) = keyed_home(dir.path())?;
    let mut command = tokenless_worker(&dir.path().join("box"), "lan");
    command.args(["--join", "-"]);
    let joined = piped(command, &format!("{token}\n"))?;
    assert!(joined.status.success(), "{joined:?}");
    assert_eq!(warnings(&joined), 0, "{joined:?}");
    Ok(())
}

#[test]
fn a_token_on_the_command_line_still_joins_with_one_warning() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let (_home, token) = keyed_home(dir.path())?;
    let joined = keyed_worker(&dir.path().join("box"), "lan", &token).output()?;
    assert!(joined.status.success(), "{joined:?}");
    assert_eq!(warnings(&joined), 1, "{joined:?}");
    Ok(())
}

#[test]
fn a_worker_without_a_token_source_or_with_two_is_refused() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let none = tokenless_worker(dir.path(), "lan").output()?;
    assert!(!none.status.success());
    let stderr = String::from_utf8(none.stderr)?;
    assert!(
        stderr.contains("no pairing token: pass --join-file PATH or --join - (read from stdin)"),
        "{stderr}"
    );
    let both = tokenless_worker(dir.path(), "lan")
        .args(["--join", "x", "--join-file", "y"])
        .output()?;
    assert!(!both.status.success());
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_token_file_readable_by_others_is_refused() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir()?;
    let (_home, token) = keyed_home(dir.path())?;
    let file = dir.path().join("token");
    std::fs::write(&file, &token)?;
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644))?;
    let refused = tokenless_worker(&dir.path().join("box"), "lan")
        .arg("--join-file")
        .arg(&file)
        .output()?;
    assert!(!refused.status.success());
    let stderr = String::from_utf8(refused.stderr)?;
    assert!(
        stderr.contains(&format!(
            "refusing --join-file {0}: it is accessible by group or others; run chmod 600 {0}",
            file.display()
        )),
        "{stderr}"
    );
    assert!(!stderr.contains(&token));
    Ok(())
}

#[test]
fn a_missing_token_file_is_named_in_the_error() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("absent");
    let output = tokenless_worker(dir.path(), "lan")
        .arg("--join-file")
        .arg(&file)
        .output()?;
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr)?;
    assert!(
        stderr.contains(&format!("cannot read --join-file {}", file.display())),
        "{stderr}"
    );
    Ok(())
}

#[cfg(unix)]
fn refused_file(
    setup: impl FnOnce(&Path) -> anyhow::Result<std::path::PathBuf>,
) -> anyhow::Result<(String, String)> {
    let dir = tempfile::tempdir()?;
    let (_home, token) = keyed_home(dir.path())?;
    let file = setup(dir.path())?;
    let output = tokenless_worker(&dir.path().join("box"), "lan")
        .arg("--join-file")
        .arg(&file)
        .stdin(std::process::Stdio::null())
        .output()?;
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr)?;
    assert!(!stderr.contains(&token));
    Ok((stderr, file.display().to_string()))
}

#[cfg(unix)]
fn private_file(path: &Path, contents: &[u8], mode: u32) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, contents)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[test]
fn a_worker_with_no_or_empty_stdin_is_refused() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    for input in ["", "\n"] {
        let mut command = tokenless_worker(dir.path(), "lan");
        command.args(["--join", "-"]);
        let output = piped(command, input)?;
        assert!(!output.status.success());
        let stderr = String::from_utf8(output.stderr)?;
        assert!(stderr.contains("no pairing token on stdin"), "{stderr}");
    }
    Ok(())
}

#[test]
fn an_oversized_stdin_token_is_refused() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut command = tokenless_worker(dir.path(), "lan");
    command.args(["--join", "-"]);
    let output = piped(command, &"a".repeat(5000))?;
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr)?;
    assert!(
        stderr.contains("refusing the stdin token: longer than 4096 bytes"),
        "{stderr}"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn an_empty_token_file_is_refused() -> anyhow::Result<()> {
    let (stderr, file) = refused_file(|dir| {
        let file = dir.join("token");
        private_file(&file, b" \n", 0o600)?;
        Ok(file)
    })?;
    assert!(
        stderr.contains(&format!("--join-file {file} contains no pairing token")),
        "{stderr}"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_symlink_to_a_private_token_file_joins_and_to_a_shared_one_is_refused() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let (_home, token) = keyed_home(dir.path())?;
    let real = dir.path().join("real");
    private_file(&real, token.as_bytes(), 0o600)?;
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&real, &link)?;
    let joined = tokenless_worker(&dir.path().join("box"), "lan")
        .arg("--join-file")
        .arg(&link)
        .output()?;
    assert!(joined.status.success(), "{joined:?}");
    let (stderr, _) = refused_file(|dir| {
        let real = dir.join("shared");
        private_file(&real, b"x", 0o644)?;
        let link = dir.join("shared-link");
        std::os::unix::fs::symlink(&real, &link)?;
        Ok(link)
    })?;
    assert!(stderr.contains("accessible by group or others"), "{stderr}");
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_group_writable_token_file_is_refused() -> anyhow::Result<()> {
    let (stderr, file) = refused_file(|dir| {
        let file = dir.join("token");
        private_file(&file, b"x", 0o620)?;
        Ok(file)
    })?;
    assert!(
        stderr.contains(&format!(
            "refusing --join-file {file}: it is accessible by group or others; run chmod 600 {file}"
        )),
        "{stderr}"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_fifo_token_file_is_refused_without_blocking() -> anyhow::Result<()> {
    let (stderr, file) = refused_file(|dir| {
        let fifo = dir.join("fifo");
        let status = Command::new("mkfifo")
            .arg("-m")
            .arg("600")
            .arg(&fifo)
            .status()?;
        assert!(status.success());
        Ok(fifo)
    })?;
    assert!(
        stderr.contains(&format!("refusing --join-file {file}: not a regular file")),
        "{stderr}"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_device_token_file_is_refused() -> anyhow::Result<()> {
    let (stderr, _) = refused_file(|_| Ok("/dev/zero".into()))?;
    assert!(
        stderr.contains("refusing --join-file /dev/zero: not a regular file"),
        "{stderr}"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn an_oversized_token_file_is_refused() -> anyhow::Result<()> {
    let (stderr, file) = refused_file(|dir| {
        let file = dir.join("token");
        private_file(&file, &[b'a'; 5000], 0o600)?;
        Ok(file)
    })?;
    assert!(
        stderr.contains(&format!(
            "refusing --join-file {file}: larger than 4096 bytes"
        )),
        "{stderr}"
    );
    Ok(())
}

#[test]
fn installer_checks_the_home_tls_pin_before_saving_or_applying() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("home");
    let pin = orbist_headless::desktop_key(&state)?;
    let mut command = headless();
    command
        .args(["coordinator", "--node", "lan", "--name", "desk"])
        .args(["--bind", "127.0.0.1", "--port", "0", "--state"])
        .arg(state)
        .arg("--confine-programs")
        .arg(dir.path())
        .args(["--enroll-listen", "127.0.0.1:0"]);
    let home = start(command);
    let enroll_address = home.line_starting("enroll ");
    home.line_starting("listening ");
    let output = Command::new(if cfg!(windows) { "python" } else { "python3" })
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .args(["-B", "scripts/install_test.py", "PinnedEnrollment"])
        .env("ORBIST_TEST_BINARY", env!("CARGO_BIN_EXE_orbist-headless"))
        .env("ORBIST_TEST_ADDRESS", enroll_address)
        .env("ORBIST_TEST_PIN", pin)
        .output()?;
    assert!(
        output.status.success(),
        "installer TLS check failed with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[test]
fn live_lan_codes_pair_two_workers_once_without_offer_secrets_in_argv() -> anyhow::Result<()> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let dir = tempfile::tempdir()?;
    let mut command = headless();
    command
        .args([
            "coordinator",
            "--node",
            "lan",
            "--name",
            "desk",
            "--port",
            "0",
            "--state",
        ])
        .arg(dir.path().join("desk"))
        .arg("--confine-programs")
        .arg(dir.path());
    let home = start(command);
    home.line_starting("listening ");
    let run = |name: &str, code: &str| -> anyhow::Result<Output> {
        let mut worker = headless();
        worker.args(["worker", "--join", "-"]);
        let argv: Vec<_> = worker.get_args().collect();
        assert_eq!(argv, ["worker", "--join", "-"]);
        let payload = URL_SAFE_NO_PAD.decode(code.strip_prefix("L.").unwrap())?;
        assert_eq!(payload.len(), 22);
        assert_eq!(payload[18..], [127, 0, 0, 1]);
        assert!(code.parse::<orbist_protocol::PairingOffer>().is_err());
        worker
            .args(["--once", "--state"])
            .arg(dir.path().join(name))
            .arg("--confine-programs")
            .arg(dir.path());
        piped(worker, code)
    };
    for name in ["one", "two"] {
        home.line_starting("████");
        assert_eq!(home.line_starting("orbist worker --join "), "-");
        let code = home.line_starting("Pairing code: ");
        let output = run(name, &code)?;
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("enrolled"));
        assert_eq!(warnings(&output), 0);
        assert!(home.line_starting("session worker-").ends_with(": ok"));
        let replay = run("thief", &code)?;
        assert!(!replay.status.success());
        assert!(String::from_utf8_lossy(&replay.stderr).contains("used pairing code"));
    }
    Ok(())
}

#[cfg(unix)]
fn desktop_invitation(
    client: &mut support::Client,
    fingerprint: &str,
) -> orbist_protocol::fleet::PairingView {
    use orbist_protocol::{LocalReply, LocalRequest, cloud::Profile};
    let reply = client.call(&LocalRequest::AuthorizeDevice {
        name: "builder.local".to_owned(),
        profile: Profile::Worker,
        address: Some("127.0.0.1:7777".to_owned()),
        fingerprint: Some(fingerprint.to_owned()),
    });
    let LocalReply::Pairing(view) = reply else {
        panic!("desktop authorization failed")
    };
    *view
}

#[cfg(unix)]
fn desktop_join(state: &Path, command: &str, code: &str) -> anyhow::Result<Output> {
    let args = command.strip_prefix("orbist --headless ").unwrap();
    assert_eq!(args, "worker --join -");
    let mut worker = headless();
    worker
        .env("ORBIST_TRACE_DIR", state.parent().unwrap().join("traces"))
        .arg("--debug")
        .args(args.split_ascii_whitespace())
        .args(["--once", "--state"])
        .arg(state)
        .arg("--confine-programs")
        .arg(state.parent().unwrap());
    piped(worker, code)
}

#[cfg(unix)]
fn check_pairing_traces(trace: &Path, code: &str) -> anyhow::Result<()> {
    let traces = fs::read_dir(trace)?.collect::<Result<Vec<_>, _>>()?;
    assert!(!traces.is_empty());
    for trace in traces {
        assert!(
            !fs::read(trace.path())?
                .windows(code.len())
                .any(|w| w == code.as_bytes())
        );
    }
    Ok(())
}

#[cfg(unix)]
#[test]
#[allow(clippy::too_many_lines)]
fn desktop_code_is_ephemeral_and_only_the_selected_worker_enrolls() -> anyhow::Result<()> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use orbist_protocol::{LocalRequest, fleet::PairingStatus};
    let dir = tempfile::tempdir()?;
    let worker = dir.path().join("worker");
    let pin = orbist_headless::desktop_key(&worker)?;
    let state = dir.path().join("desk");
    let mut command = headless();
    let trace = dir.path().join("traces");
    let log = dir.path().join("service.log");
    let mut running = command
        .env("ORBIST_TRACE_DIR", &trace)
        .args([
            "--debug",
            "coordinator",
            "--node",
            "loopback",
            "--name",
            "desk",
        ])
        .args(["--tailnet", "acme", "--port", "0", "--state"])
        .arg(&state)
        .arg("--confine-programs")
        .arg(dir.path())
        .stdout(Stdio::piped())
        .stderr(fs::File::create(&log)?)
        .spawn()?;
    let output = running.stdout.take().unwrap();
    let mut home = monitor(running, output);
    home.line_starting("listening ");
    let mut client = support::Client::connect(&state);
    let offer = desktop_invitation(&mut client, &pin);
    assert!(offer.join_command.ends_with("--join -"));
    let data = serde_json::to_value(&offer)?;
    let code = data["join_code"].as_str().unwrap();
    assert!(code.starts_with("L."));
    assert!(!offer.join_command.contains(code));
    let view = client.view_after(&LocalRequest::View);
    assert!(!serde_json::to_string(&view)?.contains(code));
    let payload = URL_SAFE_NO_PAD.decode(code.strip_prefix("L.").unwrap())?;
    let listener_addr = SocketAddr::from((
        [127, 0, 0, 1],
        u16::from_be_bytes([payload[16], payload[17]]),
    ));
    let stalled = std::net::TcpStream::connect(listener_addr)?;
    stalled.set_nonblocking(true)?;
    let impostor = dir.path().join("impostor");
    let wrong = desktop_join(&impostor, &offer.join_command, code)?;
    assert!(!wrong.status.success());
    assert_eq!(
        stalled.peek(&mut [0]).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let grouped = orbist_policy::pairing::group_fingerprint(&pin, 12);
    let mut worker_cmd = headless();
    worker_cmd
        .env("ORBIST_TEST_HEARTBEAT_MS", "500")
        .env("ORBIST_TRACE_DIR", &trace)
        .args(["--debug", "worker", "--join", "-", "--state"])
        .arg(&worker)
        .arg("--confine-programs")
        .arg(dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut worker_child = worker_cmd.spawn()?;
    {
        use std::io::Write as _;
        worker_child
            .stdin
            .take()
            .unwrap()
            .write_all(format!("{code}\n").as_bytes())?;
    }
    let worker_out = worker_child.stdout.take().unwrap();
    let worker_err = worker_child.stderr.take().unwrap();
    let mut worker_proc = monitor(worker_child, worker_out);
    let worker_stderr = Arc::new(std::sync::Mutex::new(String::new()));
    let worker_stderr_copy = Arc::clone(&worker_stderr);
    worker_proc.readers.push(std::thread::spawn(move || {
        for line in BufReader::new(worker_err).lines().map_while(Result::ok) {
            let mut buf = worker_stderr_copy.lock().unwrap();
            buf.push_str(&line);
            buf.push('\n');
        }
    }));
    worker_proc.line_starting("enrolled");
    assert_eq!(home.line_starting("session builder.local: "), "ok");
    let worker_err_text = worker_stderr.lock().unwrap().clone();
    assert!(
        worker_err_text.contains(&grouped),
        "expected grouped fingerprint {grouped:?} in {worker_err_text:?}"
    );
    assert!(
        std::net::TcpStream::connect(listener_addr).is_err(),
        "pairing listener must close after the code is used"
    );
    assert!(
        !desktop_join(&worker, &offer.join_command, code)?
            .status
            .success()
    );
    let paired = client
        .view_after(&LocalRequest::View)
        .fleet
        .pairing
        .unwrap();
    assert_eq!(paired.status, PairingStatus::Paired);
    assert_eq!(paired.join_command, "");
    let saved_port: serde_json::Value =
        serde_json::from_slice(&fs::read(state.join("pairing-worker-port.json"))?)?;
    let worker_port_addr: SocketAddr = saved_port["address"].as_str().unwrap().parse()?;
    assert_eq!(
        client.call(&LocalRequest::Shutdown),
        orbist_protocol::LocalReply::Done
    );
    assert!(home.child.wait()?.success());
    drop(home);

    let mut restart = coordinator(&state, &[]);
    restart.line_starting("listening ");
    assert_eq!(restart.line_starting("session builder.local: "), "ok");

    let mut restarted_client = support::Client::connect(&state);
    let cloud_view = restarted_client
        .view_after(&LocalRequest::View)
        .cloud
        .unwrap();
    let offline_reply = restarted_client.call(
        &LocalRequest::SetNetworkMode(orbist_protocol::cloud::Change::new(
            &cloud_view,
            orbist_protocol::cloud::NetworkMode::Offline,
        ))
        .keyed("pairing-offline".into()),
    );
    let orbist_protocol::LocalReply::Cloud(offline_view) = offline_reply else {
        panic!("expected cloud view after offline: {offline_reply:?}");
    };
    assert!(std::net::TcpStream::connect(worker_port_addr).is_err());
    assert_eq!(
        offline_view.network,
        orbist_protocol::cloud::NetworkMode::Offline
    );
    let current = restarted_client
        .view_after(&LocalRequest::View)
        .cloud
        .unwrap();
    assert_eq!(current.network, offline_view.network);
    let online_reply = restarted_client.call(
        &LocalRequest::SetNetworkMode(orbist_protocol::cloud::Change::new(
            &current,
            orbist_protocol::cloud::NetworkMode::Online,
        ))
        .keyed("pairing-online".into()),
    );
    assert!(matches!(
        online_reply,
        orbist_protocol::LocalReply::Cloud(_)
    ));
    assert_eq!(restart.line_starting("session builder.local: "), "ok");

    assert_eq!(
        restarted_client.call(&LocalRequest::RevokePairing {
            target: "builder.local".to_owned(),
        }),
        orbist_protocol::LocalReply::Done
    );
    let live_revoke_until = Instant::now() + Duration::from_millis(1600);
    while let Some(remaining) = live_revoke_until.checked_duration_since(Instant::now()) {
        match restart.lines.as_ref().unwrap().recv_timeout(remaining) {
            Ok(line) => {
                assert!(
                    !line.starts_with("session builder.local: ok"),
                    "revoked worker must not reconnect before restart: {line}"
                );
            }
            Err(
                std::sync::mpsc::RecvTimeoutError::Timeout
                | std::sync::mpsc::RecvTimeoutError::Disconnected,
            ) => break,
        }
    }
    assert_eq!(
        restarted_client.call(&LocalRequest::Shutdown),
        orbist_protocol::LocalReply::Done
    );
    assert!(restart.child.wait()?.success());
    drop(restart);

    let mut after_revoke = coordinator(&state, &[]);
    after_revoke.line_starting("listening ");
    let mut after_client = support::Client::connect(&state);
    let restored = after_client.view_after(&LocalRequest::View);
    assert!(!serde_json::to_string(&restored)?.contains(code));
    assert_eq!(
        restored.fleet.pairing.unwrap().status,
        PairingStatus::Revoked
    );
    assert!(
        after_revoke.child.try_wait()?.is_none(),
        "coordinator stays healthy"
    );
    let wait_until = Instant::now() + Duration::from_secs(3);
    while let Some(remaining) = wait_until.checked_duration_since(Instant::now()) {
        match after_revoke.lines.as_ref().unwrap().recv_timeout(remaining) {
            Ok(line) => {
                assert!(
                    !line.starts_with("session builder.local: ok"),
                    "revoked worker must not reconnect after restart: {line}"
                );
            }
            Err(
                std::sync::mpsc::RecvTimeoutError::Timeout
                | std::sync::mpsc::RecvTimeoutError::Disconnected,
            ) => break,
        }
    }
    drop(worker_proc);
    let _ = after_client.call(&LocalRequest::Shutdown);
    drop(after_revoke);

    check_pairing_traces(&trace, code)?;
    for bytes in [
        fs::read(state.join("orbist.redb"))?,
        fs::read(log)?,
        worker_err_text.into_bytes(),
        wrong.stdout,
        wrong.stderr,
    ] {
        assert!(!bytes.windows(code.len()).any(|w| w == code.as_bytes()));
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn desktop_cancel_closes_the_listener_even_with_an_unfinished_handshake() -> anyhow::Result<()> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use orbist_protocol::{LocalReply, LocalRequest};
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("desk");
    let home = coordinator(&state, &[]);
    home.line_starting("listening ");
    let mut client = support::Client::connect(&state);
    let pin = orbist_headless::desktop_key(&dir.path().join("worker"))?;
    let offer = desktop_invitation(&mut client, &pin);
    let data = serde_json::to_value(&offer)?;
    let code = data["join_code"].as_str().unwrap();
    let payload = URL_SAFE_NO_PAD.decode(code.strip_prefix("L.").unwrap())?;
    let addr = SocketAddr::from((
        [127, 0, 0, 1],
        u16::from_be_bytes([payload[16], payload[17]]),
    ));
    let _stalled = std::net::TcpStream::connect(addr)?;
    let reply = client.call(&LocalRequest::CancelPairing {
        offer_id: offer.offer_id,
    });
    assert!(matches!(reply, LocalReply::Done));
    assert!(std::net::TcpStream::connect(addr).is_err());
    Ok(())
}

#[test]
fn explicit_lan_code_in_argv_still_warns() -> anyhow::Result<()> {
    let out = headless()
        .args(["worker", "--join", "L.invalid"])
        .output()?;
    assert_eq!(warnings(&out), 1);
    assert!(!String::from_utf8_lossy(&out.stderr).contains("L.invalid"));
    Ok(())
}
