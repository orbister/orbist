use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalPeer {
    Owner,
    Managed(Option<String>),
    Unknown(PeerIssue),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeerIssue {
    Identity,
    Parent,
    Sandbox,
    Session,
}

#[derive(Clone, Copy)]
struct Process {
    parent: u32,
    started: u64,
    marked: Option<bool>,
    root: bool,
    other: bool,
}

const MARKER: &str = "ORBIST_MANAGED_RUN=1";
type Runs = BTreeMap<u32, (u64, String)>;
static RUNS: Mutex<Runs> = Mutex::new(BTreeMap::new());
static OPENERS: Mutex<BTreeMap<u32, u64>> = Mutex::new(BTreeMap::new());

pub(super) struct Opener(u32, u64);

pub(super) fn register_opener(pid: u32) -> Option<Opener> {
    orbist_trace::skip!("Track the live user program separately from managed runs");
    let (_, started) = local_instance(pid)?;
    OPENERS.lock().ok()?.insert(pid, started);
    Some(Opener(pid, started))
}

impl Drop for Opener {
    fn drop(&mut self) {
        orbist_trace::skip!("Release the opener registration after its waiter finishes");
        if let Ok(mut entries) = OPENERS.lock()
            && entries.get(&self.0) == Some(&self.1)
        {
            entries.remove(&self.0);
        }
    }
}

fn classify(
    peer: (u32, u64),
    service: u32,
    snapshot: &BTreeMap<u32, Process>,
    runs: &Runs,
) -> LocalPeer {
    orbist_trace::skip!("Pure classification of kernel-provided local process ancestry");
    classify_in(
        peer,
        service,
        snapshot.len(),
        |pid| snapshot.get(&pid),
        |pid| runs.get(&pid),
    )
}

fn classify_in<'a>(
    peer: (u32, u64),
    service: u32,
    known: usize,
    process_of: impl Fn(u32) -> Option<&'a Process>,
    run_of: impl Fn(u32) -> Option<&'a (u64, String)>,
) -> LocalPeer {
    orbist_trace::skip!("Pure walk over local process ancestry through bounded lookups");
    let (mut pid, expected) = peer;
    if process_of(pid).is_none_or(|p| p.started != expected) {
        return LocalPeer::Unknown(PeerIssue::Identity);
    }
    let mut child_started = expected;
    let mut managed = false;
    let mut gap = None;
    let verdict = |managed: bool, issue: Option<PeerIssue>| {
        if managed {
            LocalPeer::Managed(None)
        } else {
            issue.map_or(LocalPeer::Owner, LocalPeer::Unknown)
        }
    };
    for _ in 0..known {
        let Some(process) = process_of(pid) else {
            return verdict(managed, Some(PeerIssue::Parent));
        };
        if process.started == 0 || process.started > child_started {
            return verdict(managed, Some(PeerIssue::Identity));
        }
        if let Some((started, task)) = run_of(pid)
            && *started == process.started
        {
            return LocalPeer::Managed(Some(task.clone()));
        }
        if pid == service && pid != peer.0 {
            return LocalPeer::Managed(None);
        }
        managed |= process.marked == Some(true);
        let boundary =
            process.parent == 0 || process_of(process.parent).is_some_and(|parent| parent.other);
        if process.marked.is_none() && !boundary && gap.is_none() {
            gap = Some(if pid == peer.0 {
                PeerIssue::Sandbox
            } else {
                PeerIssue::Parent
            });
        }
        if process.root || process.parent == 0 {
            return verdict(managed, gap);
        }
        child_started = process.started;
        pid = process.parent;
    }
    verdict(managed, Some(PeerIssue::Parent))
}

#[cfg(target_os = "linux")]
fn stat(pid: u32) -> Option<(u32, u64)> {
    orbist_trace::skip!("Reads parent and start ticks without recording process arguments");
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut fields = text.rsplit_once(')')?.1.split_whitespace();
    if matches!(fields.next()?, "Z" | "X") {
        return None;
    }
    Some((fields.next()?.parse().ok()?, fields.nth(17)?.parse().ok()?))
}

