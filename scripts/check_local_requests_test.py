#!/usr/bin/env python3
"""Unit tests for scripts/check_local_requests.py."""

from __future__ import annotations

import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_local_requests as clr

LOCAL_RS = """
pub enum LocalRequest {
    Reachable,
    Orphan {
        id: String,
    },
    Tuple(u64),
}
"""
UNREACHABLE = (
    "Unreachable LocalRequest::{}: no constructing sender outside tests and handlers."
)


def write_fixture(root: pathlib.Path, local_rs: str, files: dict[str, str]) -> None:
    local_path = root / clr.LOCAL_RS
    local_path.parent.mkdir(parents=True, exist_ok=True)
    local_path.write_text(local_rs)
    for rel, content in files.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)


def errors_for(
    files: dict[str, str], allowlist: dict[str, clr.Entry] | None = None
) -> list[str]:
    with tempfile.TemporaryDirectory() as tmp:
        root = pathlib.Path(tmp)
        write_fixture(root, LOCAL_RS, files)
        return clr.check_repo(root, allowlist or {})


def orphan_only(body: str, path: str = "crates/headless/src/cli.rs") -> dict[str, str]:
    """A file that sends Reachable and Tuple and mentions Orphan only in `body`."""
    return {
        path: (
            "fn run() {\n"
            "    send(LocalRequest::Reachable);\n"
            "    send(LocalRequest::Tuple(1));\n"
            "}\n" + body
        )
    }


