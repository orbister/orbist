use orbist_domain::projects::NavigationTarget;
use orbist_fleet::{Cleanup, Coordinator, Identity, Job, MemberStatus, Processes, ReplicaError};
use orbist_protocol::NodeKey;
use orbist_store::Scope;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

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

impl Processes for HostProcesses {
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
        #[cfg(not(unix))]
        {
            let _ = pid;
            None
        }
    }

    fn terminate(&mut self, pid: u32) -> bool {
        orbist_trace::skip!("Sends termination signal to a verified registered process");
        #[cfg(unix)]
        {
            use rustix::process::{Pid, Signal, kill_process};
            i32::try_from(pid)
                .ok()
                .and_then(Pid::from_raw)
                .is_some_and(|target| kill_process(target, Signal::TERM).is_ok())
        }
        #[cfg(windows)]
        {
            std::process::Command::new("taskkill")
                .args(["/PID", &pid.to_string()])
                .status()
                .is_ok_and(|status| status.success())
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

fn foreign_task_ids(home: &Coordinator) -> Result<BTreeSet<String>, ReplicaError> {
    orbist_trace::skip!("Read-only set of task IDs belonging to other workspaces for privacy");
    let active = work::active_workspace(home)?;
    let mut foreign = BTreeSet::new();
    for task in journal::list::<Task>(home, "task/")? {
        let project_ws = match task.target {
            NavigationTarget::Global => None,
            NavigationTarget::Project(id) => Some(work::project_workspace(home, id)?),
        };
        if !task_visible_in_workspace(&task.workspace, project_ws.as_deref(), &active) {
            foreign.insert(task.id.0);
        }
    }
    Ok(foreign)
}

#[must_use]
pub fn task_visible_in_workspace(
    task_workspace: &str,
    project_workspace: Option<&str>,
    active_workspace: &str,
) -> bool {
    orbist_trace::skip!("Pure cross-workspace visibility predicate for contributing tasks");
    task_workspace == active_workspace
        && project_workspace.is_none_or(|workspace| workspace == active_workspace)
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn usage_filter_matches(
    work: Option<&str>,
    account: Option<&str>,
    model: Option<&str>,
    computer: Option<&str>,
    item_work: Option<&str>,
    item_account: &str,
    item_model: &str,
    item_computer: &str,
) -> bool {
    orbist_trace::skip!("Pure four-way conjunctive filter for Usage & costs");
    work.is_none_or(|chosen| item_work == Some(chosen))
        && account.is_none_or(|chosen| item_account == chosen)
        && model.is_none_or(|chosen| item_model == chosen)
        && computer.is_none_or(|chosen| item_computer == chosen)
}

#[must_use]
pub fn quota_window_matches_model(
    window_model: Option<&str>,
    window_pool: Option<&str>,
    chosen_model: &str,
) -> bool {
    orbist_trace::skip!("Pure model applicability filter for independent quota windows");
    let chosen = chosen_model.to_ascii_lowercase();
    if let Some(model) = window_model {
        let wm = model.to_ascii_lowercase();
        return chosen == wm || chosen.contains(&wm) || wm.contains(&chosen);
    }
    match window_pool.map(str::to_ascii_lowercase).as_deref() {
        Some("gemini") => chosen.contains("gemini"),
        Some("claude") => {
            chosen.contains("claude")
                || chosen.contains("sonnet")
                || chosen.contains("opus")
                || chosen.contains("haiku")
                || chosen.contains("fable")
        }
        Some("codex") => {
            chosen.contains("codex")
                || chosen.contains("gpt")
                || chosen.starts_with("o1")
                || chosen.starts_with("o3")
                || chosen.starts_with("o4")
        }
        Some("cursor") => chosen.contains("composer") || chosen.contains("cursor"),
        _ => true,
    }
}

pub fn spends(home: &Coordinator) -> Result<Vec<Spend>, ReplicaError> {
    orbist_trace::skip!("Read-only usage spend listing for desktop views");
    let foreign = foreign_task_ids(home)?;
    Ok(journal::entries::<Ledger>(home, "quota/")?
        .into_iter()
        .flat_map(|(key, ledger)| {
            let account = key.trim_start_matches("quota/").to_owned();
            let stamps = ledger.stamps;
            ledger
                .charges
                .into_iter()
                .zip(ledger.costs)
                .filter(|(charge, _)| !foreign.contains(charge))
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
    use super::{
        quota_window_matches_model, run_times, task_visible_in_workspace, usage_filter_matches,
    };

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

    #[test]
    fn cross_workspace_visibility_blocks_foreign_tasks_and_projects() {
        assert!(task_visible_in_workspace("default", None, "default"));
        assert!(task_visible_in_workspace(
            "default",
            Some("default"),
            "default"
        ));
        assert!(!task_visible_in_workspace("private", None, "default"));
        assert!(!task_visible_in_workspace(
            "default",
            Some("private"),
            "default"
        ));
    }

    #[test]
    fn four_way_usage_filter_requires_every_active_dimension() {
        assert!(usage_filter_matches(
            None,
            None,
            None,
            None,
            None,
            "Studio",
            "gpt-5.5-codex",
            "studio-mac"
        ));
        assert!(usage_filter_matches(
            Some("orbist"),
            Some("Studio"),
            Some("gpt-5.5-codex"),
            Some("studio-mac"),
            Some("orbist"),
            "Studio",
            "gpt-5.5-codex",
            "studio-mac"
        ));
        assert!(!usage_filter_matches(
            Some("orbist"),
            None,
            None,
            None,
            None,
            "Studio",
            "gpt-5.5-codex",
            "studio-mac"
        ));
        assert!(!usage_filter_matches(
            None,
            Some("Work"),
            None,
            None,
            Some("orbist"),
            "Studio",
            "gpt-5.5-codex",
            "studio-mac"
        ));
    }

    #[test]
    fn quota_window_model_filter_separates_model_only_and_pool_windows() {
        assert!(quota_window_matches_model(
            Some("fable"),
            Some("claude"),
            "claude-fable"
        ));
        assert!(!quota_window_matches_model(
            Some("fable"),
            Some("claude"),
            "claude-sonnet-5-5"
        ));
        assert!(quota_window_matches_model(
            None,
            Some("gemini"),
            "gemini-3-pro"
        ));
        assert!(!quota_window_matches_model(
            None,
            Some("gemini"),
            "claude-sonnet-5-5"
        ));
        assert!(quota_window_matches_model(
            None,
            Some("claude"),
            "claude-sonnet-5-5"
        ));
        assert!(!quota_window_matches_model(
            None,
            Some("claude"),
            "gemini-3-pro"
        ));
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    fn task_visible_in_workspace__cross_workspace_privacy_never_exposes_foreign_tasks() {
        orbist_trace::skip!("Bounded proof over synthetic task metadata");
        let workspaces = ["default", "private", "client"];
        let task_idx: usize = kani::any();
        let proj_idx: usize = kani::any();
        let has_proj: bool = kani::any();
        let active_idx: usize = kani::any();
        kani::assume(task_idx < workspaces.len());
        kani::assume(proj_idx < workspaces.len());
        kani::assume(active_idx < workspaces.len());

        let task_ws = workspaces[task_idx];
        let proj_ws = has_proj.then_some(workspaces[proj_idx]);
        let active_ws = workspaces[active_idx];
        let visible = task_visible_in_workspace(task_ws, proj_ws, active_ws);

        kani::cover!(!visible && has_proj);
        if task_idx != active_idx {
            assert!(!visible);
        }
        if has_proj && proj_idx != active_idx {
            assert!(!visible);
        }
        if task_idx == active_idx && (!has_proj || proj_idx == active_idx) {
            assert!(visible);
        }
    }

    #[kani::proof]
    fn usage_filter_matches__usage_filter_matches_is_conjunctive_and_monotone() {
        orbist_trace::skip!("Bounded proof over synthetic task metadata");
        let vals = ["a", "b"];
        let w_on: bool = kani::any();
        let a_on: bool = kani::any();
        let m_on: bool = kani::any();
        let c_on: bool = kani::any();
        let wi: usize = kani::any();
        let ai: usize = kani::any();
        let mi: usize = kani::any();
        let ci: usize = kani::any();
        let iw_some: bool = kani::any();
        let iwi: usize = kani::any();
        let iai: usize = kani::any();
        let imi: usize = kani::any();
        let ici: usize = kani::any();
        kani::assume(wi < 2 && ai < 2 && mi < 2 && ci < 2);
        kani::assume(iwi < 2 && iai < 2 && imi < 2 && ici < 2);

        let work = w_on.then_some(vals[wi]);
        let account = a_on.then_some(vals[ai]);
        let model = m_on.then_some(vals[mi]);
        let computer = c_on.then_some(vals[ci]);
        let item_work = iw_some.then_some(vals[iwi]);

        let all_open = usage_filter_matches(
            None, None, None, None, item_work, vals[iai], vals[imi], vals[ici],
        );
        assert!(all_open);

        let matched = usage_filter_matches(
            work, account, model, computer, item_work, vals[iai], vals[imi], vals[ici],
        );
        kani::cover!(matched && w_on && a_on && m_on && c_on);
        if matched {
            assert!(!w_on || item_work == work);
            assert!(!a_on || Some(vals[iai]) == account);
            assert!(!m_on || Some(vals[imi]) == model);
            assert!(!c_on || Some(vals[ici]) == computer);
        }
    }
}
