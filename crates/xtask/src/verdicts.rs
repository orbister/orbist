use std::collections::BTreeSet;
use std::env;
use std::path::Path;
use std::process::Command;

use serde::Deserialize;

const DESIGN: &str = "design/gpui-redesign";
const VERDICTS: &str = "design/gpui-redesign/verdicts";
const APPEARANCE: [&str; 10] = [
    "crates/desktop/src/ui",
    "crates/desktop/src/pages.rs",
    "crates/desktop/src/keys.rs",
    "crates/desktop/src/brand.rs",
    "crates/desktop/src/card.rs",
    "crates/desktop/src/layout.rs",
    "crates/desktop/src/theme.rs",
    "crates/desktop/src/themes.rs",
    "crates/desktop/locales",
    "crates/desktop/assets",
];

#[derive(Deserialize)]
struct Manifest {
    state: Vec<State>,
}

#[derive(Deserialize)]
struct State {
    name: String,
}

#[derive(Debug, PartialEq, Eq)]
struct Verdict {
    passed: bool,
    majors: u32,
    tree: Option<String>,
}

fn field<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    source
        .lines()
        .find_map(|line| line.trim().strip_prefix(name)?.strip_prefix(':'))
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn parse(source: &str) -> Result<Verdict, String> {
    let passed = match field(source, "Verdict") {
        Some(value) if value.eq_ignore_ascii_case("pass") => true,
        Some(value) if value.eq_ignore_ascii_case("fail") => false,
        Some(value) => return Err(format!("unknown verdict {value:?}")),
        None => return Err("no \"Verdict:\" line".to_owned()),
    };
    let majors = field(source, "Majors")
        .ok_or("no \"Majors:\" line")?
        .parse()
        .map_err(|error| format!("unreadable Majors count: {error}"))?;
    if passed != (majors == 0) {
        return Err(format!("the verdict contradicts Majors: {majors}"));
    }
    let tree = field(source, "Desktop tree").map(|value| value.trim_matches('`').to_owned());
    Ok(Verdict {
        passed,
        majors,
        tree,
    })
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|error| format!("Cannot run git: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn desktop_tree(root: &Path) -> Result<Option<String>, String> {
    if !git(root, &["status", "--porcelain", "--", "crates/desktop"])?.is_empty() {
        return Ok(None);
    }
    git(root, &["rev-parse", "HEAD:crates/desktop"]).map(Some)
}

fn judge(source: Option<&str>, tree: Option<&str>) -> (bool, String) {
    let Some(source) = source else {
        return (false, "missing verdict".to_owned());
    };
    match parse(source) {
        Err(error) => (false, error),
        Ok(verdict) => {
            let result = if verdict.passed { "pass" } else { "fail" };
            let stale = verdict.tree.is_none() || verdict.tree.as_deref() != tree;
            let note = if stale { ", stale" } else { "" };
            let majors = match verdict.majors {
                0 => String::new(),
                count => format!(", {count} majors"),
            };
            (verdict.passed, format!("{result}{majors}{note}"))
        }
    }
}

fn main_ref(root: &Path) -> Result<Option<&'static str>, String> {
    match env::var("GITHUB_EVENT_NAME").as_deref() {
        Ok("pull_request") => {
            let parents = git(root, &["rev-list", "--parents", "-n", "1", "HEAD"])?;
            Ok(Some(if parents.split(' ').count() > 2 {
                "HEAD^1"
            } else {
                "origin/main"
            }))
        }
        Ok(_) => Ok(None),
        Err(_) => Ok(
            (!git(root, &["branch", "-r", "--list", "origin/main"])?.is_empty())
                .then_some("origin/main"),
        ),
    }
}