#[cfg(target_os = "linux")]
fn group(pid: u32) -> Option<std::path::PathBuf> {
    orbist_trace::skip!("Reads only the unified control group of a local process");
    let raw = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let path = raw.lines().find_map(|line| line.strip_prefix("0::/"))?;
    if path.split('/').any(|part| part == "..") {
        return None;
    }
    Some(std::path::Path::new("/sys/fs/cgroup").join(path))
}

#[cfg(target_os = "linux")]
pub(super) fn delegated() -> bool {
    orbist_trace::skip!("Check cgroup delegation once without logging system paths");
    group(std::process::id()).is_some_and(|base| {
        let path = base.join(format!("orbist-probe-{}", std::process::id()));
        std::fs::create_dir(&path).is_ok() && std::fs::remove_dir(path).is_ok()
    })
}

#[cfg(target_os = "linux")]
fn user_manager(groups: &str, uid: u32, parent: u32) -> bool {
    orbist_trace::skip!("Verify the systemd user manager by its kernel scope and parent");
    parent == 1
        && groups.lines().any(|line| {
            line == format!("0::/user.slice/user-{uid}.slice/user@{uid}.service/init.scope")
        })
}

#[cfg(target_os = "linux")]
fn marker(pid: u32, parent: u32) -> (Option<bool>, bool) {
    orbist_trace::skip!("Inspect only managed membership and discard environment contents");
    if pid == 1 {
        return (Some(false), false);
    }
    let Ok(groups) = std::fs::read_to_string(format!("/proc/{pid}/cgroup")) else {
        return (None, false);
    };
    if groups
        .split('/')
        .any(|part| part.starts_with("orbist-run-"))
    {
        return (Some(true), false);
    }
    if let Ok(bytes) = std::fs::read(format!("/proc/{pid}/environ")) {
        let marked = bytes
            .split(|byte| *byte == 0)
            .any(|field| field == MARKER.as_bytes());
        return (Some(marked), false);
    }
    let uid = std::fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("Uid:"))?
                .split_whitespace()
                .next()?
                .parse::<u32>()
                .ok()
        });
    let other = uid.is_some_and(|uid| uid != rustix::process::getuid().as_raw());
    let manager = uid.is_some_and(|uid| user_manager(&groups, uid, parent));
    ((other || manager).then_some(false), other)
}

#[cfg(target_os = "linux")]
fn snapshot(pid: u32) -> BTreeMap<u32, Process> {
    orbist_trace::skip!("Only the classification leaves this private process snapshot");
    let mut rows = BTreeMap::new();
    let mut cursor = pid;
    while cursor != 0 && !rows.contains_key(&cursor) && rows.len() < 256 {
        let Some((parent, started)) = stat(cursor) else {
            break;
        };
        let (marked, other) = marker(cursor, parent);
        rows.insert(
            cursor,
            Process {
                parent,
                started,
                marked,
                root: cursor == 1,
                other,
            },
        );
        cursor = parent;
    }
    rows
}

#[cfg(windows)]
fn creation(pid: u32) -> Option<u64> {
    orbist_trace::skip!(
        "Check pipe client lifetime and precise creation time on one process handle"
    );
    use winsafe::co::{PROCESS, WAIT};
    let access = PROCESS::QUERY_LIMITED_INFORMATION | PROCESS::SYNCHRONIZE;
    let handle = winsafe::HPROCESS::OpenProcess(access, false, pid).ok()?;
    let created = handle.GetProcessTimes().ok()?.0;
    (handle.WaitForSingleObject(Some(0)) == Ok(WAIT::TIMEOUT)).then(|| u64::from(created))
}

#[cfg(not(any(target_os = "linux", windows)))]
fn session_root(parent: u32) -> bool {
    orbist_trace::skip!("Use the kernel parent link to the system session manager");
    parent == 1
}

