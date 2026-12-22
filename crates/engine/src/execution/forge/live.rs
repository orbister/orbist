use orbist_domain::{projects::ProjectId, tasks::TaskId};
use orbist_fleet::{Coordinator, ReplicaError};
use orbist_protocol::{CardKind, CardView, MergeCardView, MergeFileView};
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
    pub checks_passed: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks_total: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<MergeFileView>>,
    pub step: Step,
    pub pending: bool,
    pub approved: bool,
    pub hold: String,
    pub manual_merge: bool,
    pub rigor: usize,
    pub version: u64,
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
                path: path.to_owned(),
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
pub fn summarize_check_outcomes(passed: &[bool]) -> (u32, u32) {
    orbist_trace::skip!("Pure aggregation of recorded check outcomes");
    let total = u32::try_from(passed.len()).unwrap_or(u32::MAX);
    let ok = u32::try_from(passed.iter().filter(|ok| **ok).count()).unwrap_or(u32::MAX);
    (ok, total)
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
        files: Option<Vec<MergeFileView>>,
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
            .unwrap_or_default()
            .to_owned();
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
            target_branch,
            task_title,
            repo,
            author: run.account.clone(),
            commit_author,
            login: String::new(),
            pr: String::new(),
            reviewer: String::new(),
            review_revision: String::new(),
            reviewing: String::new(),
            merged: String::new(),
            checks_passed: None,
            checks_total: None,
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
        if matches!(
            self.step,
            Step::Review | Step::Merge | Step::Deploy | Step::Complete
        ) {
            lead.push_str("\nChecks passed");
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
                let _written = write!(lead, "\n{label} · {value}");
            }
        }
        let active = !self.pending && !matches!(self.step, Step::Complete | Step::Cancelled);
        let non_empty = |value: &str| (!value.trim().is_empty()).then(|| value.to_owned());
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
                task_title: non_empty(&self.task_title),
                target_branch: non_empty(&self.target_branch),
                revision: non_empty(&self.head),
                commit_author: non_empty(&self.commit_author),
                pr: non_empty(&self.pr),
                reviewer: non_empty(&self.reviewer),
                review_revision: non_empty(&self.review_revision),
                checks_passed: self.checks_passed,
                checks_total: self.checks_total,
                files: self.files.clone(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MergeFileView, parse_numstat, summarize_check_outcomes};

    #[test]
    fn parse_numstat_handles_text_and_binary_rows() {
        let output = "12\t3\tcrates/a.rs\n-\t-\tassets/logo.png\n0\t5\tREADME.md\n";
        assert_eq!(
            parse_numstat(output),
            vec![
                MergeFileView {
                    path: "crates/a.rs".to_owned(),
                    added: Some(12),
                    removed: Some(3),
                },
                MergeFileView {
                    path: "assets/logo.png".to_owned(),
                    added: None,
                    removed: None,
                },
                MergeFileView {
                    path: "README.md".to_owned(),
                    added: Some(0),
                    removed: Some(5),
                },
            ]
        );
        assert!(parse_numstat("").is_empty());
        assert_eq!(summarize_check_outcomes(&[true, false, true]), (2, 3));
        assert_eq!(summarize_check_outcomes(&[]), (0, 0));
    }
}
