use orbist_domain::{projects::ProjectId, tasks::TaskId};
use orbist_fleet::{Coordinator, ReplicaError};
use orbist_protocol::{
    CardKind, CardView, CheckOutcome, MAX_FAILED_CHECK_NAMES, MAX_MERGE_FILES, MergeCardView,
    MergeCheckView, MergeChecksView, MergeFileView, MergeFilesView,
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
    match state
        .map(str::trim)
        .unwrap_or_default()
        .to_ascii_uppercase()
        .as_str()
    {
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
        item.name = desktop::scrubbed(item.name.trim());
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
    view.items = items;
    view
}

#[must_use]
pub const fn all_checks_clear(checks: &MergeChecksView) -> bool {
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
    orbist_trace::skip!("Pure file summary capping wire items and summing totals");
    let total_files = u32::try_from(files.len()).unwrap_or(u32::MAX);
    let mut binary_files = 0_u32;
    let mut total_added = 0_u32;
    let mut total_removed = 0_u32;
    let mut items = Vec::with_capacity(files.len().min(MAX_MERGE_FILES));
    for mut file in files {
        file.path = desktop::scrubbed(file.path.trim());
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
        total_added,
        total_removed,
    }
}

const PREFIX: &str = "forge/release/";

pub fn releases(home: &Coordinator) -> Result<Vec<Release>, ReplicaError> {
    orbist_trace::skip!("Read-only delivery queue for the coordinator");
    journal::list(home, PREFIX)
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
        commit_author: String,
    ) -> Result<(), ReplicaError> {
        orbist_trace::skip!("Delegates to stage_with_diff which records delivery.staged");
        Self::stage_with_diff(
            home,
            project,
            run,
            head,
            base,
            String::new(),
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
        target_branch: String,
        repo: String,
        commit_author: String,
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
            .map(desktop::scrubbed)
            .unwrap_or_default();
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
            target_branch: desktop::scrubbed(&target_branch),
            task_title,
            repo,
            author: run.account.clone(),
            commit_author: desktop::scrubbed(&commit_author),
            login: String::new(),
            pr: String::new(),
            reviewer: String::new(),
            review_revision: String::new(),
            reviewing: String::new(),
            merged: String::new(),
            checks: None,
            files,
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
                checks: self.checks.clone(),
                files: self.files.clone(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CheckOutcome, MAX_MERGE_FILES, MergeCheckView, MergeFileView, all_checks_clear,
        can_merge_be_primary, classify_check_status, parse_numstat, summarize_checks,
        summarize_files,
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
        assert_eq!(capped.total_added, 50);
        assert_eq!(capped.total_removed, 25);
    }

    #[test]
    fn classify_and_summarize_checks_never_inflates_passed() {
        assert_eq!(
            classify_check_status(None, Some("SUCCESS")),
            CheckOutcome::Passed
        );
        assert_eq!(
            classify_check_status(None, Some("FAILURE")),
            CheckOutcome::Failed
        );
        assert_eq!(
            classify_check_status(None, Some("SKIPPED")),
            CheckOutcome::Skipped
        );
        assert_eq!(
            classify_check_status(None, Some("NEUTRAL")),
            CheckOutcome::Skipped
        );
        assert_eq!(
            classify_check_status(None, Some("CANCELLED")),
            CheckOutcome::Cancelled
        );
        assert_eq!(
            classify_check_status(Some("PENDING"), None),
            CheckOutcome::Pending
        );
        assert_eq!(
            classify_check_status(Some("MYSTERY"), None),
            CheckOutcome::Unknown
        );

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
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::{MergeChecksView, all_checks_clear, can_merge_be_primary};

    #[kani::proof]
    fn kani_check_outcome_safety() {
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
        let held: bool = kani::any();
        let same_rev: bool = kani::any();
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
        if can_merge_be_primary(hold, Some(&checks), Some(cur)) {
            assert!(!held);
            assert!(same_rev);
            assert!(reported && passed > 0);
            assert_eq!(failed, 0);
            assert_eq!(pending, 0);
            assert_eq!(cancelled, 0);
            assert_eq!(unknown, 0);
        }
    }
}