#[cfg(not(target_os = "linux"))]
fn snapshot(pid: u32) -> BTreeMap<u32, Process> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};
    orbist_trace::skip!("Read only the local caller and its ancestors on a blocking worker");
    let mut system = System::new();
    #[cfg(windows)]
    let shell = winsafe::HWND::GetShellWindow().map(|window| window.GetWindowThreadProcessId().1);
    let mut rows = BTreeMap::new();
    let mut cursor = pid;
    while cursor != 0 && !rows.contains_key(&cursor) && rows.len() < 256 {
        let target = Pid::from_u32(cursor);
        let kind = ProcessRefreshKind::new().with_environ(UpdateKind::Always);
        system.refresh_processes_specifics(ProcessesToUpdate::Some(&[target]), kind);
        let Some(process) = system.process(target) else {
            break;
        };
        if matches!(
            process.status(),
            ProcessStatus::Zombie | ProcessStatus::Dead
        ) {
            break;
        }
        #[cfg(windows)]
        let Some(started) = creation(cursor) else {
            break;
        };
        #[cfg(windows)]
        let root = Some(cursor) == shell;
        let parent = process.parent().map_or(0, Pid::as_u32);
        #[cfg(not(windows))]
        let (started, root) = (process.start_time(), session_root(parent));
        rows.insert(
            cursor,
            Process {
                parent,
                started,
                root,
                marked: (cursor != pid || !process.environ().is_empty())
                    .then(|| process.environ().iter().any(|entry| entry == MARKER)),
                other: false,
            },
        );
        if root {
            break;
        }
        cursor = parent;
    }
    rows
}

#[must_use]
pub fn local_instance(pid: u32) -> Option<(u32, u64)> {
    orbist_trace::skip!("Cache the kernel peer instance without persisting its metadata");
    #[cfg(target_os = "linux")]
    let started = stat(pid)?.1;
    #[cfg(windows)]
    let started = creation(pid)?;
    #[cfg(not(any(windows, target_os = "linux")))]
    let started = {
        use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
        let mut system = System::new();
        let target = Pid::from_u32(pid);
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[target]),
            ProcessRefreshKind::new(),
        );
        system.process(target)?.start_time()
    };
    (started != 0).then_some((pid, started))
}

#[must_use]
pub fn local_peer(peer: (u32, u64)) -> LocalPeer {
    orbist_trace::skip!("The service records refused actions without process metadata");
    if peer.0 == std::process::id() && local_instance(peer.0) == Some(peer) {
        return LocalPeer::Owner;
    }
    let mut rows = snapshot(peer.0);
    if let Ok(entries) = OPENERS.lock() {
        for (pid, process) in &mut rows {
            if process.parent == std::process::id() && entries.get(pid) == Some(&process.started) {
                process.root = true;
            }
        }
    }
    if local_instance(peer.0) != Some(peer) {
        return LocalPeer::Unknown(PeerIssue::Identity);
    }
    let Ok(runs) = RUNS.lock() else {
        return LocalPeer::Unknown(PeerIssue::Identity);
    };
    let result = classify(peer, std::process::id(), &rows, &runs);
    #[cfg(windows)]
    if matches!(
        result,
        LocalPeer::Unknown(PeerIssue::Parent | PeerIssue::Sandbox)
    ) {
        return LocalPeer::Unknown(PeerIssue::Session);
    }
    result
}

pub(super) struct ManagedRun {
    pid: u32,
    #[cfg(target_os = "linux")]
    group: Option<std::path::PathBuf>,
}

impl ManagedRun {
    pub(super) fn register(pid: u32, task: &str) -> Self {
        orbist_trace::skip!("The launcher records the managed run without process information");
        #[cfg(target_os = "linux")]
        let group = group(pid).and_then(|base| {
            let path = base.join(format!("orbist-run-{pid}"));
            std::fs::create_dir(&path).ok()?;
            if std::fs::write(path.join("cgroup.procs"), pid.to_string()).is_err() {
                std::fs::remove_dir(&path).ok();
                return None;
            }
            Some(path)
        });
        if let Some((_, started)) = local_instance(pid)
            && let Ok(mut runs) = RUNS.lock()
        {
            runs.insert(pid, (started, task.to_owned()));
        }
        Self {
            pid,
            #[cfg(target_os = "linux")]
            group,
        }
    }
}

