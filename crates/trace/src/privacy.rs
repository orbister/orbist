use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

static KNOWN: std::sync::OnceLock<fn(&str) -> bool> = std::sync::OnceLock::new();

pub fn register_secret_check(check: fn(&str) -> bool) {
    KNOWN.set(check).ok();
}

fn sensitive(s: &str) -> bool {
    KNOWN.get().is_some_and(|check| check(s)) || matches(Pattern::Secret, s)
}

const REDACTED: &str = "[redacted]";
static KEY: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)password|passwd|passphrase|secret|credential|authorization|cookie|private.?key|api.?key|access.?key|signing.?key|token$|^key$|^auth$|^env(ironment)?$|^headers$|^pwd$|^bearer$|^signature$",
    )
});
static SECRET: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
    Regex::new(
        r#"(?ix)
    -----BEGIN[^\n]*PRIVATE\s+KEY
    | [a-z][a-z0-9+.-]*://[^\s]*(@|\?)
    | \b(?:bearer|basic)\s+\S+
    | \b(?:sk-|rk-|gh[pousr]_|github_pat_|glpat-|xox[baprs]-|AIza|AKIA|ASIA|npm_|hf_|ya29\.)[a-z0-9_-]{4,}
    | \beyJ[\w-]+\.[\w-]+\.[\w-]+
    # Match sensitive key[:=]value pairs, CLI flags, prose secrets, and shell env assignments
    # without redacting ordinary prose ("the key idea") or short math assignments ("set N = 3").
    | (?:auth(?:orization)?|password|passwd|passphrase|pwd|secret|credential|token|cookie|key|signature)["']?\s*[:=]
    | (?:^|\s)--?[\w-]*(?:auth(?:orization)?|password|passwd|passphrase|pwd|secret|credential|token|cookie|key|signature)\s+\S
    | (?:password|passwd|passphrase|secret|token|credential)\s+\S
    | \b(?-i:[A-Z][A-Z0-9]{2,})\s*=
    | \bexport\s+(?-i:[A-Z_][A-Z_0-9]*)=
    | \b(?-i:[A-Z][A-Z0-9]*_[A-Z0-9_]+)=
    "#,
    )
});

#[derive(Clone, Copy)]
enum Pattern {
    Key,
    Secret,
}

fn matches(pattern: Pattern, s: &str) -> bool {
    let pattern = match pattern {
        Pattern::Key => &KEY,
        Pattern::Secret => &SECRET,
    };
    pattern.as_ref().map_or(true, |re| re.is_match(s))
}

pub fn text(s: &str) -> &str {
    if s.len() > 8192 {
        "[truncated]"
    } else if sensitive(s) {
        REDACTED
    } else {
        s
    }
}

pub fn scrub(fields: &mut Value) {
    if !fields.is_object() || !visit(fields, 0, &mut 32768) {
        *fields = json!({"truncated":true});
    }
}

fn charge(budget: &mut usize, bytes: usize) -> bool {
    let Some(left) = budget.checked_sub(bytes) else {
        return false;
    };
    *budget = left;
    true
}

fn visit(value: &mut Value, depth: usize, budget: &mut usize) -> bool {
    if depth > 12 || !charge(budget, 32) {
        return false;
    }
    match value {
        Value::String(s) => {
            if sensitive(s) {
                REDACTED.clone_into(s);
            } else if s.len() > 8192 {
                let original = s.len();
                s.truncate(s.floor_char_boundary(8150));
                *s = format!("{s}… [truncated from {original} bytes]");
            }
            charge(budget, s.len())
        }
        Value::Array(values) => values.iter_mut().all(|v| visit(v, depth + 1, budget)),
        Value::Object(map) => {
            map.retain(|key, _| key.len() <= 256 && text(key) == key);
            map.iter_mut().all(|(key, v)| {
                if !charge(budget, key.len()) {
                    return false;
                }
                if matches(Pattern::Key, key) {
                    *v = Value::from(REDACTED);
                }
                visit(v, depth + 1, budget)
            })
        }
        _ => true,
    }
}

