#![allow(clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

fn root(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn locale(code: &str) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for line in fs::read_to_string(root(&format!("locales/{code}.yml")))
        .expect("locale file")
        .lines()
        .filter(|line| line.starts_with('"'))
    {
        let entry = serde_json::from_str::<BTreeMap<String, String>>(&format!("{{{line}}}"))
            .expect("a quoted key and value per line");
        for (key, value) in entry {
            assert!(
                found.insert(key.clone(), value).is_none(),
                "{code}: duplicate key {key:?}"
            );
        }
    }
    found
}

fn placeholders(text: &str) -> Vec<&str> {
    let mut names: Vec<_> = text
        .split('{')
        .skip(1)
        .filter_map(|part| part.split_once('}').map(|(name, _)| name))
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn every_translation_answers_an_english_key_with_the_same_placeholders() {
    let english = locale("en");
    for &(name, code) in orbist_desktop::locale::LOCALES {
        if code == "en" {
            continue;
        }
        let translations = locale(code);
        assert!(translations.len() > 20, "{name}");
        for (key, value) in &translations {
            assert!(english.contains_key(key), "{code}: no English for {key:?}");
            assert_eq!(placeholders(key), placeholders(value), "{code}: {key:?}");
        }
    }
    for (key, value) in &english {
        assert_eq!(key, value);
    }
}

#[test]
fn account_and_usage_chrome_has_translations_in_every_locale() {
    let keys = [
        "5-hour session",
        "Weekly",
        "{model} weekly",
        "Quota plan",
        "Claude 5-hour",
        "Find a setting",
        "All",
        "Subscription",
        "this computer",
        "using quota faster than planned",
        "Claude usage polling",
        "Recheck",
        "Installed {version}",
        "Claude allowance, about 30 minutes early",
        "move to Codex or wait",
    ];
    for &(_, code) in orbist_desktop::locale::LOCALES {
        if code == "en" {
            continue;
        }
        let translations = locale(code);
        for key in keys {
            assert!(
                translations
                    .get(key)
                    .is_some_and(|label| !label.trim().is_empty() && label != key),
                "{code} missing translation for {key:?}"
            );
        }
    }
}

#[test]
fn settings_labels_and_distinct_weekdays_exist_in_every_locale() {
    for &(_, code) in orbist_desktop::locale::LOCALES {
        let messages = locale(code);
        for key in [
            "Setup",
            "History",
            "Notes",
            "Draft",
            "Find a setting",
            "Optional condition",
        ] {
            assert!(!messages[key].is_empty(), "{code}: {key}");
        }
        let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map(|key| &messages[key]);
        assert_eq!(days.into_iter().collect::<BTreeSet<_>>().len(), 7, "{code}");
    }
}

#[test]
fn locale_strings_avoid_parenthetical_plurals() {
    for &(_, code) in orbist_desktop::locale::LOCALES {
        let messages = locale(code);
        for (key, value) in messages {
            for pattern in ["(s)", "(e)"] {
                assert!(
                    !key.contains(pattern) && !value.contains(pattern),
                    "{code}: {key:?} => {value:?} uses {pattern}"
                );
            }
        }
    }
}
