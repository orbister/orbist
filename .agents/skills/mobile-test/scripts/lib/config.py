"""Shared configuration, toolchain discovery, and secret redaction for mobile-test."""

from __future__ import annotations

import datetime
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from typing import Any, Sequence

ANDROID_PACKAGE = "dev.orbist.android"
ALLOWED_ANDROID_PACKAGES = frozenset({ANDROID_PACKAGE, f"{ANDROID_PACKAGE}.test"})
ANDROID_ACTIVITY = "com.orbist.app.MainActivity"
IOS_BUNDLE_ID = "dev.orbist.ios"
PHONE_ADDR_DEFAULT = ""
PHONE_ADDR_ENV = "ORBIST_PHONE_ADDR"
PHONE_ADDR_MISSING_MSG = (
    "Phone TCP-IP address is not configured. Set ORBIST_PHONE_ADDR=<host>:5555 "
    "(or add ORBIST_PHONE_ADDR=<host>:5555 to untracked .agents/skills/mobile-test/state/local.env)."
)
PHONE_TAILSCALE_NAME = "redmi-note-14"

_REDACT_PATTERNS: list[tuple[re.Pattern[str], str]] = [
    (
        re.compile(
            r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z0-9 ]*PRIVATE KEY-----"
        ),
        "[REDACTED:PRIVATE_KEY]",
    ),
    (re.compile(r"(orbist://join\?[^\s\"']*?\bcode=)([^&\s\"']+)"), r"\1[REDACTED:CODE]"),
    (re.compile(r"(orbist://join\?[^\s\"']*?\bkey=)([^&\s\"']+)"), r"\1[REDACTED:KEY]"),
    (re.compile(r"\btskey-[A-Za-z0-9_-]{8,}\b"), "[REDACTED:TSKEY]"),
    (re.compile(r"\bgh[pousr]_[A-Za-z0-9_]{20,}\b"), "[REDACTED:GH_TOKEN]"),
    (re.compile(r"(?i)(Bearer\s+)[A-Za-z0-9._~+/-]{12,}=*"), r"\1[REDACTED:BEARER]"),
    (
        re.compile(
            r'(?i)(\b(?:token|secret|password|passwd|api[_-]?key|code)["\']?\s*[:=]\s*["\']?)([^\s"\',;}{]{6,})(["\']?)'
        ),
        r"\1[REDACTED:SECRET]\3",
    ),
]


def skill_dir() -> Path:
    return Path(__file__).resolve().parents[2]


def repo_root() -> Path:
    return skill_dir().parents[2]


def state_dir() -> Path:
    override = os.environ.get("ORBIST_MOBILE_TEST_STATE_DIR")
    if override:
        return Path(override).expanduser()
    return skill_dir() / "state"


def runs_dir() -> Path:
    return state_dir() / "runs"


def apk_cache_dir() -> Path:
    return state_dir() / "apk-cache"


def utc_now() -> str:
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def run_stamp() -> str:
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%d-%H%M%SZ")


def _read_local_env(name: str, extra_paths: Sequence[Path] = ()) -> str | None:
    prefix = f"{name}="
    candidates = [state_dir() / "local.env", repo_root() / ".env", *extra_paths]
    seen: set[Path] = set()
    for path in candidates:
        resolved = path.resolve()
        if resolved in seen or not resolved.is_file():
            continue
        seen.add(resolved)
        try:
            for raw_line in resolved.read_text(encoding="utf-8", errors="ignore").splitlines():
                line = raw_line.strip()
                if not line or line.startswith("#"):
                    continue
                if line.startswith("export "):
                    line = line[len("export "):].strip()
                if line.startswith(prefix):
                    parsed = line.split("=", 1)[1].strip().strip('"').strip("'")
                    if parsed:
                        return parsed
        except OSError:
            continue
    return None


def phone_addr() -> str | None:
    val = os.environ.get(PHONE_ADDR_ENV, "").strip()
    if val:
        return val
    return _read_local_env(PHONE_ADDR_ENV)


def redact(text: str, extra_secrets: Sequence[str] = ()) -> str:
    out = text
    for secret in extra_secrets:
        if secret and len(secret) >= 6:
            out = out.replace(secret, "[REDACTED]")
    for pat, repl in _REDACT_PATTERNS:
        out = pat.sub(repl, out)
    return out


def run_cmd(
    argv: Sequence[str],
    *,
    timeout: int = 30,
    cwd: Path | None = None,
    env: dict[str, str] | None = None,
    input_text: str | None = None,
) -> dict[str, Any]:
    try:
        proc = subprocess.run(
            list(argv),
            cwd=str(cwd) if cwd else None,
            env=env,
            input=input_text,
            stdin=subprocess.DEVNULL if input_text is None else None,
            text=True,
            capture_output=True,
            timeout=timeout,
        )
        return {
            "exit_code": proc.returncode,
            "stdout": proc.stdout,
            "stderr": proc.stderr,
            "timed_out": False,
        }
    except subprocess.TimeoutExpired as exc:
        return {
            "exit_code": 124,
            "stdout": exc.stdout.decode("utf-8", "replace") if isinstance(exc.stdout, bytes) else (exc.stdout or ""),
            "stderr": exc.stderr.decode("utf-8", "replace") if isinstance(exc.stderr, bytes) else (exc.stderr or ""),
            "timed_out": True,
        }
    except FileNotFoundError as exc:
        return {
            "exit_code": 127,
            "stdout": "",
            "stderr": str(exc),
            "timed_out": False,
        }


