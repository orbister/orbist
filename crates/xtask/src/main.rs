#[cfg(not(kani))]
mod captures;
#[cfg(not(kani))]
mod layout_tests;
#[cfg(not(kani))]
mod locales;
mod proofs;
mod release;
mod reuse;
mod scenarios;
mod snapshot;
mod trace_coverage;
mod verdicts;
mod wire_compat;

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

#[cfg(not(kani))]
use ra_ap_rustc_lexer::{FrontmatterAllowed, TokenKind, strip_shebang, tokenize};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[OsString]) -> Result<bool, String> {
    let (root, args) = match args {
        [flag, path, args @ ..] if flag == "--root" => (Path::new(path), args),
        _ => (
            Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")),
            args,
        ),
    };
    let root = root
        .canonicalize()
        .map_err(|error| format!("Cannot resolve the workspace root: {error}"))?;
    match args {
        #[cfg(not(kani))]
        [command] if command == "no-comments" => no_comments(&root),
        [command, flags @ ..] if command == "scenarios" => {
            let (require_all, no_pending) = scenario_flags(flags)?;
            scenarios::check(&root, require_all, no_pending)
        }
        [command] if command == "engine-plan" => scenarios::engine_plan(&root),
        [command, flag] if command == "snapshot" && flag == "--pending" => {
            let names: Vec<_> = verdicts::pending(&root)?
                .into_iter()
                .map(OsString::from)
                .collect();
            if names.is_empty() {
                println!("Every state has a current verdict.");
                return Ok(true);
            }
            snapshot::capture(&root, &names)
        }
        [command, flag, output] if command == "snapshot" && flag == "--all" => {
            snapshot::capture_all(&root, Path::new(output))
        }
        #[cfg(not(kani))]
        [command, main, branch] if command == "compare-captures" => {
            captures::compare(&root, Path::new(main), Path::new(branch))
        }
        [command, names @ ..] if command == "snapshot" => snapshot::capture(&root, names),
        #[cfg(not(kani))]
        [command] if command == "layout-tests" => layout_tests::check(&root),
        #[cfg(not(kani))]
        [command] if command == "locales" => locales::check(&root),
        [command] if command == "verdicts" => verdicts::check(&root),
        [command] if command == "release-boundary" => release::check(&root, None),
        [command, flag, binary] if command == "release-boundary" && flag == "--release-bin" => {
            release::check(&root, Some(Path::new(binary)))
        }
        [command] if command == "trace-coverage" => trace_coverage::check(&root),
        [command, args @ ..] if command == "proofs" => proofs::check(&root, args),
        [command] if command == "wire-compat" => Ok(wire_compat::check(&root)),
        [command] if command == "reuse" => reuse::check(&root, &root),
        [command, checkout] if command == "reuse" => reuse::check(&root, Path::new(checkout)),
        _ => Err(
            "Usage: cargo xtask [--root checkout] no-comments | scenarios [--require-all] [--no-pending] | engine-plan | snapshot [--pending | --all FOLDER | STATE ...] | compare-captures MAIN BRANCH | layout-tests | locales | verdicts | release-boundary [--release-bin PATH] | trace-coverage | wire-compat | proofs [--list [GROUP] | --all-functions] | reuse [checkout]"
                .to_owned(),
        ),
    }
}

fn scenario_flags(flags: &[OsString]) -> Result<(bool, bool), String> {
    let mut require_all = false;
    let mut no_pending = false;
    for flag in flags {
        match flag.to_str() {
            Some("--require-all") if !require_all => require_all = true,
            Some("--no-pending") if !no_pending => no_pending = true,
            _ => {
                return Err(format!(
                    "Unknown or repeated scenarios flag: {}",
                    flag.display()
                ));
            }
        }
    }
    Ok((require_all, no_pending))
}

