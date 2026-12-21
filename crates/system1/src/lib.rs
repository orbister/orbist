use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Copy, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Target {
    OpenRouterJev,
    CloudflareClef,
    CloudflareClairic,
    GoogleGeminiDecision1,
    CheapestSlotted,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Copy, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct Limits {
    pub prompt_bytes: u32,
    pub output_bytes: u32,
    pub schema_bytes: u32,
    pub deadline_ms: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)]
pub struct Config {
    #[serde(default)]
    pub enabled: bool,
    pub chain: Vec<Target>,
    pub limits: Limits,
    pub tiers: bool,
    pub skills: bool,
    pub compress: bool,
    pub extract: bool,
    pub prune: bool,
    pub terse: bool,
    pub standalone: bool,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chain: Option<Vec<Target>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limits: Option<Limits>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiers: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skills: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compress: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extract: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prune: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terse: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standalone: Option<bool>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Scope {
    Computer { machine: String },
    Project { machine: String, project: String },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Snapshot {
    pub scope: Scope,
    pub revision: u64,
    pub applied_revision: u64,
    pub computer_revision: u64,
    pub overrides: Overrides,
    pub effective: Config,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Question {
    Choose { subject: String, ids: Vec<String> },
    Skills { subject: String, ids: Vec<String> },
    Extract { blocks: Vec<(u32, String)> },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Answer {
    Choice(String),
    Skills(Vec<String>),
    Spans(Vec<std::ops::Range<u32>>),
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Copy, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Failure {
    Unavailable,
    MissingKey,
    Timeout,
    Invalid,
    Denied,
    Revoked,
    Exhausted,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Attempt {
    pub target: Target,
    pub result: Result<Answer, Failure>,
    pub usage: Spend,
}
#[derive(Default)]
pub struct AttemptContext<'a> {
    pub session: Option<&'a str>,
    pub model: Option<&'a str>,
    pub slot: Option<&'a str>,
}

pub trait Provider {
    fn attempt_context(&self) -> AttemptContext<'_> {
        orbist_trace::skip!(
            "Providers without model metadata use an empty context for system1.attempt"
        );
        AttemptContext::default()
    }

    fn ask(&mut self, target: Target, question: &Question, remaining_ms: u32) -> Attempt;
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Slot {
    pub id: String,
    pub estimated_micros: Option<u64>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Copy, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Tier {
    Low,
    Medium,
    High,
    Premium,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Candidate {
    pub id: String,
    pub tier: Tier,
    pub family: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Skill {
    pub id: String,
    pub category: String,
    pub description: String,
    pub keywords: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Bank {
    pub version: u16,
    pub skills: Vec<Skill>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Output {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub exit: Option<i32>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Handle(pub String);
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Page {
    pub bytes: Vec<u8>,
    pub next: Option<u64>,
}
pub trait SpillStore {
    fn put(&mut self, original: &Output) -> Result<Handle, SpillError>;
    fn read(&self, handle: &Handle, offset: u64, limit: u32) -> Result<Page, SpillError>;
    fn remove(&mut self, handle: &Handle) -> Result<(), SpillError>;
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct PrunePolicy {
    pub max_bytes: u32,
    pub required: Vec<String>,
    pub called: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Tool {
    pub name: String,
    pub schema_bytes: u32,
    pub relevance: u32,
}
#[derive(
    Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Copy, PartialOrd, Ord, Hash, Default,
)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct Spend {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub usd_micros: Option<u64>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Copy, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct Savings {
    pub before: u64,
    pub after: u64,
    pub saved: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Copy, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ConfigError {
    Limits,
    Chain,
    Version,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Copy, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SpillError {
    Range,
    Unavailable,
    Storage,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct HookEvent {
    pub harness: String,
    pub event: String,
    pub session: String,
    pub operation: String,
    pub cwd: String,
    pub payload: serde_json::Value,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum HookResult {
    Unchanged,
    Append(String),
    Replace(serde_json::Value),
}

mod compression;
pub use compression::{compress, prune, relevance};
#[cfg(not(kani))]
use std::collections::BTreeSet as SelectionSet;
#[cfg(kani)]
use std::vec::Vec as SelectionSet;

impl Default for Config {
    fn default() -> Self {
        orbist_trace::skip!(
            "<Config as Default>::default only builds an in-memory value and no transition happens"
        );
        Self {
            enabled: false,
            chain: vec![Target::CheapestSlotted],
            limits: Limits {
                prompt_bytes: 4096,
                output_bytes: 16384,
                schema_bytes: 32768,
                deadline_ms: 1500,
            },
            tiers: false,
            skills: false,
            compress: false,
            extract: false,
            prune: false,
            terse: false,
            standalone: false,
        }
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Bounds {
    pub managed: Option<Limits>,
    pub harness: Option<Limits>,
}
pub fn resolve(computer: &Config, project: &Overrides) -> Result<Config, ConfigError> {
    resolve_within(computer, project, &Bounds::default())
}
pub fn resolve_within(
    computer: &Config,
    project: &Overrides,
    bounds: &Bounds,
) -> Result<Config, ConfigError> {
    orbist_trace::skip!(
        "Validates a private decision chain and intersects its limits with both ceilings"
    );
    let chain = project.chain.as_ref().unwrap_or(&computer.chain);
    if chain.last() != Some(&Target::CheapestSlotted)
        || chain.len() > 5
        || chain
            .iter()
            .enumerate()
            .any(|(i, target)| chain[..i].contains(target))
    {
        return Err(ConfigError::Chain);
    }
    let limits = [bounds.managed, bounds.harness].into_iter().flatten().fold(
        project.limits.unwrap_or(computer.limits),
        |l, cap| Limits {
            prompt_bytes: l.prompt_bytes.min(cap.prompt_bytes),
            output_bytes: l.output_bytes.min(cap.output_bytes),
            schema_bytes: l.schema_bytes.min(cap.schema_bytes),
            deadline_ms: l.deadline_ms.min(cap.deadline_ms),
        },
    );
    if !(1..=60000).contains(&limits.deadline_ms)
        || ![
            limits.prompt_bytes,
            limits.output_bytes,
            limits.schema_bytes,
        ]
        .into_iter()
        .all(|n| (1..=1_048_576).contains(&n))
    {
        return Err(ConfigError::Limits);
    }
    Ok(Config {
        enabled: project.enabled.unwrap_or(computer.enabled),
        chain: chain.clone(),
        limits,
        tiers: project.tiers.unwrap_or(computer.tiers),
        skills: project.skills.unwrap_or(computer.skills),
        compress: project.compress.unwrap_or(computer.compress),
        extract: project.extract.unwrap_or(computer.extract),
        prune: project.prune.unwrap_or(computer.prune),
        terse: project.terse.unwrap_or(computer.terse),
        standalone: project.standalone.unwrap_or(computer.standalone),
    })
}
fn valid_ranges(ranges: &[std::ops::Range<u32>]) -> bool {
    !ranges.is_empty()
        && ranges.iter().all(|r| !r.is_empty())
        && ranges.windows(2).all(|w| w[0].end <= w[1].start)
}
fn distinct_ids<T>(items: &[T], id: impl Fn(&T) -> &str) -> bool {
    orbist_trace::skip!("Checks uniqueness without recording skill identifiers");
    if items.len() < 2 {
        return true;
    }
    let mut ids: Vec<_> = items.iter().map(id).collect();
    ids.sort_unstable();
    ids.windows(2).all(|pair| pair[0] != pair[1])
}
impl Question {
    fn useful(&self) -> bool {
        match self {
            Self::Choose { ids, .. } => ids.len() > 1,
            Self::Skills { ids, .. } => !ids.is_empty(),
            Self::Extract { blocks } => {
                !blocks.is_empty() && blocks.windows(2).all(|w| w[0].0 < w[1].0)
            }
        }
    }
    #[must_use]
    pub fn accepts(&self, answer: &Answer) -> bool {
        orbist_trace::skip!("Checks the provider response against the original choices and ranges");
        match (self, answer) {
            (Self::Choose { ids, .. }, Answer::Choice(id)) => ids.contains(id),
            (Self::Skills { ids, .. }, Answer::Skills(selected)) => {
                selected.len() <= ids.len()
                    && distinct_ids(selected, String::as_str)
                    && selected.iter().all(|id| ids.contains(id))
            }
            (Self::Extract { blocks }, Answer::Spans(ranges)) => {
                valid_ranges(ranges)
                    && ranges.iter().all(|r| {
                        blocks
                            .binary_search_by_key(&r.start, |b| b.0)
                            .is_ok_and(|i| {
                                blocks
                                    .get(i + (r.end - r.start - 1) as usize)
                                    .is_some_and(|b| b.0 == r.end - 1)
                            })
                    })
            }
            _ => false,
        }
    }
}
pub fn decide(
    config: &Config,
    provider: &mut dyn Provider,
    question: &Question,
    remaining_ms: &mut dyn FnMut() -> u32,
    record: &mut dyn FnMut(Attempt),
) -> Option<Answer> {
    resolve(config, &Overrides::default()).ok()?;
    if !config.enabled
        || !question.useful()
        || serde_json::to_vec(question).ok()?.len() > config.limits.prompt_bytes as usize
    {
        return None;
    }
    let mut budget = config.limits.deadline_ms;
    for (index, &target) in config.chain.iter().enumerate() {
        budget = budget.min(remaining_ms());
        if budget == 0 {
            break;
        }
        let mut attempt = provider.ask(target, question, budget);
        budget = budget.min(remaining_ms());
        if attempt.target != target
            || attempt.result.as_ref().is_ok_and(|a| {
                serde_json::to_vec(a)
                    .map_or(true, |v| v.len() > config.limits.output_bytes as usize)
                    || !question.accepts(a)
            })
        {
            attempt.target = target;
            attempt.result = Err(Failure::Invalid);
        }
        if budget == 0 && attempt.result.is_ok() {
            attempt.result = Err(Failure::Timeout);
        }
        if orbist_trace::enabled() {
            let context = provider.attempt_context();
            orbist_trace::event!("system1.attempt",
                "session": context.session, "provider": target, "model": context.model,
                "decision": match question {
                    Question::Choose { .. } => "choose",
                    Question::Skills { .. } => "skills",
                    Question::Extract { .. } => "extract",
                },
                "usage": attempt.usage,
                "slot": context.slot, "attempt": index + 1, "fallback": index > 0,
                "success": attempt.result.is_ok(), "failure": attempt.result.as_ref().err(),
                "remaining_ms": budget);
        }
        let result = attempt.result.clone();
        record(attempt);
        match result {
            Ok(answer) => return Some(answer),
            Err(Failure::Revoked | Failure::Exhausted) => break,
            Err(_) => {}
        }
    }
    None
}
#[must_use]
pub fn cheapest(eligible: &[Slot]) -> Option<&Slot> {
    eligible
        .iter()
        .filter(|s| s.estimated_micros.is_some())
        .min_by_key(|s| (s.estimated_micros, &s.id))
}
#[must_use]
pub fn shortlist<'a>(
    eligible: &'a [Candidate],
    complexity: Option<Tier>,
    family: Option<&str>,
) -> Vec<&'a Candidate> {
    let mut list: Vec<_> = eligible.iter().collect();
    if family.is_some() && list.iter().any(|c| c.family.as_deref() == family) {
        list.retain(|c| c.family.as_deref() == family);
    }
    if list.iter().any(|c| Some(c.tier) == complexity) {
        list.retain(|c| Some(c.tier) == complexity);
    }
    list
}

impl Bank {
    pub fn validate(&self) -> Result<(), ConfigError> {
        orbist_trace::skip!("Validates local skill metadata without recording untrusted text");
        let simple = |s: &str| {
            !s.is_empty()
                && s.len() <= 64
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        };

        if self.version != 1
            || self.skills.len() > 4096
            || self.skills.iter().any(|s| {
                !simple(&s.id)
                    || !simple(&s.category)
                    || s.description.trim().is_empty()
                    || s.description.len() > 1024
                    || s.description.contains(['/', '\\', '`'])
                    || s.description.chars().any(char::is_control)
                    || s.keywords.len() > 64
                    || !s.keywords.iter().all(|k| simple(k))
            })
            || !distinct_ids(&self.skills, |s| &s.id)
        {
            return Err(ConfigError::Version);
        }
        Ok(())
    }
}
#[must_use]
pub fn select<'a>(
    bank: &'a Bank,
    prompt: &str,
    approved: Option<&[String]>,
    max_bytes: u32,
) -> Vec<&'a Skill> {
    orbist_trace::skip!("Scores skills without recording the user prompt or skill contents");
    if bank.validate().is_err() {
        return vec![];
    }
    #[cfg(not(kani))]
    let lowercase = str::to_lowercase;
    #[cfg(kani)]
    let lowercase = |text: &str| {
        assert!(text.len() == 1 && text.as_bytes()[0].is_ascii_alphanumeric());
        String::from(char::from(text.as_bytes()[0].to_ascii_lowercase()))
    };
    let prompt = lowercase(prompt);
    #[cfg(not(kani))]
    let terms = {
        let mut terms = SelectionSet::new();
        terms.extend(prompt.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-'));
        terms
    };
    #[cfg(kani)]
    let terms = [prompt.as_str()];
    let mut ranked: Vec<_> = bank
        .skills
        .iter()
        .filter(|s| approved.is_none_or(|ids| ids.contains(&s.id)))
        .filter_map(|s| {
            let mut matches = SelectionSet::new();
            matches.extend(
                s.keywords
                    .iter()
                    .chain([&s.category])
                    .map(|v| lowercase(v))
                    .filter(|v| terms.contains(&v.as_str())),
            );
            #[cfg(kani)]
            assert!(matches.len() <= 1);
            let score = matches.len();
            (score > 0).then_some((std::cmp::Reverse(score), s))
        })
        .collect();
    ranked.sort_unstable_by_key(|(rank, s)| (*rank, &s.id));
    let mut left = max_bytes as usize;
    ranked
        .into_iter()
        .filter_map(|(_, s)| {
            left = left.checked_sub(s.description.len())?;
            Some(s)
        })
        .collect()
}
#[must_use]
pub fn preset(terse: bool) -> &'static str {
    if terse {
        "Keep prose concise. Reuse existing code and standard libraries. Make the smallest complete change. Preserve explicit requirements, validation, safety and accessibility."
    } else {
        ""
    }
}
#[must_use]
pub fn estimate(text: &str) -> u64 {
    (text.len() as u64).div_ceil(4)
}
#[must_use]
pub fn savings(before: &str, delivered: &str) -> Savings {
    let before = estimate(before);
    let after = estimate(delivered);
    Savings {
        before,
        after,
        saved: before.saturating_sub(after),
    }
}
#[must_use]
pub fn net(delivery: &Savings, attempts: &[Spend]) -> Option<i128> {
    attempts.iter().try_fold(
        i128::from(delivery.before) - i128::from(delivery.after),
        |n, s| Some(n - i128::from(s.input?) - i128::from(s.output?)),
    )
}

#[test]
fn traces_validated_fallback_without_question_or_answer() {
    struct Fallback;
    impl Provider for Fallback {
        fn attempt_context(&self) -> AttemptContext<'_> {
            AttemptContext {
                session: Some("fallback-session"),
                model: Some("test-model"),
                slot: Some("test-slot"),
            }
        }

        fn ask(&mut self, target: Target, _: &Question, _: u32) -> Attempt {
            let choice = if target == Target::CheapestSlotted {
                "private-answer"
            } else {
                "private-invalid"
            };
            Attempt {
                target,
                result: Ok(Answer::Choice(choice.into())),
                usage: Spend::default(),
            }
        }
    }
    let mut events = orbist_trace::subscribe();
    let config = Config {
        enabled: true,
        chain: vec![Target::OpenRouterJev, Target::CheapestSlotted],
        ..Config::default()
    };
    let question = Question::Choose {
        subject: "private-subject".into(),
        ids: vec!["private-answer".into(), "private-other".into()],
    };
    assert_eq!(
        decide(&config, &mut Fallback, &question, &mut || 500, &mut |_| {}),
        Some(Answer::Choice("private-answer".into()))
    );
    let mut attempts = Vec::new();
    while let Ok(event) = events.try_recv() {
        assert!(!event.to_string().contains("private-"));
        if event["event"] == "system1.attempt" {
            attempts.push(event["fields"].clone());
        }
    }
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0]["provider"], "open_router_jev");
    assert_eq!(attempts[0]["failure"], "invalid");
    assert_eq!(attempts[1]["provider"], "cheapest_slotted");
    assert_eq!(attempts[1]["session"], "fallback-session");
    assert_eq!(attempts[1]["model"], "test-model");
    assert_eq!(attempts[1]["slot"], "test-slot");
    assert_eq!(attempts[1]["decision"], "choose");
    assert_eq!(attempts[1]["fallback"], true);
    assert_eq!(attempts[1]["success"], true);
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case, dead_code)]

    use super::*;

    #[kani::proof]
    #[kani::unwind(2)]
    fn config_default__no_optimization_without_opt_in() {
        let config = Config::default();
        assert!(!config.enabled && !config.standalone);
        assert!(
            !config.tiers
                && !config.skills
                && !config.compress
                && !config.extract
                && !config.prune
                && !config.terse
        );
        assert_eq!(config.chain, [Target::CheapestSlotted]);
        assert_eq!(
            config.limits,
            Limits {
                prompt_bytes: 4096,
                output_bytes: 16_384,
                schema_bytes: 32_768,
                deadline_ms: 1500
            }
        );
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn resolve__project_switches_inherit_independently_and_chain_replaces() {
        let machine = Config {
            enabled: kani::any(),
            standalone: kani::any(),
            tiers: kani::any(),
            skills: kani::any(),
            extract: kani::any(),
            compress: kani::any(),
            prune: kani::any(),
            terse: kani::any(),
            ..Config::default()
        };
        let project = Overrides {
            enabled: kani::any(),
            standalone: kani::any(),
            tiers: kani::any(),
            skills: kani::any(),
            extract: kani::any(),
            compress: kani::any(),
            prune: kani::any(),
            terse: kani::any(),
            chain: Some(vec![Target::OpenRouterJev, Target::CheapestSlotted]),
            limits: None,
        };
        let effective = super::resolve(&machine, &project).unwrap();
        assert_eq!(
            effective.chain,
            [Target::OpenRouterJev, Target::CheapestSlotted]
        );
        assert_eq!(effective.limits, machine.limits);
        assert_eq!(
            effective.enabled,
            project.enabled.unwrap_or(machine.enabled)
        );
        assert_eq!(
            effective.standalone,
            project.standalone.unwrap_or(machine.standalone)
        );
        assert_eq!(effective.tiers, project.tiers.unwrap_or(machine.tiers));
        assert_eq!(effective.skills, project.skills.unwrap_or(machine.skills));
        assert_eq!(
            effective.compress,
            project.compress.unwrap_or(machine.compress)
        );
        assert_eq!(
            effective.extract,
            project.extract.unwrap_or(machine.extract)
        );
        assert_eq!(effective.prune, project.prune.unwrap_or(machine.prune));
        assert_eq!(effective.terse, project.terse.unwrap_or(machine.terse));
    }

    #[kani::proof]
    #[kani::unwind(7)]
    fn resolve_within__chain_has_unique_targets_and_a_terminal_slot() {
        let targets: [Target; 6] = kani::any();
        let n = usize::from(kani::any::<u8>() % 7);
        let machine = Config {
            chain: targets[..n].to_vec(),
            ..Config::default()
        };
        let actual = super::resolve_within(&machine, &Overrides::default(), &Bounds::default());
        let mut seen = 0u8;
        for &target in &targets[..n] {
            seen |= 1 << (target as u8);
        }
        let valid = n > 0
            && n <= 5
            && targets[n - 1] == Target::CheapestSlotted
            && seen.count_ones() as usize == n;
        assert_eq!(actual.is_ok(), valid);
        if !valid {
            assert!(matches!(actual, Err(ConfigError::Chain)));
        }
        kani::cover!(valid && n == 5);
        kani::cover!(n == 6 && actual.is_err());
        kani::cover!(n == 3 && targets[0] == targets[1] && actual.is_err());
    }

    fn fields(limits: Limits) -> [u32; 4] {
        [
            limits.prompt_bytes,
            limits.output_bytes,
            limits.schema_bytes,
            limits.deadline_ms,
        ]
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn resolve_within__every_limit_is_the_tightest_permitted_value() {
        let machine = Config {
            limits: kani::any(),
            ..Config::default()
        };
        let project = Overrides {
            limits: kani::any(),
            ..Overrides::default()
        };
        let bounds = Bounds {
            managed: kani::any(),
            harness: kani::any(),
        };
        let result = super::resolve_within(&machine, &project, &bounds);
        let proposed = fields(project.limits.unwrap_or(machine.limits));
        let managed = bounds.managed.map_or([u32::MAX; 4], fields);
        let harness = bounds.harness.map_or([u32::MAX; 4], fields);
        let mut valid = true;
        for i in 0..4 {
            let allowed = [proposed[i], managed[i], harness[i]];
            let max = if i == 3 { 60000 } else { 1_048_576 };
            valid &= !allowed.contains(&0) && allowed.iter().any(|&limit| limit <= max);
            if let Ok(config) = &result {
                let got = fields(config.limits)[i];
                assert!(got > 0 && got <= max);
                assert!(allowed.contains(&got) && allowed.iter().all(|&cap| got <= cap));
            }
        }
        assert_eq!(result.is_ok(), valid);
        if !valid {
            assert!(matches!(result, Err(ConfigError::Limits)));
        }
        kani::cover!(valid && bounds.managed.is_some() && bounds.harness.is_some());
        kani::cover!(valid && proposed[3] > 60_000);
        kani::cover!(!valid && proposed[0] == 0);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn valid_ranges__nonempty_ordered_disjoint_half_open_ranges() {
        let [a, b, c, d] = kani::any::<[u32; 4]>();
        assert!(!super::valid_ranges(&[]));
        assert_eq!(super::valid_ranges(&[a..b]), a < b);
        assert_eq!(super::valid_ranges(&[a..b, c..d]), a < b && b <= c && c < d);
        kani::cover!(a < b && b == c && c < d && d == u32::MAX);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn question_useful__skip_empty_singleton_and_unordered_blocks() {
        let a = kani::any();
        let b = kani::any();
        let blocks = Question::Extract {
            blocks: vec![(a, String::new()), (b, String::new())],
        };
        assert_eq!(blocks.useful(), a < b);
        let options = |ids| {
            Question::Choose {
                subject: String::new(),
                ids,
            }
            .useful()
        };
        let skills = |ids| {
            Question::Skills {
                subject: String::new(),
                ids,
            }
            .useful()
        };
        assert!(!options(vec![]));
        assert!(!options(vec![String::new()]));
        assert!(options(vec![String::new(), String::new()]));
        assert!(!skills(vec![]));
        assert!(skills(vec![String::new()]));
        assert!(skills(vec![String::new(), String::new()]));
        assert!(!Question::Extract { blocks: Vec::new() }.useful());
    }

    fn choose() -> Question {
        Question::Choose {
            subject: String::new(),
            ids: vec!["a".into(), "b".into()],
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn question_accepts__choice_must_be_an_offered_id_of_the_right_kind() {
        let question = choose();
        let ch = kani::any::<u8>() & 127;
        let text = String::from(char::from(ch));
        assert_eq!(
            question.accepts(&Answer::Choice(text)),
            matches!(ch, b'a' | b'b')
        );
        assert!(!question.accepts(&Answer::Skills(Vec::new())));
        assert!(!question.accepts(&Answer::Spans(Vec::new())));
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn question_accepts__skill_selection_excludes_duplicates_and_unknown_ids() {
        let question = Question::Skills {
            subject: String::new(),
            ids: vec!["a".into(), "b".into()],
        };
        let id = match kani::any::<u8>() % 3 {
            0 => "a",
            1 => "b",
            _ => "x",
        };
        let answer = Answer::Skills(vec!["a".into(), id.into()]);
        assert_eq!(question.accepts(&answer), id == "b");
        assert!(!question.accepts(&Answer::Choice("a".into())));
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn question_accepts__only_complete_advertised_intervals_may_be_extracted() {
        let first = kani::any::<u32>();
        let last = kani::any::<u32>();
        kani::assume(first < last);
        let question = Question::Extract {
            blocks: vec![(first, String::new()), (last, String::new())],
        };
        let start = kani::any::<u32>();
        let end = kani::any::<u32>();
        let allowed = question.accepts(&Answer::Spans(vec![start..end]));
        let one = start.checked_add(1) == Some(end) && (start == first || start == last);
        let both = start == first && first + 1 == last && last.checked_add(1) == Some(end);
        assert_eq!(allowed, one || both);
        kani::cover!(allowed && both);
        kani::cover!(allowed && end == u32::MAX);
        kani::cover!(!allowed && start == first && end > last && last - first > 1);
    }

    struct Answers {
        first: Result<Answer, Failure>,
        calls: u8,
        previous: u32,
        wrong_target: bool,
    }

    impl Provider for Answers {
        fn ask(&mut self, target: Target, _: &Question, budget: u32) -> Attempt {
            assert!(budget > 0 && budget <= self.previous);
            self.previous = budget;
            self.calls += 1;
            let expected = if self.calls == 1 {
                Target::OpenRouterJev
            } else {
                Target::CheapestSlotted
            };
            assert_eq!(target, expected);
            let result = if self.calls == 1 {
                self.first.clone()
            } else {
                Ok(Answer::Choice("b".to_owned()))
            };
            let target = if self.wrong_target && self.calls == 1 {
                Target::CloudflareClef
            } else {
                target
            };
            Attempt {
                target,
                result,
                usage: Spend {
                    input: Some(self.calls.into()),
                    ..Spend::default()
                },
            }
        }
    }

    fn answers(first: Result<Answer, Failure>) -> Answers {
        Answers {
            first,
            calls: 0,
            previous: 1500,
            wrong_target: false,
        }
    }

    #[kani::proof]
    fn provider_attempt_context__no_implicit_metadata() {
        let reply = answers(Err(Failure::Unavailable));
        let meta = reply.attempt_context();
        assert!(meta.session.is_none() && meta.slot.is_none() && meta.model.is_none());
    }

    fn config() -> Config {
        Config {
            enabled: true,
            chain: vec![Target::OpenRouterJev, Target::CheapestSlotted],
            ..Config::default()
        }
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn decide__disabled_never_spends() {
        let mut config = config();
        config.enabled = false;
        let mut provider = answers(Err(Failure::Unavailable));
        let result = super::decide(
            &config,
            &mut provider,
            &choose(),
            &mut || 1,
            &mut |_| unreachable!(),
        );
        assert!(result.is_none());
        assert_eq!(provider.calls, 0);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn decide__trivial_never_spends() {
        let question = Question::Choose {
            subject: String::new(),
            ids: vec!["a".into()],
        };
        let mut provider = answers(Err(Failure::Unavailable));
        let result = super::decide(
            &config(),
            &mut provider,
            &question,
            &mut || 1,
            &mut |_| unreachable!(),
        );
        assert!(result.is_none());
        assert_eq!(provider.calls, 0);
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn decide__oversized_never_spends() {
        let mut config = config();
        config.limits.prompt_bytes = 1;
        let mut provider = answers(Err(Failure::Unavailable));
        let result = super::decide(
            &config,
            &mut provider,
            &choose(),
            &mut || 1,
            &mut |_| unreachable!(),
        );
        assert!(result.is_none());
        assert_eq!(provider.calls, 0);
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn decide__expired_never_spends() {
        let mut provider = answers(Err(Failure::Unavailable));
        let result = super::decide(
            &config(),
            &mut provider,
            &choose(),
            &mut || 0,
            &mut |_| unreachable!(),
        );
        assert!(result.is_none());
        assert_eq!(provider.calls, 0);
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn decide__only_retryable_failures_advance_and_every_attempt_is_charged() {
        let failure: Failure = kani::any();
        let mut provider = answers(Err(failure));
        let mut count = 0u8;
        let mut record = |a: Attempt| {
            count += 1;
            assert_eq!(a.usage.input, Some(count.into()));
            if count == 1 {
                assert_eq!(a.target, Target::OpenRouterJev);
                assert_eq!(a.result, Err(failure));
            } else {
                assert_eq!(a.target, Target::CheapestSlotted);
                assert!(a.result.is_ok());
            }
        };
        let result = super::decide(
            &config(),
            &mut provider,
            &choose(),
            &mut || 750,
            &mut record,
        );
        assert_eq!(count, provider.calls);
        if matches!(failure, Failure::Revoked | Failure::Exhausted) {
            assert!(result.is_none());
            assert_eq!(count, 1);
        } else {
            assert!(matches!(result,Some(Answer::Choice(id)) if id == "b"));
            assert_eq!(count, 2);
        }
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn decide__accepted_before_deadline() {
        let mut provider = answers(Ok(Answer::Choice("a".into())));
        let mut first_error = None;
        let result = super::decide(
            &config(),
            &mut provider,
            &choose(),
            &mut || 3000,
            &mut record_first_error(&mut first_error),
        );
        assert_eq!(provider.calls, 1);
        assert_eq!(first_error, None);
        assert!(matches!(result,Some(Answer::Choice(id)) if id=="a"));
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn decide__timeout_after_deadline() {
        let mut provider = answers(Ok(Answer::Choice("a".into())));
        let mut first_error = None;
        let result = super::decide(
            &config(),
            &mut provider,
            &choose(),
            &mut expire_after_first_call(),
            &mut record_first_error(&mut first_error),
        );
        assert_eq!(provider.calls, 1);
        assert_eq!(first_error, Some(Failure::Timeout));
        assert!(result.is_none());
        kani::cover!(provider.calls == 1 && first_error == Some(Failure::Timeout));
    }

    fn expire_after_first_call() -> impl FnMut() -> u32 {
        let mut ticks = 0;
        move || {
            ticks += 1;
            if ticks == 2 { 0 } else { 3000 }
        }
    }

    fn record_first_error(error: &mut Option<Failure>) -> impl FnMut(Attempt) + '_ {
        |attempt| {
            if attempt.target == Target::OpenRouterJev {
                *error = attempt.result.err();
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn decide__unknown_answer_after_deadline() {
        let mut provider = answers(Ok(Answer::Choice("x".into())));
        let mut first_error = None;
        let result = super::decide(
            &config(),
            &mut provider,
            &choose(),
            &mut expire_after_first_call(),
            &mut record_first_error(&mut first_error),
        );
        assert_eq!(first_error, Some(Failure::Invalid));
        assert!(result.is_none());
        assert_eq!(provider.calls, 1);
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn decide__unknown_answer_uses_fallback() {
        let mut provider = answers(Ok(Answer::Choice("x".into())));
        let mut first_error = None;
        let result = super::decide(
            &config(),
            &mut provider,
            &choose(),
            &mut || 3000,
            &mut record_first_error(&mut first_error),
        );
        assert_eq!(first_error, Some(Failure::Invalid));
        assert!(matches!(result, Some(Answer::Choice(id)) if id == "b"));
        assert_eq!(provider.calls, 2);
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn decide__misattributed_answer_after_deadline() {
        let allowed: bool = kani::any();
        let mut provider = answers(Ok(Answer::Choice(String::from(if allowed {
            'a'
        } else {
            'x'
        }))));
        provider.wrong_target = true;
        let mut first_error = None;
        let result = super::decide(
            &config(),
            &mut provider,
            &choose(),
            &mut expire_after_first_call(),
            &mut record_first_error(&mut first_error),
        );
        assert_eq!(first_error, Some(Failure::Invalid));
        assert!(result.is_none());
        assert_eq!(provider.calls, 1);
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn decide__misattributed_answer_uses_fallback() {
        let allowed: bool = kani::any();
        let mut provider = answers(Ok(Answer::Choice(String::from(if allowed {
            'a'
        } else {
            'x'
        }))));
        provider.wrong_target = true;
        let mut first_error = None;
        let result = super::decide(
            &config(),
            &mut provider,
            &choose(),
            &mut || 3000,
            &mut record_first_error(&mut first_error),
        );
        assert_eq!(first_error, Some(Failure::Invalid));
        assert!(matches!(result, Some(Answer::Choice(id)) if id == "b"));
        assert_eq!(provider.calls, 2);
        kani::cover!(allowed);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn cheapest__skip_unknown_prices_and_break_ties_by_id() {
        let x: Option<u64> = kani::any();
        let y: Option<u64> = kani::any();
        let slots = [
            Slot {
                id: "b".into(),
                estimated_micros: x,
            },
            Slot {
                id: "a".into(),
                estimated_micros: y,
            },
        ];
        let selected = super::cheapest(&slots).map(|s| s.id.as_str());
        let expected = match (x, y) {
            (None, None) => None,
            (Some(_), None) => Some("b"),
            (Some(b), Some(a)) if b < a => Some("b"),
            _ => Some("a"),
        };
        assert_eq!(selected, expected);
        assert!(super::cheapest(&[]).is_none());
        kani::cover!(x == Some(u64::MAX) && x == y);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn shortlist__prefer_family_then_tier_without_emptying_eligible_pool() {
        let a = kani::any();
        let b = kani::any();
        let first = Candidate {
            id: "a".into(),
            tier: a,
            family: Some("f".into()),
        };
        let second = Candidate {
            id: "b".into(),
            tier: b,
            family: None,
        };
        let candidates = [first, second];
        let family = match kani::any::<u8>() % 3 {
            0 => Some("f"),
            1 => Some("x"),
            _ => None,
        };
        let requested: Option<Tier> = kani::any();
        let result = super::shortlist(&candidates, requested, family);
        assert!(!result.is_empty());
        if family == Some("f") || requested == Some(a) && a != b {
            assert_eq!(result.len(), 1);
            assert_eq!(result[0].id, "a");
        } else if requested == Some(b) && b != a {
            assert_eq!(result.len(), 1);
            assert_eq!(result[0].id, "b");
        } else {
            assert_eq!(result.len(), 2);
            assert_eq!(result[0].id, "a");
            assert_eq!(result[1].id, "b");
        }
        kani::cover!(a != b && family == Some("f") && requested == Some(b));
        kani::cover!(family == Some("x") && result.len() == 2);
        std::mem::forget(result);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn distinct_ids__pair_and_larger_sets() {
        let ids = [
            "a",
            if kani::any() { "a" } else { "b" },
            if kani::any() { "c" } else { "b" },
        ];
        assert_eq!(super::distinct_ids(&ids[..2], |id| *id), ids[1] == "b");
        assert_eq!(
            super::distinct_ids(&ids, |id| *id),
            ids[1] == "b" && ids[2] == "c"
        );
    }

    fn skill(id: &str, desc: &str) -> Skill {
        Skill {
            id: id.to_owned(),
            category: "t".into(),
            description: desc.to_owned(),
            keywords: Vec::new(),
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn bank_validate__only_supported_version_and_safe_identifiers() {
        let version: u16 = kani::any();
        let ch = kani::any::<u8>() & 127;
        let id = String::from(char::from(ch));
        let bank = Bank {
            version,
            skills: vec![skill(&id, "d")],
        };
        let result = bank.validate();
        assert_eq!(
            result.is_ok(),
            version == 1 && matches!(ch,b'a'..=b'z'|b'A'..=b'Z'|b'0'..=b'9'|b'-'|b'_')
        );
        kani::cover!(result.is_ok());
        kani::cover!(version == 1 && ch == b'/' && result.is_err());
        std::mem::forget(bank);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn bank_validate__distinct_ids_required() {
        let duplicate: bool = kani::any();
        let bank = Bank {
            version: 1,
            skills: vec![
                skill("a", "x"),
                skill(if duplicate { "a" } else { "b" }, "c"),
            ],
        };
        assert_eq!(bank.validate().is_ok(), !duplicate);
        kani::cover!(!duplicate);
        kani::cover!(duplicate);
    }

    fn description_bank(description: &str) -> Bank {
        Bank {
            version: 1,
            skills: vec![
                skill("a", description),
                skill(if kani::any() { "a" } else { "b" }, "c"),
            ],
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn bank_validate__reject_blank() {
        assert!(description_bank(" ").validate().is_err());
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn bank_validate__reject_slash() {
        assert!(description_bank("/").validate().is_err());
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn bank_validate__reject_backslash() {
        assert!(description_bank("\\").validate().is_err());
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn bank_validate__reject_backtick() {
        assert!(description_bank("`").validate().is_err());
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn bank_validate__reject_control_text() {
        assert!(description_bank("a\t").validate().is_err());
    }

    fn selection_bank() -> Bank {
        Bank {
            version: 1,
            skills: vec![skill("a", "dd")],
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn select__approved_and_relevant_needs_budget() {
        let bank = selection_bank();
        let budget: u32 = kani::any();
        let result = super::select(&bank, "T", Some(&["a".into()]), budget);
        assert_eq!(result.len(), usize::from(budget >= 2));
        if let Some(skill) = result.first() {
            assert_eq!(skill.id, "a");
        }
        kani::cover!(result.len() == 1 && budget == 2);
        std::mem::forget(result);
        std::mem::forget(bank);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn select__unapproved_relevant() {
        let bank = selection_bank();
        let budget: u32 = kani::any();
        let result = super::select(&bank, "T", Some(&["x".into()]), budget);
        assert!(result.is_empty());
        kani::cover!(result.is_empty() && budget > 2);
        std::mem::forget(result);
        std::mem::forget(bank);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn select__approved_irrelevant() {
        let bank = selection_bank();
        let budget: u32 = kani::any();
        let result = super::select(&bank, "s", Some(&["a".into()]), budget);
        assert!(result.is_empty());
        kani::cover!(result.is_empty() && budget > 2);
        std::mem::forget(result);
        std::mem::forget(bank);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn select__unapproved_irrelevant() {
        let bank = selection_bank();
        let budget: u32 = kani::any();
        let result = super::select(&bank, "s", Some(&["x".into()]), budget);
        assert!(result.is_empty());
        kani::cover!(result.is_empty() && budget > 2);
        std::mem::forget(result);
        std::mem::forget(bank);
    }

    #[kani::proof]
    fn preset__the_terse_instruction_is_opt_in() {
        let enabled = kani::any();
        assert_eq!(super::preset(enabled).is_empty(), !enabled);
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn estimate__bytes_round_up_including_multibyte_text() {
        let n = usize::from(kani::any::<u8>() % 10);
        let text = &"123456789"[..n];
        let tokens = super::estimate(text);
        assert!(4 * tokens >= n as u64 && 4 * tokens < n as u64 + 4);
        assert_eq!(super::estimate("ééa"), 2);
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn savings__larger_output_never_claims_a_saving() {
        let before = &"123456789"[..usize::from(kani::any::<u8>() % 10)];
        let delivered = &"123456789"[..usize::from(kani::any::<u8>() % 10)];
        let result = super::savings(before, delivered);
        assert_eq!(result.before, super::estimate(before));
        assert_eq!(result.after, super::estimate(delivered));
        assert_eq!(result.saved + result.after, result.before.max(result.after));
        kani::cover!(result.saved > 0);
        kani::cover!(result.before < result.after);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn net__unknown_usage_stays_unknown_and_charges_can_outweigh_savings() {
        let delivery: Savings = kani::any();
        let attempts: [Spend; 2] = kani::any();
        let result = super::net(&delivery, &attempts);
        match (
            attempts[0].input,
            attempts[0].output,
            attempts[1].input,
            attempts[1].output,
        ) {
            (Some(a), Some(b), Some(c), Some(d)) => {
                let spend = i128::from(a) + i128::from(b) + i128::from(c) + i128::from(d);
                assert_eq!(
                    result.unwrap() + spend + i128::from(delivery.after),
                    i128::from(delivery.before)
                );
            }
            _ => {
                assert!(result.is_none());
            }
        }
        kani::cover!(result.is_some_and(|value| value < 0));
        kani::cover!(result.is_some_and(|value| value > 0));
        kani::cover!(result.is_none());
    }
}
