#!/usr/bin/env python3
"""Self-contained remote probe for J08 (coordinator failover & old-home fencing).

Invoked by the journey runner via:
    ["probe:j08", "<phase>", ...args]
which expands to:
    ["python3", "-c", <this file>, "<phase>", ...args]
on the target host. Uses only the Python standard library and Orbist's local
Unix socket wire protocol (4-byte big-endian length + JSON payload).
"""

from __future__ import annotations

import hashlib
import json
import os
import socket
import struct
import sys
import time
from typing import Any, Callable

SOCKET_NAME = "local.sock"
LINUX_UNIX_LIMIT = 108
MAX_FRAME_BYTES = 16 << 20
TRANSIENT_ERRORS = (
    FileNotFoundError,
    ConnectionRefusedError,
    ConnectionResetError,
    BrokenPipeError,
    TimeoutError,
    EOFError,
    OSError,
)
FENCING_MARKERS = ("older authority generation", "not leader")


def resolve_local_socket(state_dir: str) -> str:
    """Match crates/headless/src/local/socket.rs path resolution."""
    direct = os.path.join(state_dir, SOCKET_NAME)
    if len(os.fsencode(direct)) < LINUX_UNIX_LIMIT:
        return direct
    digest = hashlib.sha256(os.fsencode(state_dir)).hexdigest()[:16]
    uid = os.getuid()
    return os.path.join("/tmp", f"orbist-{uid}", f"{digest}.sock")


def _recv_exact(sock: socket.socket, n: int) -> bytes:
    buf = bytearray()
    while len(buf) < n:
        chunk = sock.recv(n - len(buf))
        if not chunk:
            raise EOFError(f"socket closed after {len(buf)}/{n} bytes")
        buf.extend(chunk)
    return bytes(buf)


def local_call(state_dir: str, request: dict[str, Any], timeout: float = 10.0) -> dict[str, Any]:
    """Send one LocalRequest over local.sock and decode one LocalReply."""
    path = resolve_local_socket(state_dir)
    payload = json.dumps(request).encode("utf-8")
    if len(payload) > MAX_FRAME_BYTES:
        raise ValueError(f"request frame too large: {len(payload)}")
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
        sock.settimeout(timeout)
        sock.connect(path)
        sock.sendall(struct.pack(">I", len(payload)) + payload)
        (length,) = struct.unpack(">I", _recv_exact(sock, 4))
        if length > MAX_FRAME_BYTES:
            raise ValueError(f"reply frame too large: {length}")
        body = _recv_exact(sock, length)
    return json.loads(body.decode("utf-8"))


def fetch_view(state_dir: str, timeout: float = 10.0) -> dict[str, Any]:
    reply = local_call(state_dir, {"type": "view"}, timeout=timeout)
    if reply.get("type") == "refused":
        reason = (reply.get("body") or {}).get("reason", "refused")
        raise PermissionError(f"view refused: {reason}")
    if reply.get("type") != "view" or not isinstance(reply.get("body"), dict):
        raise RuntimeError(f"unexpected view reply: {reply!r}")
    return reply["body"]


def create_workspace(state_dir: str, name: str, timeout: float = 15.0) -> dict[str, Any]:
    return local_call(state_dir, {"type": "create_workspace", "body": {"name": name}}, timeout=timeout)


def has_workspace(view: dict[str, Any], name: str) -> bool:
    return any(ws.get("name") == name for ws in view.get("workspaces", []))


def is_fencing_refusal(reason: str) -> bool:
    low = reason.lower()
    return any(marker in low for marker in FENCING_MARKERS)


def _poll_until(
    timeout_s: float,
    interval_s: float,
    step: Callable[[], dict[str, Any] | None],
    describe_last: Callable[[], Any],
    phase: str,
) -> dict[str, Any]:
    deadline = time.monotonic() + timeout_s
    while True:
        result = step()
        if result is not None:
            return result
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError(
                f"j08 {phase} timed out after {timeout_s:.1f}s; last={describe_last()!r}"
            )
        time.sleep(min(interval_s, remaining))


