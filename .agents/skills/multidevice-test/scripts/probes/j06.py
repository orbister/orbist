#!/usr/bin/env python3
"""Self-contained remote probe for J06 (live -> stale -> recovered worker health).

Invoked by the journey runner via:
    ["probe:j06", "<phase>", ...args]
which expands to:
    ["python3", "-c", <this file>, "<phase>", ...args]
on the coordinator host. Uses only the Python standard library and Orbist's
local Unix socket wire protocol (4-byte big-endian length + JSON payload).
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
DEFAULT_STALE_WINDOW_MS = 15_000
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


def local_call(state_dir: str, request: dict[str, Any], timeout: float = 5.0) -> dict[str, Any]:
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


def fetch_status(state_dir: str, timeout: float = 5.0) -> dict[str, Any]:
    reply = local_call(state_dir, {"type": "status"}, timeout=timeout)
    if reply.get("type") != "status" or not isinstance(reply.get("body"), dict):
        raise RuntimeError(f"unexpected status reply: {reply!r}")
    return reply["body"]


def find_worker(view: dict[str, Any], worker_name: str) -> dict[str, Any] | None:
    for member in view.get("members", []):
        if member.get("name") == worker_name and member.get("role") == "worker":
            return member
    return None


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
                f"j06 {phase} timed out after {timeout_s:.1f}s; last={describe_last()!r}"
            )
        time.sleep(min(interval_s, remaining))


def probe_live(
    state_dir: str,
    worker_name: str,
    timeout_s: float = 45.0,
    stale_window_ms: int = DEFAULT_STALE_WINDOW_MS,
) -> dict[str, Any]:
    last: Any = None
    first_contact_ms: int | None = None

    def step() -> dict[str, Any] | None:
        nonlocal last, first_contact_ms
        try:
            view = fetch_status(state_dir)
        except TRANSIENT_ERRORS as exc:
            last = {"error": str(exc)}
            return None
        now_ms = view.get("now_ms")
        member = find_worker(view, worker_name)
        last = {"now_ms": now_ms, "member": member}
        if not isinstance(now_ms, int) or member is None:
            return None
        health = member.get("health")
        contact_ms = member.get("last_contact_ms")
        if health != "connected" or not isinstance(contact_ms, int) or contact_ms <= 0:
            return None
        age_ms = now_ms - contact_ms
        if age_ms < 0 or age_ms > stale_window_ms:
            return None
        if first_contact_ms is None:
            first_contact_ms = contact_ms
            return None
        if contact_ms <= first_contact_ms:
            return None
        return {
            "ok": True,
            "phase": "live",
            "worker": worker_name,
            "health": health,
            "first_contact_ms": first_contact_ms,
            "live_contact_ms": contact_ms,
            "now_ms": now_ms,
            "age_ms": age_ms,
            "delta_ms": contact_ms - first_contact_ms,
        }

    return _poll_until(timeout_s, 0.5, step, lambda: last, "live")


def probe_stale(
    state_dir: str,
    worker_name: str,
    prior_contact_ms: int,
    timeout_s: float = 50.0,
    stale_window_ms: int = DEFAULT_STALE_WINDOW_MS,
) -> dict[str, Any]:
    last: Any = None

    def step() -> dict[str, Any] | None:
        nonlocal last
        try:
            view = fetch_status(state_dir)
        except TRANSIENT_ERRORS as exc:
            last = {"error": str(exc)}
            return None
        now_ms = view.get("now_ms")
        member = find_worker(view, worker_name)
        last = {"now_ms": now_ms, "member": member}
        if not isinstance(now_ms, int) or member is None:
            return None
        health = member.get("health")
        contact_ms = member.get("last_contact_ms")
        last_failure = member.get("last_failure")
        if health != "unreachable" or not isinstance(contact_ms, int):
            return None
        if contact_ms < prior_contact_ms:
            return None
        age_ms = now_ms - contact_ms
        if age_ms <= stale_window_ms:
            return None
        if not isinstance(last_failure, str) or not last_failure.strip():
            return None
        return {
            "ok": True,
            "phase": "stale",
            "worker": worker_name,
            "health": health,
            "prior_contact_ms": prior_contact_ms,
            "stale_contact_ms": contact_ms,
            "now_ms": now_ms,
            "age_ms": age_ms,
            "last_failure": last_failure,
        }

    return _poll_until(timeout_s, 1.0, step, lambda: last, "stale")


def probe_recovered(
    state_dir: str,
    worker_name: str,
    stale_contact_ms: int,
    timeout_s: float = 65.0,
    stale_window_ms: int = DEFAULT_STALE_WINDOW_MS,
) -> dict[str, Any]:
    last: Any = None

    def step() -> dict[str, Any] | None:
        nonlocal last
        try:
            view = fetch_status(state_dir)
        except TRANSIENT_ERRORS as exc:
            last = {"error": str(exc)}
            return None
        now_ms = view.get("now_ms")
        member = find_worker(view, worker_name)
        last = {"now_ms": now_ms, "member": member}
        if not isinstance(now_ms, int) or member is None:
            return None
        health = member.get("health")
        contact_ms = member.get("last_contact_ms")
        if health != "connected" or not isinstance(contact_ms, int):
            return None
        if contact_ms <= stale_contact_ms:
            return None
        age_ms = now_ms - contact_ms
        if age_ms < 0 or age_ms > stale_window_ms:
            return None
        return {
            "ok": True,
            "phase": "recovered",
            "worker": worker_name,
            "health": health,
            "stale_contact_ms": stale_contact_ms,
            "recovered_contact_ms": contact_ms,
            "now_ms": now_ms,
            "age_ms": age_ms,
            "delta_ms": contact_ms - stale_contact_ms,
        }

    return _poll_until(timeout_s, 0.5, step, lambda: last, "recovered")


def main(argv: list[str]) -> int:
    if len(argv) < 3:
        print(
            "usage: j06.py <live|stale|recovered> <state_dir> <worker_name> [args...]",
            file=sys.stderr,
        )
        return 2
    phase, state_dir, worker_name = argv[0], argv[1], argv[2]
    try:
        if phase == "live":
            timeout_s = float(argv[3]) if len(argv) >= 4 else 45.0
            stale_window_ms = int(argv[4]) if len(argv) >= 5 else DEFAULT_STALE_WINDOW_MS
            out = probe_live(state_dir, worker_name, timeout_s, stale_window_ms)
        elif phase == "stale":
            if len(argv) < 4:
                raise ValueError("stale requires <prior_contact_ms>")
            prior_contact_ms = int(argv[3])
            timeout_s = float(argv[4]) if len(argv) >= 5 else 50.0
            stale_window_ms = int(argv[5]) if len(argv) >= 6 else DEFAULT_STALE_WINDOW_MS
            out = probe_stale(
                state_dir, worker_name, prior_contact_ms, timeout_s, stale_window_ms
            )
        elif phase == "recovered":
            if len(argv) < 4:
                raise ValueError("recovered requires <stale_contact_ms>")
            stale_contact_ms = int(argv[3])
            timeout_s = float(argv[4]) if len(argv) >= 5 else 65.0
            stale_window_ms = int(argv[5]) if len(argv) >= 6 else DEFAULT_STALE_WINDOW_MS
            out = probe_recovered(
                state_dir, worker_name, stale_contact_ms, timeout_s, stale_window_ms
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
