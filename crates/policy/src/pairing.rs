pub const MAX_PAIRING_FRAME_BYTES: usize = 16 * 1024;
pub const MAX_PAIRING_TAG_BYTES: usize = 64;
pub const MAX_DISCOVERED: usize = 64;
pub const DISCOVERED_TTL_MS: u64 = 120_000;
pub const PAIRING_CONCURRENT: usize = 4;
pub const PAIRING_MAX_ATTEMPTS: usize = 32;

const NODE_KEY_LEN: usize = 43;
const LAN_CODE_V4_LEN: usize = 30;
const LAN_CODE_V6_LEN: usize = 46;

#[must_use]
const fn base64url_value(byte: u8) -> Option<u8> {
    orbist_trace::skip!("Pure base64url character lookup with no side effects");
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

#[must_use]
fn is_canonical_base64url(bytes: &[u8], expected_len: usize, pad_mask: u8) -> bool {
    orbist_trace::skip!("Pure base64url canonical encoding check with no side effects");
    if bytes.len() != expected_len {
        return false;
    }
    let Some((&last, prefix)) = bytes.split_last() else {
        return false;
    };
    let mut index = 0;
    while index < prefix.len() {
        if base64url_value(prefix[index]).is_none() {
            return false;
        }
        index += 1;
    }
    base64url_value(last).is_some_and(|value| value & pad_mask == 0)
}

#[must_use]
pub fn is_valid_node_key(raw: &str) -> bool {
    orbist_trace::skip!("Pure node key syntax validation without tracing key material");
    is_canonical_base64url(raw.as_bytes(), NODE_KEY_LEN, 0x03)
}

#[must_use]
pub fn is_valid_lan_code_format(raw: &str) -> bool {
    orbist_trace::skip!("Pure LAN pairing code format check without tracing secret code");
    let Some(payload) = raw.strip_prefix("L.") else {
        return false;
    };
    let bytes = payload.as_bytes();
    is_canonical_base64url(bytes, LAN_CODE_V4_LEN, 0x0f)
        || is_canonical_base64url(bytes, LAN_CODE_V6_LEN, 0x0f)
}

#[must_use]
pub fn display_join_code(raw: &str) -> String {
    orbist_trace::skip!("Pure display formatting without tracing the secret pairing code");
    let Some(payload) = raw.strip_prefix("L.") else {
        return group_fingerprint(raw, raw.len());
    };
    let grouped = group_fingerprint(payload, payload.len());
    if grouped.is_empty() {
        "L.".to_owned()
    } else {
        format!("L.{grouped}")
    }
}

#[must_use]
pub fn normalize_join_code(raw: &str) -> String {
    orbist_trace::skip!("Pure whitespace stripping without tracing the secret pairing code");
    let trimmed = raw.trim();
    if let Some(payload) = trimmed.strip_prefix("L.") {
        let mut out = String::with_capacity(trimmed.len());
        out.push_str("L.");
        for ch in payload.chars() {
            if !ch.is_ascii_whitespace() {
                out.push(ch);
            }
        }
        out
    } else {
        trimmed.to_owned()
    }
}

#[must_use]
pub fn group_fingerprint(raw: &str, prefix_len: usize) -> String {
    orbist_trace::skip!("Pure fingerprint grouping helper with no side effects");
    let prefix: String = raw.chars().take(prefix_len).collect();
    let mut grouped = String::with_capacity(prefix.len() + prefix.len() / 4);
    for (index, ch) in prefix.chars().enumerate() {
        if index > 0 && index % 4 == 0 {
            grouped.push(' ');
        }
        grouped.push(ch);
    }
    grouped
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AuthorizeInput {
    pub now_ms: u64,
    pub expires_at_ms: u64,
    pub attempts_used: usize,
    pub max_attempts: usize,
    pub used: bool,
    pub pinned: bool,
    pub pin_matches: bool,
    pub proof_valid: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthorizeDecision {
    Accept,
    AlreadyUsed,
    Expired,
    TooManyAttempts,
    PinMismatch,
    InvalidProof,
}

#[must_use]
pub const fn decide_pairing_attempt(input: AuthorizeInput) -> AuthorizeDecision {
    orbist_trace::skip!("Pure pairing admission policy; callers trace the decision");
    if input.used {
        return AuthorizeDecision::AlreadyUsed;
    }
    if input.now_ms >= input.expires_at_ms {
        return AuthorizeDecision::Expired;
    }
    if input.attempts_used >= input.max_attempts {
        return AuthorizeDecision::TooManyAttempts;
    }
    if input.pinned && !input.pin_matches {
        return AuthorizeDecision::PinMismatch;
    }
    if !input.proof_valid {
        return AuthorizeDecision::InvalidProof;
    }
    AuthorizeDecision::Accept
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiscoverySelectionError {
    ConfirmFingerprint,
}

pub fn choose_discovered_index(
    fingerprints: &[&str],
    selected: Option<&str>,
) -> Result<Option<usize>, DiscoverySelectionError> {
    orbist_trace::skip!("Pure fingerprint selection check; callers record the outcome");
    if let Some(key) = selected {
        if key.is_empty() {
            return Err(DiscoverySelectionError::ConfirmFingerprint);
        }
        return fingerprints
            .iter()
            .position(|fp| *fp == key)
            .map(Some)
            .ok_or(DiscoverySelectionError::ConfirmFingerprint);
    }
    if fingerprints.is_empty() {
        return Ok(None);
    }
    Err(DiscoverySelectionError::ConfirmFingerprint)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiscoveryAdmission {
    Replace,
    Insert,
    EvictOldest,
}

#[must_use]
pub const fn is_discovery_expired(seen_at_ms: u64, now_ms: u64, ttl_ms: u64) -> bool {
    orbist_trace::skip!("Pure discovery expiry check with no side effects");
    now_ms.saturating_sub(seen_at_ms) >= ttl_ms
}

#[must_use]
pub const fn decide_discovery_admission(
    same_id_exists: bool,
    live_count: usize,
    max_entries: usize,
) -> DiscoveryAdmission {
    orbist_trace::skip!("Pure discovery table admission policy; callers record admission");
    if same_id_exists {
        DiscoveryAdmission::Replace
    } else if live_count < max_entries {
        DiscoveryAdmission::Insert
    } else {
        DiscoveryAdmission::EvictOldest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_key_requires_exact_canonical_base64url() {
        let valid = "A".repeat(43);
        assert!(is_valid_node_key(&valid));
        assert!(is_valid_node_key(
            "8EFWkwRUSVi7RgBFS1yFCW4IYc7WecS4kVEHjiuVShA"
        ));
        assert!(!is_valid_node_key(&"B".repeat(43)));
        assert!(!is_valid_node_key(&format!(" {valid}")));
        assert!(!is_valid_node_key(&format!("{valid}=")));
        assert!(!is_valid_node_key(&valid[..42]));
        assert!(!is_valid_node_key("builder.local"));
        assert!(!is_valid_node_key("orbist-1234._orbist._tcp.local."));
    }

    #[test]
    fn lan_code_format_requires_exact_v4_or_v6_canonical_encoding() {
        let v4 = format!("L.{}", "A".repeat(30));
        let v6 = format!("L.{}", "A".repeat(46));
        assert!(is_valid_lan_code_format(&v4));
        assert!(is_valid_lan_code_format(&v6));
        assert!(!is_valid_lan_code_format(&format!("L.{}", "B".repeat(30))));
        assert!(!is_valid_lan_code_format(&format!("L.{}", "B".repeat(46))));
        assert!(!is_valid_lan_code_format(&format!("L.{}", "A".repeat(29))));
        assert!(!is_valid_lan_code_format(&format!("L.{}", "A".repeat(31))));
        assert!(!is_valid_lan_code_format(&"A".repeat(30)));
        assert!(!is_valid_lan_code_format("L.not-a-code"));
    }

    #[test]
    fn group_fingerprint_splits_into_fours() {
        assert_eq!(
            group_fingerprint("8EFWkwRUSVi7RgBFS1yFCW4IYc7WecS4kVEHjiuVShA", 12),
            "8EFW kwRU SVi7"
        );
        assert_eq!(group_fingerprint("ABCDEF", 6), "ABCD EF");
        assert_eq!(group_fingerprint("ABCD", 4), "ABCD");
        assert_eq!(group_fingerprint("", 12), "");
    }

    #[test]
    fn decide_pairing_attempt_enforces_single_use_expiry_attempts_pin_and_proof() {
        let ok = AuthorizeInput {
            now_ms: 10,
            expires_at_ms: 20,
            attempts_used: 0,
            max_attempts: PAIRING_MAX_ATTEMPTS,
            used: false,
            pinned: true,
            pin_matches: true,
            proof_valid: true,
        };
        assert_eq!(decide_pairing_attempt(ok), AuthorizeDecision::Accept);
        assert_eq!(
            decide_pairing_attempt(AuthorizeInput { used: true, ..ok }),
            AuthorizeDecision::AlreadyUsed
        );
        assert_eq!(
            decide_pairing_attempt(AuthorizeInput { now_ms: 20, ..ok }),
            AuthorizeDecision::Expired
        );
        assert_eq!(
            decide_pairing_attempt(AuthorizeInput {
                attempts_used: PAIRING_MAX_ATTEMPTS,
                ..ok
            }),
            AuthorizeDecision::TooManyAttempts
        );
        assert_eq!(
            decide_pairing_attempt(AuthorizeInput {
                pin_matches: false,
                ..ok
            }),
            AuthorizeDecision::PinMismatch
        );
        assert_eq!(
            decide_pairing_attempt(AuthorizeInput {
                proof_valid: false,
                ..ok
            }),
            AuthorizeDecision::InvalidProof
        );
        assert_eq!(
            decide_pairing_attempt(AuthorizeInput {
                pinned: false,
                pin_matches: false,
                ..ok
            }),
            AuthorizeDecision::Accept
        );
    }

    #[test]
    fn choose_discovered_index_survives_reorder_and_refuses_ambiguity() {
        let a = "key-aaaaaaaa";
        let b = "key-bbbbbbbb";
        assert_eq!(choose_discovered_index(&[], None), Ok(None));
        assert_eq!(
            choose_discovered_index(&[], Some(b)),
            Err(DiscoverySelectionError::ConfirmFingerprint)
        );
        assert_eq!(
            choose_discovered_index(&[a], None),
            Err(DiscoverySelectionError::ConfirmFingerprint)
        );
        assert_eq!(
            choose_discovered_index(&[a, b], None),
            Err(DiscoverySelectionError::ConfirmFingerprint)
        );
        assert_eq!(choose_discovered_index(&[a, b], Some(b)), Ok(Some(1)));
        assert_eq!(choose_discovered_index(&[b, a], Some(b)), Ok(Some(0)));
        assert_eq!(
            choose_discovered_index(&[a, b], Some("")),
            Err(DiscoverySelectionError::ConfirmFingerprint)
        );
        assert_eq!(
            choose_discovered_index(&["key-cccccccc"], Some(b)),
            Err(DiscoverySelectionError::ConfirmFingerprint)
        );
    }

    #[test]
    fn join_code_display_and_normalize_handle_spaces() {
        let raw = format!("L.{}", "A".repeat(30));
        let shown = display_join_code(&raw);
        assert!(shown.starts_with("L.AAAA "));
        assert_eq!(normalize_join_code(&shown), raw);
        assert_eq!(normalize_join_code(&format!("  {shown}  ")), raw);
        assert_eq!(normalize_join_code("opaque-token"), "opaque-token");
    }

    #[test]
    fn discovery_admission_and_expiry_bounds() {
        assert!(is_discovery_expired(
            100,
            100 + DISCOVERED_TTL_MS,
            DISCOVERED_TTL_MS
        ));
        assert!(!is_discovery_expired(
            100,
            99 + DISCOVERED_TTL_MS,
            DISCOVERED_TTL_MS
        ));
        assert_eq!(
            decide_discovery_admission(true, MAX_DISCOVERED, MAX_DISCOVERED),
            DiscoveryAdmission::Replace
        );
        assert_eq!(
            decide_discovery_admission(false, MAX_DISCOVERED - 1, MAX_DISCOVERED),
            DiscoveryAdmission::Insert
        );
        assert_eq!(
            decide_discovery_admission(false, MAX_DISCOVERED, MAX_DISCOVERED),
            DiscoveryAdmission::EvictOldest
        );
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    fn base64url_value__alphabet() {
        let byte: u8 = kani::any();
        let decoded = base64url_value(byte);
        assert_eq!(
            decoded.is_some(),
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
        );
        if let Some(value) = decoded {
            assert!(value < 64);
        }
    }

    #[kani::proof]
    #[kani::unwind(16)]
    fn display_join_code__round_trip() {
        let code = if kani::any() { "L.ABCDE" } else { "L.ABC" };
        let shown = display_join_code(code);
        assert_eq!(normalize_join_code(&shown), code);
    }

    #[kani::proof]
    #[kani::unwind(16)]
    fn normalize_join_code__separators() {
        let code = if kani::any() { " L.A B " } else { "L.A\tB" };
        assert_eq!(normalize_join_code(code), "L.AB");
    }

    #[kani::proof]
    #[kani::unwind(16)]
    fn group_fingerprint__prefix() {
        let short: bool = kani::any();
        let shown = group_fingerprint("ABCDE", if short { 4 } else { 5 });
        assert_eq!(shown, if short { "ABCD" } else { "ABCD E" });
    }

    #[kani::proof]
    fn is_discovery_expired__deadline() {
        let seen: u64 = kani::any();
        let now: u64 = kani::any();
        let ttl: u64 = kani::any();
        let expired = is_discovery_expired(seen, now, ttl);
        assert_eq!(
            expired,
            ttl == 0 || seen.checked_add(ttl).is_some_and(|end| now >= end)
        );
    }

    #[kani::proof]
    fn decide_discovery_admission__cap() {
        let exists = kani::any();
        let count = kani::any();
        let cap = kani::any();
        let decision = decide_discovery_admission(exists, count, cap);
        assert_eq!(decision == DiscoveryAdmission::Replace, exists);
        assert_eq!(
            decision == DiscoveryAdmission::EvictOldest,
            !exists && count >= cap
        );
        assert_eq!(
            decision == DiscoveryAdmission::Insert,
            !exists && count < cap
        );
    }

    #[kani::proof]
    #[kani::unwind(48)]
    fn is_canonical_base64url__node_padding() {
        orbist_trace::skip!("Kani proof harness; never executed at runtime");
        let mut bytes = [b'A'; NODE_KEY_LEN];
        let last: u8 = kani::any();
        bytes[NODE_KEY_LEN - 1] = last;
        let accepted = is_canonical_base64url(&bytes, NODE_KEY_LEN, 0x03);
        let expected = base64url_value(last).is_some_and(|v| v & 0x03 == 0);
        assert_eq!(accepted, expected);
    }

    #[kani::proof]
    #[kani::unwind(48)]
    fn is_valid_node_key__other_lengths() {
        orbist_trace::skip!("Kani proof harness; never executed at runtime");
        let len: usize = kani::any();
        kani::assume(len <= 46 && len != NODE_KEY_LEN);
        let buf = [b'A'; 46];
        kani::cover!(len == NODE_KEY_LEN - 1);
        assert!(!is_valid_node_key(
            std::str::from_utf8(&buf[..len]).unwrap()
        ));
    }

    #[kani::proof]
    #[kani::unwind(52)]
    fn is_valid_lan_code_format__v4_v6_padding() {
        orbist_trace::skip!("Kani proof harness; never executed at runtime");
        let is_v6: bool = kani::any();
        let last: u8 = kani::any();
        let len = if is_v6 {
            LAN_CODE_V6_LEN
        } else {
            LAN_CODE_V4_LEN
        };
        kani::assume(last.is_ascii());
        kani::cover!(is_v6 && last == b'A');
        kani::cover!(!is_v6 && last == b'B');
        let mut buf = [b'A'; LAN_CODE_V6_LEN + 2];
        buf[0] = b'L';
        buf[1] = b'.';
        buf[len + 1] = last;
        let accepted = is_valid_lan_code_format(std::str::from_utf8(&buf[..len + 2]).unwrap());
        let expected = base64url_value(last).is_some_and(|v| v & 0x0f == 0);
        assert_eq!(accepted, expected);
    }

    #[kani::proof]
    fn decide_pairing_attempt__all_guards() {
        orbist_trace::skip!("Kani proof harness; never executed at runtime");
        let input = AuthorizeInput {
            now_ms: kani::any(),
            expires_at_ms: kani::any(),
            attempts_used: kani::any(),
            max_attempts: kani::any(),
            used: kani::any(),
            pinned: kani::any(),
            pin_matches: kani::any(),
            proof_valid: kani::any(),
        };
        let decision = decide_pairing_attempt(input);
        let may_accept = !input.used
            && input.now_ms < input.expires_at_ms
            && input.attempts_used < input.max_attempts
            && (!input.pinned || input.pin_matches)
            && input.proof_valid;
        assert_eq!(decision == AuthorizeDecision::Accept, may_accept);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn choose_discovered_index__exact_match() {
        orbist_trace::skip!("Kani proof harness; never executed at runtime");
        let choices = ["k0", "k1", "k2"];
        let len: usize = kani::any();
        kani::assume(len <= 3);
        let a: usize = kani::any();
        let b: usize = kani::any();
        let c: usize = kani::any();
        kani::assume(a < 3 && b < 3 && c < 3);
        let list = [choices[a], choices[b], choices[c]];
        let sel_idx: usize = kani::any();
        kani::assume(sel_idx <= 4);
        let selected = match sel_idx {
            0 => Some("k0"),
            1 => Some("k1"),
            2 => Some("k2"),
            3 => Some(""),
            _ => None,
        };
        let result = choose_discovered_index(&list[..len], selected);
        kani::cover!(result == Ok(Some(2)));
        match (selected, result) {
            (None, Ok(None)) => assert_eq!(len, 0),
            (Some(key), Ok(Some(idx))) => {
                assert!(!key.is_empty());
                assert!(idx < len);
                assert_eq!(list[idx], key);
            }
            (_, Err(DiscoverySelectionError::ConfirmFingerprint)) => {
                if let Some(key) = selected {
                    if !key.is_empty() {
                        for item in &list[..len] {
                            assert_ne!(*item, key);
                        }
                    }
                } else {
                    assert!(len > 0);
                }
            }
            _ => panic!("unexpected selection outcome"),
        }
    }
}
