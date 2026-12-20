#![allow(clippy::unwrap_used)]

use std::{fs, path::Path, process::Command};

use tempfile::TempDir;

fn tree(source: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::create_dir(dir.path().join(".config")).unwrap();
    fs::write(
        dir.path().join(".config/kani.toml"),
        "[rules]\norbist-policy = [\"*\"]\n",
    )
    .unwrap();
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
    fn double() { let _ = super::double(kani::any()); }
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
        assert_eq!(super::double(x), x);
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

fn fixture(body: &str) -> TempDir {
    tree(&format!(
        "fn target() -> bool {{ true }}
        #[cfg(kani)] mod proofs {{ use super::*; {body} }}"
    ))
}

#[test]
fn list_each_case_once_without_proof_helpers() {
    let dir = fixture(
        "fn helper() {}
        #[kani::proof] fn target__one() { assert!(super::target()); }
        #[kani::proof] fn target__two() { assert!(super::target()); }",
    );
    let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("--root")
        .arg(dir.path())
        .args(["proofs", "--list"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"target__one\ntarget__two\n");
}

#[test]
fn require_inline_proofs_module_and_super_import() {
    for module in [
        "#[cfg(kani)] mod other { use super::*;",
        "#[cfg(test)] #[cfg(kani)] mod proofs { use super::*;",
        "#[cfg(any(test, kani))] mod proofs { use super::*;",
        "#[cfg(kani)] mod proofs {",
        "#[cfg(kani)] mod proofs { #[cfg(test)] use super::*;",
    ] {
        let dir = tree(&format!(
            "fn target() -> bool {{ true }} {module}
            #[kani::proof] fn target() {{ assert!(super::target()); }} }}"
        ));
        proofs(dir.path(), false);
    }
}

#[test]
fn reject_disabled_or_nested_harnesses() {
    for attr in [
        "#[test]",
        "#[cfg(test)]",
        "#[cfg(not(kani))]",
        "#[cfg(all(kani, test))]",
    ] {
        let dir = fixture(&format!(
            "{attr} #[kani::proof] fn target() {{ assert!(super::target()); }}"
        ));
        proofs(dir.path(), false);
    }
    proofs(
        fixture("mod nested { #[kani::proof] fn target() { assert!(super::super::target()); } }")
            .path(),
        false,
    );
}

#[test]
fn require_direct_calls_in_executable_syntax() {
    for body in [
        "assert!(other::target());",
        "assert!(obj.target());",
        "assert!(target());",
        "assert!(!stringify!(super::target()).is_empty());",
        "opaque!(super::target() => true); assert!(true);",
        "fn unused() { assert!(super::target()); }",
        "#[cfg(test)] super::target(); assert!(true);",
    ] {
        let dir = fixture(&format!("#[kani::proof] fn target() {{ {body} }}"));
        assert!(
            proofs(dir.path(), false).contains("no matching harness calls"),
            "{body}"
        );
    }
}

#[test]
fn validate_every_case_even_with_a_valid_sibling() {
    for (case, reason) in [
        (
            "fn target__empty() { super::target(); }",
            "has no assertion",
        ),
        (
            "fn target__test() { super::target(); #[cfg(test)] assert!(true); }",
            "has no assertion",
        ),
        (
            "fn target__missing() { assert!(true); }",
            "no matching harness calls",
        ),
        (
            "fn target__ok() { assert!(super::target()); }",
            "duplicate harness name",
        ),
        (
            "fn target__() { assert!(super::target()); }",
            "no matching production",
        ),
    ] {
        let dir = fixture(&format!(
            "#[kani::proof] fn target__ok() {{ assert!(super::target()); }} #[kani::proof] {case}"
        ));
        assert!(proofs(dir.path(), false).contains(reason), "{case}");
    }
}

#[test]
fn distinguish_same_named_functions_in_inline_modules() {
    let source = |extra: &str| {
        tree(&format!(
            "
        mod a {{ pub fn check() -> bool {{ true }} }}
        mod b {{ pub fn check() -> bool {{ true }} }}
        #[cfg(kani)] mod proofs {{
            use super::*;
            #[kani::proof] fn check__a() {{ assert!(matches!(a::check(), x if x)); }}
            {extra}
        }}"
        ))
    };
    assert!(proofs(source("").path(), false).contains("b::check"));
    proofs(
        source("#[kani::proof] fn check__b() { kani::assert(super::b::check(), \"b\"); }").path(),
        true,
    );
}

#[test]
fn report_default_trait_methods_but_not_required_signatures_or_test_modules() {
    let dir = tree(
        "trait Rule {
            fn required(&self);
            fn allowed(&self) -> bool { false }
        }
        #[cfg(test)] mod external;
        #[cfg(test)] #[path = \"test_helpers.rs\"] mod unit;",
    );
    let src = dir.path().join("crates/policy/src");
    fs::create_dir(src.join("external")).unwrap();
    for file in ["external.rs", "external/helper.rs", "test_helpers.rs"] {
        fs::write(src.join(file), "fn helper() {}").unwrap();
    }
    let log = proofs(dir.path(), false);
    assert!(log.contains("Rule::allowed") && log.contains("rule_allowed"));
    assert!(
        !log.contains("Rule::required") && !log.contains("helper"),
        "{log}"
    );
}

#[test]
fn require_named_targets_and_report_the_full_function_inventory() {
    let dir = tree(
        "fn decide() -> bool { true }
        fn write() {}
        #[cfg(kani)] mod proofs {
            use super::*;
            #[kani::proof] fn decide__allowed() { assert!(super::decide()); }
        }",
    );
    let manifest = dir.path().join(".config/kani.toml");
    fs::write(&manifest, "[rules]\norbist-policy = [\"lib.rs:decide\"]").unwrap();
    assert!(proofs(dir.path(), true).contains("1/2 production functions"));
    let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("--root")
        .arg(dir.path())
        .args(["proofs", "--all-functions"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("`write`: no harness"));
    for (target, error) in [
        ("\"lib.rs:write\"", "`write`: no harness"),
        ("\"lib.rs:missing\"", "unknown Kani target"),
        ("\"*\", \"*\"", "duplicate Kani targets"),
        ("", "empty or duplicate"),
    ] {
        fs::write(&manifest, format!("[rules]\norbist-policy = [{target}]")).unwrap();
        assert!(proofs(dir.path(), false).contains(error));
    }
}

#[test]
fn scope_lists_to_the_requested_group_and_reject_empty_or_duplicate_packages() {
    let dir = fixture("#[kani::proof] fn target() { assert!(super::target()); }");
    let manifest = dir.path().join(".config/kani.toml");
    for (group, error) in [
        ("orbist-policy = [\"*\"]", "Duplicate Kani package"),
        ("orbist-store = [\"*\"]", "No production functions"),
        ("", "Empty Kani group"),
    ] {
        fs::write(
            &manifest,
            format!("[rules]\norbist-policy = [\"*\"]\n[other]\n{group}"),
        )
        .unwrap();
        assert!(proofs(dir.path(), false).contains(error));
    }
    for (group, valid) in [("rules", true), ("missing", false)] {
        let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .arg("--root")
            .arg(dir.path())
            .args(["proofs", "--list", group])
            .output()
            .unwrap();
        assert_eq!(out.status.success(), valid);
        if valid {
            assert_eq!(out.stdout, b"target\n");
        }
    }
}