class LocalRequestReachabilityTests(unittest.TestCase):
    def assert_orphan_unreachable(self, body: str, path: str = "crates/headless/src/cli.rs"):
        self.assertEqual(errors_for(orphan_only(body, path)), [UNREACHABLE.format("Orphan")])

    def test_counts_values_in_calls_arms_blocks_and_closures(self) -> None:
        files = {
            "crates/desktop/src/a.rs": (
                "fn a(x: X) -> Option<LocalRequest> {\n"
                "    match x {\n"
                "        X::A => Some(LocalRequest::Reachable),\n"
                "        X::B => { let id = 1; LocalRequest::Orphan { id } }\n"
                "        X::C => None,\n"
                "    }\n"
                "}\n"
                "fn b(v: Vec<u64>) { v.into_iter().map(|n| LocalRequest::Tuple(n)); }\n"
            )
        }
        self.assertEqual(errors_for(files), [])

    def test_ignores_handlers_and_test_directories(self) -> None:
        self.assert_orphan_unreachable("")
        files = orphan_only("")
        files["crates/headless/src/service.rs"] = "fn h() { send(LocalRequest::Orphan { id }); }\n"
        files["crates/headless/tests/api.rs"] = "fn t() { send(LocalRequest::Orphan { id }); }\n"
        self.assertEqual(errors_for(files), [UNREACHABLE.format("Orphan")])

    def test_ignores_other_request_types(self) -> None:
        self.assert_orphan_unreachable("fn p() { send(PhoneRequest::Orphan { id }); }\n")
        self.assert_orphan_unreachable("fn p() { send(Request::Orphan { id }); }\n")

    def test_counts_real_aliases(self) -> None:
        files = orphan_only(
            "use orbist_protocol::{LocalRequest as Wire};\n"
            "fn p() { send(Wire::Orphan { id }); }\n"
        )
        self.assertEqual(errors_for(files), [])
        files = orphan_only("type Wire = orbist_protocol::LocalRequest;\nfn p() { send(Wire::Orphan { id }); }\n")
        self.assertEqual(errors_for(files), [])

    def test_ignores_strings_and_comments(self) -> None:
        self.assert_orphan_unreachable('fn s() { log("LocalRequest::Orphan { id }"); }\n')
        self.assert_orphan_unreachable('fn s() { log(r#"LocalRequest::Orphan"#); }\n')
        self.assert_orphan_unreachable("fn s() { /* send(LocalRequest::Orphan { id }); */ }\n")
        self.assert_orphan_unreachable(
            "/* outer /* nested */ send(LocalRequest::Orphan { id }); */\n"
        )
        self.assert_orphan_unreachable("// send(LocalRequest::Orphan { id });\n")

    def test_does_not_cut_lines_at_slashes_in_strings(self) -> None:
        files = orphan_only('fn u() { let u = "http://x"; send(LocalRequest::Orphan { id: u }); }\n')
        self.assertEqual(errors_for(files), [])

    def test_ignores_patterns(self) -> None:
        for body in [
            "fn m(r: LocalRequest) { match r { LocalRequest::Orphan { .. } => {} _ => {} } }\n",
            "fn m(r: LocalRequest) { match r {\n LocalRequest::Orphan { id } if id.is_empty() => {}\n _ => {} } }\n",
            "fn m(r: LocalRequest) { match r { LocalRequest::Reachable\n | LocalRequest::Orphan { .. } => {} _ => {} } }\n",
            "fn m(r: Option<LocalRequest>) { match r { Some(LocalRequest::Orphan { id }) => {} _ => {} } }\n",
            "fn m(r: LocalRequest) { if let LocalRequest::Orphan { id } = r { use_it(id); } }\n",
            "fn m(r: LocalRequest) { let LocalRequest::Orphan { id } = r else { return }; }\n",
            "fn m(r: &LocalRequest) -> bool { matches!(r, LocalRequest::Orphan { .. }) }\n",
            "fn m(r: &LocalRequest) -> bool {\n matches!(\n r,\n LocalRequest::Reachable | LocalRequest::Orphan { .. }\n )\n}\n",
            "fn m(r: (LocalRequest, u8)) { match r { (LocalRequest::Orphan { id }, 1) => {} _ => {} } }\n",
        ]:
            with self.subTest(body=body):
                self.assert_orphan_unreachable(body)

    def test_ignores_all_test_code(self) -> None:
        for body in [
            "#[cfg(test)]\nmod tests { fn t() { send(LocalRequest::Orphan { id }); } }\n",
            "#[cfg(all(test, unix))]\nmod tests { fn t() { send(LocalRequest::Orphan { id }); } }\n",
            "#[cfg(all(unix, any(test, debug_assertions), test))]\nfn t() { send(LocalRequest::Orphan { id }); }\n",
            "#[cfg(test)]\n#[allow(clippy::unwrap_used)]\npub(crate) mod tests {\n    fn t() { send(LocalRequest::Orphan { id }); }\n}\n",
            "#[test]\nfn t() { send(LocalRequest::Orphan { id }); }\n",
            "#[tokio::test]\nasync fn t() { send(LocalRequest::Orphan { id }); }\n",
            "#[allow(dead_code)]\n#[test]\nfn t() { send(LocalRequest::Orphan { id }); }\n",
        ]:
            with self.subTest(body=body):
                self.assert_orphan_unreachable(body)
        files = orphan_only("#[cfg(test)]\nmod helpers;\n", "crates/headless/src/cli/mod.rs")
        files["crates/headless/src/cli/helpers.rs"] = "fn t() { send(LocalRequest::Orphan { id }); }\n"
        self.assertEqual(errors_for(files), [UNREACHABLE.format("Orphan")])
        files = orphan_only("", "crates/headless/src/cli/mod.rs")
        files["crates/headless/src/cli/only.rs"] = (
            "#![cfg(test)]\nfn t() { send(LocalRequest::Orphan { id }); }\n"
        )
        self.assertEqual(errors_for(files), [UNREACHABLE.format("Orphan")])

    def test_keeps_production_code_next_to_test_code(self) -> None:
        for body in [
            "#[cfg(any(test, unix))]\nfn p() { send(LocalRequest::Orphan { id }); }\n",
            "#[cfg(not(test))]\nfn p() { send(LocalRequest::Orphan { id }); }\n",
            "#[cfg(test)]\nuse helpers::*;\nfn p() { send(LocalRequest::Orphan { id }); }\n",
            "#[cfg(test)]\nmod t { fn t() {} }\nfn p() { send(LocalRequest::Orphan { id }); }\n",
        ]:
            with self.subTest(body=body):
                self.assertEqual(errors_for(orphan_only(body)), [])

    def test_rejects_stale_and_incomplete_allowlist_entries(self) -> None:
        errors = errors_for(
            orphan_only(""),
            {
                "Reachable": clr.Entry(clr.INTERNAL, "Now has a caller."),
                "Gone": clr.Entry(clr.RETIRED, "No longer in enum."),
                "Orphan": clr.Entry(clr.MISSING, "No sender yet."),
                "Tuple": clr.Entry(clr.RETIRED, "   "),
            },
        )
        self.assertIn(
            "Stale allowlist entry LocalRequest::Reachable: variant now has a production sender.",
            errors,
        )
        self.assertIn("Stale allowlist entry LocalRequest::Gone: variant no longer exists.", errors)
        self.assertIn(
            "Allowlisted LocalRequest::Orphan needs the open issue that adds its sender.", errors
        )
        self.assertIn("Allowlisted LocalRequest::Tuple is missing a reason.", errors)

    def test_accepts_missing_sender_with_issue(self) -> None:
        errors = errors_for(orphan_only(""), {"Orphan": clr.Entry(clr.MISSING, "No sender.", 1)})
        self.assertEqual(errors, [])

    def test_every_repo_entry_is_retired_internal_or_tracked(self) -> None:
        for name, entry in clr.ALLOWLIST.items():
            with self.subTest(name=name):
                self.assertEqual(clr.allowlist_errors(name, entry), [])

    def test_repo_matches_allowlist(self) -> None:
        self.assertEqual(clr.check_repo(clr.ROOT), [])


if __name__ == "__main__":
    unittest.main()
