use orbist_domain::{projects::ProjectId, tasks::TaskId};
use orbist_fleet::{Coordinator, ReplicaError};
use orbist_protocol::{
    CardKind, CardView, CheckOutcome, MAX_FAILED_CHECK_NAMES, MAX_MERGE_CHECKS, MAX_MERGE_FILES,
    MAX_MERGE_NAME_LEN, MAX_MERGE_PATH_LEN, MergeCardView, MergeCheckView, MergeChecksView,
    MergeFileView, MergeFilesView,
};
use serde::{Deserialize, Serialize};
use std::fmt::Write;

use crate::{desktop, journal, work};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Step {
    Open,
    Check,
    Review,
    Merge,
    Deploy,
    Complete,
    Cancelled,
}

impl Step {
    #[must_use]
    pub fn label(self) -> &'static str {
        orbist_trace::skip!("Static desktop action labels");
        match self {
            Self::Open => "Open PR",
            Self::Check => "Check",
            Self::Review => "Independent review",
            Self::Merge => "Merge",
            Self::Deploy => "Deploy",
            Self::Complete => "Deployment dispatched",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Release {
    pub task: TaskId,
    pub project: ProjectId,
    pub mode: usize,
    pub head: String,
    pub base: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target_branch: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub task_title: String,
    pub author: String,
    pub commit_author: String,
    pub repo: String,
    pub login: String,
    pub pr: String,
    pub reviewer: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub review_revision: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reviewing: String,
    pub merged: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<MergeChecksView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<MergeFilesView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whitespace_ok: Option<bool>,
    pub step: Step,
    pub pending: bool,
    pub approved: bool,
    pub hold: String,
    pub manual_merge: bool,
    pub rigor: usize,
    pub version: u64,
}

#[must_use]
pub fn classify_check_status(state: Option<&str>, conclusion: Option<&str>) -> CheckOutcome {
    orbist_trace::skip!("Pure classifier for forge check states and conclusions");
    if let Some(raw) = conclusion.map(str::trim).filter(|value| !value.is_empty()) {
        return match raw.to_ascii_uppercase().as_str() {
            "SUCCESS" => CheckOutcome::Passed,
            "FAILURE" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => CheckOutcome::Failed,
            "SKIPPED" | "NEUTRAL" => CheckOutcome::Skipped,
            "CANCELLED" => CheckOutcome::Cancelled,
            _ => CheckOutcome::Unknown,
        };
    }
    match state.map_or("", str::trim).to_ascii_uppercase().as_str() {
        "SUCCESS" => CheckOutcome::Passed,
        "FAILURE" | "ERROR" => CheckOutcome::Failed,
        "PENDING" | "EXPECTED" | "QUEUED" | "IN_PROGRESS" | "WAITING" | "REQUESTED" => {
            CheckOutcome::Pending
        }
        "SKIPPED" | "NEUTRAL" => CheckOutcome::Skipped,
        "CANCELLED" => CheckOutcome::Cancelled,
        _ => CheckOutcome::Unknown,
    }
}

#[must_use]
pub fn summarize_checks(revision: &str, mut items: Vec<MergeCheckView>) -> MergeChecksView {
    orbist_trace::skip!("Pure aggregation of recorded forge check outcomes");
    let mut view = MergeChecksView {
        revision: revision.to_owned(),
        reported: true,
        items: Vec::new(),
        passed: 0,
        failed: 0,
        pending: 0,
        skipped: 0,
        cancelled: 0,
        unknown: 0,
        failed_names: Vec::new(),
    };
    for item in &mut items {
        item.name = orbist_protocol::local::truncate_utf8(
            &desktop::scrubbed(item.name.trim()),
            MAX_MERGE_NAME_LEN,
        );
        match item.outcome {
            CheckOutcome::Passed => view.passed = view.passed.saturating_add(1),
            CheckOutcome::Failed => {
                view.failed = view.failed.saturating_add(1);
                if view.failed_names.len() < MAX_FAILED_CHECK_NAMES && !item.name.is_empty() {
                    view.failed_names.push(item.name.clone());
                }
            }
            CheckOutcome::Pending => view.pending = view.pending.saturating_add(1),
            CheckOutcome::Skipped => view.skipped = view.skipped.saturating_add(1),
            CheckOutcome::Cancelled => view.cancelled = view.cancelled.saturating_add(1),
            CheckOutcome::Unknown => view.unknown = view.unknown.saturating_add(1),
        }
    }
    items.truncate(MAX_MERGE_CHECKS);
    view.items = items;
    view
}

#[must_use]
pub const fn all_checks_clear(checks: &MergeChecksView) -> bool {
    orbist_trace::skip!("Pure gate checking all recorded forge checks passed");
    checks.reported
        && checks.passed > 0
        && checks.failed == 0
        && checks.pending == 0
        && checks.cancelled == 0
        && checks.unknown == 0
}

#[must_use]
pub fn is_current_revision(recorded: Option<&str>, current: Option<&str>) -> bool {
    orbist_trace::skip!("Pure revision match check for merge card figures");
    match (recorded, current) {
        (Some(rec), Some(cur)) => !rec.trim().is_empty() && rec.trim() == cur.trim(),
        _ => false,
    }
}

#[must_use]
pub fn can_merge_be_primary(
    hold: Option<&str>,
    checks: Option<&MergeChecksView>,
    current_revision: Option<&str>,
) -> bool {
    orbist_trace::skip!("Pure safety gate deciding whether Merge may be the primary action");
    if hold.is_some_and(|reason| !reason.trim().is_empty()) {
        return false;
    }
    let Some(checks) = checks else {
        return false;
    };
    is_current_revision(Some(checks.revision.as_str()), current_revision)
        && all_checks_clear(checks)
}

#[must_use]
pub fn can_local_merge_be_primary(hold: Option<&str>, whitespace_ok: Option<bool>) -> bool {
    orbist_trace::skip!("Pure safety gate for local merges based on recorded git diff --check");
    if hold.is_some_and(|reason| !reason.trim().is_empty()) {
        return false;
    }
    whitespace_ok == Some(true)
}

#[must_use]
pub fn can_merge_be_primary_for_mode(
    local_merge: bool,
    hold: Option<&str>,
    checks: Option<&MergeChecksView>,
    whitespace_ok: Option<bool>,
    current_revision: Option<&str>,
) -> bool {
    orbist_trace::skip!("Dispatches Merge primary-action safety gate for local vs PR mode");
    if local_merge {
        can_local_merge_be_primary(hold, whitespace_ok)
    } else {
        can_merge_be_primary(hold, checks, current_revision)
    }
}

#[must_use]
pub fn parse_numstat(output: &str) -> Vec<MergeFileView> {
    orbist_trace::skip!("Pure parser for git diff --numstat output");
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let added = parts.next()?;
            let removed = parts.next()?;
            let path = parts.next()?.trim();
            if path.is_empty() {
                return None;
            }
            Some(MergeFileView {
                path: desktop::scrubbed(path),
                added: if added == "-" {
                    None
                } else {
                    added.parse::<u32>().ok()
                },
                removed: if removed == "-" {
                    None
                } else {
                    removed.parse::<u32>().ok()
                },
            })
        })
        .collect()
}

