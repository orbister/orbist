use orbist_fleet::{Durable, ReplicaError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::pools::set_account_metric;
use crate::journal;

const CLAUDE_POLLING_KEY: &str = "policy/claude-usage-polling";
const AGY_IDENTITY_PREFIX: &str = "identity-state/";
pub const CLAUDE_POLL_INTERVALS: [u64; 4] = [60, 300, 900, 1800];
pub const DEFAULT_CLAUDE_POLL_SECONDS: u64 = 120;
const MIN_CLAUDE_POLL_SECONDS: u64 = 60;
const MAX_CLAUDE_POLL_SECONDS: u64 = 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountOrigin {
    #[default]
    Saved,
    Native,
}

#[must_use]
pub fn account_origin(identity: &str) -> AccountOrigin {
    orbist_trace::skip!("Pure classification of saved vs native system account identities");
    if matches!(
        identity,
        "system-codex" | "system-claude" | "system-antigravity"
    ) {
        AccountOrigin::Native
    } else {
        AccountOrigin::Saved
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaudePollingPolicy {
    pub enabled: bool,
    pub interval_seconds: u64,
}

impl Default for ClaudePollingPolicy {
    fn default() -> Self {
        orbist_trace::skip!("Pure default polling preference");
        Self {
            enabled: true,
            interval_seconds: DEFAULT_CLAUDE_POLL_SECONDS,
        }
    }
}

#[must_use]
pub fn clamp_claude_interval(seconds: u64) -> u64 {
    orbist_trace::skip!("Pure bounds check for Claude usage polling interval");
    if seconds == 0 {
        DEFAULT_CLAUDE_POLL_SECONDS
    } else {
        seconds.clamp(MIN_CLAUDE_POLL_SECONDS, MAX_CLAUDE_POLL_SECONDS)
    }
}

#[must_use]
pub fn may_fetch_claude_usage(offline: bool, policy: ClaudePollingPolicy) -> bool {
    orbist_trace::skip!("Pure offline (#273) and consent gate for Claude usage checks");
    !offline && policy.enabled
}

#[must_use]
pub fn should_poll_claude(offline: bool, policy: ClaudePollingPolicy, elapsed_ms: u64) -> bool {
    orbist_trace::skip!("Pure schedule and consent gate for background Claude usage polling");
    if !may_fetch_claude_usage(offline, policy) {
        return false;
    }
    let interval_ms = clamp_claude_interval(policy.interval_seconds).saturating_mul(1000);
    elapsed_ms >= interval_ms
}

pub fn claude_polling_policy(journal: &impl Durable) -> Result<ClaudePollingPolicy, ReplicaError> {
    orbist_trace::skip!("Read persisted Claude usage polling preference");
    let mut policy: ClaudePollingPolicy =
        journal::read(journal, CLAUDE_POLLING_KEY)?.unwrap_or_default();
    policy.interval_seconds = clamp_claude_interval(policy.interval_seconds);
    Ok(policy)
}

pub fn set_claude_polling_policy(
    journal: &mut impl Durable,
    policy: ClaudePollingPolicy,
) -> Result<ClaudePollingPolicy, ReplicaError> {
    let normalized = ClaudePollingPolicy {
        enabled: policy.enabled,
        interval_seconds: clamp_claude_interval(policy.interval_seconds),
    };
    journal.record(&[journal::put(CLAUDE_POLLING_KEY.to_owned(), &normalized)?])?;
    orbist_trace::event!(
        "account.claude_polling_updated",
        "enabled": normalized.enabled,
        "interval_seconds": normalized.interval_seconds
    );
    Ok(normalized)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityCheck {
    Unverified,
    Matches,
    Changed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AntigravityIdentityState {
    #[serde(default)]
    pub auth_method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_digest: Option<String>,
    #[serde(default)]
    pub changed: bool,
}

#[must_use]
pub fn antigravity_auth_method(origin: AccountOrigin, configured: Option<&str>) -> &'static str {
    orbist_trace::skip!("Pure display method selector for Antigravity accounts");
    match configured.map(str::trim) {
        Some("oauth_personal") => "oauth_personal",
        Some("oauth_business") => "oauth_business",
        Some("api_key") => "api_key",
        Some("agent_platform") => "agent_platform",
        Some("system_cli") => "system_cli",
        Some("file_token") => "file_token",
        _ if origin == AccountOrigin::Native => "system_cli",
        _ => "file_token",
    }
}

#[must_use]
pub fn identity_digest(raw: &str) -> Option<String> {
    orbist_trace::skip!("Hashes private account identity to a short non-secret digest");
    let normalized = raw.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return None;
    }
    let bytes = Sha256::digest(normalized.as_bytes());
    let mut out = String::with_capacity(16);
    for byte in &bytes[..8] {
        use std::fmt::Write as _;
        write!(out, "{byte:02x}").ok();
    }
    Some(out)
}

#[must_use]
pub fn check_identity_change(expected: Option<&str>, observed: Option<&str>) -> IdentityCheck {
    orbist_trace::skip!("Pure comparison of expected and observed native identity digests");
    match (expected.map(str::trim), observed.map(str::trim)) {
        (Some(exp), Some(obs)) if !exp.is_empty() && !obs.is_empty() => {
            if exp == obs {
                IdentityCheck::Matches
            } else {
                IdentityCheck::Changed
            }
        }
        _ => IdentityCheck::Unverified,
    }
}

pub fn antigravity_identity_state(
    journal: &impl Durable,
    account: &str,
) -> Result<AntigravityIdentityState, ReplicaError> {
    orbist_trace::skip!("Read persisted non-secret Antigravity identity state");
    Ok(journal::read(journal, &format!("{AGY_IDENTITY_PREFIX}{account}"))?.unwrap_or_default())
}

pub fn record_antigravity_identity(
    journal: &mut impl Durable,
    account: &str,
    observed_digest: &str,
) -> Result<IdentityCheck, ReplicaError> {
    let observed = observed_digest.trim();
    if observed.is_empty() {
        return Ok(IdentityCheck::Unverified);
    }
    let mut state = antigravity_identity_state(journal, account)?;
    if state.auth_method.is_empty() {
        state.auth_method = antigravity_auth_method(account_origin(account), None).to_owned();
    }
    let check = check_identity_change(state.expected_digest.as_deref(), Some(observed));
    match check {
        IdentityCheck::Unverified => {
            state.expected_digest = Some(observed.to_owned());
            state.observed_digest = Some(observed.to_owned());
            state.changed = false;
            journal.record(&[journal::put(
                format!("{AGY_IDENTITY_PREFIX}{account}"),
                &state,
            )?])?;
            orbist_trace::event!("account.identity_recorded", "provider": "antigravity");
        }
        IdentityCheck::Matches => {
            if state.observed_digest.as_deref() != Some(observed) || state.changed {
                state.observed_digest = Some(observed.to_owned());
                state.changed = false;
                journal.record(&[journal::put(
                    format!("{AGY_IDENTITY_PREFIX}{account}"),
                    &state,
                )?])?;
            }
        }
        IdentityCheck::Changed => {
            state.observed_digest = Some(observed.to_owned());
            state.changed = true;
            journal.record(&[journal::put(
                format!("{AGY_IDENTITY_PREFIX}{account}"),
                &state,
            )?])?;
            set_account_metric(journal, account, "identity_changed", "true")?;
            orbist_trace::event!("account.identity_changed", "provider": "antigravity");
        }
    }
    Ok(check)
}

pub fn accept_antigravity_identity(
    journal: &mut impl Durable,
    account: &str,
) -> Result<bool, ReplicaError> {
    let mut state = antigravity_identity_state(journal, account)?;
    let Some(observed) = state.observed_digest.clone().filter(|s| !s.is_empty()) else {
        return Ok(false);
    };
    state.expected_digest = Some(observed);
    state.changed = false;
    journal.record(&[journal::put(
        format!("{AGY_IDENTITY_PREFIX}{account}"),
        &state,
    )?])?;
    set_account_metric(journal, account, "identity_changed", "false")?;
    orbist_trace::event!("account.identity_accepted", "provider": "antigravity");
    Ok(true)
}

pub fn clear_antigravity_identity_change(
    journal: &mut impl Durable,
    account: &str,
) -> Result<(), ReplicaError> {
    let mut state = antigravity_identity_state(journal, account)?;
    if state.changed || state.expected_digest.is_some() {
        state.expected_digest = None;
        state.observed_digest = None;
        state.changed = false;
        journal.record(&[journal::put(
            format!("{AGY_IDENTITY_PREFIX}{account}"),
            &state,
        )?])?;
    }
    set_account_metric(journal, account, "identity_changed", "false")?;
    orbist_trace::event!("account.identity_reset", "provider": "antigravity");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_always_blocks_claude_polling_even_when_enabled() {
        let policy = ClaudePollingPolicy {
            enabled: true,
            interval_seconds: 60,
        };
        assert!(!may_fetch_claude_usage(true, policy));
        assert!(!should_poll_claude(true, policy, 600_000));
        assert!(may_fetch_claude_usage(false, policy));
        assert!(!should_poll_claude(false, policy, 59_999));
        assert!(should_poll_claude(false, policy, 60_000));
    }

    #[test]
    fn disabled_consent_blocks_claude_usage_checks() {
        let policy = ClaudePollingPolicy {
            enabled: false,
            interval_seconds: 60,
        };
        assert!(!may_fetch_claude_usage(false, policy));
        assert!(!should_poll_claude(false, policy, 9_000_000));
    }

    #[test]
    fn identity_check_distinguishes_unverified_match_and_change() {
        assert_eq!(
            check_identity_change(None, Some("abc")),
            IdentityCheck::Unverified
        );
        assert_eq!(
            check_identity_change(Some("abc"), None),
            IdentityCheck::Unverified
        );
        assert_eq!(
            check_identity_change(Some("abc"), Some("abc")),
            IdentityCheck::Matches
        );
        assert_eq!(
            check_identity_change(Some("abc"), Some("def")),
            IdentityCheck::Changed
        );
        assert_eq!(
            identity_digest("  User@Example.COM "),
            identity_digest("user@example.com")
        );
        assert_ne!(
            identity_digest("a@example.com"),
            identity_digest("b@example.com")
        );
        assert_eq!(identity_digest("   "), None);
    }

    #[test]
    fn origin_and_auth_method_defaults_are_explicit() {
        assert_eq!(account_origin("system-codex"), AccountOrigin::Native);
        assert_eq!(account_origin("system-claude"), AccountOrigin::Native);
        assert_eq!(account_origin("codex-1"), AccountOrigin::Saved);
        assert_eq!(
            antigravity_auth_method(AccountOrigin::Saved, None),
            "file_token"
        );
        assert_eq!(
            antigravity_auth_method(AccountOrigin::Native, None),
            "system_cli"
        );
        assert_eq!(
            antigravity_auth_method(AccountOrigin::Saved, Some("oauth_business")),
            "oauth_business"
        );
    }

    #[test]
    fn claude_interval_clamps_into_safe_bounds() {
        assert_eq!(clamp_claude_interval(0), DEFAULT_CLAUDE_POLL_SECONDS);
        assert_eq!(clamp_claude_interval(5), MIN_CLAUDE_POLL_SECONDS);
        assert_eq!(clamp_claude_interval(300), 300);
        assert_eq!(clamp_claude_interval(99_999), MAX_CLAUDE_POLL_SECONDS);
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    fn kani_offline_or_disabled_blocks_claude_polling() {
        orbist_trace::skip!("Bounded consent proof");
        let offline: bool = kani::any();
        let enabled: bool = kani::any();
        let interval_seconds: u64 = kani::any();
        let elapsed_ms: u64 = kani::any();
        let policy = ClaudePollingPolicy {
            enabled,
            interval_seconds,
        };
        if offline || !enabled {
            assert!(!may_fetch_claude_usage(offline, policy));
            assert!(!should_poll_claude(offline, policy, elapsed_ms));
        }
    }

    #[kani::proof]
    fn kani_claude_interval_is_always_bounded() {
        orbist_trace::skip!("Bounded interval proof");
        let raw: u64 = kani::any();
        let clamped = clamp_claude_interval(raw);
        assert!(clamped >= MIN_CLAUDE_POLL_SECONDS);
        assert!(clamped <= MAX_CLAUDE_POLL_SECONDS);
    }

    #[kani::proof]
    fn kani_identity_change_is_never_matched_when_different() {
        orbist_trace::skip!("Bounded identity comparison proof");
        let a: u8 = kani::any();
        let b: u8 = kani::any();
        let expected = if a == 0 { "aa" } else { "bb" };
        let observed = if b == 0 { "aa" } else { "bb" };
        let check = check_identity_change(Some(expected), Some(observed));
        if expected == observed {
            assert_eq!(check, IdentityCheck::Matches);
        } else {
            assert_eq!(check, IdentityCheck::Changed);
        }
    }
}
