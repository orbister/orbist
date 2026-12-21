use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalPeer {
    Owner,
    Managed,
    Unknown,
}

#[derive(Clone, Copy)]
struct Process {
    parent: u32,
    started: u64,
    marked: Option<bool>,
}

const MARKER: &str = "ORBIST_MANAGED_RUN=1";
static RUNS: Mutex<BTreeMap<u32, u64>> = Mutex::new(BTreeMap::new());

fn classify(
    mut pid: u32,
    snapshot: &BTreeMap<u32, Process>,
    runs: &BTreeMap<u32, u64>,
) -> LocalPeer {
    orbist_trace::skip!("Pure classification of kernel-provided local process ancestry");
    let mut visited = BTreeSet::new();
    let mut child_started = u64::MAX;
    let readable = snapshot.get(&pid).is_some_and(|peer| peer.marked.is_some());
    while pid != 0 && visited.insert(pid) {
        let Some(process) = snapshot.get(&pid) else {
            return LocalPeer::Unknown;
        };
        if process.started == 0 || process.started > child_started {
            return LocalPeer::Unknown;
        }
        if process.marked == Some(true) || runs.get(&pid) == Some(&process.started) {
            return LocalPeer::Managed;
        }
        if pid == 1 || process.parent == 0 {
            return if readable {
                LocalPeer::Owner
            } else {
                LocalPeer::Unknown
            };
        }
        child_started = process.started;
        pid = process.parent;
    }
    LocalPeer::Unknown
}

#[cfg(target_os = "linux")]
fn stat(pid: u32) -> Option<(u32, u64)> {
    orbist_trace::skip!("Reads parent and start ticks without recording process arguments");
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut fields = text.rsplit_once(')')?.1.split_whitespace();
    Some((fields.nth(1)?.parse().ok()?, fields.nth(17)?.parse().ok()?))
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
fn snapshot(pid: u32) -> BTreeMap<u32, Process> {
    orbist_trace::skip!("Only the classification leaves this private process snapshot");
    let mut rows = BTreeMap::new();
    let mut cursor = pid;
    while cursor != 0 && !rows.contains_key(&cursor) {
        let Some((parent, started)) = stat(cursor) else {
            break;
        };
        let marked = if cursor == pid {
            let marker = std::fs::read(format!("/proc/{pid}/environ"));
            let managed_group = group(pid).is_some_and(|path| {
                path.components().any(|part| {
                    part.as_os_str()
                        .to_string_lossy()
                        .starts_with("orbist-run-")
                })
            });
            if managed_group {
                Some(true)
            } else {
                marker.ok().map(|bytes| {
                    bytes
                        .split(|byte| *byte == 0)
                        .any(|field| field == MARKER.as_bytes())
                })
            }
        } else {
            None
        };
        rows.insert(
            cursor,
            Process {
                parent,
                started,
                marked,
            },
        );
        cursor = parent;
    }
    rows
}

#[cfg(not(target_os = "linux"))]
fn snapshot(pid: u32) -> BTreeMap<u32, Process> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    orbist_trace::skip!("Only the caller marker and process ancestry participate in the decision");
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, ProcessRefreshKind::new());
    let target = Pid::from_u32(pid);
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[target]),
        ProcessRefreshKind::new().with_environ(UpdateKind::Always),
    );
    system
        .processes()
        .values()
        .map(|process| {
            (
                process.pid().as_u32(),
                Process {
                    parent: process.parent().map_or(0, Pid::as_u32),
                    started: process.start_time(),
                    marked: (!process.environ().is_empty())
                        .then(|| process.environ().iter().any(|entry| entry == MARKER)),
                },
            )
        })
        .collect()
}

#[must_use]
pub fn local_peer(pid: Option<u32>) -> LocalPeer {
    orbist_trace::skip!("The service records refused actions without process metadata");
    let Some(pid) = pid else {
        return LocalPeer::Unknown;
    };
    let rows = snapshot(pid);
    let Ok(runs) = RUNS.lock() else {
        return LocalPeer::Unknown;
    };
    classify(pid, &rows, &runs)
}

pub(super) struct ManagedRun {
    pid: u32,
    #[cfg(target_os = "linux")]
    group: Option<std::path::PathBuf>,
}

impl ManagedRun {
    pub(super) fn register(pid: u32) -> Self {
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
        #[cfg(target_os = "linux")]
        let started = stat(pid).map(|(_, ticks)| ticks);
        #[cfg(not(target_os = "linux"))]
        let started = snapshot(pid).get(&pid).map(|row| row.started);
        if let Some(started) = started
            && let Ok(mut runs) = RUNS.lock()
        {
            runs.insert(pid, started);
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

    #[test]
    fn local_peers_are_bound_to_instances_and_detached_markers() {
        let runs = BTreeMap::from([(2, 10)]);
        let row = |parent, started, marked| Process {
            parent,
            started,
            marked: Some(marked),
        };
        let mut rows = BTreeMap::from([
            (1, row(0, 1, false)),
            (2, row(1, 10, false)),
            (3, row(2, 11, false)),
        ]);
        assert_eq!(classify(2, &rows, &runs), LocalPeer::Managed);
        assert_eq!(classify(3, &rows, &runs), LocalPeer::Managed);
        rows.insert(
            3,
            Process {
                parent: 2,
                started: 11,
                marked: None,
            },
        );
        assert_eq!(classify(3, &rows, &runs), LocalPeer::Managed);
        rows.insert(
            3,
            Process {
                parent: 1,
                started: 11,
                marked: None,
            },
        );
        assert_eq!(classify(3, &rows, &runs), LocalPeer::Unknown);
        rows.insert(3, row(2, 11, false));
        rows.insert(2, row(1, 12, false));
        assert_eq!(classify(2, &rows, &runs), LocalPeer::Owner);
        assert_eq!(classify(3, &rows, &runs), LocalPeer::Unknown);
        rows.insert(3, row(1, 11, true));
        assert_eq!(classify(3, &rows, &runs), LocalPeer::Managed);
        rows.insert(3, row(9, 11, false));
        assert_eq!(classify(3, &rows, &runs), LocalPeer::Unknown);
        rows.insert(3, row(3, 11, false));
        assert_eq!(classify(3, &rows, &runs), LocalPeer::Unknown);
        rows.insert(3, row(1, 0, false));
        assert_eq!(classify(3, &rows, &runs), LocalPeer::Unknown);
    }
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(10)]
fn managed_instances_are_never_owners() {
    orbist_trace::skip!("Bounded verification of two process identities outside runtime");
    let root = u64::from(kani::any::<u8>());
    let child = u64::from(kani::any::<u8>());
    let marked = kani::any();
    let rows = BTreeMap::from([
        (
            1,
            Process {
                parent: 0,
                started: root,
                marked: Some(false),
            },
        ),
        (
            2,
            Process {
                parent: 1,
                started: child,
                marked: Some(marked),
            },
        ),
    ]);
    let runs = BTreeMap::from([(1, root)]);
    let peer = classify(2, &rows, &runs);
    assert_ne!(peer, LocalPeer::Owner);
    if marked && child > 0 {
        assert_eq!(peer, LocalPeer::Managed);
    }
}