#[must_use]
pub fn summarize_files(revision: &str, files: Vec<MergeFileView>) -> MergeFilesView {
    orbist_trace::skip!("Delegates to summarize_files_with_total when full list is present");
    let total = u32::try_from(files.len()).unwrap_or(u32::MAX);
    summarize_files_with_total(revision, files, Some(total))
}

#[must_use]
pub fn summarize_files_with_total(
    revision: &str,
    files: Vec<MergeFileView>,
    reported_total: Option<u32>,
) -> MergeFilesView {
    const GH_PR_FILES_LIMIT: u32 = 100;
    orbist_trace::skip!(
        "Pure file summary capping wire items, summing totals, and flagging partial lists"
    );
    let listed_files = u32::try_from(files.len()).unwrap_or(u32::MAX);
    let total_files = reported_total.unwrap_or(listed_files).max(listed_files);
    let partial = reported_total.map_or(listed_files == GH_PR_FILES_LIMIT, |total| {
        total > listed_files
    });
    let mut binary_files = 0_u32;
    let mut total_added = 0_u32;
    let mut total_removed = 0_u32;
    let mut items = Vec::with_capacity(files.len().min(MAX_MERGE_FILES));
    for mut file in files {
        file.path = orbist_protocol::local::truncate_utf8(
            &desktop::scrubbed(file.path.trim()),
            MAX_MERGE_PATH_LEN,
        );
        match (file.added, file.removed) {
            (Some(added), Some(removed)) => {
                total_added = total_added.saturating_add(added);
                total_removed = total_removed.saturating_add(removed);
            }
            _ => binary_files = binary_files.saturating_add(1),
        }
        if items.len() < MAX_MERGE_FILES {
            items.push(file);
        }
    }
    let kept = u32::try_from(items.len()).unwrap_or(u32::MAX);
    MergeFilesView {
        revision: revision.to_owned(),
        items,
        total_files,
        binary_files,
        truncated: total_files.saturating_sub(kept),
        partial,
        total_added,
        total_removed,
    }
}

