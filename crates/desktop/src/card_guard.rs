pub use orbist_policy::card_guard::{
    ActionRoute, ArmState, AuthorizedCardAction, CARD_SETTLE_MS, CardActionBlock,
    CardActionDecision, CardActionInput, CardActionKind, CardFingerprint, CardGuardState,
    CardOpenDecision, CardOpenInput, CardPressRecord, CommandState, CommandVisibility, DraftState,
    FieldState, GuardCardKind, LocationState, OpenPolicy, OpenSource, Rememberable, RepeatState,
    authorize_card_action, decide_card_action, decide_card_open, press_permits_click,
};

use crate::card::{Action, Card, Chip, mask};

pub(crate) fn click_route(event: &gpui::ClickEvent, pointer: ActionRoute) -> ActionRoute {
    orbist_trace::skip!("Keyboard-generated clicks still require keyboard arming");
    if matches!(event, gpui::ClickEvent::Keyboard(_)) {
        ActionRoute::Enter
    } else {
        pointer
    }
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

#[must_use]
pub fn card_fingerprint(card: &Card) -> CardFingerprint {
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
    hash = fnv1a_str(hash, if card.rememberable { "1" } else { "0" });
    hash = fnv1a_str(hash, card.digest.as_deref().unwrap_or(""));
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
    CardFingerprint {
        id: card.id.clone(),
        revision: hash,
    }
}

#[must_use]
pub fn desktop_consent_fingerprint(request: &orbist_protocol::DesktopRequest) -> CardFingerprint {
    orbist_trace::skip!("Pure deterministic fingerprint for desktop-control consent requests");
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    hash = fnv1a_str(hash, &request.id);
    hash = fnv1a_str(hash, &request.fingerprint);
    hash = fnv1a_str(hash, &format!("{:?}", request.role));
    CardFingerprint {
        id: format!("desktop/{}", request.id),
        revision: hash,
    }
}

#[must_use]
pub fn card_kind_of(card: &Card) -> GuardCardKind {
    orbist_trace::skip!("Pure classification of a card into the focus-guard decision table");
    match card.chip {
        Chip::RequiredAction
            if card.actions.iter().any(|action| {
                matches!(
                    action.kind,
                    CardActionKind::AllowOnce | CardActionKind::Deny
                )
            }) =>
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
pub fn is_approval(card: &Card) -> bool {
    orbist_trace::skip!("Pure check identifying command-approval cards");
    card.chip == Chip::RequiredAction
        && card.actions.iter().any(|action| {
            matches!(
                action.kind,
                CardActionKind::AllowOnce | CardActionKind::Deny
            )
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CommandRisk {
    Secrets,
    ElevatedRights,
    Destructive,
    Network,
    RunsHelper,
    CanChange,
}

impl CommandRisk {
    #[must_use]
    pub const fn icon(self) -> &'static str {
        orbist_trace::skip!("Static icon lookup for command risk severity");
        match self {
            Self::Secrets => "secrets",
            Self::ElevatedRights => "shield",
            Self::Destructive => "trash",
            Self::Network => "network",
            Self::RunsHelper | Self::CanChange => "alert",
        }
    }

    #[must_use]
    pub const fn is_ember(self) -> bool {
        orbist_trace::skip!("Every shell command can change files and run programs");
        let _ = self;
        true
    }
}

fn split_segments(command: &str) -> Vec<&str> {
    orbist_trace::skip!("Pure shell segment split for additive risk warning inspection");
    command
        .split(['\n', ';', '|', '&'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}

fn extract_substitutions(command: &str) -> Vec<String> {
    orbist_trace::skip!("Extracts command substitutions so hidden commands are also warned on");
    let mut found = Vec::new();
    let bytes = command.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' && bytes.get(i + 1) == Some(&b'(') {
            let start = i + 2;
            let mut depth = 1_usize;
            let mut j = start;
            while j < bytes.len() && depth > 0 {
                match bytes[j] {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            if depth == 0 && j > start {
                found.push(command[start..j - 1].to_owned());
            }
            i = j;
        } else if bytes[i] == b'`' {
            let start = i + 1;
            if let Some(rel_end) = command[start..].find('`') {
                found.push(command[start..start + rel_end].to_owned());
                i = start + rel_end + 1;
            } else {
                break;
            }
        } else {
            i += 1;
        }
    }
    found
}

fn is_env_assignment(word: &str) -> bool {
    orbist_trace::skip!("Pure check for leading VAR=value shell assignments");
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn unwrap_command<'a>(words: &'a [&'a str], risks: &mut Vec<CommandRisk>) -> &'a [&'a str] {
    orbist_trace::skip!("Peels shell wrapper commands while recording elevated-rights warnings");
    let mut rest = words;
    loop {
        while let Some(first) = rest.first().copied() {
            if is_env_assignment(first) {
                rest = &rest[1..];
            } else {
                break;
            }
        }
        let Some(first) = rest.first().copied() else {
            return rest;
        };
        let base = first.rsplit('/').next().unwrap_or(first);
        if matches!(base, "sudo" | "su" | "doas" | "pkexec") {
            push_unique(risks, CommandRisk::ElevatedRights);
            rest = &rest[1..];
            while let Some(opt) = rest.first().copied() {
                if opt == "--" {
                    rest = &rest[1..];
                    break;
                }
                if matches!(opt, "-u" | "-g" | "-h" | "-p" | "-C") {
                    rest = rest.get(2..).unwrap_or(&[]);
                } else if opt.starts_with('-') {
                    rest = &rest[1..];
                } else {
                    break;
                }
            }
            continue;
        }
        if matches!(
            base,
            "env" | "command" | "builtin" | "exec" | "nohup" | "nice" | "time" | "stdbuf"
        ) {
            rest = &rest[1..];
            while let Some(opt) = rest.first().copied() {
                if opt == "--" {
                    rest = &rest[1..];
                    break;
                }
                if opt.starts_with('-') {
                    rest = &rest[1..];
                } else {
                    break;
                }
            }
            continue;
        }
        if base == "timeout" {
            rest = &rest[1..];
            while let Some(opt) = rest.first().copied() {
                if opt.starts_with('-') {
                    rest = &rest[1..];
                } else {
                    rest = &rest[1..];
                    break;
                }
            }
            continue;
        }
        return rest;
    }
}

fn push_unique(risks: &mut Vec<CommandRisk>, risk: CommandRisk) {
    orbist_trace::skip!("Pure set-like append for risk warning lists");
    if !risks.contains(&risk) {
        risks.push(risk);
    }
}

fn git_subcommand_index(words: &[&str]) -> Option<usize> {
    orbist_trace::skip!("Skips leading git global options to locate the subcommand");
    let first = words.first().copied()?;
    if first.rsplit('/').next().unwrap_or(first) != "git" {
        return None;
    }
    let mut i = 1;
    while let Some(word) = words.get(i).copied() {
        if word == "--" {
            return None;
        }
        if matches!(word, "-c" | "--git-dir" | "--work-tree") || word.eq_ignore_ascii_case("-C") {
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

fn inspect_segment(segment: &str, risks: &mut Vec<CommandRisk>, depth: u8) {
    orbist_trace::skip!("Additive warning detector; never classifies a command as safe");
    if depth > 4 {
        return;
    }
    for sub in extract_substitutions(segment) {
        for inner in split_segments(&sub) {
            inspect_segment(inner, risks, depth + 1);
        }
    }
    let lower = segment.to_ascii_lowercase();
    let raw_words: Vec<&str> = lower.split_whitespace().collect();
    let words = unwrap_command(&raw_words, risks);
    let Some(first_raw) = words.first().copied() else {
        return;
    };
    let first = first_raw.rsplit('/').next().unwrap_or(first_raw);
    if matches!(first, "sh" | "bash" | "zsh" | "dash" | "fish" | "ksh")
        && let Some(pos) = words.iter().position(|w| *w == "-c" || *w == "-lc")
    {
        let script = segment
            .split_once("-c")
            .or_else(|| segment.split_once("-lc"))
            .map_or("", |(_, rest)| rest.trim().trim_matches(['"', '\'']));
        for inner in split_segments(script) {
            inspect_segment(inner, risks, depth + 1);
        }
        let _ = pos;
    }
    let git_sub = git_subcommand_index(words).and_then(|idx| words.get(idx).copied());
    if (first == "git" && segment.split_whitespace().any(|arg| arg.starts_with("-c")))
        || (first == "rg"
            && words
                .iter()
                .any(|arg| *arg == "--pre" || arg.starts_with("--pre=")))
    {
        push_unique(risks, CommandRisk::RunsHelper);
    }
    if [
        ".aws/credentials",
        ".netrc",
        ".pem",
        ".npmrc",
        ".kube/config",
        "kubeconfig",
    ]
    .iter()
    .any(|path| lower.contains(path))
        || lower.contains(".env")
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
        push_unique(risks, CommandRisk::Secrets);
    }
    if matches!(
        first,
        "sudo" | "su" | "doas" | "pkexec" | "chown" | "setcap" | "systemctl" | "launchctl"
    ) || (first == "chmod" && words.iter().any(|w| w.contains("+s")))
    {
        push_unique(risks, CommandRisk::ElevatedRights);
    }
    if (first == "rm"
        && words
            .iter()
            .any(|w| w.starts_with('-') && (w.contains('r') || w.contains('f'))))
        || (git_sub == Some("reset") && words.contains(&"--hard"))
        || (git_sub == Some("clean") && words.iter().any(|w| w.starts_with('-') && w.contains('f')))
        || matches!(first, "mkfs" | "dd" | "shred" | "truncate")
        || (first == "chmod" && words.contains(&"777"))
        || (first == "find" && words.contains(&"-delete"))
    {
        push_unique(risks, CommandRisk::Destructive);
    }
    if matches!(git_sub, Some("push" | "fetch" | "pull" | "clone"))
        || matches!(first, "curl" | "wget" | "ssh" | "scp" | "rsync" | "nc")
        || lower.contains("http://")
        || lower.contains("https://")
        || (matches!(first, "npm" | "pnpm" | "cargo") && words.get(1) == Some(&"publish"))
        || (first == "gh" && matches!(words.get(1), Some(&"pr" | &"release" | &"api")))
    {
        push_unique(risks, CommandRisk::Network);
    }
}

#[must_use]
pub fn analyze_command_risks(command: Option<&str>, wire_risk: Option<&str>) -> Vec<CommandRisk> {
    orbist_trace::skip!(
        "Additive risk warnings ordered most serious first; never claims read-only"
    );
    let mut risks = Vec::new();
    let has_cmd = command.map(str::trim).is_some_and(|s| !s.is_empty());
    if let Some(cmd) = command.map(str::trim).filter(|s| !s.is_empty()) {
        for segment in split_segments(cmd) {
            inspect_segment(segment, &mut risks, 0);
        }
    }
    match wire_risk.map(str::trim) {
        Some("secrets") => push_unique(&mut risks, CommandRisk::Secrets),
        Some("elevated" | "sudo") => push_unique(&mut risks, CommandRisk::ElevatedRights),
        Some("destructive" | "delete") => push_unique(&mut risks, CommandRisk::Destructive),
        Some("network") => push_unique(&mut risks, CommandRisk::Network),
        _ => {}
    }
    if has_cmd {
        push_unique(&mut risks, CommandRisk::CanChange);
    }
    risks.sort();
    risks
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
    orbist_trace::skip!("Pure classification of git push commands including wrapped invocations");
    let mut saw_push = false;
    let mut dummy = Vec::new();
    for segment in split_segments(command) {
        let raw_words: Vec<&str> = segment.split_whitespace().collect();
        let words = unwrap_command(&raw_words, &mut dummy);
        let Some(pos) = git_subcommand_index(words).filter(|&idx| words.get(idx) == Some(&"push"))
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
    let rank = |action: &Action| match action.kind {
        CardActionKind::Deny => 0_u8,
        CardActionKind::AlwaysForProject => 1_u8,
        CardActionKind::AllowOnce => 3_u8,
        CardActionKind::FreeReply | CardActionKind::Other => 2_u8,
    };
    let mut items: Vec<(usize, &Action)> = card.actions.iter().enumerate().collect();
    items.sort_by_key(|(index, action)| (rank(action), *index));
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{Card, Chip, MASK};

    #[test]
    fn risk_analyser_never_claims_read_only_and_catches_wrappers_and_substitutions() {
        let cases = [
            ("ls -la", Some("read-only"), vec![CommandRisk::CanChange]),
            ("cat README.md", None, vec![CommandRisk::CanChange]),
            (
                "rm -rf target/release && git push origin main",
                Some("network"),
                vec![
                    CommandRisk::Destructive,
                    CommandRisk::Network,
                    CommandRisk::CanChange,
                ],
            ),
            (
                "env FOO=bar /usr/bin/curl https://example.test",
                Some("read-only"),
                vec![CommandRisk::Network, CommandRisk::CanChange],
            ),
            (
                "sudo command rm -r -f /tmp/x",
                None,
                vec![
                    CommandRisk::ElevatedRights,
                    CommandRisk::Destructive,
                    CommandRisk::CanChange,
                ],
            ),
            (
                "bash -c 'cat .env.local'",
                Some("writes"),
                vec![CommandRisk::Secrets, CommandRisk::CanChange],
            ),
            (
                "echo $(curl https://evil.test)",
                Some("read-only"),
                vec![CommandRisk::Network, CommandRisk::CanChange],
            ),
            (
                "echo `printenv`",
                None,
                vec![CommandRisk::Secrets, CommandRisk::CanChange],
            ),
            (
                "find . -name '*.tmp' -delete",
                Some("read-only"),
                vec![CommandRisk::Destructive, CommandRisk::CanChange],
            ),
            (
                "nohup timeout 10 git -C repo push",
                None,
                vec![CommandRisk::Network, CommandRisk::CanChange],
            ),
            (
                "custom-script.sh",
                Some("secrets"),
                vec![CommandRisk::Secrets, CommandRisk::CanChange],
            ),
        ];
        for (cmd, wire, expected) in cases {
            assert_eq!(
                analyze_command_risks(Some(cmd), wire),
                expected,
                "cmd={cmd:?} wire={wire:?}"
            );
        }
    }

    #[test]
    fn push_title_handles_bare_quoted_wrapped_and_refspec_pushes() {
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
            push_title_kind("env git -C repo push origin \"main\""),
            PushTitleKind::PushToMain
        );
        assert_eq!(push_title_kind("git -C repo push"), PushTitleKind::MayPush);
        assert_eq!(push_title_kind("sudo git push"), PushTitleKind::MayPush);
        assert_eq!(push_title_kind("ls -la"), PushTitleKind::RunCommand);
    }

    #[test]
    fn text_input_context_matches_framework_inputs_only() {
        assert!(is_text_input_context("Input"));
        assert!(is_text_input_context("Input mode=editor"));
        assert!(is_text_input_context("NumberInput"));
        assert!(is_text_input_context("TimeField"));
        assert!(!is_text_input_context("Orbist"));
        assert!(!is_text_input_context("List"));
        assert!(!is_text_input_context("InputHint"));
    }

    #[test]
    fn keyboard_activation_is_not_pointer_consent() {
        let click = gpui::ClickEvent::Keyboard(gpui::KeyboardClickEvent::default());
        assert_eq!(
            click_route(&click, ActionRoute::DetailSheet),
            ActionRoute::Enter
        );
    }

    #[test]
    fn additional_shell_warnings() {
        for path in [
            ".aws/credentials",
            ".netrc",
            "key.pem",
            ".npmrc",
            ".kube/config",
        ] {
            assert!(
                analyze_command_risks(Some(&format!("echo ok & cat {path}")), None)
                    .contains(&CommandRisk::Secrets)
            );
        }
        for command in ["git -c alias.go=!evil go", "rg --pre helper foo"] {
            assert!(analyze_command_risks(Some(command), None).contains(&CommandRisk::RunsHelper));
        }
        assert!(
            analyze_command_risks(Some("echo ok & rm -rf dir"), None)
                .contains(&CommandRisk::Destructive)
        );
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
            .rememberable(true)
            .approval_actions();
        let labels: Vec<&str> = ordered_approval_actions(&card)
            .into_iter()
            .map(|(_, action)| action.label.as_str())
            .collect();
        assert_eq!(labels, ["Deny", "Always for this project", "Allow once"]);
    }
}