fn outdated(root: &Path, main: &str, name: &str, tree: &str) -> Result<Option<String>, String> {
    let exclude = format!("^{main}");
    let captured = git(root, &["rev-list", "HEAD", &exclude])?
        .lines()
        .find(|commit| {
            git(root, &["rev-parse", &format!("{commit}:crates/desktop")])
                .is_ok_and(|found| found == tree)
        })
        .map(str::to_owned);
    let Some(captured) = captured else {
        return Ok(Some(format!(
            "{name}: captured from desktop tree {tree}, which no commit on this branch has. Capture it again. Merge main instead of rebasing to keep captures valid"
        )));
    };
    let range = format!("{captured}..HEAD");
    let mut args = vec![
        "log",
        "--no-merges",
        "--format=",
        "--name-only",
        &range,
        &exclude,
        "--",
    ];
    args.extend(APPEARANCE);
    let changed = git(root, &args)?;
    let changed: BTreeSet<_> = changed.lines().filter(|line| !line.is_empty()).collect();
    Ok(changed.first().map(|first| {
        format!(
            "{name}: captured at {captured:.8}, before {} interface files changed, such as {first}. Capture it again",
            changed.len()
        )
    }))
}

fn outdated_verdicts(root: &Path, main: &str) -> Result<Vec<String>, String> {
    let base = git(root, &["merge-base", "HEAD", main])?;
    let mut paths = git(
        root,
        &[
            "diff",
            "--name-only",
            "--diff-filter=d",
            &base,
            "--",
            VERDICTS,
        ],
    )?;
    paths.push('\n');
    paths.push_str(&git(
        root,
        &["ls-files", "--others", "--exclude-standard", "--", VERDICTS],
    )?);
    let mut found = Vec::new();
    for path in paths.lines().filter(|path| !path.is_empty()) {
        let name = path
            .rsplit('/')
            .next()
            .and_then(|file| file.strip_suffix(".md"))
            .unwrap_or(path);
        let source = super::read_text(&root.join(path))?;
        found.extend(match parse(&source).ok().and_then(|verdict| verdict.tree) {
            Some(tree) => outdated(root, main, name, &tree)?,
            None => Some(format!("{name}: no \"Desktop tree:\" line")),
        });
    }
    Ok(found)
}

