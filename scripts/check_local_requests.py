#!/usr/bin/env python3
"""Fail when a LocalRequest variant has no constructing sender outside tests and handlers."""

from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
LOCAL_RS = pathlib.Path("crates/protocol/src/local.rs")

# Handler, gate, trace, and fixture-adapter files match LocalRequest variants
# without sending them from a user-facing surface.
HANDLER_FILES = frozenset(
    {
        "crates/headless/src/service.rs",
        "crates/headless/src/remote.rs",
        "crates/headless/src/settings.rs",
        "crates/headless/src/phone/mod.rs",
        "crates/desktop/src/fixture_cloud.rs",
    }
)

# Short allowlist for requests without a production caller, each with a reason.
# Stale entries (removed variants or variants that gained a caller) fail this check.
ALLOWLIST: dict[str, str] = {
    # Retired / superseded
    "SetPower": "Retired by N12; handler always refuses with 'Power controls are unavailable'.",
    "SaveRunbook": (
        "Deprecated by ADR 0020 (runbooks merged into skills in PR #339); "
        "wire handler kept for older peers."
    ),
    # Returned indirectly or replaced by newer request
    "DeviceHealth": (
        "Cloud read handler kept for peer compatibility; desktop reads health via CloudStatus."
    ),
    "MachineConfiguration": (
        "Read handler kept for compatibility; desktop receives MachineConfiguration replies "
        "from EditMachineSetting, ResolveSettingConflict, and SetStandaloneHomes."
    ),
    "SaveSecret": (
        "Metadata-only secret handler kept for API compatibility; desktop uses StoreCredential."
    ),
    "ResolveSync": (
        "Legacy sync conflict resolution handler; desktop uses ResolveConflicts."
    ),
    # Internal / low-level endpoints outside issue #262
    "QueueMobile": "Internal mobile delivery queue hook (service/cloud/mobile.rs).",
    "RequerySystem1": (
        "Local API mirror of MCP system1_requery tool; MCP invokes engine directly."
    ),
    "ContextUsage": "Read-only context usage endpoint; tracked outside #262.",
    "DecideRoute": "Routing decision preview endpoint; tracked outside #262.",
    "InvokeMediaProvider": "Gated media invocation endpoint; tracked outside #262.",
    "ExpireSession": "Session expiry hook for recovery drills; tracked outside #262.",
    "ApplySetting": "Low-level fleet installer endpoint; desktop uses SetDeviceSetting.",
    "AppliedSettings": "Read-only receipt listing for ApplySetting.",
    "ListKnowledge": "Read-only knowledge list API; desktop reads knowledge via View.",
    "NoteKnowledgeUsed": "Knowledge citation recorder; tracked outside #262.",
}


def parse_variants(local_rs_text: str) -> list[str]:
    match = re.search(r"pub enum LocalRequest \{(.*?)\n\}", local_rs_text, re.S)
    if not match:
        raise ValueError("Could not locate `pub enum LocalRequest`")
    variants: list[str] = []
    depth = 0
    for line in match.group(1).splitlines():
        stripped = line.strip()
        if depth == 0:
            variant_match = re.match(r"([A-Z][A-Za-z0-9_]*)\s*(\{|\(|,)", stripped)
            if variant_match:
                variants.append(variant_match.group(1))
        depth += line.count("{") - line.count("}")
        depth += line.count("(") - line.count(")")
    return variants


def is_test_path(rel_path: str) -> bool:
    return (
        "/tests/" in rel_path
        or rel_path.endswith("/tests.rs")
        or rel_path.endswith("_tests.rs")
        or rel_path.endswith("_test.rs")
        or "/sim/" in rel_path
    )


def is_handler_path(rel_path: str) -> bool:
    return rel_path in HANDLER_FILES or rel_path.startswith("crates/headless/src/service/")