def probe_replicated(
    state_dir: str,
    coordinator_name: str,
    standby_name: str,
    witness_name: str,
    workspace_name: str,
    timeout_s: float = 60.0,
) -> dict[str, Any]:
    """Wait until quorum topology is healthy, then commit a pre-failover workspace."""
    last: Any = None

    def ready_step() -> dict[str, Any] | None:
        nonlocal last
        try:
            view = fetch_view(state_dir)
        except (*TRANSIENT_ERRORS, PermissionError) as exc:
            last = {"error": str(exc)}
            return None
        fleet = view.get("fleet") or {}
        authority = fleet.get("authority")
        standby = fleet.get("standby") or {}
        last = {"authority": authority, "standby": standby}
        if not isinstance(authority, int) or authority < 1:
            return None
        if standby.get("active") != coordinator_name:
            return None
        if standby.get("standby") != standby_name:
            return None
        if standby.get("witness") != witness_name:
            return None
        if standby.get("witness_reachable") is not True:
            return None
        if standby.get("last_confirmed_ms") is None:
            return None
        if standby.get("standby_behind") != 0:
            return None
        if standby.get("commit_index", 0) < 1:
            return None
        return view

    _poll_until(timeout_s, 0.5, ready_step, lambda: last, "replicated-ready")

    reply = create_workspace(state_dir, workspace_name)
    if reply.get("type") != "output":
        raise RuntimeError(f"pre-failover workspace write failed: {reply!r}")
    created = reply.get("body") or {}
    if created.get("name") != workspace_name:
        raise RuntimeError(f"unexpected workspace output: {reply!r}")

    after = fetch_view(state_dir)
    if not has_workspace(after, workspace_name):
        raise RuntimeError(f"pre-failover workspace {workspace_name!r} missing from coordinator view")
    fleet = after.get("fleet") or {}
    standby = fleet.get("standby") or {}
    authority = fleet.get("authority")
    commit_index = standby.get("commit_index", 0)
    if not isinstance(authority, int) or authority < 1:
        raise RuntimeError(f"lost authority after pre-failover write: {fleet!r}")
    return {
        "ok": True,
        "phase": "replicated",
        "active": standby.get("active"),
        "standby": standby.get("standby"),
        "witness": standby.get("witness"),
        "pre_generation": authority,
        "pre_commit_index": commit_index,
        "workspace": workspace_name,
    }


def probe_replica(
    state_dir: str,
    coordinator_name: str,
    standby_name: str,
    workspace_name: str,
    min_commit_index: int,
    timeout_s: float = 45.0,
) -> dict[str, Any]:
    """Confirm standby is following (not leading) and holds the replicated workspace."""
    last: Any = None

    def step() -> dict[str, Any] | None:
        nonlocal last
        try:
            view = fetch_view(state_dir)
        except (*TRANSIENT_ERRORS, PermissionError) as exc:
            last = {"error": str(exc)}
            return None
        fleet = view.get("fleet") or {}
        authority = fleet.get("authority")
        standby = fleet.get("standby") or {}
        ws_ok = has_workspace(view, workspace_name)
        commit_index = standby.get("commit_index", 0)
        last = {
            "authority": authority,
            "active": standby.get("active"),
            "commit_index": commit_index,
            "has_workspace": ws_ok,
        }
        if authority is not None:
            return None
        if not ws_ok or commit_index < min_commit_index:
            return None
        return {
            "ok": True,
            "phase": "replica",
            "standby": standby_name,
            "active": standby.get("active") or coordinator_name,
            "authority": authority,
            "commit_index": commit_index,
            "workspace": workspace_name,
        }

    return _poll_until(timeout_s, 0.5, step, lambda: last, "replica")