const PREFIX: &str = "forge/release/";

pub fn releases_partitioned(
    home: &Coordinator,
) -> Result<(Vec<Release>, Vec<String>), ReplicaError> {
    orbist_trace::skip!("Read-only delivery scan isolating unreadable records from healthy ones");
    let mut records = home.records_with_prefix(orbist_store::Scope::Engine, PREFIX)?;
    records.sort_by(|left, right| left.key.cmp(&right.key));
    let mut readable = Vec::new();
    let mut unreadable = Vec::new();
    for record in records {
        match serde_json::from_value::<Release>(record.value) {
            Ok(release) => readable.push(release),
            Err(_) => unreadable.push(record.key),
        }
    }
    Ok((readable, unreadable))
}

pub fn releases(home: &Coordinator) -> Result<Vec<Release>, ReplicaError> {
    let (readable, unreadable) = releases_partitioned(home)?;
    for key in unreadable {
        orbist_trace::event!("delivery.unreadable_record", "key": key);
    }
    Ok(readable)
}

pub fn release(home: &Coordinator, task: &TaskId) -> Result<Option<Release>, ReplicaError> {
    orbist_trace::skip!("Read-only card lookup");
    journal::get(home, &format!("{PREFIX}{}", task.0))
}

impl Release {
    pub fn stage(
        home: &mut Coordinator,
        project: &desktop::Project,
        run: &desktop::Run,
        head: String,
        base: String,
        repo: String,
        commit_author: &str,
    ) -> Result<(), ReplicaError> {
        orbist_trace::skip!("Delegates to stage_with_diff which records delivery.staged");
        Self::stage_with_diff(
            home,
            project,
            run,
            head,
            base,
            "",
            repo,
            commit_author,
            None,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Stages every recorded delivery field in one atomic commit"
    )]
    pub fn stage_with_diff(
        home: &mut Coordinator,
        project: &desktop::Project,
        run: &desktop::Run,
        head: String,
        base: String,
        target_branch: &str,
        repo: String,
        commit_author: &str,
        files: Option<MergeFilesView>,
    ) -> Result<(), ReplicaError> {
        let task = TaskId(run.task.clone());
        if let Some(old) = release(home, &task)?
            && (old.head == head || old.pending || old.step == Step::Deploy)
        {
            return Ok(());
        }
        orbist_trace::event!("delivery.staged","task":task.0);
        work::propose_head(home, &task, &run.account, &head)
            .map_err(|_| ReplicaError::Unreplicated)?;
        let task_row = desktop::task_of(home, &run.task)?;
        let task_title = task_row
            .as_ref()
            .and_then(|task| task.input.lines().next())
            .map_or_else(String::new, desktop::scrubbed);
        let manual_merge = task_row.is_some_and(|task| {
            task.input
                .to_ascii_lowercase()
                .contains("review before merge")
        });
        let mut staged = Self {
            task,
            project: project.id,
            mode: project.settings.delivery,
            head,
            base,
            target_branch: desktop::scrubbed(target_branch),
            task_title,
            repo,
            author: run.account.clone(),
            commit_author: desktop::scrubbed(commit_author),
            login: String::new(),
            pr: String::new(),
            reviewer: String::new(),
            review_revision: String::new(),
            reviewing: String::new(),
            merged: String::new(),
            checks: None,
            files,
            whitespace_ok: None,
            step: if project.settings.delivery == 1 {
                Step::Check
            } else {
                Step::Open
            },
            approved: false,
            pending: false,
            hold: String::new(),
            manual_merge,
            rigor: project.settings.rigor,
            version: 0,
        };
        staged.save(home)
    }

