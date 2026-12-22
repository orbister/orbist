use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

use orbist_domain::projects::ProjectId;
use orbist_fleet::{Coordinator, ReplicaError};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::memory::{BUILT_IN, MemoryError, Runbook, runbook_key_pub};
use crate::journal;

const SKILL_PREFIX: &str = "skill/";
const SKILL_ENABLED_PREFIX: &str = "skill-enabled/";
const SKILL_DELETE_PENDING_PREFIX: &str = "skill-delete-pending/";
pub(super) const MIGRATED_RUNBOOKS_KEY: &str = "skills/migrated-runbooks-v1";
const RUNBOOK_PREFIX: &str = "runbook/";
const TEMP_SKILL_FILE: &str = ".SKILL.md.tmp";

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
    pub repair_errors: BTreeMap<String, String>,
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

fn skill_prefix(project: ProjectId) -> String {
    orbist_trace::skip!("Pure journal prefix helper for skills");
    format!("{SKILL_PREFIX}{}/", project.0)
}

fn skill_key(project: ProjectId, slug: &str) -> String {
    orbist_trace::skip!("Pure journal key helper for skills");
    format!("{}{slug}", skill_prefix(project))
}

fn skill_enabled_key(project: ProjectId, slug: &str) -> String {
    orbist_trace::skip!("Pure journal key helper for skill enabled toggles");
    format!("{SKILL_ENABLED_PREFIX}{}/{slug}", project.0)
}

fn skill_delete_pending_key(project: ProjectId, slug: &str) -> String {
    orbist_trace::skip!("Pure journal key helper for pending skill deletes");
    format!("{SKILL_DELETE_PENDING_PREFIX}{}/{slug}", project.0)
}

#[must_use]
pub fn skill_content_hash(raw: &str) -> String {
    orbist_trace::skip!("Pure SHA-256 fingerprint for SKILL.md conflict detection");
    orbist_fleet::hex(&Sha256::digest(raw.as_bytes()))
}

#[must_use]
pub fn copy_skill_name(name: &str) -> String {
    orbist_trace::skip!("Pure copy name formatter for built-in skills");
    format!("My {name}")
}

#[must_use]
pub fn runbook_to_skill_slug(name: &str) -> String {
    orbist_trace::skip!("Pure slug derivation for skills and migrated runbooks");
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !slug.is_empty() && !last_dash {
            slug.push('-');
            last_dash = true;
        }
        if slug.len() >= 64 {
            break;
        }
    }
    let trimmed = slug.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "skill".to_owned()
    } else {
        trimmed
    }
}