pub(super) fn check(root: &Path) -> Result<bool, String> {
    let design = root.join(DESIGN);
    let manifest: Manifest = toml::from_str(&super::read_text(&design.join("visual-states.toml"))?)
        .map_err(|error| format!("visual-states.toml: {error}"))?;
    let tree = desktop_tree(root)?;
    let (mut passed, mut older) = (true, 0);
    for state in manifest.state {
        let path = design.join("verdicts").join(format!("{}.md", state.name));
        let source = path
            .is_file()
            .then(|| super::read_text(&path))
            .transpose()?;
        let (ok, report) = judge(source.as_deref(), tree.as_deref());
        if ok {
            older += u32::from(report.ends_with("stale"));
        } else {
            println!("{}: {report}", state.name);
        }
        passed &= ok;
    }
    println!("{older} passing verdicts predate the current desktop tree");
    if let Some(main) = main_ref(root)? {
        for problem in outdated_verdicts(root, main)? {
            println!("{problem}");
            passed = false;
        }
    }
    Ok(passed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_verdict_and_tree_lines() {
        let source = "# x\n\nVerdict: pass\nScore: 90\nMajors: 0\nDesktop tree: `abc123`\n";
        assert_eq!(
            parse(source),
            Ok(Verdict {
                passed: true,
                majors: 0,
                tree: Some("abc123".to_owned())
            })
        );
        assert_eq!(
            parse("Verdict: fail\nMajors: 1").map(|verdict| verdict.passed),
            Ok(false)
        );
    }

    #[test]
    fn rejects_unreadable_verdicts() {
        assert!(parse("Score: 90").is_err());
        assert!(parse("Verdict: maybe\nMajors: 0").is_err());
        assert!(parse("Verdict: pass").is_err());
        assert!(parse("Verdict: pass\nMajors: none").is_err());
        assert!(parse("Verdict: fail\nMajors: 0").is_err());
        assert!(parse("Verdict: pass\nMajors: 2").is_err());
    }

    #[test]
    fn fails_missing_and_failing_states_but_only_reports_stale_ones() {
        assert_eq!(
            judge(None, Some("a")),
            (false, "missing verdict".to_owned())
        );
        assert!(!judge(Some("Verdict: fail\nMajors: 1\nDesktop tree: a"), Some("a")).0);
        assert_eq!(
            judge(Some("Verdict: pass\nMajors: 0\nDesktop tree: a"), Some("a")),
            (true, "pass".to_owned())
        );
        assert_eq!(
            judge(Some("Verdict: pass\nMajors: 0\nDesktop tree: a"), Some("b")),
            (true, "pass, stale".to_owned())
        );
        assert_eq!(
            judge(Some("Verdict: pass\nMajors: 0"), None),
            (true, "pass, stale".to_owned())
        );
        assert!(!judge(Some("Verdict: pass\nDesktop tree: a"), Some("a")).0);
    }

    struct Checkout(tempfile::TempDir);

    impl Checkout {
        fn new() -> Self {
            let checkout = Self(tempfile::tempdir().expect("temporary checkout"));
            checkout.git(&["init", "-q", "-b", "main"]);
            checkout.commit("crates/desktop/src/theme.rs", "dark");
            checkout.git(&["switch", "-q", "-c", "themes"]);
            checkout.commit("crates/desktop/src/ui/themes.rs", "catppuccin");
            checkout.record("mocha");
            checkout
        }

        fn git(&self, args: &[&str]) -> String {
            let identity = ["-c", "user.name=Test", "-c", "user.email=test@example.org"];
            git(self.0.path(), &[&identity[..], args].concat()).expect("git")
        }

        fn commit(&self, path: &str, text: &str) {
            let path = self.0.path().join(path);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("folder");
            std::fs::write(path, text).expect("file");
            self.git(&["add", "."]);
            self.git(&["commit", "-q", "-m", "change"]);
        }

        fn record(&self, state: &str) {
            let tree = self.git(&["rev-parse", "HEAD:crates/desktop"]);
            self.commit(
                &format!("{VERDICTS}/{state}.md"),
                &format!("Verdict: pass\nMajors: 0\nDesktop tree: `{tree}`\n"),
            );
        }

        fn problems(&self) -> Vec<String> {
            outdated_verdicts(self.0.path(), "main").expect("verdict history")
        }
    }

    #[test]
    fn a_contrast_fix_after_the_capture_outdates_it() {
        let checkout = Checkout::new();
        checkout.commit("crates/desktop/tests/themes.rs", "a test");
        assert_eq!(checkout.problems(), Vec::<String>::new());
        checkout.commit("crates/desktop/src/theme.rs", "lift quiet contrast");
        let problems = checkout.problems();
        assert_eq!(problems.len(), 1);
        assert!(problems[0].starts_with("mocha: captured at "));
        assert!(problems[0].contains("crates/desktop/src/theme.rs"));
        checkout.record("mocha");
        assert_eq!(checkout.problems(), Vec::<String>::new());
    }

    #[test]
    fn merging_main_keeps_captures_and_rebasing_onto_it_does_not() {
        let checkout = Checkout::new();
        checkout.git(&["switch", "-q", "main"]);
        checkout.commit("crates/desktop/src/pages.rs", "another page");
        checkout.git(&["switch", "-q", "themes"]);
        checkout.git(&["branch", "rebased"]);
        checkout.git(&["merge", "-q", "--no-edit", "main"]);
        assert_eq!(checkout.problems(), Vec::<String>::new());
        checkout.git(&["switch", "-q", "rebased"]);
        checkout.git(&["rebase", "-q", "main"]);
        assert!(checkout.problems()[0].contains("no commit on this branch has"));
    }
}
