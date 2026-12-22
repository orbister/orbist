#!/usr/bin/env python3
"""Fail when a LocalRequest variant has no constructing sender outside tests and handlers."""

from __future__ import annotations

import pathlib
import re
import sys
from dataclasses import dataclass

ROOT = pathlib.Path(__file__).resolve().parent.parent
LOCAL_RS = pathlib.Path("crates/protocol/src/local.rs")

# Handler, gate, trace, and fixture-adapter files match LocalRequest variants
# without sending them from a user-facing surface.
HANDLER_FILES = frozenset(
    {
        "crates/headless/src/service.rs",
        "crates/headless/src/remote.rs",
        "crates/headless/src/settings.rs",
        "crates/desktop/src/fixture_cloud.rs",
    }
)

RETIRED = "retired"
INTERNAL = "internal"
MISSING = "missing"


@dataclass(frozen=True)
class Entry:
    """Why a request has no sender. A missing sender names the open issue that adds it."""

    kind: str
    reason: str
    issue: int | None = None


# Requests without a production sender. Retired and internal requests need a reason;
# every other entry needs the issue that adds its sender. Stale entries fail this check.
ALLOWLIST: dict[str, Entry] = {
    "SetPower": Entry(
        RETIRED, "Retired by N12; the handler refuses with 'Power controls are unavailable'."
    ),
    "SaveRunbook": Entry(
        RETIRED, "Runbooks merged into skills (ADR 0020, PR #339); handler kept for older peers."
    ),
    "DeviceHealth": Entry(
        RETIRED, "Superseded by CloudStatus; read handler kept for older peers."
    ),
    "MachineConfiguration": Entry(
        RETIRED,
        "Superseded: EditMachineSetting and ResolveSettingConflict return the configuration.",
    ),
    "ResolveSync": Entry(RETIRED, "Superseded by ResolveConflicts."),
    "CopyRunbook": Entry(
        RETIRED, "Runbooks merged into skills (ADR 0020, PR #339); handler kept for older peers."
    ),
    "EnableRunbook": Entry(
        RETIRED, "Runbooks merged into skills (ADR 0020, PR #339); handler kept for older peers."
    ),
    "Revoke": Entry(
        RETIRED, "Superseded by the guided retirement and EmergencyRevoke; kept for older peers."
    ),
    "SetStandaloneHomes": Entry(
        RETIRED, "Standalone homes were removed; the handler refuses and says so."
    ),
    "QueueMobile": Entry(INTERNAL, "Mobile delivery queue hook (service/cloud/mobile.rs)."),
    "RequerySystem1": Entry(
        INTERNAL, "Mirror of the MCP system1_requery tool, which calls the engine directly."
    ),
    "CliVersions": Entry(MISSING, "CLI version list read. Desktop reads the local projection directly.", 389),
    "CloudStatus": Entry(MISSING, "Personal-cloud status read.", 389),
    "ContextUsage": Entry(MISSING, "Context usage read endpoint.", 389),
    "DecideRoute": Entry(MISSING, "Routing decision endpoint.", 389),
    "InvokeMediaProvider": Entry(MISSING, "Media provider invocation.", 389),
    "ExpireSession": Entry(MISSING, "Session expiry.", 389),
    "ApplySetting": Entry(MISSING, "Fleet setting installer.", 389),
    "AppliedSettings": Entry(MISSING, "Applied setting receipts.", 389),
    "ListKnowledge": Entry(MISSING, "Knowledge listing.", 389),
    "NoteKnowledgeUsed": Entry(MISSING, "Knowledge citation recorder.", 389),
}

ITEM_KEYWORDS = frozenset(
    {
        "fn", "mod", "impl", "struct", "enum", "union", "use", "const", "static", "type",
        "trait", "pub", "async", "unsafe", "extern", "macro_rules", "let", "crate",
    }
)
PUNCTUATION = sorted(
    [
        "<<=", ">>=", "...", "..=", "::", "=>", "==", "!=", "<=", ">=", "->", "..", "&&",
        "||", "+=", "-=", "*=", "/=", "%=", "^=", "&=", "|=",
    ],
    key=len,
    reverse=True,
)
OPENERS = {"(": ")", "[": "]", "{": "}"}
CLOSERS = frozenset(OPENERS.values())


