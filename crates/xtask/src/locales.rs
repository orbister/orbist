use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use ra_ap_rustc_lexer::{LiteralKind, TokenKind};

const DESKTOP: &str = "crates/desktop";
const REVIEWED: &str = "tests/i02_same.allow";
const BASELINE: &str = "tests/i02_untranslated.allow";
const LITERALS: &str = "tests/i02_locales.allow";

type Messages = BTreeMap<String, String>;

fn messages(source: &str) -> Result<Messages, String> {
    let mut found = Messages::new();
    let lines = source
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with("_version:"));
    for line in lines {
        if !line.starts_with('"') {
            return Err(format!("unreadable locale line {line:?}"));
        }
        let entry: Messages = serde_json::from_str(&format!("{{{line}}}"))
            .map_err(|error| format!("unreadable locale line {line:?}: {error}"))?;
        for (key, value) in entry {
            if found.insert(key.clone(), value).is_some() {
                return Err(format!("{key:?} appears twice"));
            }
        }
    }
    Ok(found)
}

fn outside_placeholders(text: &str) -> String {
    let mut depth = 0_u32;
    text.chars()
        .filter(|c| {
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ => return depth == 0,
            }
            false
        })
        .collect()
}

fn has_word(text: &str) -> bool {
    outside_placeholders(text)
        .split(|c: char| !c.is_alphabetic())
        .any(|word| word.chars().count() > 1)
}

fn untranslated<'a>(english: &'a Messages, translated: &Messages) -> BTreeSet<&'a str> {
    english
        .keys()
        .filter(|key| has_word(key) && translated.get(*key).is_none_or(|value| value == *key))
        .map(String::as_str)
        .collect()
}

fn prose(text: &str) -> bool {
    let outside = outside_placeholders(text);
    let mut words = outside.split(|c: char| !c.is_alphabetic());
    let spaced = outside.trim().contains(' ') && outside.chars().any(char::is_alphabetic);
    let capitalized = words.clone().any(|word| {
        let mut letters = word.chars();
        letters.next().is_some_and(char::is_uppercase)
            && letters.next().is_some_and(char::is_lowercase)
    });
    let worded = text.contains('{') && text.contains(' ') && words.any(|word| word.len() > 1);
    spaced || capitalized || worded
}

struct Literal {
    text: String,
    translated: bool,
    trace: bool,
    line: usize,
}

fn literals(source: &str) -> Result<Vec<Literal>, String> {
    let mut found = Vec::new();
    let mut before = String::new();
    let mut line = 1;
    for (kind, text) in super::rust_tokens(source) {
        if matches!(
            kind,
            TokenKind::Literal {
                kind: LiteralKind::Str { .. } | LiteralKind::RawStr { .. },
                ..
            }
        ) {
            let value: syn::LitStr =
                syn::parse_str(text).map_err(|error| format!("line {line}: {error}"))?;
            found.push(Literal {
                text: value.value(),
                translated: before.ends_with("tr!("),
                trace: before.ends_with("orbist_trace::skip!(")
                    || before.ends_with("orbist_trace::err!("),
                line,
            });
        }
        if kind != TokenKind::Whitespace {
            before.push_str(text);
        }
        line += text.matches('\n').count();
    }
    Ok(found)
}

pub(super) fn rust_files(path: &Path, found: &mut Vec<PathBuf>) -> Result<(), String> {
    if path.is_dir() {
        let entries = fs::read_dir(path).map_err(|error| format!("{}: {error}", path.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("{}: {error}", path.display()))?;
            rust_files(&entry.path(), found)?;
        }
    } else if path.extension().is_some_and(|extension| extension == "rs") {
        found.push(path.to_owned());
    }
    Ok(())
}

fn allowed(source: &str) -> BTreeSet<&str> {
    source
        .lines()
        .map(|line| {
            line.strip_prefix('"')
                .and_then(|line| line.strip_suffix('"'))
                .unwrap_or(line)
        })
        .collect()
}

fn hard_coded(
    source: &str,
    english: &Messages,
    allowed: &BTreeSet<&str>,
) -> Result<Vec<(usize, String)>, String> {
    Ok(literals(source)?
        .into_iter()
        .filter(|literal| {
            !english.contains_key(&literal.text)
                && (literal.translated
                    || !literal.trace
                        && prose(&literal.text)
                        && !allowed.contains(literal.text.as_str()))
        })
        .map(|literal| (literal.line, literal.text))
        .collect())
}

fn tagged(source: &str) -> BTreeSet<(&str, &str)> {
    source
        .lines()
        .filter_map(|line| line.split_once(": "))
        .flat_map(|(codes, key)| codes.split(',').map(move |code| (code, key)))
        .collect()
}

