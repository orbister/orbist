use std::error::Error;

use aho_corasick::{AhoCorasick, BuildError};
use orbist_remote::privacy::ToolRedaction;
use secrecy::{ExposeSecret, SecretString};
use serde_json::{Map, Value};

const MASK: &str = "[masked]";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scrubbed(Value);

impl Scrubbed {
    #[must_use]
    pub fn value(&self) -> &Value {
        &self.0
    }
}

pub struct Scrubber {
    matcher: AhoCorasick,
    names: Vec<String>,
}

/// Shortest environment value treated as a secret; shorter values are common words.
const SHORTEST_SECRET_ENV: usize = 8;
/// Shortest home path or account name that is masked.
const SHORTEST_PRIVATE: usize = 2;

#[derive(Default)]
struct Known {
    values: Vec<SecretString>,
    scrubber: Option<Scrubber>,
}

static KNOWN: std::sync::LazyLock<std::sync::RwLock<Known>> =
    std::sync::LazyLock::new(std::sync::RwLock::default);

fn contains_secret(text: &str) -> bool {
    orbist_trace::skip!("Called by trace privacy before recording");
    KNOWN.read().map_or(true, |known| {
        known
            .scrubber
            .as_ref()
            .map_or(!known.values.is_empty(), |s| s.matcher.is_match(text))
    })
}

impl Scrubber {
    pub fn protect(value: &SecretString) {
        orbist_trace::skip!("Registers a credential for output masking");
        orbist_trace::register_secret_check(contains_secret);
        let Ok(mut known) = KNOWN.write() else { return };
        if value.expose_secret().is_empty()
            || known
                .values
                .iter()
                .any(|old| old.expose_secret() == value.expose_secret())
        {
            return;
        }
        known.values.push(value.clone());
        known.scrubber = Self::new(known.values.iter().cloned()).ok();
    }

    #[must_use]
    pub fn machine_text(text: &str) -> String {
        orbist_trace::skip!("Sanitizes untrusted machine output before publication");
        let Ok(known) = KNOWN.read() else {
            return MASK.into();
        };
        if let Some(scrubber) = &known.scrubber {
            return scrubber.mask(text);
        }
        if !known.values.is_empty() {
            return MASK.into();
        }
        scrub_url_userinfo(&ToolRedaction::default().scrub_text(text))
    }

    pub fn new(secrets: impl IntoIterator<Item = SecretString>) -> Result<Self, BuildError> {
        let secrets: Vec<SecretString> = secrets
            .into_iter()
            .filter(|secret| !secret.expose_secret().is_empty())
            .collect();
        let matcher = AhoCorasick::new(secrets.iter().map(ExposeSecret::expose_secret))?;
        Ok(Self {
            matcher,
            names: Vec::new(),
        })
    }

    /// A scrubber for output that leaves the service, such as history exports and task
    /// command output. Besides credential patterns it masks registered runtime secrets,
    /// values of environment variables with secret-looking names, home directory paths,
    /// and the system account and `accounts` names as whole words.
    pub fn private(accounts: impl IntoIterator<Item = String>) -> Result<Self, String> {
        orbist_trace::skip!("Builds a scrubber from private values without recording them");
        let mut secrets = KNOWN
            .read()
            .map_err(|_| "secret scrubber state unavailable".to_owned())?
            .values
            .clone();
        for (name, value) in std::env::vars_os() {
            let (Some(name), Some(value)) = (name.to_str(), value.to_str()) else {
                continue;
            };
            if is_secret_name(name) && value.trim().len() >= SHORTEST_SECRET_ENV {
                secrets.push(SecretString::from(value.trim().to_owned()));
            }
        }
        for home in ["HOME", "USERPROFILE"].iter().filter_map(std::env::var_os) {
            let home = std::path::PathBuf::from(home);
            let canonical = std::fs::canonicalize(&home).ok();
            for path in std::iter::once(home).chain(canonical) {
                let path = path.to_string_lossy();
                let path = path.trim_end_matches(['/', '\\']);
                if path.len() > SHORTEST_PRIVATE {
                    secrets.push(SecretString::from(path.to_owned()));
                }
            }
        }
        let mut scrubber = Self::new(secrets).map_err(|error| error.to_string())?;
        let system = ["USER", "LOGNAME", "USERNAME"]
            .iter()
            .filter_map(|name| std::env::var(name).ok());
        let mut names: Vec<String> = system
            .chain(accounts)
            .map(|name| name.trim().to_owned())
            .filter(|name| name.len() >= SHORTEST_PRIVATE)
            .collect();
        names.sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        names.dedup();
        scrubber.names = names;
        Ok(scrubber)
    }

