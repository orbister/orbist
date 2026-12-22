use orbist_domain::projects::NavigationTarget;
use orbist_fleet::{Cleanup, Coordinator, Identity, Job, MemberStatus, Processes, ReplicaError};
use orbist_protocol::NodeKey;
use orbist_store::Scope;
use serde::Deserialize;
use std::collections::BTreeMap;

use super::catalog::Ledger;
use super::{Journal, projects};
use crate::{
    execution::{self, Routed},
    journal,
    work::{self, Task},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub node: NodeKey,
    pub status: MemberStatus,
}

#[derive(Deserialize)]
struct Keyed {
    id: NodeKey,
}

pub fn members(home: &Coordinator) -> Result<Vec<Member>, ReplicaError> {
    Ok(home
        .records(Scope::Devices)?
        .into_iter()
        .filter_map(|record| serde_json::from_value::<Keyed>(record.value).ok())
        .filter_map(|keyed| {
            let status = home.status(&keyed.id, home.now())?;
            (status.liveness != orbist_fleet::Liveness::Revoked).then_some(Member {
                node: keyed.id,
                status,
            })
        })
        .collect())
}

pub fn jobs(home: &Coordinator) -> Result<Vec<Job>, ReplicaError> {
    journal::list(home, "job/")
}

pub fn remove_job(home: &mut Coordinator, scope: &str, pid: u32) -> Result<(), ReplicaError> {
    home.commit_with(None, &[journal::delete(format!("job/{scope}/{pid}"))])
        .map_err(|_| ReplicaError::Unreplicated)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct HostProcesses;

#[cfg(target_os = "linux")]
fn command_line(pid: u32) -> Vec<u8> {
    orbist_trace::skip!("Command lines can contain private arguments");
    std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn linux_process_identity(pid: u32) -> Option<Identity> {
    orbist_trace::skip!("Reads /proc metadata for a registered process ID");
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let close = stat.rfind(')')?;
    let started = stat
        .get(close + 1..)?
        .split_whitespace()
        .nth(19)?
        .parse::<u64>()
        .ok()?;
    let own = command_line(std::process::id());
    let mut raw = Vec::new();
    for _ in 0..50 {
        raw = command_line(pid);
        if pid == std::process::id() || !own.starts_with(&raw) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let cmdline = raw
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    let command = if cmdline.is_empty() {
        let open = stat.find('(')?;
        stat.get(open + 1..close)?.to_owned()
    } else {
        cmdline
    };
    Some(Identity { started, command })
}

#[cfg(all(unix, not(target_os = "linux")))]
fn unix_process_identity(pid: u32) -> Option<Identity> {
    use sha2::{Digest, Sha256};

    orbist_trace::skip!("Reads ps metadata for a registered process ID");
    let pid_text = pid.to_string();
    let started_out = std::process::Command::new("ps")
        .args(["-p", &pid_text, "-o", "lstart="])
        .output()
        .ok()?;
    if !started_out.status.success() {
        return None;
    }
    let started_raw = String::from_utf8_lossy(&started_out.stdout);
    let started_trimmed = started_raw.trim();
    if started_trimmed.is_empty() {
        return None;
    }
    let command_out = std::process::Command::new("ps")
        .args(["-p", &pid_text, "-o", "command="])
        .output()
        .ok()?;
    if !command_out.status.success() {
        return None;
    }
    let command = String::from_utf8_lossy(&command_out.stdout)
        .trim()
        .to_owned();
    if command.is_empty() {
        return None;
    }
    let digest = Sha256::digest(started_trimmed.as_bytes());
    let mut head = [0_u8; 8];
    head.copy_from_slice(&digest[..8]);
    Some(Identity {
        started: u64::from_le_bytes(head),
        command,
    })
}

#[cfg(target_os = "linux")]
fn linux_proc_stat(pid: u32) -> Option<(char, u32, u32, u64)> {
    orbist_trace::skip!("Reads /proc/<pid>/stat fields for verified process-tree cleanup");
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let close = stat.rfind(')')?;
    let mut fields = stat.get(close + 1..)?.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let parent = fields.next()?.parse::<u32>().ok()?;
    let group = fields.next()?.parse::<u32>().ok()?;
    let started = fields.nth(16)?.parse::<u64>().ok()?;
    Some((state, parent, group, started))
}

#[cfg(unix)]
fn unix_exited(pid: u32) -> bool {
    use rustix::process::{Pid, test_kill_process};
    orbist_trace::skip!("Only ESRCH proves absence when process metadata cannot be read");
    i32::try_from(pid)
        .ok()
        .and_then(Pid::from_raw)
        .is_some_and(|pid| test_kill_process(pid) == Err(rustix::io::Errno::SRCH))
}

#[cfg(target_os = "linux")]
fn linux_pid_alive(pid: u32, started: u64) -> bool {
    orbist_trace::skip!("Checks whether a specific process instance is still alive");
    linux_proc_stat(pid)
        .is_some_and(|(state, _, _, current)| current == started && !matches!(state, 'Z' | 'X'))
}

#[cfg(target_os = "linux")]
fn linux_self_lineage() -> std::collections::BTreeSet<u32> {
    orbist_trace::skip!("Collects current process and ancestors to exclude from cleanup signals");
    let mut lineage = std::collections::BTreeSet::new();
    let mut cursor = std::process::id();
    while cursor != 0 && lineage.insert(cursor) {
        cursor = linux_proc_stat(cursor).map_or(0, |(_, ppid, _, _)| ppid);
    }
    lineage
}

#[cfg(target_os = "linux")]
fn linux_owned_tree(root: u32) -> Vec<(u32, u64)> {
    use std::collections::{BTreeMap, BTreeSet, VecDeque};

    orbist_trace::skip!("Collects verified descendants of a registered task process");
    let Some((root_state, _, root_pgid, root_started)) = linux_proc_stat(root) else {
        return Vec::new();
    };
    if matches!(root_state, 'Z' | 'X') {
        return Vec::new();
    }
    let lineage = linux_self_lineage();
    if lineage.contains(&root) {
        return Vec::new();
    }
    let own_pgid = linux_proc_stat(std::process::id()).map(|(_, _, pgid, _)| pgid);
    let dedicated_group = root_pgid == root && own_pgid != Some(root);

    let mut children: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut infos: BTreeMap<u32, (char, u32, u64)> = BTreeMap::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            if let Some((state, ppid, pgid, started)) = linux_proc_stat(pid) {
                children.entry(ppid).or_default().push(pid);
                infos.insert(pid, (state, pgid, started));
            }
        }
    }

    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    let mut ordered = Vec::new();
    visited.insert(root);
    queue.push_back(root);
    ordered.push((root, root_started));

    if dedicated_group {
        for (&pid, &(state, pgid, started)) in &infos {
            if pgid == root
                && !matches!(state, 'Z' | 'X')
                && !lineage.contains(&pid)
                && visited.insert(pid)
            {
                queue.push_back(pid);
                ordered.push((pid, started));
            }
        }
    }

    while let Some(parent) = queue.pop_front() {
        if let Some(kids) = children.get(&parent) {
            for &kid in kids {
                if lineage.contains(&kid) || !visited.insert(kid) {
                    continue;
                }
                if let Some(&(state, _, started)) = infos.get(&kid)
                    && !matches!(state, 'Z' | 'X')
                {
                    queue.push_back(kid);
                    ordered.push((kid, started));
                }
            }
        }
    }
    ordered.reverse();
    ordered
}

#[cfg(target_os = "linux")]
fn terminate_linux_tree(pid: u32, expected: &Identity) -> bool {
    use rustix::process::{Pid, Signal, kill_process};
    use std::collections::BTreeMap;
    use std::time::{Duration, Instant};

    orbist_trace::skip!("Terminates and verifies exit of a registered Linux process tree");
    let mut tracked: BTreeMap<u32, u64> = linux_owned_tree(pid).into_iter().collect();
    if tracked.get(&pid) != Some(&expected.started) {
        return unix_exited(pid)
            || linux_proc_stat(pid).is_some_and(|(state, _, _, started)| {
                started == expected.started && matches!(state, 'Z' | 'X')
            });
    }
    for (&target, &started) in &tracked {
        if linux_pid_alive(target, started)
            && let Some(raw) = i32::try_from(target).ok().and_then(Pid::from_raw)
            && let Err(error) = kill_process(raw, Signal::TERM)
            && error != rustix::io::Errno::SRCH
        {
            orbist_trace::err!("cannot signal pid {target} with TERM: {error}");
        }
    }
    let term_deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < term_deadline && tracked.iter().any(|(&p, &s)| linux_pid_alive(p, s)) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let fresh = linux_owned_tree(pid);
    if fresh.last() == Some(&(pid, expected.started)) {
        for (p, s) in fresh {
            tracked.entry(p).or_insert(s);
        }
    }
    if tracked.iter().any(|(&p, &s)| linux_pid_alive(p, s)) {
        for (&target, &started) in &tracked {
            if linux_pid_alive(target, started)
                && let Some(raw) = i32::try_from(target).ok().and_then(Pid::from_raw)
                && let Err(error) = kill_process(raw, Signal::KILL)
                && error != rustix::io::Errno::SRCH
            {
                orbist_trace::err!("cannot signal pid {target} with KILL: {error}");
            }
        }
        let kill_deadline = Instant::now() + Duration::from_millis(300);
        while Instant::now() < kill_deadline && tracked.iter().any(|(&p, &s)| linux_pid_alive(p, s))
        {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    tracked.iter().all(|(&pid, &started)| {
        linux_proc_stat(pid).map_or_else(
            || unix_exited(pid),
            |(state, _, _, current)| current != started || matches!(state, 'Z' | 'X'),
        )
    })
}

#[cfg(all(unix, not(target_os = "linux")))]
fn unix_ps_snapshot() -> std::collections::BTreeMap<u32, (u32, u32, bool)> {
    orbist_trace::skip!("Snapshots Unix process parent and group metadata via ps");
    let mut map = std::collections::BTreeMap::new();
    let Ok(out) = std::process::Command::new("ps")
        .args(["-axo", "pid=,ppid=,pgid=,stat="])
        .output()
    else {
        return map;
    };
    if !out.status.success() {
        return map;
    }
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let mut parts = line.split_whitespace();
        let Some(pid) = parts.next().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let Some(parent) = parts.next().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let Some(group) = parts.next().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let stat = parts.next().unwrap_or_default();
        let alive = !stat.starts_with('Z') && !stat.starts_with('X');
        map.insert(pid, (parent, group, alive));
    }
    map
}

#[cfg(all(unix, not(target_os = "linux")))]
fn terminate_unix_tree(pid: u32, expected: &Identity) -> bool {
    use rustix::process::{Pid, Signal, kill_process};
    use std::collections::{BTreeMap, BTreeSet, VecDeque};
    use std::time::{Duration, Instant};

    orbist_trace::skip!("Terminates and verifies exit of a registered Unix process tree");
    let snap = unix_ps_snapshot();
    let Some(&(_, root_pgid, root_alive)) = snap.get(&pid) else {
        return unix_exited(pid);
    };
    if !root_alive {
        return true;
    }
    let mut lineage = BTreeSet::new();
    let mut cursor = std::process::id();
    while cursor != 0 && lineage.insert(cursor) {
        cursor = snap.get(&cursor).map_or(0, |&(ppid, _, _)| ppid);
    }
    if lineage.contains(&pid) {
        return false;
    }
    let own_pgid = snap.get(&std::process::id()).map(|&(_, pgid, _)| pgid);
    let dedicated_group = root_pgid == pid && own_pgid != Some(pid);

    let mut children: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (&p, &(ppid, _, _)) in &snap {
        children.entry(ppid).or_default().push(p);
    }
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    visited.insert(pid);
    queue.push_back(pid);
    if dedicated_group {
        for (&p, &(_, pgid, alive)) in &snap {
            if pgid == pid && alive && !lineage.contains(&p) && visited.insert(p) {
                queue.push_back(p);
            }
        }
    }
    while let Some(parent) = queue.pop_front() {
        if let Some(kids) = children.get(&parent) {
            for &kid in kids {
                if !lineage.contains(&kid)
                    && snap.get(&kid).is_some_and(|&(_, _, alive)| alive)
                    && visited.insert(kid)
                {
                    queue.push_back(kid);
                }
            }
        }
    }
    let Some(tracked) = visited
        .into_iter()
        .map(|p| unix_process_identity(p).map(|id| (p, id)))
        .collect::<Option<BTreeMap<u32, Identity>>>()
    else {
        return false;
    };
    if tracked.get(&pid) != Some(expected) {
        return false;
    }
    let is_still_alive = |target: u32, id: &Identity| {
        unix_ps_snapshot()
            .get(&target)
            .is_some_and(|&(_, _, alive)| alive)
            && unix_process_identity(target).as_ref() == Some(id)
    };
    for (&target, id) in &tracked {
        if is_still_alive(target, id)
            && let Some(raw) = i32::try_from(target).ok().and_then(Pid::from_raw)
            && let Err(error) = kill_process(raw, Signal::TERM)
            && error != rustix::io::Errno::SRCH
        {
            orbist_trace::err!("cannot signal pid {target} with TERM: {error}");
        }
    }
    let term_deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < term_deadline && tracked.iter().any(|(&p, id)| is_still_alive(p, id)) {
        std::thread::sleep(Duration::from_millis(10));
    }
    if tracked.iter().any(|(&p, id)| is_still_alive(p, id)) {
        for (&target, id) in &tracked {
            if is_still_alive(target, id)
                && let Some(raw) = i32::try_from(target).ok().and_then(Pid::from_raw)
                && let Err(error) = kill_process(raw, Signal::KILL)
                && error != rustix::io::Errno::SRCH
            {
                orbist_trace::err!("cannot signal pid {target} with KILL: {error}");
            }
        }
        let kill_deadline = Instant::now() + Duration::from_millis(300);
        while Instant::now() < kill_deadline && tracked.iter().any(|(&p, id)| is_still_alive(p, id))
        {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let final_snapshot = unix_ps_snapshot();
    tracked.keys().all(|&pid| {
        unix_exited(pid)
            || final_snapshot
                .get(&pid)
                .is_some_and(|&(_, _, alive)| !alive)
    })
}

#[cfg(any(windows, test))]
fn format_command(
    cmd: &[std::ffi::OsString],
    exe: Option<&std::path::Path>,
    name: &std::ffi::OsStr,
) -> String {
    orbist_trace::skip!("Formats process command metadata without tracing private arguments");
    let joined = cmd
        .iter()
        .filter(|part| !part.is_empty())
        .map(|part| part.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    if !joined.is_empty() {
        joined
    } else if let Some(path) = exe {
        path.to_string_lossy().into_owned()
    } else {
        name.to_string_lossy().into_owned()
    }
}

#[cfg(any(windows, test))]
fn snapshot_identity(
    start_time: u64,
    cmd: &[std::ffi::OsString],
    exe: Option<&std::path::Path>,
    name: &std::ffi::OsStr,
) -> Option<Identity> {
    orbist_trace::skip!("Validates process creation time and command metadata for identity checks");
    if start_time == 0 {
        return None;
    }
    let command = format_command(cmd, exe, name);
    if command.is_empty() {
        return None;
    }
    Some(Identity {
        started: start_time,
        command,
    })
}

#[cfg(any(windows, test))]
fn should_terminate_instance(expected: &Identity, observed: Option<&Identity>) -> bool {
    orbist_trace::skip!("Pure check ensuring only the matching process instance is terminated");
    expected.started != 0 && !expected.command.is_empty() && observed == Some(expected)
}

#[cfg(any(windows, test))]
fn owned_process_tree(
    root: u32,
    self_pid: u32,
    rows: &[(u32, Option<u32>, Identity)],
) -> Option<Vec<(u32, Identity)>> {
    use std::collections::{BTreeMap, BTreeSet, VecDeque};

    orbist_trace::skip!("Builds leaves-first owned process tree excluding self and ancestors");
    let mut parents: BTreeMap<u32, Option<u32>> = BTreeMap::new();
    let mut children: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut identities: BTreeMap<u32, Identity> = BTreeMap::new();
    for (pid, parent, identity) in rows {
        if parents.insert(*pid, *parent).is_some() {
            return None;
        }
        if let Some(ppid) = *parent {
            children.entry(ppid).or_default().push(*pid);
        }
        identities.insert(*pid, identity.clone());
    }

    let mut lineage = BTreeSet::new();
    let mut cursor = Some(self_pid);
    while let Some(current) = cursor {
        if current == 0 || !lineage.insert(current) {
            break;
        }
        cursor = parents.get(&current).copied().flatten();
    }
    if lineage.contains(&root) {
        return None;
    }
    let root_id = identities.get(&root)?.clone();
    if root_id.started == 0 || root_id.command.is_empty() {
        return None;
    }

    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    let mut ordered = Vec::new();
    visited.insert(root);
    queue.push_back(root);
    ordered.push((root, root_id));

    while let Some(parent) = queue.pop_front() {
        if let Some(kids) = children.get(&parent) {
            for &kid in kids {
                if lineage.contains(&kid) || !visited.insert(kid) {
                    return None;
                }
                let kid_id = identities.get(&kid)?;
                let parent_started = identities.get(&parent)?.started;
                if kid_id.started == 0
                    || kid_id.command.is_empty()
                    || kid_id.started == parent_started
                {
                    return None;
                }
                if kid_id.started > parent_started {
                    queue.push_back(kid);
                    ordered.push((kid, kid_id.clone()));
                }
            }
        }
    }
    ordered.reverse();
    Some(ordered)
}

#[cfg(windows)]
fn windows_handle_identity(process: &winsafe::HPROCESS) -> Option<Identity> {
    orbist_trace::skip!(
        "The process image and creation time stay local to registered job matching"
    );
    let started = u64::from(process.GetProcessTimes().ok()?.0);
    let image = process
        .QueryFullProcessImageName(winsafe::co::PROCESS_NAME::WIN32)
        .ok()?;
    snapshot_identity(
        started,
        &[],
        Some(std::path::Path::new(&image)),
        std::ffi::OsStr::new(""),
    )
}

#[cfg(windows)]
fn windows_process_identity(pid: u32) -> Option<Identity> {
    orbist_trace::skip!("Read precise creation time on a handle to the requested process");
    let process =
        winsafe::HPROCESS::OpenProcess(winsafe::co::PROCESS::QUERY_LIMITED_INFORMATION, false, pid)
            .ok()?;
    windows_handle_identity(&process)
}

#[cfg(windows)]
fn windows_processes() -> sysinfo::System {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    orbist_trace::skip!("Collect process ancestry without exposing arguments or environment");
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new());
    system
}

#[cfg(windows)]
fn windows_snapshot_rows() -> Vec<(u32, Option<u32>, Identity)> {
    orbist_trace::skip!("Preserve unreadable rows so missing credentials cannot imply exit");
    let cutoff = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |now| now.as_nanos() / 100 + 116_444_736_000_000_000);
    windows_processes()
        .processes()
        .values()
        .map(|process| {
            let pid = process.pid().as_u32();
            let parent = process.parent().map(sysinfo::Pid::as_u32);
            let identity = windows_process_identity(pid)
                .filter(|identity| u128::from(identity.started) <= cutoff)
                .unwrap_or(Identity {
                    started: 0,
                    command: String::new(),
                });
            (pid, parent, identity)
        })
        .collect()
}

#[cfg(windows)]
fn terminate_windows_tree(pid: u32, registered: &Identity) -> bool {
    use winsafe::{
        HPROCESS,
        co::{PROCESS, WAIT},
    };
    orbist_trace::skip!("Validate each handle before signaling and require a signaled exit");
    let Some(tree) = owned_process_tree(pid, std::process::id(), &windows_snapshot_rows()) else {
        return false;
    };
    if !should_terminate_instance(registered, tree.last().map(|(_, identity)| identity)) {
        return false;
    }
    let mut handles = Vec::new();
    for (target, expected) in tree {
        let access = PROCESS::QUERY_LIMITED_INFORMATION | PROCESS::TERMINATE | PROCESS::SYNCHRONIZE;
        let Ok(process) = HPROCESS::OpenProcess(access, false, target) else {
            return false;
        };
        if !should_terminate_instance(&expected, windows_handle_identity(&process).as_ref()) {
            return false;
        }
        handles.push(process);
    }
    let mut stopped = true;
    for process in &handles {
        if process.WaitForSingleObject(Some(0)) != Ok(WAIT::OBJECT_0)
            && let Err(error) = process.TerminateProcess(1)
            && process.WaitForSingleObject(Some(0)) != Ok(WAIT::OBJECT_0)
        {
            orbist_trace::err!("cannot stop registered Windows process: {error}");
        }
        stopped &= process.WaitForSingleObject(Some(800)) == Ok(WAIT::OBJECT_0);
    }
    stopped
}

impl Processes for HostProcesses {
    fn supports_identity(&self) -> bool {
        orbist_trace::skip!("Reports whether the host OS supports process-identity verification");
        cfg!(any(unix, windows))
    }

    fn identity(&self, pid: u32) -> Option<Identity> {
        orbist_trace::skip!("Queries host process identity before scoped cleanup");
        #[cfg(target_os = "linux")]
        {
            linux_process_identity(pid)
        }
        #[cfg(all(unix, not(target_os = "linux")))]
        {
            unix_process_identity(pid)
        }
        #[cfg(windows)]
        {
            windows_process_identity(pid)
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = pid;
            None
        }
    }

    fn confirmed_exited(&self, pid: u32) -> bool {
        orbist_trace::skip!("Distinguish absent processes from unreadable identities");
        #[cfg(unix)]
        {
            unix_exited(pid)
        }
        #[cfg(windows)]
        {
            use winsafe::{
                HPROCESS,
                co::{ERROR, PROCESS},
            };
            if !matches!(
                HPROCESS::OpenProcess(PROCESS::QUERY_LIMITED_INFORMATION, false, pid),
                Err(error) if error == ERROR::INVALID_PARAMETER
            ) {
                return false;
            }
            let system = windows_processes();
            system
                .process(sysinfo::Pid::from_u32(std::process::id()))
                .is_some()
                && system.process(sysinfo::Pid::from_u32(pid)).is_none()
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = pid;
            false
        }
    }

    fn terminate(&mut self, pid: u32) -> bool {
        orbist_trace::skip!("Refuse an unverifiable root before collecting descendants");
        self.identity(pid)
            .is_some_and(|id| self.terminate_registered(pid, &id))
    }

    fn terminate_registered(&mut self, pid: u32, expected: &Identity) -> bool {
        orbist_trace::skip!("Terminates a verified registered process tree and confirms exit");
        #[cfg(target_os = "linux")]
        {
            terminate_linux_tree(pid, expected)
        }
        #[cfg(all(unix, not(target_os = "linux")))]
        {
            terminate_unix_tree(pid, expected)
        }
        #[cfg(windows)]
        {
            terminate_windows_tree(pid, expected)
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = pid;
            false
        }
    }
}

pub fn check_jobs(
    home: &mut Coordinator,
    scope: &str,
    pid: u32,
    processes: &mut impl Processes,
) -> Result<Cleanup, ReplicaError> {
    let cleanup = orbist_fleet::cleanup_matching(&mut Journal(home), processes, scope, Some(pid))?;
    orbist_trace::event!(
        "jobs.check",
        "terminated": cleanup.terminated.len(),
        "unresolved": cleanup.unresolved.len(),
    );
    Ok(cleanup)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CostKind {
    Reported,
    Estimated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spend {
    pub account: String,
    pub charge: String,
    pub cost: u64,
    pub at: Option<u64>,
    pub money: Option<u64>,
    pub cost_kind: Option<CostKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DailyUsage {
    pub day: u64,
    pub tokens: u64,
    pub money: Option<u64>,
    pub reported_money: Option<u64>,
    pub estimated_money: Option<u64>,
}

const DAY: u64 = 86_400_000;

pub fn usage_by_day(home: &Coordinator) -> Result<Vec<DailyUsage>, ReplicaError> {
    orbist_trace::skip!("Read-only daily usage aggregation for desktop views");
    let mut days = BTreeMap::<u64, DailyUsage>::new();
    for spend in spends(home)? {
        let Some(at) = spend.at else { continue };
        let used = days.entry(at / DAY).or_insert(DailyUsage {
            day: at / DAY,
            tokens: 0,
            money: None,
            reported_money: None,
            estimated_money: None,
        });
        used.tokens = used.tokens.saturating_add(spend.cost);
        if let Some(money) = spend.money {
            used.money = Some(used.money.unwrap_or_default().saturating_add(money));
            match spend.cost_kind {
                Some(CostKind::Reported) => {
                    used.reported_money = Some(
                        used.reported_money
                            .unwrap_or_default()
                            .saturating_add(money),
                    );
                }
                Some(CostKind::Estimated) | None => {
                    used.estimated_money = Some(
                        used.estimated_money
                            .unwrap_or_default()
                            .saturating_add(money),
                    );
                }
            }
        }
    }
    Ok(days.into_values().collect())
}

pub fn spends(home: &Coordinator) -> Result<Vec<Spend>, ReplicaError> {
    orbist_trace::skip!("Read-only usage spend listing for desktop views");
    Ok(journal::entries::<Ledger>(home, "quota/")?
        .into_iter()
        .flat_map(|(key, ledger)| {
            let account = key.trim_start_matches("quota/").to_owned();
            let stamps = ledger.stamps;
            ledger
                .charges
                .into_iter()
                .zip(ledger.costs)
                .map(move |(charge, cost)| {
                    let stamp = stamps.get(&charge).copied();
                    let (money, cost_kind) = match stamp {
                        Some(stamp) => match (stamp.reported_money(), stamp.estimated_money()) {
                            (Some(reported), _) => (Some(reported), Some(CostKind::Reported)),
                            (None, Some(estimated)) => (Some(estimated), Some(CostKind::Estimated)),
                            (None, None) => (None, None),
                        },
                        None => (None, None),
                    };
                    Spend {
                        account: account.clone(),
                        at: stamp.map(|stamp| stamp.at),
                        money,
                        cost_kind,
                        charge,
                        cost,
                    }
                })
        })
        .collect())
}

#[derive(Debug, Clone)]
pub struct Trace {
    pub task: Task,
    pub routed: Option<Routed>,
    pub evidence: Vec<String>,
    pub tokens: u64,
    pub duration_ms: u64,
    pub finished: bool,
}

pub fn traces(home: &mut Coordinator) -> Result<Vec<Trace>, ReplicaError> {
    orbist_trace::skip!("Read-only aggregation of task traces for the Observe view");
    let spent = spends(home)?;
    let finished = work::finished_tasks(home)?;
    let runs = super::runs(home)?;
    let mut targets = vec![NavigationTarget::Global];
    targets.extend(
        projects(home)?
            .into_iter()
            .map(|project| NavigationTarget::Project(project.id)),
    );
    let mut traces = Vec::new();
    for target in targets {
        for task in work::tasks(home, target)? {
            let routed = execution::routed(&Journal(home), &task.id.0)?;
            let evidence = work::evidence(home, &task.id)?;
            let tokens: u64 = spent
                .iter()
                .filter(|spend| spend.charge == task.id.0)
                .map(|spend| spend.cost)
                .sum();
            let finished = finished.contains(&task.id.0);
            let turns = super::turns(home, &task.id.0)?;
            let turn_ms: u64 = turns
                .iter()
                .map(|turn| {
                    if turn.duration_ms > 0 {
                        turn.duration_ms
                    } else {
                        turn.calls
                            .iter()
                            .map(|call| call.duration_ms)
                            .fold(0_u64, u64::saturating_add)
                    }
                })
                .fold(0_u64, u64::saturating_add);
            let run_ms = runs
                .iter()
                .find(|run| run.task == task.id.0 && run.ended > run.started)
                .map_or(0, |run| {
                    run.ended.saturating_sub(run.started).saturating_mul(1000)
                });
            let duration_ms = if turn_ms > 0 { turn_ms } else { run_ms };
            if routed.is_none()
                && evidence.is_empty()
                && tokens == 0
                && !finished
                && turns.is_empty()
            {
                continue;
            }
            traces.push(Trace {
                task,
                routed,
                evidence,
                tokens,
                duration_ms,
                finished,
            });
        }
    }
    Ok(traces)
}

pub fn diagnostic_events(
    home: &mut Coordinator,
) -> Result<Vec<orbist_store::DiagnosticEvent>, ReplicaError> {
    use orbist_store::{DiagnosticEvent, EventKind};
    orbist_trace::skip!("The service records successful corpus publication");
    let visible: BTreeMap<_, _> = traces(home)?
        .into_iter()
        .map(|trace| (trace.task.id.0, trace.finished))
        .collect();
    let mut events = Vec::new();
    for source in home.records_with_prefix(Scope::Engine, "task/")? {
        let task: Task = serde_json::from_value(source.value)?;
        let name = &task.id.0;
        let Some(&finished) = visible.get(name) else {
            continue;
        };
        let Some(id) = source
            .key
            .strip_prefix("task/")
            .and_then(|number| number.parse().ok())
        else {
            continue;
        };
        let mut add = |kind, at| {
            events.push(DiagnosticEvent {
                version: 1,
                kind,
                id,
                at,
            });
        };
        let conversation = task.target.conversation().0;
        let received = journal::get::<work::Turn>(home, &format!("turn/{conversation}/{id:020}"))?
            .filter(|turn| turn.task == task.id)
            .and_then(|turn| turn.received_at_ms);
        let run = home.lookup(Scope::Engine, &format!("{}{name}", super::host::RUNS))?;
        let failure_at = run
            .as_ref()
            .map(|record| record.updated_at)
            .filter(|at| *at != 0);
        let run = run
            .map(|record| serde_json::from_value::<super::Run>(record.value))
            .transpose()?;
        let (dispatch, failure) = run_times(received, source.updated_at, run.as_ref(), failure_at);
        if let Some(at) = dispatch {
            add(EventKind::Dispatch, at);
        }
        for record in
            home.records_with_prefix(Scope::Engine, &format!("{}{name}/", super::records::TURNS))?
        {
            if record.updated_at != 0 {
                let turn: super::Turn = serde_json::from_value(record.value)?;
                for _ in turn.calls.iter().filter(|call| call.failed) {
                    add(EventKind::Error, record.updated_at);
                }
            }
        }
        if let Some(at) = failure {
            add(EventKind::Error, at);
        }
        if finished
            && let Some(at) =
                work::verified_ms(home, &task.id)?.or(work::finished_at(home, &task.id)?)
        {
            add(EventKind::Supervision, at);
        }
    }
    events.sort_by_key(|event| (event.at, event.id));
    Ok(events)
}

fn run_times(
    received: Option<u64>,
    queued: u64,
    run: Option<&super::Run>,
    failure_at: Option<u64>,
) -> (Option<u64>, Option<u64>) {
    orbist_trace::skip!("Pure selection of recorded times without consulting the export clock");
    let dispatch = received
        .or((queued != 0).then_some(queued))
        .or_else(|| run.filter(|r| r.started != 0)?.started.checked_mul(1000));
    let failure = run
        .filter(|r| r.state == super::RunState::Failed)
        .and_then(|r| failure_at.or_else(|| (r.ended != 0).then_some(r.ended)?.checked_mul(1000)));
    (dispatch, failure)
}

#[cfg(test)]
mod tests {
    use super::super::{Run, RunState};
    use super::{owned_process_tree, run_times, should_terminate_instance, snapshot_identity};
    use orbist_fleet::Identity;
    use std::ffi::{OsStr, OsString};
    use std::path::Path;

    #[test]
    fn recorded_times_only() {
        let mut run = Run::waiting("private");
        assert_eq!(run_times(None, 0, Some(&run), None), (None, None));
        run.started = 20;
        run.ended = 22;
        run.state = RunState::Failed;
        assert_eq!(
            run_times(None, 0, Some(&run), None),
            (Some(20000), Some(22000))
        );
        assert_eq!(
            run_times(Some(19002), 0, Some(&run), Some(22222)),
            (Some(19002), Some(22222))
        );
        assert_eq!(run_times(None, 19003, None, None), (Some(19003), None));
        run.started = u64::MAX;
        run.ended = u64::MAX;
        assert_eq!(run_times(None, 0, Some(&run), None), (None, None));
    }

    fn id(started: u64, command: &str) -> Identity {
        Identity {
            started,
            command: command.to_owned(),
        }
    }

    #[test]
    fn snapshot_identity_rejects_missing_start_time_and_falls_back_to_exe_or_name() {
        let cmd = [OsString::from("agent.exe"), OsString::from("--run")];
        assert_eq!(
            snapshot_identity(
                0,
                &cmd,
                Some(Path::new("C:\\agent.exe")),
                OsStr::new("agent.exe")
            ),
            None
        );
        assert_eq!(snapshot_identity(100, &[], None, OsStr::new("")), None);
        assert_eq!(
            snapshot_identity(
                100,
                &cmd,
                Some(Path::new("C:\\agent.exe")),
                OsStr::new("agent.exe")
            ),
            Some(id(100, "agent.exe --run"))
        );
        assert_eq!(
            snapshot_identity(
                100,
                &[],
                Some(Path::new("C:\\agent.exe")),
                OsStr::new("agent.exe")
            ),
            Some(id(100, "C:\\agent.exe"))
        );
        assert_eq!(
            snapshot_identity(100, &[], None, OsStr::new("agent.exe")),
            Some(id(100, "agent.exe"))
        );
    }

    #[test]
    fn owned_process_tree_excludes_self_ancestors_siblings_and_orders_leaves_first() {
        let rows = vec![
            (10, Some(1), id(10, "init")),
            (20, Some(10), id(20, "orbist")),
            (30, Some(20), id(30, "agent-root")),
            (31, Some(30), id(31, "child")),
            (32, Some(31), id(32, "grandchild")),
            (40, Some(10), id(40, "unrelated-sibling")),
        ];
        assert_eq!(owned_process_tree(10, 20, &rows), None);
        assert_eq!(owned_process_tree(20, 20, &rows), None);
        assert_eq!(owned_process_tree(999, 20, &rows), None);
        let pids: Option<Vec<u32>> = owned_process_tree(30, 20, &rows)
            .map(|tree| tree.into_iter().map(|(pid, _)| pid).collect());
        assert_eq!(pids, Some(vec![32, 31, 30]));
    }

    #[test]
    fn owned_process_tree_refuses_unreadable_root_or_descendant() {
        let root = (30, Some(10), id(10, "agent"));
        let unreadable = (31, Some(30), id(0, "unknown"));
        assert_eq!(
            owned_process_tree(31, 20, std::slice::from_ref(&unreadable)),
            None
        );
        assert_eq!(owned_process_tree(30, 20, &[root, unreadable]), None);
    }

    #[test]
    fn owned_process_tree_excludes_previous_parent_instances() {
        let rows = [
            (30, Some(10), id(100, "agent")),
            (31, Some(30), id(99, "unrelated")),
            (32, Some(31), id(102, "also unrelated")),
            (33, Some(30), id(101, "child")),
        ];
        assert_eq!(
            owned_process_tree(30, 20, &rows),
            Some(vec![(33, id(101, "child")), (30, id(100, "agent"))])
        );
    }

    #[test]
    fn owned_process_tree_refuses_cycles_and_ambiguous_birth_order() {
        let mut rows = [
            (30, Some(31), id(10, "agent")),
            (31, Some(30), id(11, "child")),
        ];
        assert_eq!(owned_process_tree(30, 20, &rows), None);
        rows[0] = (30, Some(10), id(11, "agent"));
        assert_eq!(owned_process_tree(30, 20, &rows), None);
    }

    #[cfg(unix)]
    #[test]
    fn host_refuses_to_claim_it_stopped_itself() {
        use orbist_fleet::Processes as _;
        assert!(!super::HostProcesses.terminate(std::process::id()));
    }

    #[test]
    fn reused_pid_identity_mismatch_refuses_termination() {
        let expected = id(100, "agent.exe --task t1");
        let reused_time = id(101, "agent.exe --task t1");
        let reused_cmd = id(100, "notepad.exe");
        assert!(should_terminate_instance(&expected, Some(&expected)));
        assert!(!should_terminate_instance(&expected, Some(&reused_time)));
        assert!(!should_terminate_instance(&expected, Some(&reused_cmd)));
        assert!(!should_terminate_instance(&expected, None));
    }

    #[cfg(windows)]
    #[allow(clippy::unwrap_used)]
    #[test]
    fn windows_host_processes_verifies_identity_and_refuses_self() {
        use super::{HostProcesses, terminate_windows_tree};
        use orbist_fleet::Processes as _;
        use std::process::{Command, Stdio};

        let host = HostProcesses;
        assert!(host.supports_identity());
        assert!(host.identity(std::process::id()).is_some());
        assert_eq!(host.identity(0), None);
        assert!(!HostProcesses.terminate(std::process::id()));

        let mut target = Command::new("cmd")
            .args(["/C", "ping -n 60 127.0.0.1 >nul"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut sibling = Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();

        let target_id = host.identity(target.id()).unwrap();
        let mismatched = Identity {
            started: target_id.started.saturating_add(1),
            command: target_id.command.clone(),
        };
        assert!(!should_terminate_instance(&mismatched, Some(&target_id)));
        assert!(!terminate_windows_tree(target.id(), &mismatched));
        assert!(target.try_wait().unwrap().is_none());
        assert!(terminate_windows_tree(target.id(), &target_id));
        assert!(target.wait().is_ok());
        assert!(sibling.try_wait().unwrap().is_none());
        assert!(HostProcesses.terminate(sibling.id()));
        drop(sibling.wait());
    }
}
