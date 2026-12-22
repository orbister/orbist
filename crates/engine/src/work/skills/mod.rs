mod risk;
mod slug;
mod storage;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

pub use risk::classify_step_risk;
pub use slug::{
    copy_skill_name, is_safe_existing_skill_name, is_valid_skill_slug, runbook_to_skill_slug,
};
pub(crate) use storage::{
    MIGRATED_RUNBOOKS_KEY, built_in_skill_enabled, disabled_skill_slugs, enabled_journal_skills,
};
pub use storage::{
    cleanup_orphan_enabled_flags, copy_built_in_skill, delete_skill, ensure_personal_skills_dir,
    list_skills, migrate_runbooks, personal_skills_dir, save_skill, save_skill_checked,
    toggle_skill,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillOrigin {
    BuiltIn,
    Personal,
    Project,
    Plugin,
    MigratedRunbook,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillRecord {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub body: String,
    pub enabled: bool,
    pub project: Option<u64>,
    pub icon: String,
    pub experimental: bool,
    pub origin: SkillOrigin,
    #[serde(default)]
    pub disk_hash: Option<String>,
    #[serde(default)]
    pub sync_error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MigrationReport {
    pub migrated: usize,
    pub errors: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillIssue {
    pub field: String,
    pub message: String,
    pub step_index: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillValidation {
    pub ok: bool,
    pub slug: String,
    pub errors: Vec<SkillIssue>,
    pub warnings: Vec<SkillIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewStep {
    pub index: usize,
    pub text: String,
    pub rendered: String,
    pub risk: String,
    pub requires_approval: bool,
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillPreview {
    pub ok: bool,
    pub summary: String,
    pub steps: Vec<PreviewStep>,
    pub errors: Vec<SkillIssue>,
    pub warnings: Vec<SkillIssue>,
}

#[must_use]
pub fn skill_content_hash(raw: &str) -> String {
    orbist_trace::skip!("Pure SHA-256 fingerprint for SKILL.md conflict detection");
    orbist_fleet::hex(&Sha256::digest(raw.as_bytes()))
}

fn yaml_quote(value: &str) -> String {
    orbist_trace::skip!("Pure YAML frontmatter scalar quoting");
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ");
    format!("\"{escaped}\"")
}

#[must_use]
pub fn render_skill_md(name: &str, description: &str, body: &str) -> String {
    orbist_trace::skip!("Pure SKILL.md serializer");
    format!(
        "---\nname: {}\ndescription: {}\n---\n\n{}\n",
        yaml_quote(name.trim()),
        yaml_quote(description.trim()),
        body.trim_end()
    )
}

#[must_use]
pub(crate) fn replace_skill_name(raw: &str, new_name: &str) -> String {
    orbist_trace::skip!(
        "Replaces only the frontmatter name: line while preserving the rest of SKILL.md"
    );
    let quoted = yaml_quote(new_name.trim());
    let newline = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let normalized = raw.replace("\r\n", "\n");
    if let Some(rest) = normalized.strip_prefix("---\n")
        && let Some((front, tail)) = rest.split_once("\n---\n")
    {
        let mut found = false;
        let mut lines: Vec<String> = front
            .lines()
            .map(|line| {
                if !found && line.strip_prefix("name:").is_some() {
                    found = true;
                    format!("name: {quoted}")
                } else {
                    line.to_owned()
                }
            })
            .collect();
        if !found {
            lines.insert(0, format!("name: {quoted}"));
        }
        return format!(
            "---{newline}{}{newline}---{newline}{tail}",
            lines.join(newline)
        );
    }
    format!("---{newline}name: {quoted}{newline}---{newline}{newline}{raw}")
}

#[must_use]
pub fn parse_skill_md(raw: &str, fallback_name: &str) -> (String, String, String) {
    orbist_trace::skip!("Pure SKILL.md frontmatter parser");
    let mut name = fallback_name.to_owned();
    let mut description = String::new();
    let normalized = raw.replace("\r\n", "\n");
    let body = if let Some(rest) = normalized.strip_prefix("---\n")
        && let Some((front, tail)) = rest.split_once("\n---\n")
    {
        for line in front.lines() {
            if let Some(value) = line.strip_prefix("name:") {
                let cleaned = unquote(value.trim());
                if !cleaned.is_empty() {
                    name = cleaned;
                }
            } else if let Some(value) = line.strip_prefix("description:") {
                description = unquote(value.trim());
            }
        }
        tail.trim_start_matches('\n').trim_end().to_owned()
    } else {
        normalized.trim().to_owned()
    };
    (name, description, body)
}

fn unquote(raw: &str) -> String {
    orbist_trace::skip!("Pure YAML scalar unquoting");
    if raw.len() >= 2
        && ((raw.starts_with('"') && raw.ends_with('"'))
            || (raw.starts_with('\'') && raw.ends_with('\'')))
    {
        let inner = &raw[1..raw.len() - 1];
        inner.replace("\\\"", "\"").replace("\\\\", "\\")
    } else {
        raw.to_owned()
    }
}

fn extract_steps(body: &str) -> Vec<String> {
    orbist_trace::skip!("Pure markdown step extractor");
    let mut steps = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let cleaned = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| {
                let (num, rest) = trimmed.split_once(". ")?;
                (!num.is_empty() && num.bytes().all(|b| b.is_ascii_digit())).then_some(rest)
            })
            .unwrap_or(trimmed);
        if !cleaned.trim().is_empty() {
            steps.push(cleaned.trim().to_owned());
        }
    }
    steps
}

fn check_placeholders(line: &str, step_index: usize) -> Vec<SkillIssue> {
    orbist_trace::skip!("Pure placeholder syntax check");
    let mut issues = Vec::new();
    let opens = line.matches("{{").count();
    let closes = line.matches("}}").count();
    if opens != closes {
        issues.push(SkillIssue {
            field: "body".to_owned(),
            message: format!("Step {} has unmatched {{{{ }}}} braces", step_index + 1),
            step_index: Some(step_index),
        });
    }
    let mut rest = line;
    while let Some((_, after_open)) = rest.split_once("{{") {
        let Some((inner, after_close)) = after_open.split_once("}}") else {
            break;
        };
        if inner.trim().is_empty() {
            issues.push(SkillIssue {
                field: "body".to_owned(),
                message: format!("Step {} has an empty placeholder", step_index + 1),
                step_index: Some(step_index),
            });
        }
        rest = after_close;
    }
    issues
}

#[must_use]
pub fn validate_skill(name: &str, description: &str, body: &str) -> SkillValidation {
    orbist_trace::skip!("Pure skill validator with no side effects");
    let trimmed_name = name.trim();
    let slug = runbook_to_skill_slug(trimmed_name);
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    if trimmed_name.is_empty() {
        errors.push(SkillIssue {
            field: "name".to_owned(),
            message: "Name is required".to_owned(),
            step_index: None,
        });
    } else if !is_valid_skill_slug(&slug) {
        errors.push(SkillIssue {
            field: "name".to_owned(),
            message: "Name must use letters, numbers or dashes and cannot be orbist-config"
                .to_owned(),
            step_index: None,
        });
    } else if trimmed_name.contains('/')
        || trimmed_name.contains('\\')
        || trimmed_name.contains("..")
    {
        errors.push(SkillIssue {
            field: "name".to_owned(),
            message: "Name cannot contain path separators or ..".to_owned(),
            step_index: None,
        });
    }
    if description.trim().is_empty() {
        warnings.push(SkillIssue {
            field: "description".to_owned(),
            message: "Add a short description so agents know when to use this skill".to_owned(),
            step_index: None,
        });
    }
    let steps = extract_steps(body);
    if steps.is_empty() {
        errors.push(SkillIssue {
            field: "body".to_owned(),
            message: "Add at least one step or instruction".to_owned(),
            step_index: Some(0),
        });
    } else {
        for (idx, step) in steps.iter().enumerate() {
            errors.extend(check_placeholders(step, idx));
        }
    }
    SkillValidation {
        ok: errors.is_empty(),
        slug,
        errors,
        warnings,
    }
}

#[must_use]
pub fn preview_skill(
    name: &str,
    description: &str,
    body: &str,
    sample_input: &str,
) -> SkillPreview {
    orbist_trace::skip!("Pure dry-run skill preview; executes zero side effects");
    let validation = validate_skill(name, description, body);
    let sample = sample_input.trim();
    let mut errors = validation.errors;
    let mut steps = Vec::new();
    for (index, text) in extract_steps(body).into_iter().enumerate() {
        let mut step_error = None;
        let mut rendered = text.clone();
        if text.contains("{{input}}") || text.contains("{{sample}}") {
            if sample.is_empty() {
                let message = format!("Step {} needs sample input for {{{{input}}}}", index + 1);
                errors.push(SkillIssue {
                    field: "sample".to_owned(),
                    message: message.clone(),
                    step_index: Some(index),
                });
                step_error = Some(message);
            } else {
                rendered = rendered
                    .replace("{{input}}", sample)
                    .replace("{{sample}}", sample);
            }
        }
        if step_error.is_none() {
            step_error = errors
                .iter()
                .find(|issue| issue.step_index == Some(index) && issue.field == "body")
                .map(|issue| issue.message.clone());
        }
        let risk = classify_step_risk(&rendered);
        let requires_approval = risk != "read-only";
        steps.push(PreviewStep {
            index,
            text,
            rendered,
            risk: risk.to_owned(),
            requires_approval,
            ok: step_error.is_none(),
            error: step_error,
        });
    }
    let ok = errors.is_empty() && steps.iter().all(|step| step.ok);
    let gated = steps.iter().filter(|step| step.requires_approval).count();
    let summary = if ok {
        if gated > 0 {
            format!(
                "Dry run passed: {} steps ({gated} would require approval). No side effects ran.",
                steps.len()
            )
        } else {
            format!(
                "Dry run passed: {} read-only steps. No side effects ran.",
                steps.len()
            )
        }
    } else if errors.len() == 1 {
        "Dry run failed: 1 issue found. No side effects ran.".to_owned()
    } else {
        format!(
            "Dry run failed: {} issues found. No side effects ran.",
            errors.len()
        )
    };
    SkillPreview {
        ok,
        summary,
        steps,
        errors,
        warnings: validation.warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_and_validation_reject_reserved_and_bad_names() {
        assert_eq!(runbook_to_skill_slug("Rigor levels"), "rigor-levels");
        assert_eq!(runbook_to_skill_slug("My Rigor levels!"), "my-rigor-levels");
        assert!(!is_valid_skill_slug("orbist-config"));
        assert!(!is_valid_skill_slug("../escape"));
        assert!(!is_valid_skill_slug(""));

        let empty = validate_skill("", "", "");
        assert!(!empty.ok);
        assert!(empty.errors.iter().any(|e| e.field == "name"));
        assert!(empty.errors.iter().any(|e| e.field == "body"));
        assert!(empty.warnings.iter().any(|w| w.field == "description"));

        let reserved = validate_skill("orbist-config", "desc", "1. Do something");
        assert!(!reserved.ok);

        let bad_braces = validate_skill("Good", "desc", "1. Read {{input");
        assert!(!bad_braces.ok);
        assert_eq!(bad_braces.errors[0].step_index, Some(0));
    }

    #[test]
    fn skill_md_round_trips_frontmatter_and_body() {
        let md = render_skill_md(
            "Release check",
            "Check \"all\" gates",
            "1. Run tests\n2. Check",
        );
        let (name, desc, body) = parse_skill_md(&md, "fallback");
        assert_eq!(name, "Release check");
        assert_eq!(desc, "Check \"all\" gates");
        assert_eq!(body, "1. Run tests\n2. Check");
    }

    #[test]
    fn preview_substitutes_sample_flags_risks_and_reports_missing_input() {
        let missing = preview_skill(
            "Deploy check",
            "Check release",
            "1. Read {{input}}\n2. git push origin main",
            "",
        );
        assert!(!missing.ok);
        assert_eq!(missing.steps.len(), 2);
        assert!(!missing.steps[0].ok);
        assert_eq!(missing.steps[1].risk, "network");
        assert!(missing.steps[1].requires_approval);

        let ok = preview_skill(
            "Deploy check",
            "Check release",
            "1. cat {{input}}\n2. Save notes\n3. Check secret token",
            "README.md",
        );
        assert!(ok.ok);
        assert_eq!(ok.steps[0].rendered, "cat README.md");
        assert_eq!(ok.steps[0].risk, "read-only");
        assert!(!ok.steps[0].requires_approval);
        assert_eq!(ok.steps[1].risk, "writes");
        assert!(ok.steps[1].requires_approval);
        assert_eq!(ok.steps[2].risk, "secrets");
        assert!(ok.steps[2].requires_approval);
        assert!(ok.summary.contains("No side effects ran"));
    }
}