impl Drop for ManagedRun {
    fn drop(&mut self) {
        orbist_trace::skip!("Private process registration ends with the driver");
        if let Ok(mut runs) = RUNS.lock() {
            runs.remove(&self.pid);
        }
        #[cfg(target_os = "linux")]
        if let Some(path) = &self.group {
            std::fs::remove_dir(path).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn terminal_processes_have_a_clean_session() -> std::io::Result<()> {
        use std::process::Command;
        let exe = std::env::current_exe()?;
        if std::env::var_os("ORBIST_SESSION_TEST").is_some() {
            let mut terminal = Command::new("/bin/cat")
                .stdin(std::process::Stdio::piped())
                .spawn()?;
            let peer = local_instance(terminal.id()).unwrap();
            let result = classify(peer, u32::MAX, &snapshot(peer.0), &Runs::new());
            terminal.wait()?;
            assert_eq!(result, LocalPeer::Owner);
            return Ok(());
        }
        let test = "execution::peers::tests::terminal_processes_have_a_clean_session";
        if let Ok(output) = Command::new("unshare")
            .args([
                "--user",
                "--map-root-user",
                "--pid",
                "--fork",
                "--mount-proc",
            ])
            .arg(exe)
            .args(["--exact", test])
            .env("ORBIST_SESSION_TEST", "1")
            .output()
            && !String::from_utf8_lossy(&output.stderr).contains("Operation not permitted")
        {
            assert!(output.status.success(), "{output:?}");
        } else {
            skipped("new user and process namespaces are unavailable")?;
        }
        let dir = tempfile::tempdir()?;
        let socket = dir.path().join("tmux");
        if let Ok(output) = Command::new("tmux")
            .arg("-S")
            .arg(&socket)
            .args(["new-session", "-d", "-P", "-F", "#{pane_pid}", "/bin/cat"])
            .output()
        {
            assert!(output.status.success(), "{output:?}");
            let pid = String::from_utf8_lossy(&output.stdout)
                .trim()
                .parse()
                .unwrap();
            let peer = local_instance(pid).unwrap();
            let result = local_peer(peer);
            Command::new("tmux")
                .arg("-S")
                .arg(socket)
                .arg("kill-server")
                .status()?;
            assert_eq!(result, LocalPeer::Owner);
        } else {
            skipped("tmux is not installed")?;
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn skipped(reason: &str) -> std::io::Result<()> {
        use std::io::Write;
        writeln!(std::io::stderr(), "skipped: {reason}")
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_and_terminal_launch_paths() {
        let row = |parent, started| Process {
            parent,
            started,
            root: parent == 0,
            marked: Some(false),
            other: false,
        };
        let mut boundary = BTreeMap::from([(2, row(0, 10)), (3, row(2, 11))]);
        boundary.get_mut(&3).unwrap().marked = None;
        boundary.get_mut(&2).unwrap().marked = Some(true);
        assert_eq!(
            classify((3, 11), 4, &boundary, &Runs::new()),
            LocalPeer::Managed(None)
        );
        let root = row(0, 1);
        let launcher = row(1, 10);
        let manager = Process {
            marked: user_manager(
                "0::/user.slice/user-42.slice/user@42.service/init.scope\n",
                42,
                1,
            )
            .then_some(false),
            ..launcher
        };
        assert!(!user_manager(
            "0::/user.slice/user-42.slice/user@42.service/init.scope\n",
            42,
            3
        ));
        for (name, parent, started) in [
            ("launcher", launcher, 21),
            ("autostart", launcher, 11),
            ("systemd user unit", manager, 21),
            ("existing tmux", launcher, 19),
            ("SSH", launcher, 22),
        ] {
            let rows = BTreeMap::from([
                (1, root),
                (2, parent),
                (3, row(2, started)),
                (4, row(1, 20)),
            ]);
            assert_eq!(
                classify((3, started), 4, &rows, &Runs::new()),
                LocalPeer::Owner,
                "{name}"
            );
        }
    }

    #[test]
    fn unreadable_ancestors_end_a_session_only_at_another_user_or_no_parent() {
        let row = |parent, started| Process {
            parent,
            started,
            marked: Some(false),
            root: parent == 0 && started == 1,
            other: false,
        };
        let hidden = |parent, started| Process {
            marked: None,
            ..row(parent, started)
        };
        let peer = |rows: &BTreeMap<u32, Process>| classify((4, 14), 99, rows, &Runs::new());
        let login = Process {
            other: true,
            ..row(1, 5)
        };
        let ssh = BTreeMap::from([
            (1, row(0, 1)),
            (2, login),
            (3, hidden(2, 12)),
            (4, row(3, 14)),
        ]);
        assert_eq!(peer(&ssh), LocalPeer::Owner, "SSH login");
        let container = BTreeMap::from([(3, hidden(0, 12)), (4, row(3, 14))]);
        assert_eq!(peer(&container), LocalPeer::Owner, "container entry");
        let exec = BTreeMap::from([(4, row(0, 14))]);
        assert_eq!(peer(&exec), LocalPeer::Owner, "no visible parent");
        let same_user = BTreeMap::from([
            (1, row(0, 1)),
            (2, row(1, 5)),
            (3, hidden(2, 12)),
            (4, row(3, 14)),
        ]);
        assert_eq!(peer(&same_user), LocalPeer::Unknown(PeerIssue::Parent));
        let sandboxed = BTreeMap::from([(1, row(0, 1)), (2, row(1, 5)), (4, hidden(2, 14))]);
        assert_eq!(peer(&sandboxed), LocalPeer::Unknown(PeerIssue::Sandbox));
        let behind_login = BTreeMap::from([(1, row(0, 1)), (2, login), (4, hidden(2, 14))]);
        assert_eq!(peer(&behind_login), LocalPeer::Owner);
        for mut rows in [ssh, container, same_user, sandboxed] {
            let parent = rows.get(&3).map_or(2, |hidden| hidden.parent);
            rows.insert(
                3,
                Process {
                    marked: Some(true),
                    ..row(parent, 12)
                },
            );
            rows.entry(2).and_modify(|login| login.marked = None);
            rows.insert(4, row(3, 14));
            assert_eq!(peer(&rows), LocalPeer::Managed(None));
        }
        let missing = BTreeMap::from([
            (
                3,
                Process {
                    marked: Some(true),
                    ..row(7, 12)
                },
            ),
            (4, hidden(3, 14)),
        ]);
        assert_eq!(peer(&missing), LocalPeer::Managed(None));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_unreadable_login_process_is_a_session_boundary() -> std::io::Result<()> {
        use std::process::{Command, Stdio};
        if std::env::var_os("ORBIST_LOGIN_TEST").is_some() {
            rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)?;
            let mut terminal = Command::new("/bin/cat").stdin(Stdio::piped()).spawn()?;
            std::io::Write::write_all(
                &mut std::io::stdout(),
                format!("{}\n", terminal.id()).as_bytes(),
            )?;
            std::io::Read::read(&mut std::io::stdin(), &mut [0])?;
            terminal.kill()?;
            return Ok(());
        }
        let mut login = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "execution::peers::tests::an_unreadable_login_process_is_a_session_boundary",
                "--nocapture",
            ])
            .env("ORBIST_LOGIN_TEST", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut line = String::new();
        let mut out = std::io::BufReader::new(login.stdout.take().unwrap());
        while line.trim().parse::<u32>().is_err() {
            line.clear();
            if std::io::BufRead::read_line(&mut out, &mut line)? == 0 {
                return Err(std::io::Error::other("no terminal"));
            }
        }
        let peer = local_instance(line.trim().parse().unwrap()).unwrap();
        let mut rows = snapshot(peer.0);
        let hidden = rows[&login.id()].marked;
        let service = u32::MAX;
        let same_user = classify(peer, service, &rows, &Runs::new());
        rows.get_mut(&std::process::id()).unwrap().other = true;
        let other_user = classify(peer, service, &rows, &Runs::new());
        let own = local_instance(std::process::id()).unwrap();
        let runner = classify(own, service, &snapshot(own.0), &Runs::new());
        drop(login.stdin.take());
        login.wait()?;
        assert_eq!(hidden, None);
        assert_eq!(same_user, LocalPeer::Unknown(PeerIssue::Parent));
        assert_eq!(other_user, runner);
        Ok(())
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn launcher_and_service_share_a_local_session() {
        let peer = local_instance(std::process::id()).unwrap();
        assert_eq!(local_peer(peer), LocalPeer::Owner);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn launchd_children_are_session_roots() {
        assert!(session_root(1));
        assert!(!session_root(0));
        assert!(!session_root(12));
    }

    #[test]
    fn local_peers_need_a_complete_live_chain_and_the_original_instance() {
        let runs = Runs::from([(2, (10, "task".into()))]);
        let row = |parent, started| Process {
            parent,
            started,
            marked: Some(false),
            root: parent == 0 && started == 1,
            other: false,
        };
        let mut rows = BTreeMap::from([(1, row(0, 1)), (2, row(1, 10)), (3, row(2, 11))]);
        let peer = |rows: &BTreeMap<_, _>| classify((3, 11), 8, rows, &runs);
        assert_eq!(peer(&rows), LocalPeer::Managed(Some("task".into())));
        rows.insert(
            2,
            Process {
                marked: None,
                ..row(1, 9)
            },
        );
        assert_eq!(peer(&rows), LocalPeer::Unknown(PeerIssue::Parent));
        rows.remove(&2);
        assert_eq!(peer(&rows), LocalPeer::Unknown(PeerIssue::Parent));
        rows.insert(2, row(1, 12));
        assert_eq!(peer(&rows), LocalPeer::Unknown(PeerIssue::Identity));
        rows.insert(3, row(1, 11));
        assert_eq!(peer(&rows), LocalPeer::Owner);
        rows.insert(3, row(1, 12));
        assert_eq!(peer(&rows), LocalPeer::Unknown(PeerIssue::Identity));
        rows.insert(
            3,
            Process {
                marked: None,
                ..row(1, 11)
            },
        );
        assert_eq!(peer(&rows), LocalPeer::Unknown(PeerIssue::Sandbox));
        rows.insert(
            3,
            Process {
                marked: Some(true),
                ..row(1, 11)
            },
        );
        assert_eq!(peer(&rows), LocalPeer::Managed(None));
        rows.insert(3, row(8, 11));
        rows.insert(8, row(1, 8));
        assert_eq!(peer(&rows), LocalPeer::Managed(None));
        for parent in [3, 9] {
            rows.insert(3, row(parent, 11));
            assert_eq!(peer(&rows), LocalPeer::Unknown(PeerIssue::Parent));
        }
    }
}

#[cfg(all(target_os = "linux", test))]
#[test]
fn user_opener_is_distinct_from_a_managed_child() -> std::io::Result<()> {
    let mut child = std::process::Command::new("/bin/cat")
        .stdin(std::process::Stdio::piped())
        .spawn()?;
    let peer = local_instance(child.id()).ok_or_else(|| std::io::Error::other("no child"))?;
    assert_eq!(local_peer(peer), LocalPeer::Managed(None));
    let _opener = register_opener(child.id());
    assert_eq!(local_peer(peer), LocalPeer::Owner);
    drop(child.stdin.take());
    assert!(child.wait()?.success());
    assert_eq!(local_peer(peer), LocalPeer::Unknown(PeerIssue::Identity));
    Ok(())
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    #[kani::unwind(3)]
    fn classify_in__a_child_of_the_service_is_never_the_owner() {
        let root = u64::from(kani::any::<u8>());
        let child = u64::from(kani::any::<u8>());
        let service = Process {
            parent: 0,
            started: root,
            marked: Some(false),
            root: true,
            other: false,
        };
        let caller = Process {
            parent: 1,
            started: child,
            marked: Some(kani::any()),
            root: false,
            other: false,
        };
        let peer = super::classify_in(
            (2, child),
            1,
            2,
            |pid| match pid {
                1 => Some(&service),
                2 => Some(&caller),
                _ => None,
            },
            |_| None,
        );
        kani::cover!(matches!(peer, LocalPeer::Managed(None)));
        assert!(!matches!(peer, LocalPeer::Owner));
    }
}