fn is_windows_device_name(slug: &str) -> bool {
    orbist_trace::skip!("Rejects reserved Windows device names regardless of case or extension");
    let stem = slug.split('.').next().unwrap_or(slug).to_ascii_lowercase();
    matches!(
        stem.as_str(),
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

#[must_use]
pub fn is_valid_skill_slug(slug: &str) -> bool {
    orbist_trace::skip!("Pure skill slug validation against reserved names and traversal");
    if slug.is_empty()
        || slug.len() > 100
        || slug == "orbist-config"
        || slug.ends_with('.')
        || is_windows_device_name(slug)
    {
        return false;
    }
    if slug.contains("..") || slug.starts_with('.') || slug.starts_with('-') {
        return false;
    }
    slug.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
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

#[must_use]
pub fn classify_step_risk(step: &str) -> &'static str {
    orbist_trace::skip!("Pure allowlist risk classifier for skill preview steps");
    let lower = step.to_ascii_lowercase();
    let secrets = [
        "secret",
        "token",
        "password",
        "credential",
        "keychain",
        "keyring",
        "vault",
        "api key",
        "api_key",
    ];
    if secrets.iter().any(|word| lower.contains(word)) {
        return "secrets";
    }
    let network = [
        "curl ",
        "wget ",
        "ssh ",
        "scp ",
        "rsync ",
        "nc ",
        "netcat ",
        "http://",
        "https://",
        "fetch",
        "webhook",
        "deploy",
        "git push",
        "git fetch",
        "git pull",
        "git clone",
        "gh ",
        "open pr",
        "publish",
        "upload",
        "send ",
    ];
    if network.iter().any(|word| lower.contains(word)) || lower.trim() == "gh" {
        return "network";
    }
    if is_allowlisted_read_only(&lower) {
        return "read-only";
    }
    "writes"
}

fn has_shell_composition(lower: &str) -> bool {
    orbist_trace::skip!("Rejects pipes, redirects, chaining, subshells and substitutions");
    lower.contains("$(")
        || lower.contains("${")
        || lower.chars().any(|ch| {
            matches!(
                ch,
                '|' | '>' | '<' | ';' | '&' | '(' | ')' | '`' | '\n' | '\r'
            )
        })
}

fn flags_ok(
    args: &[&str],
    short: &str,
    long_exact: &[&str],
    long_prefix: &[&str],
    allow_positional: bool,
    respect_double_dash: bool,
) -> bool {
    orbist_trace::skip!("Allowlists only known-safe flags per read-only command");
    let mut after_dd = false;
    for arg in args {
        if respect_double_dash && !after_dd && *arg == "--" {
            after_dd = true;
            continue;
        }
        if !after_dd && arg.starts_with("--") {
            let ok = long_exact.contains(arg) || long_prefix.iter().any(|p| arg.starts_with(p));
            if !ok {
                return false;
            }
        } else if !after_dd && arg.starts_with('-') && *arg != "-" {
            let chars = &arg[1..];
            if chars.is_empty() || !chars.chars().all(|ch| short.contains(ch)) {
                return false;
            }
        } else if !allow_positional {
            return false;
        }
    }
    true
}

fn head_tail_ok(args: &[&str]) -> bool {
    orbist_trace::skip!("Allowlists read-only head/tail flags and numeric shorthand");
    let mut after_dd = false;
    for arg in args {
        if !after_dd && *arg == "--" {
            after_dd = true;
            continue;
        }
        if !after_dd && arg.starts_with("--") {
            let ok = matches!(
                *arg,
                "--lines" | "--bytes" | "--quiet" | "--silent" | "--verbose" | "--zero-terminated"
            ) || arg.starts_with("--lines=")
                || arg.starts_with("--bytes=");
            if !ok {
                return false;
            }
        } else if !after_dd && arg.starts_with('-') && *arg != "-" {
            let rest = &arg[1..];
            let numeric = !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit());
            let flag_chars = matches!(rest, "q" | "v" | "z" | "n" | "c")
                || ((rest.starts_with('n') || rest.starts_with('c'))
                    && rest[1..].bytes().all(|b| b.is_ascii_digit()));
            if !numeric && !flag_chars {
                return false;
            }
        }
    }
    true
}

fn date_ok(args: &[&str]) -> bool {
    orbist_trace::skip!("Allowlists read-only date flags and +format arguments only");
    for arg in args {
        if arg.starts_with('+') {
            continue;
        }
        let ok = matches!(*arg, "-u" | "--utc" | "--universal" | "-r" | "-i")
            || matches!(*arg, "--rfc-email" | "--iso-8601")
            || arg.starts_with("--iso-8601=")
            || arg.starts_with("--rfc-3339=");
        if !ok {
            return false;
        }
    }
    true
}

fn find_ok(args: &[&str]) -> bool {
    orbist_trace::skip!("Allowlists only known-safe find predicates");
    const SAFE: &[&str] = &[
        "-name",
        "-iname",
        "-path",
        "-ipath",
        "-regex",
        "-iregex",
        "-type",
        "-maxdepth",
        "-mindepth",
        "-size",
        "-mtime",
        "-mmin",
        "-atime",
        "-amin",
        "-ctime",
        "-cmin",
        "-empty",
        "-readable",
        "-writable",
        "-executable",
        "-newer",
        "-perm",
        "-user",
        "-group",
        "-not",
        "-and",
        "-or",
        "-a",
        "-o",
        "-print",
        "-print0",
        "-ls",
        "-prune",
        "-depth",
        "-follow",
        "-l",
        "-h",
        "-p",
    ];
    args.iter()
        .all(|arg| !arg.starts_with('-') || *arg == "-" || SAFE.contains(arg))
}

#[allow(clippy::too_many_lines)]
fn git_ok(args: &[&str]) -> bool {
    orbist_trace::skip!("Allowlists only known-safe git subcommands and flags");
    let Some((sub, rest)) = args.split_first() else {
        return false;
    };
    match *sub {
        "status" => flags_ok(
            rest,
            "sbuz",
            &[
                "--short",
                "--branch",
                "--porcelain",
                "--untracked-files",
                "--ignored",
                "--show-stash",
                "--ahead-behind",
                "--no-ahead-behind",
            ],
            &["--porcelain=", "--untracked-files="],
            true,
            true,
        ),
        "log" => flags_ok(
            rest,
            "n",
            &[
                "--oneline",
                "--stat",
                "--shortstat",
                "--numstat",
                "--graph",
                "--decorate",
                "--all",
                "--abbrev-commit",
                "--no-merges",
                "--merges",
                "--first-parent",
                "--reverse",
            ],
            &[
                "--max-count=",
                "--decorate=",
                "--author=",
                "--since=",
                "--until=",
                "--grep=",
                "--pretty=",
                "--format=",
            ],
            true,
            true,
        ),
        "diff" => flags_ok(
            rest,
            "uwbp",
            &[
                "--stat",
                "--shortstat",
                "--numstat",
                "--name-only",
                "--name-status",
                "--cached",
                "--staged",
                "--summary",
                "--check",
                "--no-color",
                "--color",
                "--ignore-all-space",
                "--ignore-space-change",
                "--no-index",
                "--patch",
            ],
            &["--color=", "--unified="],
            true,
            true,
        ),
        "show" => flags_ok(
            rest,
            "su",
            &[
                "--stat",
                "--shortstat",
                "--numstat",
                "--name-only",
                "--name-status",
                "--no-patch",
                "--oneline",
                "--no-color",
                "--color",
            ],
            &["--pretty=", "--format=", "--unified=", "--color="],
            true,
            true,
        ),
        "branch" => flags_ok(
            rest,
            "arv",
            &[
                "--all",
                "--remotes",
                "--list",
                "--show-current",
                "--no-color",
                "--color",
            ],
            &[],
            false,
            false,
        ),
        "rev-parse" => flags_ok(
            rest,
            "",
            &[
                "--show-toplevel",
                "--git-dir",
                "--git-common-dir",
                "--abbrev-ref",
                "--short",
                "--verify",
                "--is-inside-work-tree",
                "--symbolic-full-name",
            ],
            &[],
            true,
            true,
        ),
        "ls-files" => flags_ok(
            rest,
            "cmdoisz",
            &[
                "--cached",
                "--modified",
                "--deleted",
                "--others",
                "--ignored",
                "--exclude-standard",
                "--stage",
                "--error-unmatch",
            ],
            &[],
            true,
            true,
        ),
        "ls-tree" => flags_ok(
            rest,
            "rdtlz",
            &[
                "--long",
                "--name-only",
                "--name-status",
                "--full-name",
                "--full-tree",
            ],
            &[],
            true,
            true,
        ),
        "blame" => flags_ok(
            rest,
            "lnsew",
            &["--line-porcelain", "--porcelain"],
            &[],
            true,
            true,
        ),
        "describe" => flags_ok(
            rest,
            "",
            &["--tags", "--always", "--long", "--dirty", "--exact-match"],
            &["--abbrev=", "--match="],
            true,
            true,
        ),
        "shortlog" => flags_ok(
            rest,
            "sne",
            &["--summary", "--numbered", "--email", "--all"],
            &[],
            true,
            true,
        ),
        "grep" => flags_ok(
            rest,
            "nivwlcefhz",
            &[
                "--line-number",
                "--ignore-case",
                "--invert-match",
                "--word-regexp",
                "--files-with-matches",
                "--files-without-match",
                "--count",
                "--extended-regexp",
                "--fixed-strings",
                "--cached",
                "--untracked",
                "--no-index",
                "--heading",
                "--break",
            ],
            &[],
            true,
            true,
        ),
        "cat-file" => flags_ok(rest, "tspe", &[], &[], true, true),
        _ => false,
    }
}

#[allow(clippy::too_many_lines)]
fn is_allowlisted_read_only(lower: &str) -> bool {
    orbist_trace::skip!("Strict per-command and per-flag allowlist without shell composition");
    if has_shell_composition(lower) {
        return false;
    }
    let mut tokens = lower.split_whitespace();
    let Some(program) = tokens.next() else {
        return false;
    };
    let args: Vec<&str> = tokens.collect();
    match program {
        "ls" => flags_ok(
            &args,
            "lah1rtsdfinpqgkmucx",
            &[
                "--all",
                "--almost-all",
                "--human-readable",
                "--reverse",
                "--recursive",
                "--directory",
                "--classify",
                "--color",
                "--group-directories-first",
                "--full-time",
                "--no-group",
                "--numeric-uid-gid",
                "--size",
            ],
            &["--color="],
            true,
            true,
        ),
        "cat" => flags_ok(
            &args,
            "nbestvau",
            &[
                "--number",
                "--number-nonblank",
                "--show-ends",
                "--squeeze-blank",
                "--show-tabs",
                "--show-nonprinting",
                "--show-all",
            ],
            &[],
            true,
            true,
        ),
        "head" | "tail" => head_tail_ok(&args),
        "wc" => flags_ok(
            &args,
            "lwcm",
            &[
                "--lines",
                "--words",
                "--bytes",
                "--chars",
                "--max-line-length",
            ],
            &[],
            true,
            true,
        ),
        "grep" => flags_ok(
            &args,
            "ivnclrefgpwxhqsaizbma",
            &[
                "--ignore-case",
                "--invert-match",
                "--line-number",
                "--count",
                "--files-with-matches",
                "--files-without-match",
                "--recursive",
                "--extended-regexp",
                "--fixed-strings",
                "--word-regexp",
                "--line-regexp",
                "--only-matching",
                "--with-filename",
                "--no-filename",
                "--quiet",
                "--silent",
                "--no-messages",
                "--color",
            ],
            &[
                "--color=",
                "--include=",
                "--exclude=",
                "--exclude-dir=",
                "--max-count=",
                "--after-context=",
                "--before-context=",
                "--context=",
            ],
            true,
            true,
        ),
        "rg" => flags_ok(
            &args,
            "isvnclfwxohquapabcmtgdl",
            &[
                "--hidden",
                "--no-ignore",
                "--files",
                "--files-with-matches",
                "--files-without-match",
                "--count",
                "--line-number",
                "--no-line-number",
                "--ignore-case",
                "--smart-case",
                "--case-sensitive",
                "--invert-match",
                "--fixed-strings",
                "--word-regexp",
                "--line-regexp",
                "--only-matching",
                "--with-filename",
                "--no-filename",
                "--quiet",
                "--json",
                "--stats",
            ],
            &[
                "--color=",
                "--glob=",
                "--iglob=",
                "--type=",
                "--type-not=",
                "--max-depth=",
                "--max-count=",
                "--after-context=",
                "--before-context=",
                "--context=",
                "--sort=",
                "--sortr=",
            ],
            true,
            true,
        ),
        "find" => find_ok(&args),
        "pwd" => flags_ok(&args, "lp", &["--logical", "--physical"], &[], false, false),
        "which" => flags_ok(&args, "as", &[], &[], true, true),
        "stat" => flags_ok(
            &args,
            "ltfc",
            &["--dereference", "--terse", "--file-system"],
            &["--format=", "--printf="],
            true,
            true,
        ),
        "file" => flags_ok(
            &args,
            "bilhznks",
            &[
                "--brief",
                "--mime",
                "--mime-type",
                "--mime-encoding",
                "--dereference",
                "--no-dereference",
                "--uncompress",
                "--no-pad",
                "--keep-going",
                "--special-files",
            ],
            &[],
            true,
            true,
        ),
        "tree" => flags_ok(
            &args,
            "adfilncpughsdfqrtlp",
            &["--noreport", "--dirsfirst"],
            &["--sort=", "--charset="],
            true,
            true,
        ),
        "date" => date_ok(&args),
        "whoami" => flags_ok(&args, "", &[], &[], false, false),
        "hostname" => flags_ok(
            &args,
            "sfid",
            &[
                "--short",
                "--fqdn",
                "--ip-address",
                "--all-ip-addresses",
                "--domain",
            ],
            &[],
            false,
            false,
        ),
        "uname" => flags_ok(
            &args,
            "asnrvmpo",
            &[
                "--all",
                "--kernel-name",
                "--nodename",
                "--kernel-release",
                "--machine",
            ],
            &[],
            false,
            false,
        ),
        "id" => flags_ok(
            &args,
            "ugnr",
            &["--user", "--group", "--name", "--real"],
            &[],
            true,
            false,
        ),
        "df" => flags_ok(
            &args,
            "htik",
            &["--human-readable", "--print-type", "--inodes"],
            &[],
            true,
            true,
        ),
        "du" => flags_ok(
            &args,
            "shack",
            &["--summarize", "--human-readable", "--all", "--total"],
            &["--max-depth="],
            true,
            true,
        ),
        "basename" => flags_ok(&args, "az", &["--multiple", "--zero"], &[], true, true),
        "dirname" => flags_ok(&args, "z", &["--zero"], &[], true, true),
        "realpath" => flags_ok(
            &args,
            "emsqz",
            &[
                "--canonicalize-existing",
                "--canonicalize-missing",
                "--strip",
                "--quiet",
                "--zero",
            ],
            &[],
            true,
            true,
        ),
        "readlink" => flags_ok(
            &args,
            "femnqz",
            &[
                "--canonicalize",
                "--canonicalize-existing",
                "--no-newline",
                "--quiet",
                "--zero",
            ],
            &[],
            true,
            true,
        ),
        "lsblk" => flags_ok(
            &args,
            "afjlno",
            &["--all", "--fs", "--json", "--list", "--nodeps"],
            &[],
            true,
            true,
        ),
        "diff" => flags_ok(
            &args,
            "uqrnwb",
            &[
                "--unified",
                "--brief",
                "--recursive",
                "--ignore-all-space",
                "--ignore-space-change",
            ],
            &["--unified="],
            true,
            true,
        ),
        "cmp" => flags_ok(
            &args,
            "ls",
            &["--verbose", "--quiet", "--silent"],
            &[],
            true,
            true,
        ),
        "sha256sum" | "md5sum" => flags_ok(
            &args,
            "ct",
            &["--check", "--text", "--binary"],
            &[],
            true,
            true,
        ),
        "echo" => flags_ok(&args, "ne", &[], &[], true, false),
        "printf" => flags_ok(&args, "", &[], &[], true, true),
        "git" => git_ok(&args),
        _ => false,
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
        let key = inner.trim();
        if key.is_empty() {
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
        let step_syntax_bad = errors
            .iter()
            .any(|issue| issue.step_index == Some(index) && issue.field == "body");
        if step_syntax_bad && step_error.is_none() {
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

#[must_use]
pub fn personal_skills_dir(data: &Path) -> PathBuf {
    orbist_trace::skip!("Pure path helper for Orbist personal skills folder");
    data.join("skills")
}

pub fn ensure_personal_skills_dir(data: &Path) -> Result<PathBuf, std::io::Error> {
    orbist_trace::event!("skills.dir_ensured");
    let dir = personal_skills_dir(data);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn sync_dir(dir: &Path) -> Result<(), MemoryError> {
    orbist_trace::skip!("Fsyncs directory metadata after atomic rename or unlink");
    #[cfg(unix)]
    {
        let handle = fs::File::open(dir).map_err(|err| MemoryError::Invalid(err.to_string()))?;
        if let Err(err) = handle.sync_all()
            && err.kind() != ErrorKind::InvalidInput
        {
            return Err(MemoryError::Invalid(err.to_string()));
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

fn write_personal_skill_file(data: &Path, record: &SkillRecord) -> Result<String, MemoryError> {
    orbist_trace::skip!("Delegates to atomic personal SKILL.md writer");
    write_personal_skill_file_with(data, record, || Ok(()))
}

fn write_personal_skill_file_with(
    data: &Path,
    record: &SkillRecord,
    before_rename: impl FnOnce() -> Result<(), MemoryError>,
) -> Result<String, MemoryError> {
    use std::io::Write as _;

    orbist_trace::skip!("Atomically writes SKILL.md and fsyncs the containing directory");
    if !is_valid_skill_slug(&record.slug) {
        return Err(MemoryError::Invalid(format!(
            "Invalid skill name: {}",
            record.name
        )));
    }
    let dir = personal_skills_dir(data).join(&record.slug);
    fs::create_dir_all(&dir).map_err(|err| MemoryError::Invalid(err.to_string()))?;
    let content = render_skill_md(&record.name, &record.description, &record.body);
    let tmp = dir.join(TEMP_SKILL_FILE);
    let target = dir.join("SKILL.md");
    let mut file = fs::File::create(&tmp).map_err(|err| MemoryError::Invalid(err.to_string()))?;
    if let Err(err) = file
        .write_all(content.as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        drop(fs::remove_file(&tmp));
        return Err(MemoryError::Invalid(err.to_string()));
    }
    drop(file);
    if let Err(err) = before_rename() {
        drop(fs::remove_file(&tmp));
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp, &target) {
        drop(fs::remove_file(&tmp));
        return Err(MemoryError::Invalid(err.to_string()));
    }
    sync_dir(&dir)?;
    Ok(skill_content_hash(&content))
}

fn remove_personal_skill_file(data: &Path, slug: &str) -> Result<(), MemoryError> {
    orbist_trace::skip!("Removes only SKILL.md (and dir if empty) inside Orbist data/skills");
    if !is_valid_skill_slug(slug) {
        return Err(MemoryError::Invalid(format!("Cannot delete skill: {slug}")));
    }
    let dir = personal_skills_dir(data).join(slug);
    if !dir.exists() {
        return Ok(());
    }
    let skill_file = dir.join("SKILL.md");
    let mut removed_any = false;
    match fs::remove_file(&skill_file) {
        Ok(()) => removed_any = true,
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(MemoryError::Invalid(err.to_string())),
    }
    let tmp_file = dir.join(TEMP_SKILL_FILE);
    match fs::remove_file(&tmp_file) {
        Ok(()) => removed_any = true,
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(MemoryError::Invalid(err.to_string())),
    }
    if removed_any {
        sync_dir(&dir)?;
    }
    match fs::remove_dir(&dir) {
        Ok(()) => {
            sync_dir(&personal_skills_dir(data))?;
        }
        Err(err)
            if matches!(
                err.kind(),
                ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty | ErrorKind::AlreadyExists
            ) => {}
        Err(err) => return Err(MemoryError::Invalid(err.to_string())),
    }
    Ok(())
}

pub(crate) fn built_in_skill_enabled(
    home: &Coordinator,
    name: &str,
    default_enabled: bool,
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only check for built-in skill enabled flag with legacy fallback");
    let slug = runbook_to_skill_slug(name);
    if let Some(enabled) = journal::get::<bool>(home, &skill_enabled_key(ProjectId(0), &slug))? {
        return Ok(enabled);
    }
    if let Some(legacy) = journal::get::<Runbook>(home, &runbook_key_pub(ProjectId(0), name))? {
        return Ok(legacy.enabled);
    }
    Ok(default_enabled)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MigrationStep {
    BeforeCommit,
    AfterCommitBeforeWrite,
    BeforeRename,
    AfterWrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeleteStep {
    BeforeMarkPending,
    AfterMarkPending,
    AfterRemoveFile,
    BeforeCommitDelete,
}

pub fn migrate_runbooks_to_skills(
    home: &mut Coordinator,
    data: &Path,
) -> Result<usize, MemoryError> {
    orbist_trace::skip!("Delegates to crash-safe migration helper");
    let report = migrate_runbooks_to_skills_with(home, data, |_| Ok(()))?;
    if let Some((_, err)) = report.repair_errors.into_iter().next() {
        return Err(MemoryError::Invalid(err));
    }
    Ok(report.migrated)
}

pub fn migrate_and_repair_skills(
    home: &mut Coordinator,
    data: &Path,
) -> Result<MigrationReport, MemoryError> {
    orbist_trace::skip!("Migrates runbooks and repairs personal skill files without failing list");
    migrate_runbooks_to_skills_with(home, data, |_| Ok(()))
}

fn pending_delete_keys(home: &Coordinator) -> Result<BTreeSet<(u64, String)>, ReplicaError> {
    orbist_trace::skip!("Reads pending two-phase delete markers");
    let mut pending = BTreeSet::new();
    for (key, flag) in journal::entries::<bool>(home, SKILL_DELETE_PENDING_PREFIX)? {
        if !flag {
            continue;
        }
        let Some(rest) = key.strip_prefix(SKILL_DELETE_PENDING_PREFIX) else {
            continue;
        };
        let Some((pid_str, slug)) = rest.split_once('/') else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u64>() else {
            continue;
        };
        pending.insert((pid, slug.to_owned()));
    }
    Ok(pending)
}

fn finish_pending_deletes(
    home: &mut Coordinator,
    data: &Path,
    repair_errors: &mut BTreeMap<String, String>,
) -> Result<BTreeSet<(u64, String)>, MemoryError> {
    orbist_trace::skip!("Completes any interrupted two-phase skill deletes");
    let mut still_pending = BTreeSet::new();
    for (pid, slug) in pending_delete_keys(home)? {
        if pid == 0
            && let Err(err) = remove_personal_skill_file(data, &slug)
        {
            repair_errors.insert(slug.clone(), format!("delete failed: {err}"));
            still_pending.insert((pid, slug));
            continue;
        }
        let changes = vec![
            journal::delete(skill_key(ProjectId(pid), &slug)),
            journal::delete(skill_enabled_key(ProjectId(pid), &slug)),
            journal::delete(skill_delete_pending_key(ProjectId(pid), &slug)),
        ];
        home.commit_with(None, &changes)?;
    }
    Ok(still_pending)
}

fn migrate_runbooks_to_skills_with(
    home: &mut Coordinator,
    data: &Path,
    mut hook: impl FnMut(MigrationStep) -> Result<(), MemoryError>,
) -> Result<MigrationReport, MemoryError> {
    let mut report = MigrationReport::default();
    let still_pending = finish_pending_deletes(home, data, &mut report.repair_errors)?;
    let mut changes = Vec::new();
    let mut seen_keys = BTreeSet::new();
    for (key, book) in journal::entries::<Runbook>(home, RUNBOOK_PREFIX)? {
        let marker = format!("{MIGRATED_RUNBOOKS_KEY}/{key}");
        if journal::get::<bool>(home, &marker)?.unwrap_or(false) {
            continue;
        }
        let Some(rest) = key.strip_prefix(RUNBOOK_PREFIX) else {
            continue;
        };
        let Some((project_str, _)) = rest.split_once('/') else {
            continue;
        };
        let Ok(project_id) = project_str.parse::<u64>() else {
            continue;
        };
        changes.push(journal::put(marker, &true)?);
        let slug = runbook_to_skill_slug(&book.name);
        let is_built_in = project_id == 0 && BUILT_IN.iter().any(|entry| entry.0 == book.name);
        if is_built_in {
            let ek = skill_enabled_key(ProjectId(0), &slug);
            if seen_keys.insert(ek.clone()) && journal::get::<bool>(home, &ek)?.is_none() {
                changes.push(journal::put(ek, &book.enabled)?);
                report.migrated += 1;
            }
        } else {
            let base = slug;
            let mut slug = base.clone();
            let mut suffix = 1;
            while !is_valid_skill_slug(&slug)
                || seen_keys.contains(&skill_key(ProjectId(project_id), &slug))
                || journal::get::<SkillRecord>(home, &skill_key(ProjectId(project_id), &slug))?
                    .is_some()
                || (project_id == 0
                    && (personal_skills_dir(data)
                        .join(&slug)
                        .join("SKILL.md")
                        .exists()
                        || BUILT_IN
                            .iter()
                            .any(|entry| runbook_to_skill_slug(entry.0) == slug)))
            {
                suffix += 1;
                slug = format!("{base}-{suffix}");
            }
            let sk = skill_key(ProjectId(project_id), &slug);
            seen_keys.insert(sk.clone());
            let record = SkillRecord {
                slug: slug.clone(),
                name: book.name.clone(),
                description: book
                    .steps
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
                body: book.steps.clone(),
                enabled: book.enabled,
                project: (project_id != 0).then_some(project_id),
                icon: "runbooks".to_owned(),
                experimental: false,
                origin: SkillOrigin::MigratedRunbook,
                disk_hash: None,
                sync_error: None,
            };
            changes.push(journal::put(sk, &record)?);
            changes.push(journal::put(
                skill_enabled_key(ProjectId(project_id), &slug),
                &book.enabled,
            )?);
            report.migrated += 1;
        }
    }
    if !changes.is_empty() {
        hook(MigrationStep::BeforeCommit)?;
        home.commit_with(None, &changes)?;
    }
    for record in journal::list::<SkillRecord>(home, &skill_prefix(ProjectId(0)))? {
        if record.project.is_some()
            || !matches!(
                record.origin,
                SkillOrigin::MigratedRunbook | SkillOrigin::Personal
            )
            || still_pending.contains(&(0, record.slug.clone()))
        {
            continue;
        }
        let target = personal_skills_dir(data)
            .join(&record.slug)
            .join("SKILL.md");
        if target.exists() {
            continue;
        }
        hook(MigrationStep::AfterCommitBeforeWrite)?;
        if let Err(err) =
            write_personal_skill_file_with(data, &record, || hook(MigrationStep::BeforeRename))
        {
            report
                .repair_errors
                .insert(record.slug.clone(), format!("SKILL.md missing: {err}"));
            continue;
        }
        hook(MigrationStep::AfterWrite)?;
    }
    if report.migrated > 0 {
        orbist_trace::event!("skills.runbooks_migrated", "count": report.migrated);
    }
    Ok(report)
}

#[allow(clippy::too_many_lines)]
pub fn list_skills(
    home: &Coordinator,
    data: &Path,
    project: Option<u64>,
) -> Result<Vec<SkillRecord>, ReplicaError> {
    orbist_trace::skip!("Read-only listing of built-in, personal, and project skills");
    let mut skills = Vec::new();
    let mut seen = BTreeSet::new();
    let pending_deletes = pending_delete_keys(home)?;

    skills.push(SkillRecord {
        slug: "orbist-config".to_owned(),
        name: "orbist-config".to_owned(),
        description: "Built-in Orbist configuration and offline recovery skill".to_owned(),
        body: super::resources::ORBIST_CONFIG.to_owned(),
        enabled: true,
        project: None,
        icon: "shield".to_owned(),
        experimental: false,
        origin: SkillOrigin::BuiltIn,
        disk_hash: None,
        sync_error: None,
    });
    seen.insert((0u64, "orbist-config".to_owned()));

    for &(name, icon, steps, default_enabled, experimental) in &BUILT_IN {
        let slug = runbook_to_skill_slug(name);
        let enabled = built_in_skill_enabled(home, name, default_enabled)?;
        skills.push(SkillRecord {
            slug: slug.clone(),
            name: name.to_owned(),
            description: steps.to_owned(),
            body: steps.to_owned(),
            enabled,
            project: None,
            icon: icon.to_owned(),
            experimental,
            origin: SkillOrigin::BuiltIn,
            disk_hash: None,
            sync_error: None,
        });
        seen.insert((0u64, slug));
    }

    let journal_skills: Vec<SkillRecord> = journal::list(home, SKILL_PREFIX)?;
    for mut record in journal_skills {
        let pid = record.project.unwrap_or(0);
        if pending_deletes.contains(&(pid, record.slug.clone())) {
            continue;
        }
        if let Some(target_project) = project
            && pid != 0
            && pid != target_project
        {
            continue;
        }
        if let Some(enabled) =
            journal::get::<bool>(home, &skill_enabled_key(ProjectId(pid), &record.slug))?
        {
            record.enabled = enabled;
        }
        if pid == 0 {
            let path = personal_skills_dir(data)
                .join(&record.slug)
                .join("SKILL.md");
            match fs::read_to_string(&path) {
                Ok(raw) => {
                    let (name, description, body) = parse_skill_md(&raw, &record.name);
                    record.name = name;
                    record.description = description;
                    record.body = body;
                    record.disk_hash = Some(skill_content_hash(&raw));
                    record.sync_error = None;
                }
                Err(err) if err.kind() == ErrorKind::NotFound => {
                    record.disk_hash = None;
                }
                Err(err) => {
                    record.disk_hash = None;
                    record.sync_error = Some(err.to_string());
                }
            }
        }
        seen.insert((pid, record.slug.clone()));
        skills.push(record);
    }

    for (key, book) in journal::entries::<Runbook>(home, RUNBOOK_PREFIX)? {
        let marker = format!("{MIGRATED_RUNBOOKS_KEY}/{key}");
        if journal::get::<bool>(home, &marker)?.unwrap_or(false) {
            continue;
        }
        let Some(rest) = key.strip_prefix(RUNBOOK_PREFIX) else {
            continue;
        };
        let Some((project_str, _)) = rest.split_once('/') else {
            continue;
        };
        let Ok(pid) = project_str.parse::<u64>() else {
            continue;
        };
        if let Some(target_project) = project
            && pid != 0
            && pid != target_project
        {
            continue;
        }
        let slug = runbook_to_skill_slug(&book.name);
        if seen.contains(&(pid, slug.clone())) || pending_deletes.contains(&(pid, slug.clone())) {
            continue;
        }
        seen.insert((pid, slug.clone()));
        skills.push(SkillRecord {
            slug,
            name: book.name,
            description: book.steps.lines().next().unwrap_or_default().to_owned(),
            body: book.steps,
            enabled: book.enabled,
            project: (pid != 0).then_some(pid),
            icon: "runbooks".to_owned(),
            experimental: false,
            origin: SkillOrigin::MigratedRunbook,
            disk_hash: None,
            sync_error: None,
        });
    }

    let personal_dir = personal_skills_dir(data);
    if let Ok(entries) = fs::read_dir(personal_dir) {
        for entry in entries.flatten() {
            let Ok(slug) = entry.file_name().into_string() else {
                continue;
            };
            if !is_valid_skill_slug(&slug)
                || seen.contains(&(0, slug.clone()))
                || pending_deletes.contains(&(0, slug.clone()))
            {
                continue;
            }
            let path = entry.path().join("SKILL.md");
            let Ok(raw) = fs::read_to_string(path) else {
                continue;
            };
            let (name, description, body) = parse_skill_md(&raw, &slug);
            let enabled = journal::get::<bool>(home, &skill_enabled_key(ProjectId(0), &slug))?
                .unwrap_or(true);
            seen.insert((0, slug.clone()));
            skills.push(SkillRecord {
                slug,
                name,
                description,
                body,
                enabled,
                project: None,
                icon: "runbooks".to_owned(),
                experimental: false,
                origin: SkillOrigin::Personal,
                disk_hash: Some(skill_content_hash(&raw)),
                sync_error: None,
            });
        }
    }

    skills.sort_by_key(|skill| skill.origin == SkillOrigin::BuiltIn);
    Ok(skills)
}

pub(crate) fn enabled_journal_skills(
    home: &Coordinator,
    project: ProjectId,
) -> Result<Vec<SkillRecord>, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of enabled journal skills for launch context");
    let mut out = Vec::new();
    for mut record in journal::list::<SkillRecord>(home, &skill_prefix(project))? {
        if let Some(enabled) =
            journal::get::<bool>(home, &skill_enabled_key(project, &record.slug))?
        {
            record.enabled = enabled;
        }
        if record.enabled {
            out.push(record);
        }
    }
    Ok(out)
}

pub(crate) fn disabled_skill_slugs(
    home: &Coordinator,
    project: ProjectId,
) -> Result<BTreeSet<String>, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of disabled skill slugs");
    let mut disabled = BTreeSet::new();
    let prefix = format!("{SKILL_ENABLED_PREFIX}{}/", project.0);
    for (key, enabled) in journal::entries::<bool>(home, &prefix)? {
        if let Some(slug) = key.strip_prefix(&prefix)
            && !enabled
        {
            disabled.insert(slug.to_owned());
        }
    }
    for record in journal::list::<SkillRecord>(home, &skill_prefix(project))? {
        if !record.enabled {
            disabled.insert(record.slug);
        }
    }
    Ok(disabled)
}

pub fn save_skill(
    home: &mut Coordinator,
    data: &Path,
    project: Option<u64>,
    name: &str,
    description: &str,
    body: &str,
    enabled: bool,
) -> Result<SkillRecord, MemoryError> {
    orbist_trace::skip!("Delegates to save_skill_checked without expected disk hash");
    save_skill_checked(home, data, project, name, description, body, enabled, None)
}

#[allow(clippy::too_many_arguments)]
pub fn save_skill_checked(
    home: &mut Coordinator,
    data: &Path,
    project: Option<u64>,
    name: &str,
    description: &str,
    body: &str,
    enabled: bool,
    expected_disk_hash: Option<&str>,
) -> Result<SkillRecord, MemoryError> {
    let validation = validate_skill(name, description, body);
    if !validation.ok {
        let msg = validation
            .errors
            .into_iter()
            .map(|e| e.message)
            .collect::<Vec<_>>()
            .join("; ");
        return Err(MemoryError::Invalid(msg));
    }
    let pid = project.unwrap_or(0);
    if pid == 0
        && let Some(expected) = expected_disk_hash
    {
        let target = personal_skills_dir(data)
            .join(&validation.slug)
            .join("SKILL.md");
        match fs::read_to_string(&target) {
            Ok(raw) if skill_content_hash(&raw) != expected => {
                return Err(MemoryError::ChangedOnDisk(name.trim().to_owned()));
            }
            Ok(_) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(MemoryError::Invalid(err.to_string())),
        }
    }
    let origin = if pid == 0 {
        SkillOrigin::Personal
    } else {
        SkillOrigin::Project
    };
    let mut record = SkillRecord {
        slug: validation.slug.clone(),
        name: name.trim().to_owned(),
        description: description.trim().to_owned(),
        body: body.to_owned(),
        enabled,
        project: (pid != 0).then_some(pid),
        icon: "runbooks".to_owned(),
        experimental: false,
        origin,
        disk_hash: None,
        sync_error: None,
    };
    let mut changes = vec![
        journal::put(skill_key(ProjectId(pid), &record.slug), &record)?,
        journal::put(skill_enabled_key(ProjectId(pid), &record.slug), &enabled)?,
    ];
    let legacy_key = runbook_key_pub(ProjectId(pid), &record.name);
    if let Some(legacy) = journal::get::<Runbook>(home, &legacy_key)? {
        changes.push(journal::put(legacy_key, &Runbook { enabled, ..legacy })?);
    }
    home.commit_with(None, &changes)?;
    if pid == 0 {
        match write_personal_skill_file(data, &record) {
            Ok(hash) => record.disk_hash = Some(hash),
            Err(err) => {
                return Err(MemoryError::FileSyncFailed(record.name, err.to_string()));
            }
        }
    }
    orbist_trace::event!("skill.saved", "project": pid, "slug": record.slug, "enabled": enabled);
    Ok(record)
}

pub fn delete_skill(
    home: &mut Coordinator,
    data: &Path,
    project: u64,
    slug: &str,
) -> Result<(), MemoryError> {
    orbist_trace::skip!("Delegates to two-phase crash-safe skill deletion");
    delete_skill_with(home, data, project, slug, |_| Ok(()))
}

fn delete_skill_with(
    home: &mut Coordinator,
    data: &Path,
    project: u64,
    slug: &str,
    mut hook: impl FnMut(DeleteStep) -> Result<(), MemoryError>,
) -> Result<(), MemoryError> {
    if !is_valid_skill_slug(slug) {
        return Err(MemoryError::Invalid(format!("Cannot delete skill: {slug}")));
    }
    if project == 0
        && BUILT_IN
            .iter()
            .any(|entry| runbook_to_skill_slug(entry.0) == slug)
    {
        return Err(MemoryError::Invalid(
            "Built-in skills cannot be deleted; turn it off instead".to_owned(),
        ));
    }
    let pending_key = skill_delete_pending_key(ProjectId(project), slug);
    hook(DeleteStep::BeforeMarkPending)?;
    home.commit_with(None, &[journal::put(pending_key.clone(), &true)?])?;
    hook(DeleteStep::AfterMarkPending)?;
    if project == 0
        && let Err(err) = remove_personal_skill_file(data, slug)
    {
        drop(home.commit_with(None, &[journal::delete(pending_key)]));
        return Err(err);
    }
    hook(DeleteStep::AfterRemoveFile)?;
    hook(DeleteStep::BeforeCommitDelete)?;
    let changes = vec![
        journal::delete(skill_key(ProjectId(project), slug)),
        journal::delete(skill_enabled_key(ProjectId(project), slug)),
        journal::delete(pending_key),
    ];
    home.commit_with(None, &changes)?;
    orbist_trace::event!("skill.deleted", "project": project, "slug": slug);
    Ok(())
}

pub fn copy_built_in_skill(
    home: &mut Coordinator,
    data: &Path,
    name_or_slug: &str,
    target_project: u64,
) -> Result<SkillRecord, MemoryError> {
    let target_slug = runbook_to_skill_slug(name_or_slug);
    let Some(&(name, icon, steps, _, _)) = BUILT_IN
        .iter()
        .find(|entry| entry.0 == name_or_slug || runbook_to_skill_slug(entry.0) == target_slug)
    else {
        return Err(MemoryError::Unknown);
    };
    let copy_name = copy_skill_name(name);
    let copy_slug = runbook_to_skill_slug(&copy_name);
    let exists_journal =
        journal::get::<SkillRecord>(home, &skill_key(ProjectId(target_project), &copy_slug))?
            .is_some();
    let legacy = runbook_key_pub(ProjectId(target_project), &copy_name);
    let exists_legacy = journal::get::<Runbook>(home, &legacy)?.is_some()
        && !journal::get::<bool>(home, &format!("{MIGRATED_RUNBOOKS_KEY}/{legacy}"))?
            .unwrap_or(false);
    let exists_disk = target_project == 0
        && personal_skills_dir(data)
            .join(&copy_slug)
            .join("SKILL.md")
            .is_file();
    if exists_journal || exists_legacy || exists_disk {
        return Err(MemoryError::AlreadyExists(copy_name));
    }
    let mut record = SkillRecord {
        slug: copy_slug.clone(),
        name: copy_name,
        description: steps.to_owned(),
        body: steps.to_owned(),
        enabled: true,
        project: (target_project != 0).then_some(target_project),
        icon: icon.to_owned(),
        experimental: false,
        origin: if target_project == 0 {
            SkillOrigin::Personal
        } else {
            SkillOrigin::Project
        },
        disk_hash: None,
        sync_error: None,
    };
    let changes = vec![
        journal::put(skill_key(ProjectId(target_project), &copy_slug), &record)?,
        journal::put(
            skill_enabled_key(ProjectId(target_project), &copy_slug),
            &true,
        )?,
    ];
    home.commit_with(None, &changes)?;
    if target_project == 0 {
        match write_personal_skill_file(data, &record) {
            Ok(hash) => record.disk_hash = Some(hash),
            Err(err) => {
                return Err(MemoryError::FileSyncFailed(record.name, err.to_string()));
            }
        }
    }
    orbist_trace::event!("skill.copied", "project": target_project, "slug": copy_slug);
    Ok(record)
}

pub fn toggle_skill(
    home: &mut Coordinator,
    project: u64,
    slug_or_name: &str,
    enabled: bool,
) -> Result<(), MemoryError> {
    let slug = runbook_to_skill_slug(slug_or_name);
    if slug == "orbist-config" {
        return Err(MemoryError::Invalid(
            "orbist-config stays enabled for offline recovery".to_owned(),
        ));
    }
    let mut changes = vec![journal::put(
        skill_enabled_key(ProjectId(project), &slug),
        &enabled,
    )?];
    let mut synced_legacy = false;
    if let Some(existing) =
        journal::get::<SkillRecord>(home, &skill_key(ProjectId(project), &slug))?
    {
        let updated = SkillRecord {
            enabled,
            ..existing.clone()
        };
        changes.push(journal::put(
            skill_key(ProjectId(project), &slug),
            &updated,
        )?);
        let legacy_key = runbook_key_pub(ProjectId(project), &existing.name);
        if let Some(legacy) = journal::get::<Runbook>(home, &legacy_key)? {
            changes.push(journal::put(legacy_key, &Runbook { enabled, ..legacy })?);
            synced_legacy = true;
        }
    }
    if project == 0
        && let Some(&(name, _, steps, _, _)) = BUILT_IN
            .iter()
            .find(|entry| entry.0 == slug_or_name || runbook_to_skill_slug(entry.0) == slug)
    {
        changes.push(journal::put(
            runbook_key_pub(ProjectId(0), name),
            &Runbook {
                name: name.to_owned(),
                steps: steps.to_owned(),
                enabled,
            },
        )?);
        synced_legacy = true;
    }
    if !synced_legacy {
        let legacy_key = runbook_key_pub(ProjectId(project), slug_or_name);
        if let Some(legacy) = journal::get::<Runbook>(home, &legacy_key)? {
            changes.push(journal::put(legacy_key, &Runbook { enabled, ..legacy })?);
        }
    }
    home.commit_with(None, &changes)?;
    orbist_trace::event!("skill.toggled", "project": project, "slug": slug, "enabled": enabled);
    Ok(())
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

    #[test]
    fn classify_step_risk_uses_strict_read_only_allowlist_and_property_checks() {
        for safe in [
            "ls -la",
            "cat README.md",
            "head -n 20 src/main.rs",
            "tail -n 5 app.log",
            "wc -l Cargo.toml",
            "grep foo bar.txt",
            "rg pattern crates/",
            "find . -name '*.rs'",
            "pwd",
            "stat Cargo.toml",
            "git status",
            "git log -n 5",
            "git diff HEAD~1",
            "git show HEAD",
            "git branch --show-current",
            "git rev-parse HEAD",
        ] {
            assert_eq!(classify_step_risk(safe), "read-only", "{safe}");
        }

        for unsafe_step in [
            "mv a b",
            "chmod 755 script.sh",
            "chown root:root file",
            "git reset --hard HEAD",
            "kill -9 1234",
            "rm -rf target",
            "cp a b",
            "touch new.txt",
            "mkdir foo",
            "find . -name '*.tmp' -delete",
            "find . -exec sh -c id {} ;",
            "rg --pre=sh foo .",
            "git diff --output=out.patch",
            "git diff --ext-diff",
            "git grep -O vim foo",
            "git grep --open-files-in-pager=less foo",
            "tree -o out.txt",
            "rg --hostname-bin=sh foo .",
            "date -s yesterday",
            "date 12220000",
            "file -C",
            "hostname evil",
            "git branch -D main",
            "git branch new-branch",
            "git -c core.pager=sh status",
            "Read PR #42",
            "FOO=bar ls",
            "",
            "   ",
            "cat a | head",
            "echo hi > out.txt",
            "cat < in.txt",
            "ls; pwd",
            "ls && pwd",
            "ls || pwd",
            "(ls)",
            "echo $(id)",
            "echo `id`",
            "echo ${HOME}",
            "ls\npwd",
            "ls &",
        ] {
            assert_ne!(
                classify_step_risk(unsafe_step),
                "read-only",
                "{unsafe_step:?}"
            );
        }

        let allowed_prefixes = [
            "ls",
            "cat",
            "head",
            "tail",
            "wc",
            "grep",
            "rg",
            "find",
            "pwd",
            "which",
            "stat",
            "file",
            "echo",
            "printf",
            "date",
            "whoami",
            "uname",
            "hostname",
            "id",
            "df",
            "du",
            "basename",
            "dirname",
            "realpath",
            "readlink",
            "tree",
            "lsblk",
            "diff",
            "cmp",
            "sha256sum",
            "md5sum",
            "git status",
            "git log",
            "git diff",
            "git show",
            "git branch",
            "git rev-parse",
            "git ls-files",
            "git ls-tree",
            "git blame",
            "git describe",
            "git shortlog",
            "git grep",
            "git cat-file",
        ];
        let hazards = [
            "|", ">", "<", ";", "&&", "||", "(", ")", "$(", "${", "`", "\n", "\r", "&",
        ];
        for base in allowed_prefixes {
            for hazard in hazards {
                let cmd = format!("{base} arg {hazard} tail");
                assert_ne!(classify_step_risk(&cmd), "read-only", "{cmd:?}");
            }
        }

        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let alphabet: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789 _-./|><;&()$`\n";
        for _ in 0..2000 {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let len = ((seed >> 32) % 32) as usize + 1;
            let mut s = String::with_capacity(len);
            for _ in 0..len {
                seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let idx = ((seed >> 40) as usize) % alphabet.len();
                s.push(alphabet[idx] as char);
            }
            if classify_step_risk(&s) == "read-only" {
                assert!(!has_shell_composition(&s.to_ascii_lowercase()), "{s:?}");
                let lower = s.to_ascii_lowercase();
                let first = lower.split_whitespace().next().unwrap_or("");
                assert!(
                    allowed_prefixes
                        .iter()
                        .any(|prefix| prefix.split_whitespace().next() == Some(first)),
                    "unexpected read-only command: {s:?}"
                );
            }
        }
    }

    fn test_home(dir: &Path) -> Coordinator {
        use orbist_protocol::{NodeKey, PeerIdentity, TailnetId};
        use orbist_store::Store;

        let store = Store::open(&dir.join("orbist.redb")).expect("open store");
        let identity = PeerIdentity {
            node_key: NodeKey("migration-test".to_owned()),
            tailnet_id: TailnetId("tailnet".to_owned()),
            device_name: "home".to_owned(),
        };
        Coordinator::restore(identity, ([100, 64, 0, 1], 4100).into(), store)
            .expect("restore coordinator")
    }

    fn seed_runbooks_for_migration(home: &mut Coordinator) {
        super::super::memory::save_runbook(home, ProjectId(0), "My Check", "1. ls")
            .expect("save personal runbook");
        super::super::memory::enable_runbook(home, ProjectId(0), "My Check", false)
            .expect("disable personal runbook");
        super::super::memory::save_runbook(home, ProjectId(7), "Proj Check", "1. pwd")
            .expect("save project runbook");
        super::super::memory::enable_runbook(home, ProjectId(7), "Proj Check", false)
            .expect("disable project runbook");
    }

    fn assert_migrated_once(home: &Coordinator, data: &Path, label: &str) {
        let personal_matches: Vec<_> = list_skills(home, data, None)
            .expect("list personal skills")
            .into_iter()
            .filter(|s| s.name == "My Check")
            .collect();
        assert_eq!(personal_matches.len(), 1, "{label}: {personal_matches:?}");
        assert_eq!(personal_matches[0].slug, "my-check", "{label}");
        assert_eq!(personal_matches[0].project, None, "{label}");
        assert!(!personal_matches[0].enabled, "{label}");
        let raw = fs::read_to_string(personal_skills_dir(data).join("my-check").join("SKILL.md"))
            .expect("read migrated SKILL.md");
        let (name, desc, body) = parse_skill_md(&raw, "fallback");
        assert_eq!(
            (name.as_str(), desc.as_str(), body.as_str()),
            ("My Check", "1. ls", "1. ls"),
            "{label}"
        );
        assert!(
            !personal_skills_dir(data).join("my-check-2").exists(),
            "{label}"
        );

        let project_matches: Vec<_> = list_skills(home, data, Some(7))
            .expect("list project skills")
            .into_iter()
            .filter(|s| s.name == "Proj Check")
            .collect();
        assert_eq!(project_matches.len(), 1, "{label}: {project_matches:?}");
        assert_eq!(project_matches[0].slug, "proj-check", "{label}");
        assert_eq!(project_matches[0].project, Some(7), "{label}");
        assert!(!project_matches[0].enabled, "{label}");
    }

    fn run_crash_step_test(fail_step: MigrationStep, label: &str) {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        seed_runbooks_for_migration(&mut home);
        let mut failed_once = false;
        let first = migrate_runbooks_to_skills_with(&mut home, &data, |step| {
            if step == fail_step && !failed_once {
                failed_once = true;
                return Err(MemoryError::Invalid(format!("injected {step:?}")));
            }
            Ok(())
        });
        assert!(failed_once, "expected to reach {label}");
        assert!(first.is_err(), "expected failure at {label}");
        migrate_runbooks_to_skills(&mut home, &data).expect("retry migration");
        assert_eq!(
            migrate_runbooks_to_skills(&mut home, &data).expect("idempotent rerun"),
            0
        );
        assert_migrated_once(&home, &data, label);
    }

    #[test]
    fn migrate_recovers_after_failure_before_commit() {
        run_crash_step_test(MigrationStep::BeforeCommit, "BeforeCommit");
    }

    #[test]
    fn migrate_recovers_after_failure_before_write() {
        run_crash_step_test(
            MigrationStep::AfterCommitBeforeWrite,
            "AfterCommitBeforeWrite",
        );
    }

    #[test]
    fn migrate_recovers_after_failure_before_rename() {
        run_crash_step_test(MigrationStep::BeforeRename, "BeforeRename");
    }

    #[test]
    fn migrate_recovers_after_failure_after_write() {
        run_crash_step_test(MigrationStep::AfterWrite, "AfterWrite");
    }

    #[test]
    fn migrate_preserves_existing_same_name_skill_and_user_edit() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        let existing_dir = personal_skills_dir(&data).join("my-check");
        fs::create_dir_all(&existing_dir).expect("create existing dir");
        let existing_md = render_skill_md("My Check", "Existing", "1. pwd");
        fs::write(existing_dir.join("SKILL.md"), &existing_md).expect("write existing SKILL.md");

        super::super::memory::save_runbook(&mut home, ProjectId(0), "My Check", "1. ls")
            .expect("save runbook");
        migrate_runbooks_to_skills(&mut home, &data).expect("migrate");
        assert_eq!(
            fs::read_to_string(existing_dir.join("SKILL.md")).expect("existing untouched"),
            existing_md
        );
        let migrated_md = fs::read_to_string(
            personal_skills_dir(&data)
                .join("my-check-2")
                .join("SKILL.md"),
        )
        .expect("migrated copy");
        assert!(migrated_md.contains("1. ls"));

        let edited_md = render_skill_md("My Check", "Edited", "1. stat Cargo.toml");
        fs::write(
            personal_skills_dir(&data)
                .join("my-check-2")
                .join("SKILL.md"),
            &edited_md,
        )
        .expect("user edit");
        assert_eq!(
            migrate_runbooks_to_skills(&mut home, &data).expect("rerun"),
            0
        );
        assert_eq!(
            fs::read_to_string(
                personal_skills_dir(&data)
                    .join("my-check-2")
                    .join("SKILL.md")
            )
            .expect("read user edit"),
            edited_md
        );
    }

    #[test]
    fn migrate_replaces_leftover_temp_file() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        seed_runbooks_for_migration(&mut home);
        let dir = personal_skills_dir(&data).join("my-check");
        fs::create_dir_all(&dir).expect("create dir");
        fs::write(dir.join(TEMP_SKILL_FILE), "partial garbage").expect("write leftover temp");

        migrate_runbooks_to_skills(&mut home, &data).expect("migrate");
        assert!(!dir.join(TEMP_SKILL_FILE).exists());
        assert_migrated_once(&home, &data, "leftover temp");
    }

    #[test]
    fn delete_skill_removes_only_skill_md_and_preserves_sibling_files() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        let saved = save_skill(&mut home, &data, None, "Notes skill", "d", "1. ls", true)
            .expect("save skill");
        let dir = personal_skills_dir(&data).join(&saved.slug);
        let sibling = dir.join("user-notes.txt");
        fs::write(&sibling, "keep me").expect("write sibling");

        delete_skill(&mut home, &data, 0, &saved.slug).expect("delete skill");
        assert!(!dir.join("SKILL.md").exists());
        assert_eq!(
            fs::read_to_string(&sibling).expect("sibling kept"),
            "keep me"
        );
        assert!(
            !list_skills(&home, &data, None)
                .expect("list")
                .iter()
                .any(|s| s.slug == saved.slug)
        );
    }

    #[test]
    fn delete_skill_stays_consistent_after_crash_steps() {
        for fail_step in [
            DeleteStep::BeforeMarkPending,
            DeleteStep::AfterMarkPending,
            DeleteStep::AfterRemoveFile,
            DeleteStep::BeforeCommitDelete,
        ] {
            let temp = tempfile::tempdir().expect("tempdir");
            let data = temp.path().join("data");
            let mut home = test_home(temp.path());
            let saved = save_skill(&mut home, &data, None, "Crash del", "d", "1. ls", true)
                .expect("save skill");
            let mut failed_once = false;
            let err = delete_skill_with(&mut home, &data, 0, &saved.slug, |step| {
                if step == fail_step && !failed_once {
                    failed_once = true;
                    return Err(MemoryError::Invalid(format!("injected {step:?}")));
                }
                Ok(())
            });
            assert!(failed_once && err.is_err(), "{fail_step:?}");
            migrate_and_repair_skills(&mut home, &data).expect("repair after delete crash");
            if matches!(fail_step, DeleteStep::BeforeMarkPending) {
                assert!(
                    list_skills(&home, &data, None)
                        .expect("list")
                        .iter()
                        .any(|s| s.slug == saved.slug),
                    "{fail_step:?}: should still exist before pending marker"
                );
                delete_skill(&mut home, &data, 0, &saved.slug).expect("retry delete");
            }
            assert!(
                !personal_skills_dir(&data)
                    .join(&saved.slug)
                    .join("SKILL.md")
                    .exists(),
                "{fail_step:?}: SKILL.md should be gone"
            );
            assert!(
                !list_skills(&home, &data, None)
                    .expect("list")
                    .iter()
                    .any(|s| s.slug == saved.slug),
                "{fail_step:?}: deleted skill must not reappear"
            );
        }
    }

    #[test]
    fn list_skills_shows_disk_edits_and_save_refuses_stale_overwrite() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        let saved = save_skill(&mut home, &data, None, "Disk edit", "v1", "1. ls", true)
            .expect("save skill");
        let old_hash = saved.disk_hash.clone().expect("hash");

        let path = personal_skills_dir(&data)
            .join(&saved.slug)
            .join("SKILL.md");
        let external = render_skill_md("Disk edit", "v2", "1. pwd");
        fs::write(&path, &external).expect("external edit");

        let listed = list_skills(&home, &data, None).expect("list");
        let item = listed
            .iter()
            .find(|s| s.slug == saved.slug)
            .expect("listed skill");
        assert_eq!(item.description, "v2");
        assert_eq!(item.body, "1. pwd");
        assert_ne!(item.disk_hash.as_deref(), Some(old_hash.as_str()));

        let conflict = save_skill_checked(
            &mut home,
            &data,
            None,
            "Disk edit",
            "stale",
            "1. stat Cargo.toml",
            true,
            Some(&old_hash),
        );
        assert!(matches!(conflict, Err(MemoryError::ChangedOnDisk(_))));
        assert_eq!(fs::read_to_string(&path).expect("preserved"), external);
    }

    #[test]
    fn windows_device_names_and_trailing_dot_are_rejected() {
        for bad in [
            "con", "CON", "prn", "aux", "nul", "com1", "COM9", "lpt1", "lpt9", "con.md", "foo.",
        ] {
            assert!(!is_valid_skill_slug(bad), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn repair_reports_per_skill_error_without_refusing_other_skills() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        let saved = save_skill(&mut home, &data, None, "Blocked skill", "d", "1. ls", true)
            .expect("save skill");
        let skill_dir = personal_skills_dir(&data).join(&saved.slug);
        fs::remove_file(skill_dir.join("SKILL.md")).expect("remove file");
        fs::remove_dir(&skill_dir).expect("remove dir");
        fs::write(&skill_dir, "not a directory").expect("block repair");

        let report = migrate_and_repair_skills(&mut home, &data).expect("repair report");
        assert!(report.repair_errors.contains_key(&saved.slug), "{report:?}");
        let skills = list_skills(&home, &data, None).expect("still lists all skills");
        assert!(skills.iter().any(|s| s.slug == "orbist-config"));
        assert!(skills.iter().any(|s| s.slug == saved.slug));
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    #[kani::unwind(10)]
    fn kani_is_valid_skill_slug_rejects_reserved_and_traversal() {
        let bytes: [u8; 8] = kani::any();
        let len: usize = kani::any();
        kani::assume(len <= bytes.len());
        if let Ok(slug) = std::str::from_utf8(&bytes[..len])
            && is_valid_skill_slug(slug)
        {
            assert!(!slug.is_empty());
            assert!(slug != "orbist-config");
            assert!(!slug.starts_with('.'));
            assert!(!slug.starts_with('-'));
            assert!(!slug.ends_with('.'));
            assert!(!slug.contains(".."));
            assert!(!is_windows_device_name(slug));
        }
    }

    #[kani::proof]
    #[kani::unwind(12)]
    fn kani_classify_step_risk_rejects_shell_composition() {
        let bytes: [u8; 10] = kani::any();
        let len: usize = kani::any();
        kani::assume(len <= bytes.len());
        if let Ok(step) = std::str::from_utf8(&bytes[..len])
            && classify_step_risk(step) == "read-only"
        {
            let lower = step.to_ascii_lowercase();
            assert!(!has_shell_composition(&lower));
        }
    }
}