    #[must_use]
    pub fn text(&self, text: &str) -> Scrubbed {
        Scrubbed(Value::String(self.mask(text)))
    }

    #[must_use]
    pub fn value(&self, value: &Value) -> Scrubbed {
        Scrubbed(self.walk(value))
    }

    #[must_use]
    pub fn error(&self, error: &dyn Error) -> Scrubbed {
        let chain = std::iter::successors(Some(error), |&inner| inner.source())
            .map(|inner| Value::String(self.mask(&inner.to_string())))
            .collect();
        Scrubbed(Value::Array(chain))
    }

    fn walk(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => Value::String(self.mask(text)),
            Value::Array(items) => self.scrub_arguments(items),
            Value::Object(fields) => {
                let mut clean = Map::new();
                for (key, item) in fields {
                    let value = if is_secret_name(key) && !item.is_null() {
                        Value::from(MASK)
                    } else {
                        self.walk(item)
                    };
                    insert_apart(&mut clean, &self.mask(key), value);
                }
                Value::Object(clean)
            }
            Value::Number(number) if self.matcher.is_match(&number.to_string()) => {
                Value::String(MASK.to_owned())
            }
            other => other.clone(),
        }
    }

    fn scrub_arguments(&self, items: &[Value]) -> Value {
        let mut hide_value = false;
        let mut flags = true;
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            if std::mem::take(&mut hide_value) {
                out.push(Value::from(MASK));
                continue;
            }
            if flags && let Some(arg) = item.as_str() {
                if arg == "--" {
                    flags = false;
                } else if let Some((flag, _)) = arg.split_once('=')
                    && is_secret_flag_name(flag)
                {
                    out.push(Value::String(format!("{}={MASK}", self.mask(flag))));
                    continue;
                } else {
                    hide_value = is_secret_flag_name(arg);
                }
            }
            out.push(self.walk(item));
        }
        Value::Array(out)
    }

    fn mask(&self, text: &str) -> String {
        orbist_trace::skip!("Pure text masking of secrets; the text is not traced");
        let mut spans: Vec<(usize, usize)> = self
            .matcher
            .find_overlapping_iter(text)
            .map(|found| (found.start(), found.end()))
            .collect();
        spans.sort_unstable();
        let mut masked = String::new();
        let mut copied = 0;
        for (start, end) in spans {
            if start >= copied {
                masked.push_str(&text[copied..start]);
                masked.push_str(MASK);
            }
            copied = copied.max(end);
        }
        masked.push_str(&text[copied..]);
        let masked = scrub_assignments(&self.mask_names(&masked));
        scrub_url_userinfo(&ToolRedaction::default().scrub_text(&masked))
    }

    fn mask_names(&self, text: &str) -> String {
        orbist_trace::skip!("Pure whole-word masking of account names; the text is not traced");
        if self.names.is_empty() {
            return text.to_owned();
        }
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let mut masked = String::with_capacity(text.len());
        let mut at = 0;
        while let Some(c) = text[at..].chars().next() {
            let starts_word = !text[..at].chars().next_back().is_some_and(word);
            let found = starts_word
                .then(|| {
                    self.names.iter().find(|name| {
                        text[at..].starts_with(name.as_str())
                            && !text[at + name.len()..].chars().next().is_some_and(word)
                    })
                })
                .flatten();
            if let Some(name) = found {
                masked.push_str(MASK);
                at += name.len();
            } else {
                masked.push(c);
                at += c.len_utf8();
            }
        }
        masked
    }
}

/// Masks values given to secret-named keys in free text: `--token=v`, `API_KEY=v`
/// and `--token v`.
fn scrub_assignments(text: &str) -> String {
    orbist_trace::skip!("Pure masking of secret assignments; the text is not traced");
    let key = |key: &str| {
        let bare = key.trim_start_matches('-');
        !bare.is_empty()
            && bare
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            && is_secret_name(bare)
    };
    let mut masked = String::with_capacity(text.len());
    let mut hide_next = false;
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end_matches(char::is_whitespace);
        let space = &piece[word.len()..];
        if word.is_empty() {
            masked.push_str(piece);
            continue;
        }
        if std::mem::take(&mut hide_next) && !word.starts_with('-') {
            masked.push_str(MASK);
            masked.push_str(space);
            continue;
        }
        if let Some((name, value)) = word.split_once('=')
            && !value.is_empty()
            && value != MASK
            && key(name)
        {
            masked.push_str(name);
            masked.push('=');
            masked.push_str(MASK);
            masked.push_str(space);
            continue;
        }
        hide_next = word.starts_with("--") && !word.contains('=') && is_secret_flag_name(word);
        masked.push_str(piece);
    }
    masked
}