def parse_variants(local_rs_text: str) -> list[str]:
    match = re.search(r"pub enum LocalRequest \{(.*?)\n\}", local_rs_text, re.S)
    if not match:
        raise ValueError("Could not locate `pub enum LocalRequest`")
    variants: list[str] = []
    depth = 0
    for token in tokens(match.group(1)):
        if token in OPENERS:
            depth += 1
        elif token in CLOSERS:
            depth -= 1
        elif depth == 0 and re.fullmatch(r"[A-Z][A-Za-z0-9_]*", token):
            variants.append(token)
    return variants


def tokens(source: str) -> list[str]:
    """Rust tokens without comments; every string, char or byte literal becomes `"`."""
    out: list[str] = []
    i, n = 0, len(source)
    while i < n:
        c = source[i]
        if c.isspace():
            i += 1
        elif source.startswith("//", i):
            end = source.find("\n", i)
            i = n if end == -1 else end
        elif source.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if source.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif source.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
        elif raw := re.match(r'(?:b|c)?r(#*)"', source[i:]):
            close = '"' + raw.group(1)
            end = source.find(close, i + raw.end())
            i = n if end == -1 else end + len(close)
            out.append('"')
        elif c == '"' or (c in "bc" and source.startswith('"', i + 1)):
            i += 1 if c == '"' else 2
            while i < n and source[i] != '"':
                i += 2 if source[i] == "\\" else 1
            i += 1
            out.append('"')
        elif c == "'" or (c == "b" and source.startswith("'", i + 1)):
            start = i + (1 if c == "'" else 2)
            if source.startswith("\\", start):
                end = source.find("'", start + 2)
                i = n if end == -1 else end + 1
                out.append('"')
            elif start + 1 < n and source[start + 1] == "'":
                i = start + 2
                out.append('"')
            else:
                word = re.match(r"[A-Za-z_][A-Za-z0-9_]*", source[start:])
                i = start + (word.end() if word else 0)
                out.append("'" + (word.group(0) if word else ""))
        elif word := re.match(r"(?:r#)?[A-Za-z_][A-Za-z0-9_]*", source[i:]):
            out.append(word.group(0).removeprefix("r#"))
            i += word.end()
        elif number := re.match(r"[0-9][0-9A-Za-z_]*", source[i:]):
            out.append(number.group(0))
            i += number.end()
        else:
            symbol = next((p for p in PUNCTUATION if source.startswith(p, i)), c)
            out.append(symbol)
            i += len(symbol)
    return out


def closing(toks: list[str], start: int) -> int:
    """Index just past the group opened at `start`."""
    depth = 0
    for index in range(start, len(toks)):
        if toks[index] in OPENERS:
            depth += 1
        elif toks[index] in CLOSERS:
            depth -= 1
            if depth == 0:
                return index + 1
    return len(toks)


def needs_test(predicate: list[str]) -> bool:
    """Whether a cfg predicate holds only in test builds."""

    def parse(at: int) -> tuple[bool, int]:
        name = predicate[at]
        if at + 1 < len(predicate) and predicate[at + 1] == "(":
            end = closing(predicate, at + 1)
            parts: list[bool] = []
            inner = at + 2
            while inner < end - 1:
                value, inner = parse(inner)
                parts.append(value)
                if inner < end - 1 and predicate[inner] == ",":
                    inner += 1
            if name == "all":
                return any(parts), end
            if name == "any":
                return bool(parts) and all(parts), end
            return False, end
        end = at + 1
        while end < len(predicate) and predicate[end] not in {",", ")"}:
            end += 1
        return name == "test" and end == at + 1, end

    return bool(predicate) and parse(0)[0]


