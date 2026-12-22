#!/usr/bin/env python3
"""Unit tests for scripts/check_local_requests.py."""

from __future__ import annotations

import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_local_requests as clr


def write_fixture(root: pathlib.Path, local_rs: str, files: dict[str, str]) -> None:
    local_path = root / clr.LOCAL_RS
    local_path.parent.mkdir(parents=True, exist_ok=True)
    local_path.write_text(local_rs)
    for rel, content in files.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)


class LocalRequestReachabilityTests(unittest.TestCase):
    def test_catches_unreachable_variant_and_ignores_handlers_and_tests(self) -> None:
        local_rs = """
pub enum LocalRequest {
    Reachable,
    Orphan {
        id: String,
    },
    MatchRhs,
    Internal,
}
"""
        files = {
            "crates/headless/src/service.rs": (
                "fn handle(r: LocalRequest) {\n"
                "    match r { LocalRequest::Orphan { .. } => {} _ => {} }\n"
                "}\n"
            ),
            "crates/headless/src/cli.rs": (
                "fn run(flag: bool) {\n"
                "    send(LocalRequest::Reachable);\n"
                "    let _ = match flag { true => LocalRequest::MatchRhs, false => LocalRequest::Reachable };\n"
                "}\n"
                "#[cfg(test)]\n"
                "mod tests {\n"
                "    fn t() { send(LocalRequest::Orphan { id: \"1\".into() }); }\n"
                "}\n"
            ),
            "crates/headless/tests/local_api.rs": (
                "fn t() { send(LocalRequest::Orphan { id: \"1\".into() }); }\n"
            ),
        }
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            write_fixture(root, local_rs, files)
            errors = clr.check_repo(root, {"Internal": "Internal test-only hook."})
            self.assertEqual(
                errors,
                [
                    "Unreachable LocalRequest::Orphan: no constructing sender outside tests and handlers."
                ],
            )

    def test_rejects_stale_and_blank_allowlist_entries(self) -> None:
        local_rs = """
pub enum LocalRequest {
    Wired,
    BlankReason,
}
"""
        files = {
            "crates/headless/src/cli.rs": "fn run() { send(LocalRequest::Wired); }\n",
        }
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            write_fixture(root, local_rs, files)
            errors = clr.check_repo(
                root,
                {
                    "Wired": "Now has a caller.",
                    "Gone": "No longer in enum.",
                    "BlankReason": "   ",
                },
            )
            self.assertIn(
                "Stale allowlist entry LocalRequest::Wired: variant now has a production sender.",
                errors,
            )
            self.assertIn(
                "Stale allowlist entry LocalRequest::Gone: variant no longer exists.",
                errors,
            )
            self.assertIn(
                "Allowlisted LocalRequest::BlankReason is missing a reason.",
                errors,
            )

    def test_repo_matches_allowlist(self) -> None:
        self.assertEqual(clr.check_repo(clr.ROOT), [])


if __name__ == "__main__":
    unittest.main()