    #[must_use]
    pub fn authorized(&self, settings: &desktop::Settings) -> bool {
        orbist_trace::skip!("Read-only grant and task override check before claiming an action");
        if self.mode == 2 && settings.grants.iter().any(|key| key == "batch-paused") {
            return false;
        }
        if self.approved {
            return true;
        }
        if !matches!(settings.autonomy, 1 | 2) {
            return false;
        }
        let key = match self.step {
            Step::Open => "pr",
            Step::Check => "check",
            Step::Review => "review",
            Step::Merge if !self.manual_merge && self.rigor < 2 => "merge",
            Step::Merge | Step::Complete | Step::Cancelled => return false,
            Step::Deploy => "deploy",
        };
        settings.grants.iter().any(|grant| grant == key)
    }

    pub fn save(&mut self, home: &mut Coordinator) -> Result<(), ReplicaError> {
        orbist_trace::event!("delivery.changed","task":self.task.0,"step":self.step,"pending":self.pending);
        self.version += 1;
        let put = journal::put(format!("{PREFIX}{}", self.task.0), self)?;
        home.commit_with(None, &[put])
            .map_err(|_| ReplicaError::Unreplicated)
    }

    #[must_use]
    pub fn card(&self) -> CardView {
        orbist_trace::skip!("Pure delivery projection from durable receipts");
        let mode = match self.mode {
            1 => "Local merge",
            2 => "Batch",
            _ => "Pull request",
        };
        let action = if self.pending {
            "In progress or awaiting reconciliation"
        } else {
            self.step.label()
        };
        let mut lead = format!(
            "{mode} · {action}\nRevision {}\nCommit author · {}",
            self.head, self.commit_author
        );
        if self.mode == 1 {
            match self.whitespace_ok {
                Some(true) => lead.push_str("\nWhitespace check passed"),
                Some(false) => lead.push_str("\nWhitespace check failed"),
                None => {}
            }
        }
        if self.manual_merge || self.rigor == 2 {
            lead.push_str("\nReview before merge");
        }
        if self.step == Step::Deploy && !self.pending {
            lead.push_str("\nRelease waiting for deployment");
        }
        for (label, value) in [
            ("PR", &self.pr),
            ("Reviewed by", &self.reviewer),
            ("Merged", &self.merged),
            ("Held", &self.hold),
        ] {
            if !value.is_empty() {
                let _written = write!(lead, "\n{label} · {}", desktop::scrubbed(value));
            }
        }
        let active = !self.pending && !matches!(self.step, Step::Complete | Step::Cancelled);
        let scrubbed_opt = |value: &str| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| desktop::scrubbed(trimmed))
        };
        CardView {
            reason_code: None,
            pool_switch: None,
            id: format!("delivery/{}", self.task.0),
            task: self.task.0.clone(),
            kind: if active {
                CardKind::Merge
            } else {
                CardKind::Evidence
            },
            update: format!("{}:{}:{}", self.head, self.version, self.step.label()),
            lead,
            risk: None,
            command: None,
            merge: Some(MergeCardView {
                task_title: scrubbed_opt(&self.task_title),
                target_branch: scrubbed_opt(&self.target_branch),
                revision: scrubbed_opt(&self.head),
                commit_author: scrubbed_opt(&self.commit_author),
                pr: scrubbed_opt(&self.pr),
                reviewer: scrubbed_opt(&self.reviewer),
                review_revision: scrubbed_opt(&self.review_revision),
                hold: scrubbed_opt(&self.hold),
                local_merge: self.mode == 1,
                whitespace_ok: (self.mode == 1).then_some(self.whitespace_ok).flatten(),
                manual_merge: self.manual_merge || self.rigor == 2,
                checks: self.checks.clone(),
                files: self.files.clone(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CheckOutcome, MAX_MERGE_CHECKS, MAX_MERGE_FILES, MAX_MERGE_NAME_LEN, MAX_MERGE_PATH_LEN,
        MergeCheckView, MergeFileView, all_checks_clear, can_local_merge_be_primary,
        can_merge_be_primary, can_merge_be_primary_for_mode, classify_check_status, parse_numstat,
        summarize_checks, summarize_files, summarize_files_with_total,
    };

    #[test]
    fn parse_numstat_and_summarize_files_cap_and_count_binary() {
        let output = "12\t3\tcrates/a.rs\n-\t-\tassets/logo.png\n0\t5\tREADME.md\n";
        let parsed = parse_numstat(output);
        assert_eq!(parsed.len(), 3);
        let summary = summarize_files("rev1", parsed);
        assert_eq!(summary.revision, "rev1");
        assert_eq!(summary.total_files, 3);
        assert_eq!(summary.binary_files, 1);
        assert_eq!(summary.total_added, 12);
        assert_eq!(summary.total_removed, 8);
        assert_eq!(summary.truncated, 0);
        assert!(!summary.partial);

        let many: Vec<_> = (0..25)
            .map(|i| MergeFileView {
                path: format!("src/f{i}.rs"),
                added: Some(2),
                removed: Some(1),
            })
            .collect();
        let capped = summarize_files("rev2", many);
        assert_eq!(capped.items.len(), MAX_MERGE_FILES);
        assert_eq!(capped.total_files, 25);
        assert_eq!(capped.truncated, 5);
        assert!(!capped.partial);
        assert_eq!(capped.total_added, 50);
        assert_eq!(capped.total_removed, 25);

        let hundred: Vec<_> = (0..100)
            .map(|i| MergeFileView {
                path: format!("src/p{i}.rs"),
                added: Some(1),
                removed: Some(0),
            })
            .collect();
        assert!(!summarize_files_with_total("rev3", hundred[..99].to_vec(), None).partial);
        assert!(summarize_files_with_total("rev3", hundred.clone(), None).partial);
        assert!(!summarize_files_with_total("rev3", hundred.clone(), Some(100)).partial);
        assert!(!summarize_files("local", hundred.clone()).partial);
        let partial = summarize_files_with_total("rev3", hundred, Some(150));
        assert_eq!(partial.items.len(), MAX_MERGE_FILES);
        assert_eq!(partial.total_files, 150);
        assert_eq!(partial.truncated, 130);
        assert!(partial.partial);

        let exact = summarize_files_with_total(
            "rev4",
            vec![MergeFileView {
                path: "a.rs".to_owned(),
                added: Some(1),
                removed: Some(0),
            }],
            Some(1),
        );
        assert_eq!(exact.total_files, 1);
        assert_eq!(exact.truncated, 0);
        assert!(!exact.partial);

        let clamped = summarize_files_with_total(
            "rev5",
            vec![
                MergeFileView {
                    path: "a.rs".to_owned(),
                    added: Some(1),
                    removed: Some(0),
                },
                MergeFileView {
                    path: "b.rs".to_owned(),
                    added: Some(1),
                    removed: Some(0),
                },
            ],
            Some(1),
        );
        assert_eq!(clamped.total_files, 2);
        assert!(!clamped.partial);

        let long_path = summarize_files(
            "rev6",
            vec![MergeFileView {
                path: "x".repeat(MAX_MERGE_PATH_LEN + 200),
                added: Some(1),
                removed: Some(0),
            }],
        );
        assert_eq!(long_path.items[0].path.len(), MAX_MERGE_PATH_LEN);
    }

    #[test]
    fn classify_check_status_table_covers_all_gh_states() {
        let cases = [
            (None, Some("SUCCESS"), CheckOutcome::Passed),
            (None, Some("success"), CheckOutcome::Passed),
            (None, Some("FAILURE"), CheckOutcome::Failed),
            (None, Some("failure"), CheckOutcome::Failed),
            (None, Some("TIMED_OUT"), CheckOutcome::Failed),
            (None, Some("timed_out"), CheckOutcome::Failed),
            (None, Some("ACTION_REQUIRED"), CheckOutcome::Failed),
            (None, Some("action_required"), CheckOutcome::Failed),
            (None, Some("STARTUP_FAILURE"), CheckOutcome::Failed),
            (None, Some("startup_failure"), CheckOutcome::Failed),
            (None, Some("STALE"), CheckOutcome::Unknown),
            (None, Some("stale"), CheckOutcome::Unknown),
            (None, Some("SKIPPED"), CheckOutcome::Skipped),
            (None, Some("skipped"), CheckOutcome::Skipped),
            (None, Some("NEUTRAL"), CheckOutcome::Skipped),
            (None, Some("neutral"), CheckOutcome::Skipped),
            (None, Some("CANCELLED"), CheckOutcome::Cancelled),
            (None, Some("cancelled"), CheckOutcome::Cancelled),
            (None, Some("UNRECOGNIZED"), CheckOutcome::Unknown),
            (Some("SUCCESS"), None, CheckOutcome::Passed),
            (Some("success"), None, CheckOutcome::Passed),
            (Some("FAILURE"), None, CheckOutcome::Failed),
            (Some("failure"), None, CheckOutcome::Failed),
            (Some("ERROR"), None, CheckOutcome::Failed),
            (Some("error"), None, CheckOutcome::Failed),
            (Some("PENDING"), None, CheckOutcome::Pending),
            (Some("pending"), None, CheckOutcome::Pending),
            (Some("EXPECTED"), None, CheckOutcome::Pending),
            (Some("expected"), None, CheckOutcome::Pending),
            (Some("QUEUED"), None, CheckOutcome::Pending),
            (Some("queued"), None, CheckOutcome::Pending),
            (Some("IN_PROGRESS"), None, CheckOutcome::Pending),
            (Some("in_progress"), None, CheckOutcome::Pending),
            (Some("WAITING"), None, CheckOutcome::Pending),
            (Some("waiting"), None, CheckOutcome::Pending),
            (Some("REQUESTED"), None, CheckOutcome::Pending),
            (Some("requested"), None, CheckOutcome::Pending),
            (Some("SKIPPED"), None, CheckOutcome::Skipped),
            (Some("NEUTRAL"), None, CheckOutcome::Skipped),
            (Some("CANCELLED"), None, CheckOutcome::Cancelled),
            (Some("COMPLETED"), None, CheckOutcome::Unknown),
            (Some("completed"), None, CheckOutcome::Unknown),
            (Some("COMPLETED"), Some(""), CheckOutcome::Unknown),
            (Some("COMPLETED"), Some("   "), CheckOutcome::Unknown),
            (Some("MYSTERY"), None, CheckOutcome::Unknown),
            (None, None, CheckOutcome::Unknown),
            (Some("PENDING"), Some("SUCCESS"), CheckOutcome::Passed),
            (Some("SUCCESS"), Some("FAILURE"), CheckOutcome::Failed),
            (Some("IN_PROGRESS"), Some("TIMED_OUT"), CheckOutcome::Failed),
        ];
        for (state, conclusion, expected) in cases {
            assert_eq!(
                classify_check_status(state, conclusion),
                expected,
                "state={state:?} conclusion={conclusion:?}"
            );
        }
    }

    #[test]
    fn summarize_checks_caps_wire_items_and_names_and_gates_modes() {
        let empty = summarize_checks("rev1", Vec::new());
        assert!(empty.reported);
        assert_eq!(empty.total(), 0);
        assert!(!all_checks_clear(&empty));

        let mixed = summarize_checks(
            "rev1",
            vec![
                MergeCheckView {
                    name: "unit".to_owned(),
                    outcome: CheckOutcome::Passed,
                },
                MergeCheckView {
                    name: "lint".to_owned(),
                    outcome: CheckOutcome::Failed,
                },
                MergeCheckView {
                    name: "e2e".to_owned(),
                    outcome: CheckOutcome::Pending,
                },
                MergeCheckView {
                    name: "ios".to_owned(),
                    outcome: CheckOutcome::Skipped,
                },
            ],
        );
        assert_eq!(mixed.passed, 1);
        assert_eq!(mixed.failed, 1);
        assert_eq!(mixed.pending, 1);
        assert_eq!(mixed.skipped, 1);
        assert_eq!(mixed.failed_names, vec!["lint"]);
        assert!(!all_checks_clear(&mixed));
        assert!(!can_merge_be_primary(None, Some(&mixed), Some("rev1")));

        let passed = summarize_checks(
            "rev1",
            vec![MergeCheckView {
                name: "ci".to_owned(),
                outcome: CheckOutcome::Passed,
            }],
        );
        assert!(all_checks_clear(&passed));
        assert!(can_merge_be_primary(None, Some(&passed), Some("rev1")));
        assert!(!can_merge_be_primary(
            Some("PR head changed"),
            Some(&passed),
            Some("rev1")
        ));
        assert!(!can_merge_be_primary(None, Some(&passed), Some("rev2")));

        assert!(can_local_merge_be_primary(None, Some(true)));
        assert!(!can_local_merge_be_primary(None, Some(false)));
        assert!(!can_local_merge_be_primary(None, None));
        assert!(!can_local_merge_be_primary(Some("held"), Some(true)));
        assert!(can_merge_be_primary_for_mode(
            true,
            None,
            None,
            Some(true),
            Some("rev1")
        ));
        assert!(!can_merge_be_primary_for_mode(
            false,
            None,
            None,
            Some(true),
            Some("rev1")
        ));

        let mut many: Vec<_> = (0..(MAX_MERGE_CHECKS + 10))
            .map(|i| MergeCheckView {
                name: format!("c{i}-{}", "z".repeat(MAX_MERGE_NAME_LEN + 50)),
                outcome: CheckOutcome::Passed,
            })
            .collect();
        many.push(MergeCheckView {
            name: "late-failure".to_owned(),
            outcome: CheckOutcome::Failed,
        });
        let capped = summarize_checks("rev1", many);
        assert_eq!(capped.items.len(), MAX_MERGE_CHECKS);
        assert_eq!(capped.passed as usize, MAX_MERGE_CHECKS + 10);
        assert_eq!(capped.failed, 1);
        assert!(!all_checks_clear(&capped));
        assert!(
            capped
                .items
                .iter()
                .all(|c| c.name.len() <= MAX_MERGE_NAME_LEN)
        );
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::{MergeChecksView, all_checks_clear, can_merge_be_primary_for_mode};

    #[kani::proof]
    fn kani_check_outcome_safety() {
        orbist_trace::skip!("Bounded Kani proof harness");
        let reported: bool = kani::any();
        let passed: u32 = kani::any();
        let failed: u32 = kani::any();
        let pending: u32 = kani::any();
        let skipped: u32 = kani::any();
        let cancelled: u32 = kani::any();
        let unknown: u32 = kani::any();
        let checks = MergeChecksView {
            revision: String::new(),
            reported,
            items: Vec::new(),
            passed,
            failed,
            pending,
            skipped,
            cancelled,
            unknown,
            failed_names: Vec::new(),
        };
        if all_checks_clear(&checks) {
            assert!(reported);
            assert!(passed > 0);
            assert_eq!(failed, 0);
            assert_eq!(pending, 0);
            assert_eq!(cancelled, 0);
            assert_eq!(unknown, 0);
        }
    }

    #[kani::proof]
    fn kani_merge_primary_hold_gate() {
        orbist_trace::skip!("Bounded Kani proof harness");
        let local_merge: bool = kani::any();
        let held: bool = kani::any();
        let same_rev: bool = kani::any();
        let whitespace_ok: Option<bool> = kani::any();
        let reported: bool = kani::any();
        let passed: u32 = kani::any();
        let failed: u32 = kani::any();
        let pending: u32 = kani::any();
        let cancelled: u32 = kani::any();
        let unknown: u32 = kani::any();
        let checks = MergeChecksView {
            revision: "rev-a".to_owned(),
            reported,
            items: Vec::new(),
            passed,
            failed,
            pending,
            skipped: 0,
            cancelled,
            unknown,
            failed_names: Vec::new(),
        };
        let hold = held.then_some("held reason");
        let cur = if same_rev { "rev-a" } else { "rev-b" };
        if can_merge_be_primary_for_mode(local_merge, hold, Some(&checks), whitespace_ok, Some(cur))
        {
            assert!(!held);
            if local_merge {
                assert_eq!(whitespace_ok, Some(true));
            } else {
                assert!(same_rev);
                assert!(reported && passed > 0);
                assert_eq!(failed, 0);
                assert_eq!(pending, 0);
                assert_eq!(cancelled, 0);
                assert_eq!(unknown, 0);
            }
        }
    }
}