def probe_promoted(
    state_dir: str,
    coordinator_name: str,
    standby_name: str,
    witness_name: str,
    pre_generation: int,
    workspace_name: str,
    timeout_s: float = 65.0,
) -> dict[str, Any]:
    """Wait for standby to win majority election with witness and keep committed state."""
    last: Any = None

    def step() -> dict[str, Any] | None:
        nonlocal last
        try:
            view = fetch_view(state_dir)
        except (*TRANSIENT_ERRORS, PermissionError) as exc:
            last = {"error": str(exc)}
            return None
        fleet = view.get("fleet") or {}
        authority = fleet.get("authority")
        standby = fleet.get("standby") or {}
        election = standby.get("election") or {}
        votes = election.get("votes") or []
        required = election.get("required", 2)
        ws_ok = has_workspace(view, workspace_name)
        last = {
            "authority": authority,
            "active": standby.get("active"),
            "election": election,
            "has_workspace": ws_ok,
        }
        if not isinstance(authority, int) or authority <= pre_generation:
            return None
        if standby.get("active") != standby_name:
            return None
        if election.get("won") is not True:
            return None
        if election.get("deposed") != coordinator_name:
            return None
        if standby_name not in votes or witness_name not in votes or len(votes) < required:
            return None
        if not ws_ok:
            return None
        return {
            "ok": True,
            "phase": "promoted",
            "new_generation": authority,
            "pre_generation": pre_generation,
            "active": standby.get("active"),
            "deposed": election.get("deposed"),
            "votes": votes,
            "required": required,
            "commit_index": standby.get("commit_index", 0),
            "workspace": workspace_name,
        }

    return _poll_until(timeout_s, 0.5, step, lambda: last, "promoted")


def probe_fenced(
    state_dir: str,
    new_leader: str,
    workspace_name: str,
    timeout_s: float = 45.0,
    require_redirect: bool = False,
) -> dict[str, Any]:
    """Ensure the old coordinator refuses writes as fenced (split-brain prevented)."""
    last: Any = None
    phase = "redirected" if require_redirect else "fenced"

    def step() -> dict[str, Any] | None:
        nonlocal last
        try:
            reply = create_workspace(state_dir, workspace_name)
        except TRANSIENT_ERRORS as exc:
            last = {"error": str(exc)}
            return None
        last = reply
        rtype = reply.get("type")
        if rtype == "output":
            raise AssertionError(
                f"split-brain: old home accepted write {workspace_name!r}: {reply!r}"
            )
        if rtype != "refused":
            return None
        reason = str((reply.get("body") or {}).get("reason") or "")
        if require_redirect:
            if "not leader" in reason.lower() and new_leader in reason:
                return {
                    "ok": True,
                    "phase": phase,
                    "new_leader": new_leader,
                    "reason": reason,
                    "workspace": workspace_name,
                }
            return None
        if is_fencing_refusal(reason):
            return {
                "ok": True,
                "phase": phase,
                "new_leader": new_leader,
                "reason": reason,
                "workspace": workspace_name,
            }
        return None

    return _poll_until(timeout_s, 1.0, step, lambda: last, phase)


