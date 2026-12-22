use std::path::PathBuf;

use orbist_engine::execution::forge::live::{
    all_checks_clear, can_merge_be_primary_for_mode, is_current_revision,
};
use orbist_protocol::{MergeCardView, MergeChecksView, MergeFileView, MergeFilesView};

use crate::card::{Fact, Tone, fact};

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
            (Some(added), Some(0) | None) => format!("+{added}"),
            (Some(added), Some(removed)) => format!("+{added} -{removed}"),
            (None, Some(removed)) => format!("-{removed}"),
            (None, None) => tr!("binary").to_owned(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergeData {
    pub task_title: Option<String>,
    pub target_branch: Option<String>,
    pub revision: Option<String>,
    pub commit_author: Option<String>,
    pub pr: Option<String>,
    pub reviewer: Option<String>,
    pub review_revision: Option<String>,
    pub hold: Option<String>,
    pub local_merge: bool,
    pub whitespace_ok: Option<bool>,
    pub manual_merge: bool,
    pub checks: Option<MergeChecksView>,
    pub files: Option<MergeFilesView>,
    pub is_review: bool,
    pub comparison: Option<ComparisonImages>,
}

fn clean(value: Option<String>) -> Option<String> {
    orbist_trace::skip!("Pure trim-and-filter helper for optional merge fields");
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

impl MergeData {
    #[must_use]
    pub fn from_protocol(view: Option<&MergeCardView>) -> Self {
        orbist_trace::skip!("Pure conversion from protocol merge payload to desktop merge data");
        let Some(view) = view else {
            return Self::default();
        };
        Self {
            task_title: clean(view.task_title.clone()),
            target_branch: clean(view.target_branch.clone()),
            revision: clean(view.revision.clone()),
            commit_author: clean(view.commit_author.clone()),
            pr: clean(view.pr.clone()),
            reviewer: clean(view.reviewer.clone()),
            review_revision: clean(view.review_revision.clone()),
            hold: clean(view.hold.clone()),
            local_merge: view.local_merge,
            whitespace_ok: view.whitespace_ok,
            manual_merge: view.manual_merge,
            checks: view.checks.clone(),
            files: view.files.clone(),
            is_review: false,
            comparison: None,
        }
    }

    #[must_use]
    pub fn title_for(&self, fallback_title: &str) -> String {
        orbist_trace::skip!("Pure merge or review card title builder");
        let title = self
            .task_title
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(fallback_title);
        if self.is_review {
            return if title.trim().is_empty() {
                tr!("Independent review").to_owned()
            } else {
                tr!("Independent review of \"{title}\"", title = title)
            };
        }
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
    pub fn can_merge_be_primary(&self) -> bool {
        orbist_trace::skip!("Delegates merge primary-action safety gate to engine rule");
        can_merge_be_primary_for_mode(
            self.local_merge,
            self.hold.as_deref(),
            self.checks.as_ref(),
            self.whitespace_ok,
            self.revision.as_deref(),
        )
    }

    #[must_use]
    pub fn checks_stale(&self) -> bool {
        orbist_trace::skip!("Detects check results belonging to an earlier revision");
        self.checks.as_ref().is_some_and(|checks| {
            checks.reported
                && !is_current_revision(Some(checks.revision.as_str()), self.revision.as_deref())
        })
    }

    #[must_use]
    pub fn files_stale(&self) -> bool {
        orbist_trace::skip!("Detects file summaries belonging to an earlier revision");
        self.files.as_ref().is_some_and(|files| {
            !is_current_revision(Some(files.revision.as_str()), self.revision.as_deref())
        })
    }

    #[must_use]
    pub fn truncated_files(&self) -> u32 {
        orbist_trace::skip!("Reads truncated file count for the merge card");
        self.files.as_ref().map_or(0, |files| files.truncated)
    }

    #[must_use]
    pub fn files_partial(&self) -> bool {
        orbist_trace::skip!("Reads whether the returned PR file list is shorter than changedFiles");
        self.files.as_ref().is_some_and(|files| files.partial)
    }

    #[must_use]
    pub fn failed_check_names(&self) -> &[String] {
        orbist_trace::skip!("Reads failed check names for display and screen readers");
        self.checks
            .as_ref()
            .map_or(&[], |checks| checks.failed_names.as_slice())
    }

    fn format_checks(&self) -> (String, Tone) {
        orbist_trace::skip!("Pure formatter for recorded forge check outcomes");
        let not_reported = || (tr!("Not reported").to_owned(), Tone::Plain);
        let Some(checks) = &self.checks else {
            return not_reported();
        };
        if !checks.reported {
            return not_reported();
        }
        let stale = !is_current_revision(Some(checks.revision.as_str()), self.revision.as_deref());
        let label = if checks.total() == 0 {
            tr!("No checks").to_owned()
        } else {
            let mut parts = Vec::new();
            if checks.passed > 0 {
                parts.push(tr!("{n} passed", n = checks.passed));
            }
            if checks.failed > 0 {
                parts.push(tr!("{n} failed", n = checks.failed));
            }
            if checks.pending > 0 {
                parts.push(tr!("{n} pending", n = checks.pending));
            }
            if checks.skipped > 0 {
                parts.push(tr!("{n} skipped", n = checks.skipped));
            }
            if checks.cancelled > 0 {
                parts.push(tr!("{n} cancelled", n = checks.cancelled));
            }
            if checks.unknown > 0 {
                parts.push(tr!("{n} unknown", n = checks.unknown));
            }
            parts.join(" · ")
        };
        if stale {
            return (
                tr!("{label} (for an earlier revision)", label = label),
                Tone::Ember,
            );
        }
        let tone = if checks.failed > 0 || checks.cancelled > 0 {
            Tone::Lava
        } else if checks.pending > 0 || checks.unknown > 0 {
            Tone::Ember
        } else if all_checks_clear(checks) {
            Tone::Accent
        } else {
            Tone::Plain
        };
        (label, tone)
    }

    fn format_whitespace(&self) -> (String, Tone) {
        orbist_trace::skip!("Pure formatter for local git diff --check result");
        match self.whitespace_ok {
            Some(true) => (tr!("Whitespace check passed").to_owned(), Tone::Accent),
            Some(false) => (tr!("Whitespace check failed").to_owned(), Tone::Lava),
            None => (tr!("Not reported").to_owned(), Tone::Plain),
        }
    }

    #[must_use]
    pub fn stats_facts(&self) -> Vec<Fact> {
        orbist_trace::skip!("Pure builder for merge card summary facts");
        let not_reported = || tr!("Not reported").to_owned();
        let (files_value, lines_value) = match &self.files {
            Some(files) => {
                let stale =
                    !is_current_revision(Some(files.revision.as_str()), self.revision.as_deref());
                let mut count_label = files.total_files.to_string();
                let mut line_label = if files.total_files == 0 {
                    "+0 -0".to_owned()
                } else if files.binary_files > 0
                    && files.total_added == 0
                    && files.total_removed == 0
                {
                    tr!("{n} binary", n = files.binary_files)
                } else if files.binary_files > 0 {
                    format!(
                        "+{} -{} · {}",
                        files.total_added,
                        files.total_removed,
                        tr!("{n} binary", n = files.binary_files)
                    )
                } else {
                    format!("+{} -{}", files.total_added, files.total_removed)
                };
                if files.partial {
                    line_label = tr!("{label} (partial)", label = line_label);
                }
                if stale {
                    count_label = tr!("{label} (for an earlier revision)", label = count_label);
                    line_label = tr!("{label} (for an earlier revision)", label = line_label);
                }
                (count_label, line_label)
            }
            None => (not_reported(), not_reported()),
        };
        let gate_fact = if self.local_merge && self.checks.is_none() {
            let (label, tone) = self.format_whitespace();
            fact(tr!("Whitespace"), &label).tone(tone)
        } else {
            let (label, tone) = self.format_checks();
            fact(tr!("Checks"), &label).tone(tone)
        };
        let target = self.target_branch.clone().unwrap_or_else(not_reported);
        vec![
            fact(tr!("Files"), &files_value),
            fact(tr!("Lines"), &lines_value),
            gate_fact,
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
            (Some(reviewer), Some(rev)) => {
                if self.revision.is_some()
                    && !is_current_revision(Some(rev.as_str()), self.revision.as_deref())
                {
                    tr!(
                        "{reviewer} · {rev} (for an earlier revision)",
                        reviewer = reviewer,
                        rev = rev
                    )
                } else {
                    format!("{reviewer} · {rev}")
                }
            }
            (Some(reviewer), None) => reviewer.clone(),
            (None, Some(rev)) => tr!("{rev} (reviewer not reported)", rev = rev),
            (None, None) => not_reported(),
        };
        let mut facts = vec![
            fact(tr!("Revision"), &revision),
            fact(tr!("Commit author"), &author),
            fact(tr!("Reviewer"), &reviewer),
        ];
        if self.manual_merge {
            facts.push(fact(tr!("Merge mode"), tr!("Manual review before merge")));
        }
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
            .items
            .iter()
            .map(|file: &MergeFileView| {
                let item = MergeFile {
                    path: file.path.clone(),
                    added: file.added,
                    removed: file.removed,
                };
                fact(&item.path, &item.line_label())
            })
            .collect()
    }

    #[must_use]
    pub fn spoken_extras(&self) -> Vec<String> {
        orbist_trace::skip!("Builds screen reader lines for merge provenance and hold reasons");
        let mut lines = Vec::new();
        if let Some(hold) = &self.hold {
            lines.push(tr!("Held: {reason}", reason = hold));
        }
        let failed = self.failed_check_names();
        if !failed.is_empty() {
            lines.push(tr!("Failed: {names}", names = failed.join(", ")));
        }
        lines.extend(self.metadata_facts().iter().map(Fact::spoken));
        let truncated = self.truncated_files();
        let partial = self.files_partial();
        if truncated > 0 {
            lines.push(if partial {
                tr!("and {n} more (partial list)", n = truncated)
            } else {
                tr!("and {n} more", n = truncated)
            });
        } else if partial {
            lines.push(tr!("Partial file list").to_owned());
        }
        lines
    }
}