def find_android_sdk() -> Path | None:
    candidates = [
        os.environ.get("ANDROID_HOME", ""),
        os.environ.get("ANDROID_SDK_ROOT", ""),
        str(Path.home() / ".local" / "share" / "android-sdk"),
        str(Path.home() / "Android" / "Sdk"),
        str(Path.home() / "Library" / "Android" / "sdk"),
        "/usr/lib/android-sdk",
    ]
    for cand in candidates:
        if not cand:
            continue
        p = Path(cand).expanduser()
        if p.is_dir() and ((p / "platform-tools").is_dir() or (p / "platforms").is_dir()):
            return p
    return None


def _is_box_adb_shim(path: str) -> bool:
    try:
        return Path(path).resolve().name == "box-adb"
    except OSError:
        return False


def find_adb() -> str | None:
    override = os.environ.get("ADB")
    if override and Path(override).is_file() and os.access(override, os.X_OK):
        return override
    which_adb = shutil.which("adb")
    if which_adb and Path(which_adb).is_file() and os.access(which_adb, os.X_OK) and not _is_box_adb_shim(which_adb):
        return which_adb
    sdk = find_android_sdk()
    if sdk:
        p = sdk / "platform-tools" / "adb"
        if p.is_file() and os.access(p, os.X_OK):
            return str(p)
    local_adb = str(Path.home() / ".local" / "bin" / "adb")
    if Path(local_adb).is_file() and os.access(local_adb, os.X_OK) and not _is_box_adb_shim(local_adb):
        return local_adb
    if which_adb and Path(which_adb).is_file() and os.access(which_adb, os.X_OK):
        return which_adb
    return None


def find_java_home() -> Path | None:
    env_home = os.environ.get("JAVA_HOME")
    if env_home and (Path(env_home) / "bin" / "java").is_file():
        return Path(env_home)
    mise = shutil.which("mise")
    if mise:
        for spec in ("java@temurin-21", "java"):
            res = run_cmd([mise, "where", spec], timeout=5)
            if res["exit_code"] == 0:
                p = Path(res["stdout"].strip())
                if (p / "bin" / "java").is_file():
                    return p
    mise_root = Path.home() / ".local" / "share" / "mise" / "installs" / "java"
    if mise_root.is_dir():
        for entry in sorted(mise_root.iterdir(), reverse=True):
            if (entry / "bin" / "java").is_file():
                return entry
    java = shutil.which("java")
    if java:
        resolved = Path(java).resolve()
        if resolved.parent.name == "bin":
            return resolved.parent.parent
    return None


def find_go_bin() -> Path | None:
    which_go = shutil.which("go")
    if (
        which_go
        and Path(which_go).is_file()
        and os.access(which_go, os.X_OK)
        and "mise/shims" not in Path(which_go).as_posix()
    ):
        return Path(which_go).parent
    mise = shutil.which("mise")
    if mise:
        for spec in ("go@1.27.4", "go"):
            res = run_cmd([mise, "where", spec], timeout=5)
            if res["exit_code"] == 0:
                p = Path(res["stdout"].strip()) / "bin"
                if (p / "go").is_file():
                    return p
    mise_root = Path.home() / ".local" / "share" / "mise" / "installs" / "go"
    if mise_root.is_dir():
        for entry in sorted(mise_root.iterdir(), reverse=True):
            if (entry / "bin" / "go").is_file():
                return entry / "bin"
    return Path(which_go).parent if which_go else None


def android_build_env() -> dict[str, str]:
    env = dict(os.environ)
    sdk = find_android_sdk()
    java_home = find_java_home()
    go_bin = find_go_bin()
    path_parts: list[str] = []
    if java_home:
        env["JAVA_HOME"] = str(java_home)
        path_parts.append(str(java_home / "bin"))
    if go_bin:
        path_parts.append(str(go_bin))
    if sdk:
        env["ANDROID_HOME"] = str(sdk)
        env["ANDROID_SDK_ROOT"] = str(sdk)
        path_parts.append(str(sdk / "platform-tools"))
        path_parts.append(str(sdk / "cmdline-tools" / "latest" / "bin"))
    if path_parts:
        env["PATH"] = ":".join(path_parts) + ":" + env.get("PATH", "")
    return env


def git_head_sha(root: Path | None = None) -> str:
    res = run_cmd(["git", "rev-parse", "--short", "HEAD"], cwd=root or repo_root(), timeout=5)
    return res["stdout"].strip() if res["exit_code"] == 0 else "unknown"


def tailscale_ipv4() -> str | None:
    for cli in ("tailscale", "/Applications/Tailscale.app/Contents/MacOS/Tailscale"):
        if not shutil.which(cli) and not Path(cli).is_file():
            continue
        res = run_cmd([cli, "ip", "-4"], timeout=5)
        if res["exit_code"] == 0:
            line = res["stdout"].strip().splitlines()
            if line:
                return line[0].strip()
    return None


def emit_json(payload: dict[str, Any]) -> None:
    print(json.dumps(payload, indent=2, sort_keys=True), flush=True)


def log(msg: str) -> None:
    print(f"[mobile-test] {msg}", file=sys.stderr, flush=True)
