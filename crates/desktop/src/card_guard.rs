#![allow(unexpected_cfgs)]

use crate::card::{Action, Card, Chip, mask};

pub const CARD_SETTLE_MS: u64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionRoute {
    Enter,
    Space,
    Digit,
    PrimaryShortcut,
    MouseClick,
    DetailSheet,
    SearchCommand,
    Voice,
}

impl ActionRoute {
    pub const ALL: [Self; 8] = [
        Self::Enter,
        Self::Space,
        Self::Digit,
        Self::PrimaryShortcut,
        Self::MouseClick,
        Self::DetailSheet,
        Self::SearchCommand,
        Self::Voice,
    ];

    #[must_use]
    pub const fn is_keyboard_entry(self) -> bool {
        orbist_trace::skip!("Pure classification of keyboard card entry routes");
        matches!(self, Self::Enter | Self::Space | Self::Digit)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenSource {
    Automatic,
    UserOpened,
    UserFocusedAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardCardKind {
    Approval,
    Question,
    Outcome,
    Merge,
    Deploy,
    Other,
}

impl GuardCardKind {
    pub const ALL: [Self; 6] = [
        Self::Approval,
        Self::Question,
        Self::Outcome,
        Self::Merge,
        Self::Deploy,
        Self::Other,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardActionKind {
    AllowOnce,
    AlwaysForProject,
    Deny,
    Other,
}

impl CardActionKind {
    pub const ALL: [Self; 4] = [
        Self::AllowOnce,
        Self::AlwaysForProject,
        Self::Deny,
        Self::Other,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArmState {
    Unarmed,
    Armed,
}

impl ArmState {
    pub const ALL: [Self; 2] = [Self::Unarmed, Self::Armed];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatState {
    Fresh,
    Held,
}

impl RepeatState {
    pub const ALL: [Self; 2] = [Self::Fresh, Self::Held];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldState {
    Clear,
    Focused,
    Composing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftState {
    Empty,
    Present,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandState {
    Present,
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RiskState {
    Declared,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenPolicy {
    DeferWithCount,
    OpenCardFocused,
    OpenInteractive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardOpenInput {
    pub open_source: OpenSource,
    pub field_state: FieldState,
    pub draft_state: DraftState,
    pub card_kind: GuardCardKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardOpenDecision {
    pub open: OpenPolicy,
    pub announce_politely: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardActionInput {
    pub route: ActionRoute,
    pub card_kind: GuardCardKind,
    pub action_kind: CardActionKind,
    pub armed: ArmState,
    pub age_ms: u64,
    pub repeat: RepeatState,
    pub field_state: FieldState,
    pub command_state: CommandState,
    pub risk_state: RiskState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardActionBlock {
    Composing,
    FieldFocused,
    KeyRepeat,
    Unarmed,
    Settling,
    MissingCommand,
    UnknownRisk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardActionDecision {
    Allow,
    Block(CardActionBlock),
}

#[must_use]
pub const fn decide_card_open(input: CardOpenInput) -> CardOpenDecision {
    orbist_trace::skip!("Pure card open decision; callers trace overlay transitions");
    let busy = !matches!(input.field_state, FieldState::Clear)
        || matches!(input.draft_state, DraftState::Present);
    let open = match input.open_source {
        OpenSource::Automatic if busy => OpenPolicy::DeferWithCount,
        OpenSource::Automatic => OpenPolicy::OpenCardFocused,
        OpenSource::UserOpened | OpenSource::UserFocusedAction => OpenPolicy::OpenInteractive,
    };
    CardOpenDecision {
        open,
        announce_politely: matches!(open, OpenPolicy::DeferWithCount),
    }
}

#[must_use]
pub const fn decide_card_action(input: CardActionInput) -> CardActionDecision {
    orbist_trace::skip!("Single pure gate deciding whether any card action may run");
    if matches!(input.field_state, FieldState::Composing) {
        return CardActionDecision::Block(CardActionBlock::Composing);
    }
    if matches!(input.field_state, FieldState::Focused) && input.route.is_keyboard_entry() {
        return CardActionDecision::Block(CardActionBlock::FieldFocused);
    }
    if matches!(input.repeat, RepeatState::Held) {
        return CardActionDecision::Block(CardActionBlock::KeyRepeat);
    }
    if matches!(input.armed, ArmState::Unarmed) {
        return CardActionDecision::Block(CardActionBlock::Unarmed);
    }
    if input.age_ms < CARD_SETTLE_MS {
        return CardActionDecision::Block(CardActionBlock::Settling);
    }
    if matches!(input.card_kind, GuardCardKind::Approval) {
        if matches!(input.command_state, CommandState::Missing)
            && matches!(
                input.action_kind,
                CardActionKind::AllowOnce | CardActionKind::AlwaysForProject
            )
        {
            return CardActionDecision::Block(CardActionBlock::MissingCommand);
        }
        if matches!(input.risk_state, RiskState::Unknown)
            && matches!(input.action_kind, CardActionKind::AlwaysForProject)
        {
            return CardActionDecision::Block(CardActionBlock::UnknownRisk);
        }
    }
    CardActionDecision::Allow
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardFingerprint {
    pub id: String,
    pub revision: u64,
}

fn fnv1a_byte(mut hash: u64, byte: u8) -> u64 {
    orbist_trace::skip!("Pure FNV-1a byte step for card revision fingerprinting");
    hash ^= u64::from(byte);
    hash.wrapping_mul(0x0100_0000_01b3)
}

fn fnv1a_str(mut hash: u64, text: &str) -> u64 {
    orbist_trace::skip!("Pure FNV-1a string step for card revision fingerprinting");
    for byte in text.as_bytes() {
        hash = fnv1a_byte(hash, *byte);
    }
    fnv1a_byte(hash, 0xff)
}

impl CardFingerprint {
    #[must_use]
    pub fn of(card: &Card) -> Self {
        orbist_trace::skip!("Pure deterministic fingerprint of card content and revision");
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        hash = fnv1a_str(hash, &card.id);
        hash = fnv1a_str(hash, card.chip.label());
        hash = fnv1a_str(hash, &card.title);
        hash = fnv1a_str(hash, &card.lead);
        hash = fnv1a_str(hash, card.risk.as_deref().unwrap_or(""));
        hash = fnv1a_str(hash, card.command.as_deref().unwrap_or(""));
        hash = fnv1a_str(hash, card.computer.as_deref().unwrap_or(""));
        hash = fnv1a_str(hash, card.folder.as_deref().unwrap_or(""));
        hash = fnv1a_str(hash, &card.verdict);
        for choice in &card.choices {
            hash = fnv1a_str(hash, choice);
        }
        for action in &card.actions {
            hash = fnv1a_str(hash, &action.label);
        }
        for item in &card.evidence {
            hash = fnv1a_str(hash, item);
        }
        Self {
            id: card.id.clone(),
            revision: hash,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CardGuardState {
    shown: Option<CardFingerprint>,
    shown_at_ms: u64,
    armed: Option<CardFingerprint>,
    open_source: OpenSource,
}

impl Default for CardGuardState {
    fn default() -> Self {
        orbist_trace::skip!("Default guard state starts unarmed with no card shown");
        Self {
            shown: None,
            shown_at_ms: 0,
            armed: None,
            open_source: OpenSource::UserOpened,
        }
    }
}

impl CardGuardState {
    #[must_use]
    pub fn shown(&self) -> Option<&CardFingerprint> {
        orbist_trace::skip!("Read-only accessor for the currently tracked card fingerprint");
        self.shown.as_ref()
    }

    #[must_use]
    pub fn open_source(&self) -> OpenSource {
        orbist_trace::skip!("Single source of truth for how the current card was opened");
        self.open_source
    }

    pub fn open_automatic(&mut self, card: Option<CardFingerprint>, now_ms: u64) {
        orbist_trace::skip!("Tracks an automatically opened card without arming it");
        self.shown = card;
        self.shown_at_ms = now_ms;
        self.armed = None;
        self.open_source = OpenSource::Automatic;
    }

    pub fn open_by_user(&mut self, card: Option<CardFingerprint>, now_ms: u64) {
        orbist_trace::skip!("Tracks a user-opened card, arming only that card after settle delay");
        self.armed.clone_from(&card);
        self.shown = card;
        self.shown_at_ms = now_ms;
        self.open_source = OpenSource::UserOpened;
    }

    pub fn observe_shown(&mut self, card: Option<CardFingerprint>, now_ms: u64) {
        orbist_trace::skip!("Resets settle timer and disarms whenever shown card content changes");
        if self.shown != card {
            self.open_source = if card.is_some() {
                OpenSource::Automatic
            } else {
                OpenSource::UserOpened
            };
            self.shown = card;
            self.shown_at_ms = now_ms;
            self.armed = None;
        }
    }

    pub fn arm_current(&mut self, card: &CardFingerprint) {
        orbist_trace::skip!("Arms only the exact currently shown card revision");
        if self.shown.as_ref() == Some(card) {
            self.armed = Some(card.clone());
            self.open_source = OpenSource::UserFocusedAction;
        }
    }

    pub fn disarm(&mut self) {
        orbist_trace::skip!("Clears armed card state on dismissal, change, or window reactivation");
        self.armed = None;
        if self.shown.is_some() {
            self.open_source = OpenSource::Automatic;
        }
    }

    pub fn reset_for_reactivation(&mut self, now_ms: u64) {
        orbist_trace::skip!("Disarms and restarts settle window when window regains focus");
        self.armed = None;
        self.shown_at_ms = now_ms;
        if self.shown.is_some() {
            self.open_source = OpenSource::Automatic;
        }
    }

    #[must_use]
    pub fn arm_state(&self, card: &CardFingerprint) -> ArmState {
        orbist_trace::skip!("Pure arm-state check for an exact card id and revision");
        if self.armed.as_ref() == Some(card) && self.shown.as_ref() == Some(card) {
            ArmState::Armed
        } else {
            ArmState::Unarmed
        }
    }

    #[must_use]
    pub fn age_ms(&self, now_ms: u64) -> u64 {
        orbist_trace::skip!("Pure elapsed time since the card appeared or changed");
        now_ms.saturating_sub(self.shown_at_ms)
    }

    #[must_use]
    pub fn is_any_armed(&self) -> bool {
        orbist_trace::skip!("Pure check for whether any card is currently armed");
        self.armed.is_some()
    }
}

#[must_use]
pub fn card_kind_of(card: &Card) -> GuardCardKind {
    orbist_trace::skip!("Pure classification of a card into the focus-guard decision table");
    match card.chip {
        Chip::RequiredAction
            if card
                .actions
                .iter()
                .any(|action| action.label == "Allow once" || action.label == "Deny") =>
        {
            GuardCardKind::Approval
        }
        Chip::Decision | Chip::QuickAnswer | Chip::Guide => GuardCardKind::Question,
        Chip::Merge if card.actions.iter().any(|action| action.label == "Deploy") => {
            GuardCardKind::Deploy
        }
        Chip::Merge => GuardCardKind::Merge,
        Chip::Note => GuardCardKind::Outcome,
        Chip::Ended
        | Chip::Past
        | Chip::RequiredAction
        | Chip::Secrets
        | Chip::Setup
        | Chip::Attention => GuardCardKind::Other,
    }
}

#[must_use]
pub fn action_kind_of(label: &str) -> CardActionKind {
    orbist_trace::skip!("Pure classification of card action labels for consent gating");
    match label {
        "Allow once" => CardActionKind::AllowOnce,
        "Always for this project" => CardActionKind::AlwaysForProject,
        "Deny" => CardActionKind::Deny,
        _ => CardActionKind::Other,
    }
}

#[must_use]
pub fn is_approval(card: &Card) -> bool {
    orbist_trace::skip!("Pure check identifying command-approval cards");
    card.chip == Chip::RequiredAction
        && card
            .actions
            .iter()
            .any(|action| action.label == "Allow once" || action.label == "Deny")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CommandRisk {
    Secrets,
    Destructive,
    Network,
    Writes,
    UnknownOrProgram,
    ReadOnly,
}

impl CommandRisk {
    #[must_use]
    pub const fn icon(self) -> &'static str {
        orbist_trace::skip!("Static icon lookup for command risk severity");
        match self {
            Self::Secrets => "secrets",
            Self::Destructive => "trash",
            Self::Network => "network",
            Self::Writes => "doc",
            Self::UnknownOrProgram => "alert",
            Self::ReadOnly => "eye",
        }
    }

    #[must_use]
    pub const fn is_ember(self) -> bool {
        orbist_trace::skip!("Static severity color classification for command risk");
        matches!(
            self,
            Self::Secrets | Self::Destructive | Self::Network | Self::UnknownOrProgram
        )
    }
}

fn split_segments(command: &str) -> Vec<&str> {
    orbist_trace::skip!("Pure shell segment split for risk inspection");
    command
        .split(['\n', ';', '|'])
        .flat_map(|part| part.split("&&"))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}

fn git_subcommand_index(words: &[&str]) -> Option<usize> {
    orbist_trace::skip!("Skips leading git global options to locate the subcommand");
    if words.first() != Some(&"git") {
        return None;
    }
    let mut i = 1;
    while let Some(word) = words.get(i).copied() {
        if word == "--" {
            return None;
        }
        if matches!(word, "-C" | "-c" | "--git-dir" | "--work-tree") {
            i += 2;
            continue;
        }
        if word.starts_with('-') {
            i += 1;
            continue;
        }
        return Some(i);
    }
    None
}

fn classify_segment(segment: &str) -> Option<CommandRisk> {
    orbist_trace::skip!("Pure per-segment risk classifier");
    let lower = segment.to_ascii_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    let first = *words.first()?;
    let git_idx = git_subcommand_index(&words);
    let git_sub = git_idx.and_then(|idx| words.get(idx).copied());
    if lower.contains(".env")
        || lower.contains("id_rsa")
        || lower.contains("id_ed25519")
        || lower.contains("keychain")
        || lower.contains("keyring")
        || lower.contains("secret")
        || lower.contains("password")
        || lower.contains("api_key")
        || lower.contains("auth token")
        || matches!(first, "printenv" | "env")
    {
        return Some(CommandRisk::Secrets);
    }
    if (first == "rm"
        && words
            .iter()
            .any(|w| w.starts_with('-') && (w.contains('r') || w.contains('f'))))
        || (git_sub == Some("reset") && words.contains(&"--hard"))
        || (git_sub == Some("clean") && words.iter().any(|w| w.starts_with('-') && w.contains('f')))
        || matches!(first, "mkfs" | "dd" | "shred" | "truncate")
        || (first == "chmod" && words.contains(&"777"))
    {
        return Some(CommandRisk::Destructive);
    }
    if matches!(git_sub, Some("push" | "fetch" | "pull" | "clone"))
        || matches!(first, "curl" | "wget" | "ssh" | "scp" | "rsync")
        || lower.contains("http://")
        || lower.contains("https://")
        || (matches!(first, "npm" | "pnpm" | "cargo") && words.get(1) == Some(&"publish"))
        || (first == "gh" && matches!(words.get(1), Some(&"pr" | &"release" | &"api")))
    {
        return Some(CommandRisk::Network);
    }
    if segment.contains('>')
        || matches!(first, "tee" | "mv" | "cp" | "mkdir" | "touch" | "rm" | "ln")
        || (first == "sed" && words.iter().any(|w| w.starts_with("-i")))
        || matches!(
            git_sub,
            Some("commit" | "checkout" | "merge" | "rebase" | "add" | "stash")
        )
        || (first == "cargo"
            && matches!(words.get(1), Some(&"build" | &"test" | &"fmt" | &"clippy")))
    {
        return Some(CommandRisk::Writes);
    }
    if matches!(
        first,
        "ls" | "cat" | "pwd" | "whoami" | "echo" | "head" | "tail" | "grep" | "rg" | "wc" | "date"
    ) || matches!(git_sub, Some("status" | "diff" | "log" | "show"))
        || (first == "find"
            && !words
                .iter()
                .any(|w| matches!(*w, "-exec" | "-execdir" | "-delete")))
    {
        return Some(CommandRisk::ReadOnly);
    }
    Some(CommandRisk::UnknownOrProgram)
}

#[must_use]
pub fn analyze_command_risks(command: Option<&str>, wire_risk: Option<&str>) -> Vec<CommandRisk> {
    orbist_trace::skip!("Pure command risk analysis ordered most serious first");
    let mut risks = Vec::new();
    let mut matched_any = false;
    if let Some(cmd) = command.map(str::trim).filter(|s| !s.is_empty()) {
        for segment in split_segments(cmd) {
            if let Some(risk) = classify_segment(segment) {
                matched_any = true;
                if !risks.contains(&risk) {
                    risks.push(risk);
                }
            }
        }
        if !matched_any && !risks.contains(&CommandRisk::UnknownOrProgram) {
            risks.push(CommandRisk::UnknownOrProgram);
        }
    }
    match wire_risk.map(str::trim) {
        Some("secrets") if !risks.contains(&CommandRisk::Secrets) => {
            risks.push(CommandRisk::Secrets);
        }
        Some("network") if !risks.contains(&CommandRisk::Network) => {
            risks.push(CommandRisk::Network);
        }
        Some("writes" | "write") if !risks.contains(&CommandRisk::Writes) => {
            risks.push(CommandRisk::Writes);
        }
        Some("read-only" | "reads") if risks.is_empty() && !matched_any => {
            risks.push(CommandRisk::ReadOnly);
        }
        _ => {}
    }
    if risks.len() > 1 {
        risks.retain(|r| *r != CommandRisk::ReadOnly);
    }
    risks.sort();
    risks
}

#[must_use]
pub fn risk_state_of(command: Option<&str>, wire_risk: Option<&str>) -> RiskState {
    orbist_trace::skip!("Pure check whether risk is explicitly known for Always-allow gating");
    let declared = matches!(
        wire_risk.map(str::trim),
        Some("read-only" | "reads" | "writes" | "write" | "network" | "secrets")
    );
    let has_unknown_cmd =
        analyze_command_risks(command, wire_risk).contains(&CommandRisk::UnknownOrProgram);
    if declared && !has_unknown_cmd {
        RiskState::Declared
    } else {
        RiskState::Unknown
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushTitleKind {
    RunCommand,
    MayPush,
    PushToMain,
}

#[must_use]
pub fn is_text_input_context(context: &str) -> bool {
    orbist_trace::skip!("Matches GPUI framework text-input key contexts");
    context
        .split_whitespace()
        .any(|token| matches!(token, "Input" | "NumberInput" | "TimeField"))
}

#[must_use]
pub fn push_title_kind(command: &str) -> PushTitleKind {
    orbist_trace::skip!("Pure classification of git push commands");
    let mut saw_push = false;
    for segment in split_segments(command) {
        let words: Vec<&str> = segment.split_whitespace().collect();
        let Some(pos) = git_subcommand_index(&words).filter(|&idx| words.get(idx) == Some(&"push"))
        else {
            continue;
        };
        saw_push = true;
        let args = &words[pos + 1..];
        if args.iter().any(|word| {
            let clean = word.trim_matches(['"', '\'']);
            clean == "main"
                || clean.ends_with(":main")
                || clean == "refs/heads/main"
                || clean.ends_with(":refs/heads/main")
        }) {
            return PushTitleKind::PushToMain;
        }
    }
    if saw_push {
        PushTitleKind::MayPush
    } else {
        PushTitleKind::RunCommand
    }
}

#[must_use]
pub fn command_for_clipboard(command: &str) -> String {
    orbist_trace::skip!("Masks secrets before placing an approval command on the clipboard");
    mask(command)
}

#[must_use]
pub fn ordered_approval_actions(card: &Card) -> Vec<(usize, &Action)> {
    orbist_trace::skip!("Pure approval action ordering: Deny, Always for this project, Allow once");
    let rank = |action: &Action| match action.label.as_str() {
        "Deny" => 0_u8,
        "Always for this project" => 1_u8,
        "Allow once" => 3_u8,
        _ => 2_u8,
    };
    let mut items: Vec<(usize, &Action)> = card.actions.iter().enumerate().collect();
    items.sort_by_key(|(index, action)| (rank(action), *index));
    items
}

#[cfg(test)]
mod tests {
    use super::{
        ActionRoute, ArmState, CARD_SETTLE_MS, CardActionBlock, CardActionDecision,
        CardActionInput, CardActionKind, CardFingerprint, CardGuardState, CardOpenInput,
        CommandRisk, CommandState, DraftState, FieldState, GuardCardKind, OpenPolicy, OpenSource,
        PushTitleKind, RepeatState, RiskState, analyze_command_risks, command_for_clipboard,
        decide_card_action, decide_card_open, ordered_approval_actions, push_title_kind,
    };
    use crate::card::{Card, Chip, Hotkey, MASK, primary, secondary};

    #[test]
    fn exhaustive_action_gate_matrix() {
        for route in ActionRoute::ALL {
            for card_kind in GuardCardKind::ALL {
                for armed in ArmState::ALL {
                    for age_ms in [0_u64, CARD_SETTLE_MS - 1, CARD_SETTLE_MS, 5_000] {
                        for repeat in RepeatState::ALL {
                            let decision = decide_card_action(CardActionInput {
                                route,
                                card_kind,
                                action_kind: CardActionKind::AllowOnce,
                                armed,
                                age_ms,
                                repeat,
                                field_state: FieldState::Clear,
                                command_state: CommandState::Present,
                                risk_state: RiskState::Declared,
                            });
                            let expected = if repeat == RepeatState::Held {
                                CardActionDecision::Block(CardActionBlock::KeyRepeat)
                            } else if armed == ArmState::Unarmed {
                                CardActionDecision::Block(CardActionBlock::Unarmed)
                            } else if age_ms < CARD_SETTLE_MS {
                                CardActionDecision::Block(CardActionBlock::Settling)
                            } else {
                                CardActionDecision::Allow
                            };
                            assert_eq!(
                                decision, expected,
                                "route={route:?} kind={card_kind:?} armed={armed:?} age={age_ms} repeat={repeat:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn composing_and_missing_command_and_unknown_risk_gate_correctly() {
        let base = CardActionInput {
            route: ActionRoute::Enter,
            card_kind: GuardCardKind::Approval,
            action_kind: CardActionKind::AllowOnce,
            armed: ArmState::Armed,
            age_ms: CARD_SETTLE_MS,
            repeat: RepeatState::Fresh,
            field_state: FieldState::Clear,
            command_state: CommandState::Present,
            risk_state: RiskState::Declared,
        };
        assert_eq!(
            decide_card_action(CardActionInput {
                field_state: FieldState::Composing,
                ..base
            }),
            CardActionDecision::Block(CardActionBlock::Composing)
        );
        assert_eq!(
            decide_card_action(CardActionInput {
                route: ActionRoute::MouseClick,
                field_state: FieldState::Composing,
                ..base
            }),
            CardActionDecision::Block(CardActionBlock::Composing)
        );
        assert_eq!(
            decide_card_action(CardActionInput {
                command_state: CommandState::Missing,
                action_kind: CardActionKind::AllowOnce,
                ..base
            }),
            CardActionDecision::Block(CardActionBlock::MissingCommand)
        );
        assert_eq!(
            decide_card_action(CardActionInput {
                command_state: CommandState::Missing,
                action_kind: CardActionKind::AlwaysForProject,
                ..base
            }),
            CardActionDecision::Block(CardActionBlock::MissingCommand)
        );
        assert_eq!(
            decide_card_action(CardActionInput {
                command_state: CommandState::Missing,
                action_kind: CardActionKind::Deny,
                ..base
            }),
            CardActionDecision::Allow
        );
        assert_eq!(
            decide_card_action(CardActionInput {
                risk_state: RiskState::Unknown,
                action_kind: CardActionKind::AlwaysForProject,
                ..base
            }),
            CardActionDecision::Block(CardActionBlock::UnknownRisk)
        );
        assert_eq!(
            decide_card_action(CardActionInput {
                risk_state: RiskState::Unknown,
                action_kind: CardActionKind::Deny,
                ..base
            }),
            CardActionDecision::Allow
        );
    }

    #[test]
    fn open_table_defers_over_field_or_draft_or_composing() {
        for field_state in [
            FieldState::Clear,
            FieldState::Focused,
            FieldState::Composing,
        ] {
            for draft_state in [DraftState::Empty, DraftState::Present] {
                let decision = decide_card_open(CardOpenInput {
                    open_source: OpenSource::Automatic,
                    field_state,
                    draft_state,
                    card_kind: GuardCardKind::Approval,
                });
                if field_state != FieldState::Clear || draft_state == DraftState::Present {
                    assert_eq!(decision.open, OpenPolicy::DeferWithCount);
                    assert!(decision.announce_politely);
                } else {
                    assert_eq!(decision.open, OpenPolicy::OpenCardFocused);
                    assert!(!decision.announce_politely);
                }
            }
        }
    }

    #[test]
    fn guard_state_disarms_on_change_reactivation_and_never_arms_on_auto() {
        let first = Card::new("c1", Chip::RequiredAction, "Bash", "T-1")
            .command(Some("echo one"))
            .action(primary("Allow once"));
        let edited = Card::new("c1", Chip::RequiredAction, "Bash", "T-1")
            .command(Some("rm -rf /tmp/x"))
            .action(primary("Allow once"));
        let f1 = CardFingerprint::of(&first);
        let f2 = CardFingerprint::of(&edited);
        assert_ne!(f1.revision, f2.revision);

        let mut state = CardGuardState::default();
        state.open_automatic(Some(f1.clone()), 1000);
        assert_eq!(state.open_source(), OpenSource::Automatic);
        assert_eq!(state.arm_state(&f1), ArmState::Unarmed);
        assert_eq!(state.age_ms(1200), 200);

        state.arm_current(&f1);
        assert_eq!(state.open_source(), OpenSource::UserFocusedAction);
        assert_eq!(state.arm_state(&f1), ArmState::Armed);

        state.observe_shown(Some(f2.clone()), 2000);
        assert_eq!(state.open_source(), OpenSource::Automatic);
        assert_eq!(state.arm_state(&f1), ArmState::Unarmed);
        assert_eq!(state.arm_state(&f2), ArmState::Unarmed);
        assert_eq!(state.age_ms(2100), 100);

        state.arm_current(&f2);
        assert_eq!(state.arm_state(&f2), ArmState::Armed);
        state.reset_for_reactivation(3000);
        assert_eq!(state.open_source(), OpenSource::Automatic);
        assert_eq!(state.arm_state(&f2), ArmState::Unarmed);
        assert_eq!(state.age_ms(3200), 200);
    }

    #[test]
    fn risk_analyzer_lists_all_risks_most_serious_first_and_never_downplays_unknown() {
        assert_eq!(
            analyze_command_risks(
                Some("rm -rf target/release && git push origin main"),
                Some("network")
            ),
            vec![CommandRisk::Destructive, CommandRisk::Network]
        );
        assert_eq!(
            analyze_command_risks(
                Some("cat .env.local && curl https://x.test"),
                Some("network")
            ),
            vec![CommandRisk::Secrets, CommandRisk::Network]
        );
        assert_eq!(
            analyze_command_risks(Some("./custom-script.sh"), Some("read-only")),
            vec![CommandRisk::UnknownOrProgram]
        );
        assert_eq!(
            analyze_command_risks(Some("ls -la"), Some("read-only")),
            vec![CommandRisk::ReadOnly]
        );
    }

    #[test]
    fn push_title_handles_bare_quoted_and_refspec_pushes() {
        assert_eq!(
            push_title_kind("git push origin main"),
            PushTitleKind::PushToMain
        );
        assert_eq!(
            push_title_kind("git push origin \"main\""),
            PushTitleKind::PushToMain
        );
        assert_eq!(
            push_title_kind("git push origin 'HEAD:main'"),
            PushTitleKind::PushToMain
        );
        assert_eq!(
            push_title_kind("git -C repo push origin \"main\""),
            PushTitleKind::PushToMain
        );
        assert_eq!(push_title_kind("git -C repo push"), PushTitleKind::MayPush);
        assert_eq!(push_title_kind("git push"), PushTitleKind::MayPush);
        assert_eq!(
            push_title_kind("git push origin feature-branch"),
            PushTitleKind::MayPush
        );
        assert_eq!(push_title_kind("ls -la"), PushTitleKind::RunCommand);
    }

    #[test]
    fn text_input_context_matches_framework_inputs_only() {
        assert!(super::is_text_input_context("Input"));
        assert!(super::is_text_input_context("Input mode=editor"));
        assert!(super::is_text_input_context("NumberInput"));
        assert!(super::is_text_input_context("TimeField"));
        assert!(!super::is_text_input_context("Orbist"));
        assert!(!super::is_text_input_context("List"));
        assert!(!super::is_text_input_context("InputHint"));
    }

    #[test]
    fn clipboard_masks_secrets() {
        let copied = command_for_clipboard("OPENAI_API_KEY=sk-secret123 echo ok");
        assert!(!copied.contains("sk-secret123"));
        assert!(copied.contains(MASK));
    }

    #[test]
    fn actions_order_is_deny_always_allow() {
        let card = Card::new("a1", Chip::RequiredAction, "Bash", "T-1 · Studio")
            .command(Some("echo hi"))
            .action(primary("Allow once"))
            .action(secondary("Always for this project", Hotkey::Primary("2")))
            .action(secondary("Deny", Hotkey::Primary("shift-d")));
        let labels: Vec<&str> = ordered_approval_actions(&card)
            .into_iter()
            .map(|(_, action)| action.label.as_str())
            .collect();
        assert_eq!(labels, ["Deny", "Always for this project", "Allow once"]);
    }
}

#[cfg(kani)]
mod proofs {
    use super::{
        ActionRoute, ArmState, CARD_SETTLE_MS, CardActionDecision, CardActionInput, CardActionKind,
        CardOpenInput, CommandState, DraftState, FieldState, GuardCardKind, OpenPolicy, OpenSource,
        RepeatState, RiskState, decide_card_action, decide_card_open,
    };

    fn any_route() -> ActionRoute {
        orbist_trace::skip!("Kani proof input generator");
        ActionRoute::ALL[usize::from(kani::any::<u8>() % 8)]
    }

    fn any_kind() -> GuardCardKind {
        orbist_trace::skip!("Kani proof input generator");
        GuardCardKind::ALL[usize::from(kani::any::<u8>() % 6)]
    }

    fn any_action_kind() -> CardActionKind {
        orbist_trace::skip!("Kani proof input generator");
        CardActionKind::ALL[usize::from(kani::any::<u8>() % 4)]
    }

    fn any_field() -> FieldState {
        orbist_trace::skip!("Kani proof input generator");
        match kani::any::<u8>() % 3 {
            0 => FieldState::Clear,
            1 => FieldState::Focused,
            _ => FieldState::Composing,
        }
    }

    fn any_action_input() -> CardActionInput {
        orbist_trace::skip!("Kani proof input generator");
        CardActionInput {
            route: any_route(),
            card_kind: any_kind(),
            action_kind: any_action_kind(),
            armed: if kani::any() {
                ArmState::Armed
            } else {
                ArmState::Unarmed
            },
            age_ms: kani::any(),
            repeat: if kani::any() {
                RepeatState::Held
            } else {
                RepeatState::Fresh
            },
            field_state: any_field(),
            command_state: if kani::any() {
                CommandState::Present
            } else {
                CommandState::Missing
            },
            risk_state: if kani::any() {
                RiskState::Declared
            } else {
                RiskState::Unknown
            },
        }
    }

    #[kani::proof]
    fn unarmed_card_never_allows_any_route() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.armed = ArmState::Unarmed;
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn settling_card_never_allows_any_route() {
        orbist_trace::skip!("Kani formal verification harness");
        let input = any_action_input();
        kani::assume(input.age_ms < CARD_SETTLE_MS);
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn held_repeat_never_allows_any_route() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.repeat = RepeatState::Held;
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn composing_ime_never_allows_any_route() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.field_state = FieldState::Composing;
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn focused_field_blocks_keyboard_entry() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.field_state = FieldState::Focused;
        kani::assume(input.route.is_keyboard_entry());
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn missing_command_blocks_allow_actions() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.card_kind = GuardCardKind::Approval;
        input.command_state = CommandState::Missing;
        kani::assume(matches!(
            input.action_kind,
            CardActionKind::AllowOnce | CardActionKind::AlwaysForProject
        ));
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn unknown_risk_blocks_always_allow() {
        orbist_trace::skip!("Kani formal verification harness");
        let mut input = any_action_input();
        input.card_kind = GuardCardKind::Approval;
        input.risk_state = RiskState::Unknown;
        input.action_kind = CardActionKind::AlwaysForProject;
        assert_ne!(decide_card_action(input), CardActionDecision::Allow);
    }

    #[kani::proof]
    fn automatic_open_defers_over_field_or_draft() {
        orbist_trace::skip!("Kani formal verification harness");
        let field_state = any_field();
        let draft_state = if kani::any() {
            DraftState::Present
        } else {
            DraftState::Empty
        };
        kani::assume(
            !matches!(field_state, FieldState::Clear) || matches!(draft_state, DraftState::Present),
        );
        let decision = decide_card_open(CardOpenInput {
            open_source: OpenSource::Automatic,
            field_state,
            draft_state,
            card_kind: any_kind(),
        });
        assert_eq!(decision.open, OpenPolicy::DeferWithCount);
        assert!(decision.announce_politely);
    }
}