def test_attribute(attribute: list[str]) -> bool:
    if attribute[:2] == ["cfg", "("]:
        return needs_test(attribute[2 : closing(attribute, 1) - 1])
    path = [token for token in attribute if token != "::"]
    return bool(path) and path[-1] in {"test", "bench"} and "(" not in attribute


def production(toks: list[str]) -> tuple[list[str], list[str]]:
    """Drop test-only items; return remaining tokens and names of `#[cfg(test)] mod x;`."""
    out: list[str] = []
    test_modules: list[str] = []
    i = 0
    while i < len(toks):
        if toks[i] == "#" and i + 2 < len(toks) and toks[i + 1] == "!" and toks[i + 2] == "[":
            end = closing(toks, i + 2)
            if test_attribute(toks[i + 3 : end - 1]):
                return [], test_modules
            out.extend(toks[i:end])
            i = end
            continue
        if not (toks[i] == "#" and i + 1 < len(toks) and toks[i + 1] == "["):
            out.append(toks[i])
            i += 1
            continue
        start = i
        test = False
        while i + 1 < len(toks) and toks[i] == "#" and toks[i + 1] == "[":
            end = closing(toks, i + 1)
            test = test or test_attribute(toks[i + 2 : end - 1])
            i = end
        if not test:
            out.extend(toks[start:i])
            continue
        item = i
        if toks[item : item + 1] == ["pub"] and toks[item + 1 : item + 2] == ["("]:
            item = closing(toks, item + 1)
        if toks[item : item + 1] == ["mod"] and toks[item + 2 : item + 3] == [";"]:
            test_modules.append(toks[item + 1])
        keyword = i < len(toks) and toks[i] in ITEM_KEYWORDS
        depth = 0
        while i < len(toks):
            token = toks[i]
            if token in OPENERS:
                if token == "{" and depth == 0:
                    i = closing(toks, i)
                    break
                depth += 1
            elif token in CLOSERS:
                if depth == 0:
                    break
                depth -= 1
            elif depth == 0 and (token == ";" or (token == "," and not keyword)):
                i += 1
                break
            i += 1
    return out, test_modules


def module_dir(rel_path: str) -> str:
    path = pathlib.PurePosixPath(rel_path)
    if path.name in {"mod.rs", "lib.rs", "main.rs"}:
        return path.parent.as_posix()
    return (path.parent / path.stem).as_posix()


def is_test_path(rel_path: str) -> bool:
    return (
        "/tests/" in rel_path
        or "/benches/" in rel_path
        or rel_path.endswith("/tests.rs")
        or rel_path.endswith("_tests.rs")
        or rel_path.endswith("_test.rs")
        or "/sim/" in rel_path
    )


def is_handler_path(rel_path: str) -> bool:
    return rel_path in HANDLER_FILES or rel_path.startswith("crates/headless/src/service/")


def request_names(toks: list[str]) -> set[str]:
    """`LocalRequest` and the names this file gives it with `as` or `type`."""
    names = {"LocalRequest"}
    for index, token in enumerate(toks):
        if token == "LocalRequest" and toks[index + 1 : index + 2] == ["as"]:
            names.add(toks[index + 2])
        if token == "type" and toks[index + 2 : index + 3] == ["="]:
            end = index + 3
            while end < len(toks) and toks[end] in {"::", "crate", "super", "self"} | {
                t for t in toks[end : end + 1] if re.fullmatch(r"[a-z_][a-z0-9_]*", t)
            }:
                end += 1
            if toks[end : end + 2] == ["LocalRequest", ";"]:
                names.add(toks[index + 1])
    return names


