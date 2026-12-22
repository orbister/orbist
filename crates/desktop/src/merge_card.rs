use std::path::PathBuf;

use orbist_protocol::{MergeCardView, MergeFileView};

use crate::card::{Fact, Tone, fact};

pub const RISK_AXES: [&str; 5] = [
    "Behavior",
    "Blast radius",
    "Reversibility",
    "Tests",
    "Data",
];

#[derive(Clone, Debug, PartialEq)]
pub struct RiskProfile {
    pub reporter: String,
    /// One value per axis in [`RISK_AXES`], each finite and within `0.0..=1.0`.
    pub axes: [f32; 5],
}

impl RiskProfile {
    /// Constructs a risk profile only when the reporter is named and every axis is reported
    /// as a finite value in `0.0..=1.0`. Missing or invalid values return `None` so no
    /// invented radar shape can ever be drawn.
    #[must_use]
    pub fn validated(reporter: impl Into<String>, axes: [Option<f32>; 5]) -> Option<Self> {
        orbist_trace::skip!("Pure validation over self-reported risk axes");
        let reporter = reporter.into();
        let reporter = reporter.trim().to_owned();
        if reporter.is_empty() {
            return None;
        }
        let mut values = [0.0_f32; 5];
        for (slot, raw) in values.iter_mut().zip(axes) {
            let value = raw?;
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return None;
            }
            *slot = value;
        }
        Some(Self {
            reporter,
            axes: values,
        })
    }

    #[must_use]
    pub fn spoken(&self) -> String {
        orbist_trace::skip!("Formats screen reader text for a validated risk profile");
        let summary = RISK_AXES
            .iter()
            .zip(self.axes)
            .map(|(axis, value)| {
                let pct = format!("{:.0}%", value * 100.0);
                format!("{} {pct}", crate::locale::shown(axis))
            })
            .collect::<Vec<_>>()
            .join(", ");
        tr!(
            "Risk radar, reported by {reporter}: {summary}",
            reporter = self.reporter,
            summary = summary
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComparisonImages {
    pub before: PathBuf,
    pub after: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeFile {
    pub path: String,
    pub added: Option<u32>,
    pub removed: Option<u32>,
}

impl MergeFile {
    #[must_use]
    pub fn line_label(&self) -> String {
        orbist_trace::skip!("Pure formatter for a file's recorded line counts");
        match (self.added, self.removed) {
            (Some(added), Some(0)) => format!("+{added}"),
            (Some(added), Some(removed)) => format!("+{added} -{removed}"),
            (Some(added), None) => format!("+{added}"),
            (None, Some(removed)) => format!("-{removed}"),
            (None, None) => tr!("binary").to_owned(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MergeData {
    pub task_title: Option<String>,
    pub target_branch: Option<String>,
    pub revision: Option<String>,
    pub commit_author: Option<String>,
    pub pr: Option<String>,
    pub reviewer: Option<String>,
    pub review_revision: Option<String>,
    pub checks_passed: Option<u32>,
    pub checks_total: Option<u32>,
    pub files: Option<Vec<MergeFile>>,
    pub risk: Option<RiskProfile>,
    pub comparison: Option<ComparisonImages>,
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

impl MergeData {
    #[must_use]
    pub fn from_protocol(view: Option<&MergeCardView>) -> Self {
        orbist_trace::skip!("Pure conversion from protocol merge payload to desktop merge data");
        let Some(view) = view else {
            return Self::default();
        };
        let files = view.files.as_ref().map(|items| {
            items
                .iter()
                .map(|file: &MergeFileView| MergeFile {
                    path: file.path.clone(),
                    added: file.added,
                    removed: file.removed,
                })
                .collect()
        });
        Self {
            task_title: clean(view.task_title.clone()),
            target_branch: clean(view.target_branch.clone()),
            revision: clean(view.revision.clone()),
            commit_author: clean(view.commit_author.clone()),
            pr: clean(view.pr.clone()),
            reviewer: clean(view.reviewer.clone()),
            review_revision: clean(view.review_revision.clone()),
            checks_passed: view.checks_passed,
            checks_total: view.checks_total,
            files,
            risk: None,
            comparison: None,
        }
    }

    #[must_use]
    pub fn title_for(&self, fallback_title: &str) -> String {
        orbist_trace::skip!("Pure merge card question title builder");
        let title = self
            .task_title
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(fallback_title);
        match self
            .target_branch
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            Some(branch) => tr!(
                "Merge \"{title}\" into {branch}?",
                title = title,
                branch = branch
            ),
            None => tr!("Merge \"{title}\"?", title = title),
        }
    }

    #[must_use]
    pub fn totals(&self) -> Option<(usize, u32, u32, bool)> {
        orbist_trace::skip!("Pure sum over recorded changed files");
        let files = self.files.as_ref()?;
        let mut added = 0_u32;
        let mut removed = 0_u32;
        let mut binary = false;
        for file in files {
            match (file.added, file.removed) {
                (Some(a), Some(r)) => {
                    added = added.saturating_add(a);
                    removed = removed.saturating_add(r);
                }
                _ => binary = true,
            }
        }
        Some((files.len(), added, removed, binary))
    }

    #[must_use]
    pub fn stats_facts(&self) -> Vec<Fact> {
        orbist_trace::skip!("Pure builder for merge card summary facts");
        let not_reported = || tr!("Not reported").to_owned();
        let (files_value, lines_value) = match self.totals() {
            Some((count, added, removed, binary)) => {
                let lines = if count == 0 {
                    "+0 -0".to_owned()
                } else if binary && added == 0 && removed == 0 {
                    tr!("binary").to_owned()
                } else {
                    format!("+{added} -{removed}")
                };
                (count.to_string(), lines)
            }
            None => (not_reported(), not_reported()),
        };
        let checks = match (self.checks_passed, self.checks_total) {
            (Some(passed), Some(total)) => (
                format!("{passed} / {total}"),
                if total > 0 && passed == total {
                    Tone::Accent
                } else if passed < total {
                    Tone::Lava
                } else {
                    Tone::Plain
                },
            ),
            _ => (not_reported(), Tone::Plain),
        };
        let target = self.target_branch.clone().unwrap_or_else(not_reported);
        vec![
            fact(tr!("Files"), &files_value),
            fact(tr!("Lines"), &lines_value),
            fact(tr!("Checks"), &checks.0).tone(checks.1),
            fact(tr!("Target"), &target),
        ]
    }

    #[must_use]
    pub fn metadata_facts(&self) -> Vec<Fact> {
        orbist_trace::skip!("Pure builder for merge card provenance facts");
        let not_reported = || tr!("Not reported").to_owned();
        let revision = self.revision.clone().unwrap_or_else(not_reported);
        let author = self.commit_author.clone().unwrap_or_else(not_reported);
        let reviewer = match (&self.reviewer, &self.review_revision) {
            (Some(reviewer), Some(rev)) => format!("{reviewer} · {rev}"),
            (Some(reviewer), None) => reviewer.clone(),
            (None, Some(rev)) => tr!("{rev} (reviewer not reported)", rev = rev),
            (None, None) => not_reported(),
        };
        let mut facts = vec![
            fact(tr!("Revision"), &revision),
            fact(tr!("Commit author"), &author),
            fact(tr!("Reviewer"), &reviewer),
        ];
        if let Some(pr) = &self.pr {
            facts.push(fact(tr!("PR"), pr));
        }
        facts
    }

    #[must_use]
    pub fn file_rows(&self) -> Vec<Fact> {
        orbist_trace::skip!("Pure builder for changed file rows");
        let Some(files) = &self.files else {
            return Vec::new();
        };
        files
            .iter()
            .map(|file| fact(&file.path, &file.line_label()))
            .collect()
    }

    #[must_use]
    pub fn spoken_extras(&self) -> Vec<String> {
        orbist_trace::skip!("Builds screen reader lines for merge provenance and reported risk");
        let mut lines: Vec<String> = self.metadata_facts().iter().map(Fact::spoken).collect();
        if let Some(risk) = &self.risk {
            lines.push(risk.spoken());
        }
        lines
    }
}
