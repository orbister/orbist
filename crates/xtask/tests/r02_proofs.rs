#![allow(clippy::unwrap_used)]

use std::{fs, path::Path, process::Command};

use tempfile::TempDir;

fn tree(source: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("crates/policy/src/lib.rs");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, source).unwrap();
    dir
}

fn proofs(root: &Path, success: bool) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("--root")
        .arg(root)
        .arg("proofs")
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.success(), success, "{log}");
    log
}

#[test]
fn report_a_function_without_a_harness() {
    let dir = tree("pub fn double(x: u8) -> u8 { x }\n");
    let log = proofs(dir.path(), false);
    assert!(log.contains("crates/policy/src/lib.rs:1:"), "{log}");
    assert!(log.contains("`double`") && log.contains("expected harness `double`"));
}

#[test]
fn require_the_harness_to_call_its_function() {
    let dir = tree(
        "fn double(x: u8) -> u8 { x }
#[cfg(kani)]
mod proofs {
    use super::*;
    #[kani::proof]
    fn double() { let x: u8 = kani::any(); assert!(x == x); }
}
",
    );
    assert!(proofs(dir.path(), false).contains("no matching harness calls it"));
}

#[test]
fn require_an_assertion() {
    let dir = tree(
        "fn double(x: u8) -> u8 { x }
#[cfg(kani)]
mod proofs {
    use super::*;
    #[kani::proof]
    fn double() { let _ = double(kani::any()); }
}
",
    );
    assert!(proofs(dir.path(), false).contains("has no assertion"));
}

#[test]
fn require_cover_with_assume() {
    let dir = tree(
        "fn double(x: u8) -> u8 { x }
#[cfg(kani)]
mod proofs {
    use super::*;
    #[kani::proof]
    fn double() {
        let x: u8 = kani::any();
        kani::assume(x < 8);
        assert_eq!(double(x), x);
    }
}
",
    );
    let log = proofs(dir.path(), false);
    assert!(log.contains("harness `double` uses kani::assume without kani::cover!"));
    assert!(!log.contains("expected harness"));
}

#[test]
fn ignore_test_only_functions_and_pass_methods_with_case_suffixes() {
    let dir = tree(
        "pub struct HttpRule;
impl HttpRule {
    fn matches(&self, x: u8) -> bool { x > 1 }
}
#[cfg(test)]
fn helper() {}
#[cfg(test)]
mod tests { fn also_ignored() {} }
#[test]
fn unit() {}
#[cfg(kani)]
mod proofs {
    use super::*;
    #[kani::proof]
    fn http_rule_matches__bounded() {
        let x: u8 = kani::any();
        kani::assume(x < 8);
        kani::cover!(x > 1);
        assert_eq!(HttpRule.matches(x), x > 1);
    }
}
",
    );
    proofs(dir.path(), true);
}

#[test]
fn fail_when_no_production_function_exists() {
    let dir = tree("#[cfg(test)]\nfn only() {}\n");
    assert!(proofs(dir.path(), false).contains("No production functions"));
}