def inside_matches_pattern(toks: list[str], index: int) -> bool:
    """Whether `index` sits after the first top-level comma of a `matches!(...)`."""
    depth = 0
    comma = False
    for back in range(index - 1, -1, -1):
        token = toks[back]
        if token in CLOSERS:
            depth += 1
        elif token in OPENERS:
            if depth == 0:
                if toks[back - 2 : back] == ["matches", "!"]:
                    return comma
                comma = False
                if token == "{":
                    return False
            else:
                depth -= 1
        elif token == "," and depth == 0:
            comma = True
        elif token == ";" and depth == 0:
            return False
    return False


def struct_pattern(toks: list[str], close: int) -> bool:
    """Whether the braces that `close` ends belong to a struct pattern like `Foo { .. }`."""
    depth = 0
    for back in range(close - 1, 0, -1):
        if toks[back] in CLOSERS:
            depth += 1
        elif toks[back] in OPENERS:
            if depth == 0:
                return toks[back] == "{" and bool(re.fullmatch(r"[A-Z]\w*", toks[back - 1]))
            depth -= 1
    return False


def is_pattern(toks: list[str], index: int) -> bool:
    """Whether the variant path ending at `index` is a pattern rather than a value."""
    if inside_matches_pattern(toks, index):
        return True
    if toks[index - 3 : index - 2] == ["=>"]:
        return False
    after = index + 1
    if after < len(toks) and toks[after] in {"{", "("}:
        end = closing(toks, after)
        if toks[after] == "{" and toks[end - 2] == "..":
            return True
        after = end
    depth = 0
    for at in range(after, len(toks)):
        token = toks[at]
        if token == "{" and depth <= 0 and not re.fullmatch(r"[A-Z]\w*", toks[at - 1]):
            return False
        if token in OPENERS:
            depth += 1
        elif token in CLOSERS:
            if token == "}" and depth <= 0 and not struct_pattern(toks, at):
                return False
            depth -= 1
        elif depth <= 0 and token in {"=>", "="}:
            return True
        elif token == ";" or (token == "," and depth < 0):
            return False
    return False


def senders(toks: list[str], variants: set[str]) -> set[str]:
    names = request_names(toks)
    found: set[str] = set()
    for index in range(2, len(toks)):
        variant = toks[index]
        if (
            variant in variants
            and toks[index - 1] == "::"
            and toks[index - 2] in names
            and not is_pattern(toks, index)
        ):
            found.add(variant)
    return found


def find_unreachable(variants: list[str], sources: dict[str, str]) -> set[str]:
    production_sources: dict[str, list[str]] = {}
    excluded: set[str] = set()
    for path, text in sources.items():
        if is_test_path(path):
            continue
        kept, test_modules = production(tokens(text))
        production_sources[path] = kept
        for name in test_modules:
            excluded.add(f"{module_dir(path)}/{name}")
    variant_set = set(variants)
    reached: set[str] = set()
    for path, toks in production_sources.items():
        hidden = any(path == f"{m}.rs" or path.startswith(f"{m}/") for m in excluded)
        if hidden or is_handler_path(path):
            continue
        reached |= senders(toks, variant_set)
    return variant_set - reached


def allowlist_errors(name: str, entry: Entry) -> list[str]:
    if not entry.reason.strip():
        return [f"Allowlisted LocalRequest::{name} is missing a reason."]
    if entry.kind == MISSING:
        if entry.issue is None or entry.issue <= 0:
            return [f"Allowlisted LocalRequest::{name} needs the open issue that adds its sender."]
        return []
    if entry.kind not in {RETIRED, INTERNAL}:
        return [f"Allowlisted LocalRequest::{name} has unknown kind {entry.kind!r}."]
    return []


def check_repo(root: pathlib.Path, allowlist: dict[str, Entry] = ALLOWLIST) -> list[str]:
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
    for name, entry in sorted(allowlist.items()):
        errors.extend(allowlist_errors(name, entry))
        if name not in variant_set:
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
            "Wire a production caller (desktop, phone, CLI, or safe MCP tool), or allowlist "
            "the request in scripts/check_local_requests.py: retired and internal requests "
            "with a reason, any other with the open issue that adds its sender.",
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