def probe_postwrite(
    state_dir: str,
    new_leader: str,
    new_generation: int,
    pre_workspace: str,
    post_workspace: str,
    timeout_s: float = 45.0,
) -> dict[str, Any]:
    """Commit a new write on the promoted leader and verify old home catches up."""
    deadline = time.monotonic() + timeout_s
    last: Any = None
    committed = False

    while True:
        try:
            view = fetch_view(state_dir)
            fleet = view.get("fleet") or {}
            standby = fleet.get("standby") or {}
            if has_workspace(view, post_workspace):
                committed = True
            last = {
                "authority": fleet.get("authority"),
                "standby_behind": standby.get("standby_behind"),
                "committed": committed,
            }
            if not committed:
                reply = create_workspace(state_dir, post_workspace)
                last = {"write_reply": reply}
                rtype = reply.get("type")
                if rtype == "output":
                    committed = True
                elif rtype == "refused":
                    reason = str((reply.get("body") or {}).get("reason") or "")
                    if is_fencing_refusal(reason):
                        raise AssertionError(
                            f"promoted leader {new_leader!r} was unexpectedly fenced: {reason}"
                        )
            if committed:
                view = fetch_view(state_dir)
                fleet = view.get("fleet") or {}
                standby = fleet.get("standby") or {}
                authority = fleet.get("authority")
                has_pre = has_workspace(view, pre_workspace)
                has_post = has_workspace(view, post_workspace)
                behind = standby.get("standby_behind")
                last = {
                    "authority": authority,
                    "has_pre": has_pre,
                    "has_post": has_post,
                    "standby_behind": behind,
                    "commit_index": standby.get("commit_index", 0),
                }
                if (
                    authority == new_generation
                    and has_pre
                    and has_post
                    and behind == 0
                ):
                    return {
                        "ok": True,
                        "phase": "postwrite",
                        "active": new_leader,
                        "new_generation": authority,
                        "pre_workspace": pre_workspace,
                        "post_workspace": post_workspace,
                        "commit_index": standby.get("commit_index", 0),
                        "standby_behind": behind,
                    }
        except AssertionError:
            raise
        except (*TRANSIENT_ERRORS, PermissionError) as exc:
            last = {"error": str(exc)}
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError(
                f"j08 postwrite timed out after {timeout_s:.1f}s; last={last!r}"
            )
        time.sleep(min(0.5, remaining))


def main(argv: list[str]) -> int:
    if len(argv) < 2:
        print("usage: j08.py <replicated|replica|promoted|fenced|redirected|postwrite> ...", file=sys.stderr)
        return 2
    phase = argv[0]
    try:
        if phase == "replicated":
            if len(argv) < 6:
                raise ValueError(
                    "replicated requires <state_dir> <coord> <standby> <witness> <workspace> [timeout_s]"
                )
            out = probe_replicated(
                argv[1],
                argv[2],
                argv[3],
                argv[4],
                argv[5],
                float(argv[6]) if len(argv) >= 7 else 60.0,
            )
        elif phase == "replica":
            if len(argv) < 6:
                raise ValueError(
                    "replica requires <state_dir> <coord> <standby> <workspace> <min_commit> [timeout_s]"
                )
            out = probe_replica(
                argv[1],
                argv[2],
                argv[3],
                argv[4],
                int(argv[5]),
                float(argv[6]) if len(argv) >= 7 else 45.0,
            )
        elif phase == "promoted":
            if len(argv) < 7:
                raise ValueError(
                    "promoted requires <state_dir> <coord> <standby> <witness> <pre_gen> <workspace> [timeout_s]"
                )
            out = probe_promoted(
                argv[1],
                argv[2],
                argv[3],
                argv[4],
                int(argv[5]),
                argv[6],
                float(argv[7]) if len(argv) >= 8 else 65.0,
            )
        elif phase in ("fenced", "redirected"):
            if len(argv) < 4:
                raise ValueError(
                    f"{phase} requires <state_dir> <new_leader> <workspace> [timeout_s]"
                )
            out = probe_fenced(
                argv[1],
                argv[2],
                argv[3],
                float(argv[4]) if len(argv) >= 5 else 45.0,
                require_redirect=(phase == "redirected"),
            )
        elif phase == "postwrite":
            if len(argv) < 6:
                raise ValueError(
                    "postwrite requires <state_dir> <new_leader> <new_gen> <pre_ws> <post_ws> [timeout_s]"
                )
            out = probe_postwrite(
                argv[1],
                argv[2],
                int(argv[3]),
                argv[4],
                argv[5],
                float(argv[6]) if len(argv) >= 7 else 45.0,
            )
        else:
            raise ValueError(f"unknown phase: {phase!r}")
    except Exception as exc:
        print(json.dumps({"ok": False, "phase": phase, "error": str(exc)}), file=sys.stderr)
        return 1
    print(json.dumps(out, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