fn changelog_problems(source: &str) -> Vec<String> {
    let mut path: Vec<&str> = Vec::new();
    let (mut headings, mut entries) = (BTreeSet::new(), BTreeSet::new());
    let mut problems = Vec::new();
    for line in source.lines() {
        let level = line.bytes().take_while(|byte| *byte == b'#').count();
        if level > 0 {
            path.truncate(level - 1);
            path.push(line);
            if !headings.insert(path.clone()) {
                problems.push(format!("{line:?} appears twice in one section"));
            }
        } else if line.starts_with("- ")
            && !entries.insert((path.iter().take(3).copied().collect::<Vec<_>>(), line))
        {
            problems.push(format!("{line:?} appears twice"));
        }
    }
    problems
}

fn unmatched(
    source: &str,
    english: &Messages,
    translated: &BTreeMap<String, Messages>,
) -> Vec<String> {
    tagged(source)
        .into_iter()
        .filter(|(code, key)| {
            !english.contains_key(*key)
                || translated
                    .get(*code)
                    .is_some_and(|messages| messages.get(*key).is_some_and(|value| value != key))
        })
        .map(|(code, key)| format!("{code}: {key}"))
        .collect()
}

fn grown(
    root: &Path,
    main: &str,
    baseline: &BTreeSet<(&str, &str)>,
) -> Result<Vec<String>, String> {
    let base = super::verdicts::git(root, &["merge-base", "HEAD", main])?;
    let path = format!("{base}:{DESKTOP}/{BASELINE}");
    if super::verdicts::git(root, &["cat-file", "-e", &path]).is_err() {
        return Ok(Vec::new());
    }
    let before = super::verdicts::git(root, &["show", &path])?;
    let before = tagged(&before);
    Ok(baseline
        .difference(&before)
        .map(|(code, key)| format!("{code}: {key}"))
        .collect())
}