#[test]
fn credentials() {
    let mut fields = json!({
        "nested":[{"apiKey":"planted", "refresh_token":"planted", "env":{"A":"planted"}}],
        "ghp_planted":"planted",
        "chat":[
            "paste (sk-proj-planted) here", "prefix:github_pat_planted",
            "https://me:planted@host", "https://host/?sig=planted",
            "Authorization: Basic planted", "bearer planted",
            "run --password planted", "export ANY_VAR=planted",
            "-----BEGIN OPENSSH PRIVATE KEY-----\nplanted\n-----END OPENSSH PRIVATE KEY-----",
            "eyJhbGciOi.planted.planted", "Cookie: session=planted"
        ],
        "normal": "retry running tests", "count":42
    });
    scrub(&mut fields);
    assert!(!fields.to_string().contains("planted"));
    assert_eq!(fields["normal"], "retry running tests");
    assert_eq!(fields["count"], 42);
}

#[test]
fn bounds() {
    let mut fields = json!({"chat":"🦀".repeat(3000)});
    scrub(&mut fields);
    let message = fields["chat"].as_str().unwrap_or_default();
    assert!(message.starts_with('🦀') && message.ends_with("[truncated from 12000 bytes]"));
    assert_eq!(text("task-12345"), "task-12345");
    let mut fields = json!({"items":vec![1;2000]});
    scrub(&mut fields);
    assert_eq!(fields, json!({"truncated":true}));
}

#[test]
fn prose_and_cli_redaction() {
    let keep = ["the key idea", "set N = 3 in the loop", "X=5"];
    for s in keep {
        assert_eq!(text(s), s, "should not redact: {s}");
    }
    let redact = [
        "--token planted",
        "--access-token abc",
        "--auth-token abc",
        "--client-secret abc",
        "--db-password abc",
        "--bearer-token abc",
        "-db_key abc",
        "--session-cookie abc",
        "password hunter2",
        "my token abc123",
        "passwd planted",
        "passphrase planted",
        "credential planted",
        "a secret garden",
        "use the token count",
        "AUTH0=planted",
        "PGURI=planted",
        "ABC = planted",
        "API_KEY=planted",
        "password: planted",
        "key=planted",
        "export ANY_VAR=planted",
        "run --password planted",
    ];
    for s in redact {
        assert_eq!(text(s), REDACTED, "should redact: {s}");
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case, dead_code)]

    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

    static FLAGGED: AtomicBool = AtomicBool::new(false);

    fn regex_match(_: Pattern, _: &str) -> bool {
        FLAGGED.load(Relaxed)
    }

    fn known(_: &str) -> bool {
        true
    }

    #[kani::proof]
    fn charge__failed_charge_preserves_budget_and_success_debits_exact_bytes() {
        let before = kani::any();
        let mut remaining = before;
        let bytes = kani::any();
        let fits = super::charge(&mut remaining, bytes);
        assert_eq!(fits, bytes <= before);
        if fits {
            assert_eq!(remaining + bytes, before);
        } else {
            assert_eq!(remaining, before);
        }
        kani::cover!(remaining == 0 && before == usize::MAX);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    #[kani::stub(super::matches, regex_match)]
    fn sensitive__known_secrets_and_pattern_matches_are_both_sensitive() {
        let pattern = kani::any();
        let registered = kani::any();
        FLAGGED.store(pattern, Relaxed);
        if registered {
            register_secret_check(known);
        }
        assert_eq!(super::sensitive("x"), pattern || registered);
        kani::cover!(!pattern && registered);
        kani::cover!(pattern && !registered);
    }

    #[kani::proof]
    #[kani::unwind(16)]
    #[kani::stub(super::matches, regex_match)]
    fn text__redact_before_disclosing_and_truncate_long_fields() {
        let pattern = kani::any();
        FLAGGED.store(pattern, Relaxed);
        let short = super::text("x");
        assert_eq!(short, if pattern { "[redacted]" } else { "x" });
        let content = "x".repeat(8193);
        assert_eq!(super::text(&content), "[truncated]");
    }

    #[kani::proof]
    #[kani::unwind(2)]
    #[kani::stub(super::matches, regex_match)]
    fn visit__depth_or_budget_cannot_wrap() {
        let mut value = Value::Null;
        let depth = kani::any();
        let initial = kani::any();
        let mut budget = initial;
        let accepted = super::visit(&mut value, depth, &mut budget);
        assert_eq!(accepted, depth <= 12 && initial >= 32);
        assert_eq!(budget, if accepted { initial - 32 } else { initial });
        kani::cover!(depth == 12 && initial == 32);
        kani::cover!(depth == 13 && initial == usize::MAX);
        std::mem::forget(value);
    }
}