pub(crate) fn scrub_unregistered(text: &str) -> String {
    orbist_trace::skip!("Pure credential scrubbing over text without recording it");
    scrub_url_userinfo(&ToolRedaction::default().scrub_text(text))
}

fn is_secret_flag_name(flag: &str) -> bool {
    matches!(flag, "-u" | "--user" | "--proxy-user")
        || flag.strip_prefix("--").is_some_and(|name| {
            matches!(name, "passphrase" | "signing-key" | "access-key") || is_secret_name(name)
        })
}

fn scrub_url_userinfo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((prefix, url)) = rest.split_once("://") {
        out.push_str(prefix);
        out.push_str("://");
        let end = url
            .find(['/', '?', '#', ' ', '\t', '\n', '\r', '"', '\''])
            .unwrap_or(url.len());
        let (authority, tail) = url.split_at(end);
        if let Some((_, host)) = authority.rsplit_once('@') {
            out.push_str(MASK);
            out.push('@');
            out.push_str(host);
        } else {
            out.push_str(authority);
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

fn is_secret_name(key: &str) -> bool {
    let name = key.to_ascii_lowercase().replace(['-', '_'], "");
    name == "auth"
        || [
            "token",
            "secret",
            "passw",
            "session",
            "cookie",
            "credential",
            "authoriz",
            "apikey",
            "csrf",
            "xsrf",
            "otp",
            "cvc",
            "cvv",
            "privatekey",
            "bearer",
        ]
        .iter()
        .any(|part| name.contains(part))
}

fn insert_apart(map: &mut Map<String, Value>, key: &str, value: Value) {
    let mut candidate = key.to_owned();
    let mut n = 2;
    while map.contains_key(&candidate) {
        candidate = format!("{key} {n}");
        n += 1;
    }
    map.insert(candidate, value);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mask_unregistered_arguments_and_url_credentials() -> Result<(), BuildError> {
        let scrub = Scrubber::new([])?;
        let args = json!([
            "run",
            "--token=hidden",
            "--api-key",
            "hidden",
            "https://user:hidden@local/path"
        ]);
        assert_eq!(
            scrub.value(&args).value(),
            &json!([
                "run",
                "--token=[masked]",
                "--api-key",
                MASK,
                "https://[masked]@local/path"
            ])
        );
        Ok(())
    }

    #[test]
    fn private_masks_secrets_home_paths_and_account_names() -> Result<(), String> {
        let sentinel = "orbist-known-secret-value-262";
        Scrubber::protect(&SecretString::from(sentinel.to_owned()));
        let home = std::env::var("HOME").unwrap_or_default();
        let scrub = Scrubber::private(["alice@example.invalid".to_owned(), "orbiteer".to_owned()])?;
        let text = format!(
            "leaked {sentinel} in {home}/repo by alice@example.invalid and orbiteer, not orbiteers"
        );
        let masked = scrub.text(&text);
        let masked = masked.value().as_str().unwrap_or_default();
        assert!(!masked.contains(sentinel), "{masked}");
        assert!(home.len() < 2 || !masked.contains(&home), "{masked}");
        assert!(!masked.contains("alice@example.invalid"), "{masked}");
        assert!(masked.contains("and [masked], not orbiteers"), "{masked}");
        let plain = Scrubber::new([]).map_err(|error| error.to_string())?;
        let plain = plain.text(&text);
        assert!(plain.value().as_str().unwrap_or_default().contains(sentinel));
        Ok(())
    }

    #[test]
    fn mask_secret_assignments_in_free_text() -> Result<(), BuildError> {
        let scrub = Scrubber::new([])?;
        let masked = scrub.text(
            "keep --token=abc123 API_KEY=def456 --password hunter2 --verbose ok key=value a+b=c",
        );
        assert_eq!(
            masked.value(),
            &json!(
                "keep --token=[masked] API_KEY=[masked] --password [masked] --verbose ok key=value a+b=c"
            )
        );
        Ok(())
    }

    #[test]
    fn mask_credentials_and_keep_colliding_keys() -> Result<(), BuildError> {
        let scrub = Scrubber::new(["alpha".into(), "beta".into(), "phabet".into()])?;
        let clean = scrub.value(&json!({
            "alpha": 1, "beta": 2, "message": "alphabet",
            "credentials": {"nested": "hidden"}, "api-key": 123,
            "headers": "Authorization: Bearer hidden\r\nCookie: hidden\nOK",
        }));
        assert_eq!(
            clean.value(),
            &json!({
                "[masked]": 1, "[masked] 2": 2, "message": MASK,
                "credentials": MASK, "api-key": MASK,
                "headers": "Authorization: [redacted]\r\nCookie: [redacted]\nOK",
            })
        );
        Ok(())
    }
}
