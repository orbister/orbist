use std::collections::{BTreeMap, BTreeSet};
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

#[cfg(target_os = "linux")]
pub(super) fn opener(pid: u32) -> bool {
    orbist_trace::skip!("The opener waiter owns this process's exit status");
    OPENERS
        .lock()
        .is_ok_and(|entries| entries.contains_key(&pid))
}

fn classify(
    peer: (u32, u64),
    service: u32,
    snapshot: &BTreeMap<u32, Process>,
    runs: &Runs,
) -> LocalPeer {
    orbist_trace::skip!("Pure classification of kernel-provided local process ancestry");
    let (mut pid, expected) = peer;
    if snapshot.get(&pid).is_none_or(|p| p.started != expected) {
        return LocalPeer::Unknown(PeerIssue::Identity);
    }
    if snapshot[&pid].marked.is_none() {
        return LocalPeer::Unknown(PeerIssue::Sandbox);
    }
    let mut visited = BTreeSet::new();
    let mut child_started = expected;
    let mut managed = false;
    let mut complete = true;
    while pid != 0 && visited.insert(pid) {
        let Some(process) = snapshot.get(&pid) else {
            return LocalPeer::Unknown(PeerIssue::Parent);
        };
        if process.started == 0 || process.started > child_started {
            return LocalPeer::Unknown(PeerIssue::Identity);
        }
        if let Some((started, task)) = runs.get(&pid)
            && *started == process.started
        {
            return LocalPeer::Managed(Some(task.clone()));
        }
        if pid == service && pid != peer.0 {
            return LocalPeer::Managed(None);
        }
        managed |= process.marked == Some(true);
        complete &= process.marked.is_some();
        if process.root {
            return if managed {
                LocalPeer::Managed(None)
            } else if complete {
                LocalPeer::Owner
            } else {
                LocalPeer::Unknown(PeerIssue::Parent)
            };
        }
        child_started = process.started;
        pid = process.parent;
    }
    LocalPeer::Unknown(PeerIssue::Parent)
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
fn marker(pid: u32, parent: u32) -> Option<bool> {
    orbist_trace::skip!("Inspect only managed membership and discard environment contents");
    if pid == 1 {
        return Some(false);
    }
    let groups = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    if groups
        .split('/')
        .any(|part| part.starts_with("orbist-run-"))
    {
        return Some(true);
    }
    if let Ok(bytes) = std::fs::read(format!("/proc/{pid}/environ")) {
        return Some(
            bytes
                .split(|byte| *byte == 0)
                .any(|field| field == MARKER.as_bytes()),
        );
    }
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let uid: u32 = status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    (uid != rustix::process::getuid().as_raw() || user_manager(&groups, uid, parent))
        .then_some(false)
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
        let marked = marker(cursor, parent);
        rows.insert(
            cursor,
            Process {
                parent,
                started,
                marked,
                root: cursor == 1,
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
            let mut terminal = Command::new("/bin/cat").stdin(std::process::Stdio::piped()).spawn()?;
            let peer = local_instance(terminal.id()).unwrap();
            let result = classify(peer, u32::MAX, &snapshot(peer.0), &Runs::new());
            terminal.wait()?;
            assert_eq!(result, LocalPeer::Owner);
            return Ok(());
        }
        let test = "execution::peers::tests::terminal_processes_have_a_clean_session";
        if let Ok(output) = Command::new("unshare")
            .args(["--user", "--map-root-user", "--pid", "--fork", "--mount-proc"])
            .arg(exe).args(["--exact", test]).env("ORBIST_SESSION_TEST", "1").output()
            && !String::from_utf8_lossy(&output.stderr).contains("Operation not permitted")
        {
            assert!(output.status.success(), "{output:?}");
        }
        let dir = tempfile::tempdir()?;
        let socket = dir.path().join("tmux");
        if let Ok(output) = Command::new("tmux").arg("-S").arg(&socket)
            .args(["new-session", "-d", "-P", "-F", "#{pane_pid}", "/bin/cat"]).output()
        {
            assert!(output.status.success(), "{output:?}");
            let pid = String::from_utf8_lossy(&output.stdout).trim().parse().unwrap();
            let peer = local_instance(pid).unwrap();
            let result = local_peer(peer);
            Command::new("tmux").arg("-S").arg(socket).arg("kill-server").status()?;
            assert_eq!(result, LocalPeer::Owner);
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_and_terminal_launch_paths() {
        let row = |parent, started| Process {
            parent,
            started,
            root: parent == 0,
            marked: Some(false),
        };
        let mut boundary = BTreeMap::from([(2, row(0, 10)), (3, row(2, 11))]);
        boundary.get_mut(&3).unwrap().marked = None;
        boundary.get_mut(&2).unwrap().marked = Some(true);
        assert_eq!(classify((3, 11), 4, &boundary, &Runs::new()), LocalPeer::Managed(None));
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
        for parent in [0, 3, 9] {
            rows.insert(3, row(parent, 11));
            assert_eq!(peer(&rows), LocalPeer::Unknown(PeerIssue::Parent));
        }
    }
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(10)]
fn managed_instances_are_never_owners() {
    orbist_trace::skip!("Bounded verification of two process identities outside runtime");
    let root = u64::from(kani::any::<u8>());
    let child = u64::from(kani::any::<u8>());
    let rows = BTreeMap::from([
        (
            1,
            Process {
                parent: 0,
                started: root,
                marked: Some(false),
                root: true,
            },
        ),
        (
            2,
            Process {
                parent: 1,
                started: child,
                marked: Some(kani::any()),
                root: false,
            },
        ),
    ]);
    assert_ne!(
        classify((2, child), 1, &rows, &Runs::new()),
        LocalPeer::Owner
    );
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