def strip_cfg_test(source: str) -> str:
    """Drop #[cfg(test)] items so test-only callers never count as production callers."""
    lines = source.splitlines()
    out: list[str] = []
    skip_depth: int | None = None
    in_cfg_test = False
    for line in lines:
        stripped = line.strip()
        if skip_depth is not None:
            skip_depth += line.count("{") - line.count("}")
            if skip_depth <= 0:
                skip_depth = None
            continue
        if stripped == "#[cfg(test)]":
            in_cfg_test = True
            continue
        if in_cfg_test:
            in_cfg_test = False
            if "{" in line and not stripped.endswith(";"):
                skip_depth = line.count("{") - line.count("}")
                if skip_depth <= 0:
                    skip_depth = None
                continue
            if stripped.startswith("mod ") and stripped.endswith(";"):
                continue
            if stripped.startswith(("fn ", "pub fn ", "async fn ")):
                if "{" in line:
                    skip_depth = line.count("{") - line.count("}")
                    if skip_depth <= 0:
                        skip_depth = None
                continue
        out.append(line)
    return "\n".join(out)


def is_constructing_ref(lines: list[str], index: int, pattern: re.Pattern[str]) -> bool:
    code = lines[index].split("//", 1)[0]
    found = pattern.search(code)
    if not found:
        return False
    if "matches!(" in code[: found.start()]:
        return False
    if index > 0 and "matches!(" in lines[index - 1].split("//", 1)[0]:
        return False
    arrow = code.find("=>")
    if arrow != -1 and found.start() < arrow:
        return False
    if code.lstrip().startswith("|"):
        return False
    if code.rstrip().endswith("{"):
        for ahead in range(index + 1, min(index + 12, len(lines))):
            next_code = lines[ahead].split("//", 1)[0].strip()
            if next_code == "..":
                return False
            if next_code.startswith("}"):
                if "=>" in next_code:
                    return False
                break
    return True


def find_unreachable(
    variants: list[str], sources: dict[str, str]
) -> set[str]:
    prepared = {
        path: strip_cfg_test(text).splitlines()
        for path, text in sources.items()
        if not is_test_path(path) and not is_handler_path(path)
    }
    unreachable: set[str] = set()
    for variant in variants:
        pattern = re.compile(rf"(?:LocalRequest|Request)::{variant}\b")
        has_sender = any(
            is_constructing_ref(lines, idx, pattern)
            for lines in prepared.values()
            for idx in range(len(lines))
        )
        if not has_sender:
            unreachable.add(variant)
    return unreachable


def check_repo(root: pathlib.Path, allowlist: dict[str, str] = ALLOWLIST) -> list[str]:
    local_path = root / LOCAL_RS
    variants = parse_variants(local_path.read_text())
    variant_set = set(variants)
    sources: dict[str, str] = {}
    for rs_file in sorted((root / "crates").rglob("*.rs")):
        rel = rs_file.relative_to(root).as_posix()
        if "/target/" in rel or rel == LOCAL_RS.as_posix():
            continue
        sources[rel] = rs_file.read_text(errors="replace")
    unreachable = find_unreachable(variants, sources)
    errors: list[str] = []
    for name, reason in sorted(allowlist.items()):
        if not reason or not reason.strip():
            errors.append(f"Allowlisted LocalRequest::{name} is missing a reason.")
        elif name not in variant_set:
            errors.append(
                f"Stale allowlist entry LocalRequest::{name}: variant no longer exists."
            )
        elif name not in unreachable:
            errors.append(
                f"Stale allowlist entry LocalRequest::{name}: variant now has a production sender."
            )
    for name in sorted(unreachable - set(allowlist)):
        errors.append(
            f"Unreachable LocalRequest::{name}: no constructing sender outside tests and handlers."
        )
    return errors


def main() -> int:
    errors = check_repo(ROOT)
    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        print(
            "Wire a production caller (desktop, phone, CLI, or safe MCP tool) "
            "or allowlist internal/deprecated requests with a reason in "
            "scripts/check_local_requests.py.",
            file=sys.stderr,
        )
        return 1
    variants = parse_variants((ROOT / LOCAL_RS).read_text())
    print(
        f"LocalRequest reachability OK: {len(variants)} variants, "
        f"{len(ALLOWLIST)} allowlisted."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