pub(super) fn check(root: &Path) -> Result<bool, String> {
    let desktop = root.join(DESKTOP);
    let read = |path: &str| super::read_text(&desktop.join(path));
    let english = messages(&read("locales/en.yml")?).map_err(|error| format!("en: {error}"))?;
    let (reviewed_file, baseline_file) = (read(REVIEWED)?, read(BASELINE)?);
    let (reviewed, baseline) = (tagged(&reviewed_file), tagged(&baseline_file));
    let known = |code, key| {
        reviewed.contains(&("*", key))
            || reviewed.contains(&(code, key))
            || baseline.contains(&(code, key))
    };
    let mut passed = true;
    let main = super::verdicts::main_ref(root)?;
    let grown = main.map(|main| grown(root, main, &baseline)).transpose()?;
    for entry in grown.unwrap_or_default() {
        eprintln!(
            "{DESKTOP}/{BASELINE}: {entry:?} is new. Translate it: this list may only shrink"
        );
        passed = false;
    }
    for problem in changelog_problems(&super::read_text(&root.join("CHANGELOG.md"))?) {
        eprintln!("CHANGELOG.md: {problem}");
        passed = false;
    }
    let mut remaining = 0;
    let mut languages = BTreeMap::new();
    let mut codes: Vec<_> = fs::read_dir(desktop.join("locales"))
        .map_err(|error| format!("{DESKTOP}/locales: {error}"))?
        .filter_map(|entry| Some(entry.ok()?.path().file_stem()?.to_str()?.to_owned()))
        .filter(|code| code != "en")
        .collect();
    codes.sort_unstable();
    for code in &codes {
        let translated = messages(&read(&format!("locales/{code}.yml"))?)
            .map_err(|error| format!("{code}: {error}"))?;
        for key in untranslated(&english, &translated) {
            if known(code.as_str(), key) {
                remaining += usize::from(baseline.contains(&(code.as_str(), key)));
            } else {
                eprintln!("{DESKTOP}/locales/{code}.yml: {key:?} is still English");
                passed = false;
            }
        }
        languages.insert(code.clone(), translated);
    }
    let list = read(LITERALS)?;
    let list = allowed(&list);
    let mut views = Vec::new();
    for path in ["src/ui", "src/pages.rs", "src/keys.rs"] {
        rust_files(&desktop.join(path), &mut views)?;
    }
    views.sort_unstable();
    for path in views {
        let shown = path.strip_prefix(root).unwrap_or(&path).display();
        let found = hard_coded(&super::read_text(&path)?, &english, &list)
            .map_err(|error| format!("{shown}: {error}"))?;
        for (line, text) in found {
            eprintln!("{shown}:{line}: {text:?} bypasses the locale files");
            passed = false;
        }
    }
    println!("{remaining} known translation gaps remain in {DESKTOP}/{BASELINE}");
    for (path, source) in [(REVIEWED, &reviewed_file), (BASELINE, &baseline_file)] {
        let unused = unmatched(source, &english, &languages);
        if !unused.is_empty() {
            println!(
                "{DESKTOP}/{path}: remove {} unused entries: {}",
                unused.len(),
                unused.join("; ")
            );
        }
    }
    if !passed {
        eprintln!(
            "Translate the text in every locale. Add only names and words that are the same in that language to {DESKTOP}/{REVIEWED}."
        );
    }
    Ok(passed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(source: &str) -> Messages {
        messages(source).expect("locale lines")
    }

    #[test]
    fn missing_and_unchanged_text_counts_as_untranslated() {
        let english = map(
            "\"Find a setting\": \"Find a setting\"\n\"Draft\": \"Draft\"\n\"{a0}%\": \"{a0}%\"\n\"Close\": \"Close\"\n",
        );
        let german = map("\"Draft\": \"Draft\"\n\"Close\": \"Schließen\"\n");
        assert_eq!(
            untranslated(&english, &german),
            BTreeSet::from(["Draft", "Find a setting"])
        );
    }

    #[test]
    fn a_key_kept_from_both_sides_of_a_merge_is_reported() {
        assert_eq!(
            messages("\"Computer\": \"Computer\"\n\"Computer\": \"Rechner\"\n"),
            Err("\"Computer\" appears twice".to_owned())
        );
    }

    #[test]
    fn view_text_outside_the_locale_files_is_reported() {
        let source = "fn view() {\n    div().child(\"Auto (Orbist decides)\");\n    div().child(tr!(\"Pinned\"));\n    orbist_trace::skip!(\"Render only; callers record changes\");\n    div().id(\"placement\").child(tr!(\"Close\")).child(\"OpenRouter\");\n}\n";
        assert_eq!(
            hard_coded(
                source,
                &map("\"Close\": \"Close\"\n"),
                &BTreeSet::from(["OpenRouter"])
            ),
            Ok(vec![
                (2, "Auto (Orbist decides)".to_owned()),
                (3, "Pinned".to_owned())
            ])
        );
    }

    #[test]
    fn a_line_that_is_not_a_translation_is_reported() {
        assert!(messages("_version: 1\n\n\"Close\": \"Fermer\"\n").is_ok());
        for source in [
            "Close: Fermer\n",
            "\"Close\": \"Fermer\n",
            " \"Close\": \"Fermer\"\n",
        ] {
            assert!(messages(source).is_err(), "{source}");
        }
    }

    #[test]
    fn entries_repeated_by_a_merge_are_reported() {
        let clean = "# Changelog\n\n## Unreleased\n\n### Desktop\n\n#### Fixes\n\n- One\n\n### Mobile\n\n#### Fixes\n\n- One\n";
        assert_eq!(changelog_problems(clean), Vec::<String>::new());
        let merged = clean.replacen("- One\n", "- One\n- Two\n- One\n\n#### Fixes\n\n- Two\n", 1);
        assert_eq!(
            changelog_problems(&merged),
            [
                "\"- One\" appears twice",
                "\"#### Fixes\" appears twice in one section",
                "\"- Two\" appears twice"
            ]
        );
    }

    #[test]
    fn unused_allow_list_entries_are_listed() {
        let english = map("\"Draft\": \"Draft\"\n\"Close\": \"Close\"\n");
        let german = map("\"Close\": \"Schließen\"\n");
        assert_eq!(
            unmatched(
                "de: Draft\nde: Close\n*: Gone\n",
                &english,
                &BTreeMap::from([("de".to_owned(), german)])
            ),
            ["*: Gone", "de: Close"]
        );
    }

    #[test]
    fn known_gaps_cannot_grow_past_the_branch_point() {
        let folder = tempfile::tempdir().expect("temporary checkout");
        let git = |args: &[&str]| {
            let identity = ["-c", "user.name=Test", "-c", "user.email=test@example.org"];
            super::super::verdicts::git(folder.path(), &[&identity[..], args].concat())
                .expect("git")
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["commit", "-q", "--allow-empty", "-m", "start"]);
        let gaps = BTreeSet::from([("de", "Draft"), ("fr", "Draft")]);
        assert_eq!(grown(folder.path(), "main", &gaps), Ok(Vec::new()));
        let list = folder.path().join(DESKTOP).join(BASELINE);
        fs::create_dir_all(list.parent().expect("folder")).expect("folder");
        fs::write(&list, "de: Draft\nde: Close\n").expect("list");
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "baseline"]);
        assert_eq!(
            grown(folder.path(), "main", &gaps),
            Ok(vec!["fr: Draft".to_owned()])
        );
    }

    #[test]
    fn allow_lists_name_their_languages() {
        assert_eq!(
            tagged("*: Codex\nde,pt-BR: Status: {name}\n"),
            BTreeSet::from([
                ("*", "Codex"),
                ("de", "Status: {name}"),
                ("pt-BR", "Status: {name}")
            ])
        );
    }
}