#[cfg(not(kani))]
fn no_comments(root: &Path) -> Result<bool, String> {
    let tracked = std::process::Command::new("git")
        .args(["ls-files", "--deduplicate", "-z", "--", "*.rs"])
        .current_dir(root)
        .output()
        .map_err(|error| format!("Cannot run git ls-files: {error}"))?;
    if !tracked.status.success() {
        return Err(format!(
            "git ls-files failed: {}",
            String::from_utf8_lossy(&tracked.stderr).trim()
        ));
    }

    let mut clean = true;
    for path in tracked
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
    {
        #[cfg(unix)]
        let path = {
            use std::ffi::OsStr;
            use std::os::unix::ffi::OsStrExt;
            Path::new(OsStr::from_bytes(path))
        };
        #[cfg(not(unix))]
        let path = Path::new(
            std::str::from_utf8(path)
                .map_err(|error| format!("Git returned a path that is not UTF-8: {error}"))?,
        );
        let source = match read_text(&root.join(path)) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("{error}");
                clean = false;
                continue;
            }
        };
        for line in comment_lines(&source) {
            eprintln!("{}:{line}: Rust comment", path.display());
            clean = false;
        }
    }
    Ok(clean)
}

fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(not(kani))]
fn rust_tokens(source: &str) -> impl Iterator<Item = (TokenKind, &str)> {
    let source = source.trim_start_matches('\u{feff}');
    let source = &source[strip_shebang(source).unwrap_or(0)..];
    let mut offset = 0;
    tokenize(source, FrontmatterAllowed::Yes).map(move |token| {
        let start = offset;
        offset += token.len as usize;
        (token.kind, &source[start..offset])
    })
}

#[cfg(not(kani))]
fn is_comment(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::LineComment { .. } | TokenKind::BlockComment { .. }
    )
}

#[cfg(not(kani))]
fn comment_lines(source: &str) -> impl Iterator<Item = usize> {
    let mut line = 1;
    rust_tokens(source).filter_map(move |(kind, text)| {
        let start_line = line;
        line += text.bytes().filter(|byte| *byte == b'\n').count();
        is_comment(kind).then_some(start_line)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scenario_flags_in_either_order() {
        let parse =
            |flags: &[&str]| scenario_flags(&flags.iter().map(OsString::from).collect::<Vec<_>>());
        assert_eq!(parse(&[]), Ok((false, false)));
        assert_eq!(parse(&["--require-all"]), Ok((true, false)));
        assert_eq!(parse(&["--no-pending"]), Ok((false, true)));
        assert_eq!(parse(&["--require-all", "--no-pending"]), Ok((true, true)));
        assert_eq!(parse(&["--no-pending", "--require-all"]), Ok((true, true)));
        assert!(parse(&["--require-all", "--require-all"]).is_err());
        assert!(parse(&["--unknown"]).is_err());
    }

    #[test]
    fn finds_line_block_and_doc_comments() {
        let source = "#!/bin/rust-script\r\n//! inner\r\n/// outer\nfn main() { /* block */ } // end\n/** doc block */";
        assert_eq!(comment_lines(source).collect::<Vec<_>>(), [2, 3, 4, 4, 5]);
    }

    #[test]
    fn finds_nested_and_unterminated_block_comments() {
        let source = "/* outer\n  /* inner */\n*/\nfn main() {}\n/* unterminated";
        assert_eq!(comment_lines(source).collect::<Vec<_>>(), [1, 5]);
    }

    #[test]
    fn ignores_comment_text_in_literals() {
        let source = r##"
            const URL: &str = "https://example.test/* literal */";
            const MULTILINE: &str = r#"line one
                //! also a literal"#;
            const BYTES: &[u8] = br#"// raw bytes"#;
            const C_TEXT: &core::ffi::CStr = c"/* not a comment */";
            const SLASH: char = '/';
            const BYTE: u8 = b'/';
            fn borrow<'a>(s: &'a str) -> &'a str { s }
        "##;
        assert_eq!(comment_lines(source).next(), None);
    }

    #[test]
    fn modules_with_host_only_dependencies_are_left_out_of_kani_builds() -> Result<(), String> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let main = read_text(&dir.join("main.rs"))?;
        let lines: Vec<&str> = main.lines().collect();
        for (at, line) in lines.iter().enumerate() {
            let Some(module) = line
                .strip_prefix("mod ")
                .and_then(|rest| rest.strip_suffix(';'))
            else {
                continue;
            };
            let source = read_text(&dir.join(format!("{module}.rs")))?;
            if ["ra_ap_rustc_lexer", "rust_tokens", "image::"]
                .iter()
                .any(|dependency| source.contains(dependency))
            {
                assert_eq!(
                    at.checked_sub(1).map(|before| lines[before]),
                    Some("#[cfg(not(kani))]"),
                    "mod {module} uses a dependency that Kani builds leave out"
                );
            }
        }
        Ok(())
    }
}
