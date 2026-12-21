"""Self-contained container probe for J09 (host kill, failover, checkpoint recovery).

Executed on the target host via ``python3 -c <contents> <subcommand> ...args``.
Uses only the Python 3 standard library and Orbist's local Unix-socket wire API.
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import signal
import socket
import stat
import struct
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

SOCKET_LIMIT = 108 if sys.platform.startswith("linux") else 104
DEFAULT_TIMEOUT = 90.0


def local_socket(state_dir: str | Path) -> Path:
    """Resolve Orbist's local Unix socket path (matching crates/headless/src/local/socket.rs)."""
    directory = Path(state_dir)
    direct = directory / "local.sock"
    if len(os.fsencode(direct)) < SOCKET_LIMIT:
        return direct
    digest = hashlib.sha256(os.fsencode(directory)).digest()[:8].hex()
    return Path("/tmp") / f"orbist-{os.getuid()}" / f"{digest}.sock"


def _recv_exact(sock: socket.socket, size: int) -> bytes:
    buf = bytearray()
    while len(buf) < size:
        chunk = sock.recv(size - len(buf))
        if not chunk:
            raise EOFError("local socket closed while reading frame")
        buf.extend(chunk)
    return bytes(buf)


def wire_call(state_dir: str | Path, request: dict[str, Any], timeout: float = 15.0) -> dict[str, Any]:
    """Send one length-prefixed JSON LocalRequest and return the decoded LocalReply."""
    sock_path = local_socket(state_dir)
    payload = json.dumps(request, separators=(",", ":")).encode("utf-8")
    frame = struct.pack("!I", len(payload)) + payload
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
        sock.settimeout(timeout)
        sock.connect(str(sock_path))
        sock.sendall(frame)
        header = _recv_exact(sock, 4)
        length = struct.unpack("!I", header)[0]
        body = _recv_exact(sock, length)
    return json.loads(body.decode("utf-8"))


def _write_executable(path: Path, body: str) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(body, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    return path


def cmd_setup_coord(coord_bin_dir: str) -> int:
    bin_path = Path(coord_bin_dir)
    if bin_path.exists():
        shutil.rmtree(bin_path)
    script = (
        "#!/bin/sh\n"
        'if [ "$1" = "--version" ]; then\n'
        '  echo "claude 9.9"\n'
        "  exit 0\n"
        "fi\n"
        'if [ "$*" = "auth status --json" ]; then\n'
        '  echo \'{"loggedIn":true}\'\n'
        "  exit 0\n"
        "fi\n"
        "read -r _line\n"
        "printf 'from-coordinator\\n' > checkpoint-artifact.txt\n"
        'echo \'{"type":"system","subtype":"init","session_id":"j09-session"}\'\n'
        "while read -r _wait; do :; done\n"
    )
    _write_executable(bin_path / "claude", script)
    print(f"COORD_FIXTURE_READY={bin_path}")
    return 0


def cmd_setup_standby(standby_bin_dir: str) -> int:
    bin_path = Path(standby_bin_dir)
    if bin_path.exists():
        shutil.rmtree(bin_path)
    script = (
        "#!/bin/sh\n"
        'if [ "$1" = "--version" ]; then\n'
        '  echo "claude 9.9"\n'
        "  exit 0\n"
        "fi\n"
        'if [ "$*" = "auth status --json" ]; then\n'
        '  echo \'{"loggedIn":true}\'\n'
        "  exit 0\n"
        "fi\n"
        "read -r _line\n"
        'case "$*" in\n'
        '  *"--resume j09-session"*) ;;\n'
        '  *) echo "missing --resume j09-session in args: $*" >&2; exit 1 ;;\n'
        "esac\n"
        "printf 'recovered-on-standby\\n' > recovered.txt\n"
        'echo \'{"type":"result","is_error":false,"session_id":"j09-session",'
        '"result":"recovered-after-kill","usage":{"input_tokens":4,"output_tokens":6}}\'\n'
    )
    _write_executable(bin_path / "claude", script)
    print(f"STANDBY_FIXTURE_READY={bin_path}")
    return 0


def _poll_view(
    state_dir: str | Path,
    predicate: Any,
    *,
    timeout: float,
    description: str,
) -> dict[str, Any]:
    deadline = time.monotonic() + timeout
    last_view: dict[str, Any] | None = None
    last_err: str | None = None
    while time.monotonic() < deadline:
        try:
            reply = wire_call(state_dir, {"type": "view"})
            if reply.get("type") == "view":
                view = reply["body"]
                last_view = view
                if predicate(view):
                    return view
            else:
                last_err = f"non-view reply: {reply}"
        except (OSError, EOFError) as exc:
            last_err = str(exc)
        time.sleep(0.25)
    raise RuntimeError(
        f"timed out waiting for {description}; last_err={last_err}; last_view={json.dumps(last_view)}"
    )


def cmd_submit_and_wait_checkpoint(state_dir: str, timeout: float = DEFAULT_TIMEOUT) -> int:
    # Ensure coordinator holds replicated authority before submitting work.
    _poll_view(
        state_dir,
        lambda v: v.get("fleet", {}).get("authority") is not None,
        timeout=min(timeout, 45.0),
        description="coordinator authority",
    )

    reply = wire_call(
        state_dir,
        {
            "type": "submit",
            "body": {
                "type": "ask",
                "body": {
                    "request": "j09-checkpoint-ask",
                    "target": "global",
                    "capture": {"type": "typed", "body": "checkpoint recovery before host kill"},
                },
            },
        },
    )
    if reply.get("type") != "accepted":
        raise RuntimeError(f"submit ask failed: {reply}")
    task_id = reply["body"]["task"]

    def checkpoint_confirmed(view: dict[str, Any]) -> bool:
        for run in view.get("runs", []):
            if run.get("task") == task_id:
                rec = run.get("recovery")
                if isinstance(rec, dict) and rec.get("confirmed_at") is not None:
                    return True
        return False

    view = _poll_view(
        state_dir,
        checkpoint_confirmed,
        timeout=timeout,
        description=f"confirmed checkpoint for {task_id}",
    )
    run = next(r for r in view["runs"] if r.get("task") == task_id)
    confirmed_at = int(run["recovery"]["confirmed_at"])
    print(f"TASK_ID={task_id}")
    print(f"CONFIRMED_AT={confirmed_at}")
    return 0


def find_coordinator_pids(state_dir: str, *, self_pid: int | None = None) -> list[int]:
    """Find PIDs of the coordinator process using `state_dir`."""
    me = os.getpid() if self_pid is None else self_pid
    pids: list[int] = []
    proc_root = Path("/proc")
    if proc_root.is_dir():
        for entry in proc_root.iterdir():
            if not entry.name.isdigit():
                continue
            pid = int(entry.name)
            if pid == me:
                continue
            try:
                raw = (entry / "cmdline").read_bytes()
            except OSError:
                continue
            argv = [part.decode("utf-8", errors="replace") for part in raw.split(b"\0") if part]
            if not argv:
                continue
            # Skip wrapper python3 -c commands (such as this probe itself).
            if os.path.basename(argv[0]).startswith("python"):
                continue
            if "coordinator" in argv and state_dir in argv:
                pids.append(pid)
        return sorted(pids)

    # Fallback for non-/proc platforms (e.g. macOS real tier).
    res = subprocess.run(
        ["ps", "-eo", "pid=,args="],
        capture_output=True,
        text=True,
        check=False,
    )
    for line in res.stdout.splitlines():
        parts = line.strip().split(None, 1)
        if len(parts) != 2 or not parts[0].isdigit():
            continue
        pid = int(parts[0])
        if pid == me:
            continue
        cmdline = parts[1]
        if "python" in cmdline.split()[0]:
            continue
        if "coordinator" in cmdline and state_dir in cmdline:
            pids.append(pid)
    return sorted(pids)


def cmd_kill_coordinator(state_dir: str, timeout: float = 10.0) -> int:
    pids = find_coordinator_pids(state_dir)
    if not pids:
        raise RuntimeError(f"no coordinator process found for state dir {state_dir}")
    for pid in pids:
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        alive = []
        for pid in pids:
            try:
                os.kill(pid, 0)
                alive.append(pid)
            except ProcessLookupError:
                pass
        if not alive:
            print(f"KILLED_COORDINATOR_PID={','.join(str(p) for p in pids)}")
            return 0
        time.sleep(0.1)
    raise RuntimeError(f"coordinator pid(s) still alive after SIGKILL: {pids}")


def cmd_verify_failover_and_recovery(
    standby_state_dir: str,
    task_id: str,
    original_confirmed_at_raw: str,
    timeout: float = DEFAULT_TIMEOUT,
) -> int:
    original_confirmed_at = int(original_confirmed_at_raw)

    # 1. Wait for standby to win election, automatically resume the task from the
    #    replicated checkpoint (--resume j09-session), and land it.
    def standby_recovered(view: dict[str, Any]) -> bool:
        if view.get("fleet", {}).get("authority") is None:
            return False
        for run in view.get("runs", []):
            if run.get("task") == task_id and run.get("status") == "landed":
                rec = run.get("recovery")
                return isinstance(rec, dict) and rec.get("confirmed_at") is not None
        return False

    view = _poll_view(
        standby_state_dir,
        standby_recovered,
        timeout=timeout,
        description=f"standby leadership and landed recovery for {task_id}",
    )
    authority = view["fleet"]["authority"]
    run = next(r for r in view["runs"] if r.get("task") == task_id)
    if run.get("detail") != "recovered-after-kill":
        raise RuntimeError(f"unexpected recovered run detail: {run}")
    rec = run["recovery"]
    restored_from = rec.get("restored_from")
    new_confirmed_at = int(rec["confirmed_at"])
    if restored_from != original_confirmed_at:
        raise RuntimeError(
            f"expected restored_from={original_confirmed_at}, got {restored_from} (recovery={rec})"
        )
    if new_confirmed_at <= original_confirmed_at:
        raise RuntimeError(
            f"expected new confirmed_at > {original_confirmed_at}, got {new_confirmed_at}"
        )

    # 2. Explicitly exercise RestoreCheckpoint on standby and verify restored files on disk.
    restore_reply = wire_call(
        standby_state_dir,
        {
            "type": "restore_checkpoint",
            "body": {"task": task_id, "at": new_confirmed_at},
        },
    )
    if restore_reply.get("type") != "done":
        raise RuntimeError(f"restore_checkpoint refused: {restore_reply}")

    state_path = Path(standby_state_dir)
    recovered_dirs = sorted(
        p for p in state_path.glob("recovered-*") if p.is_dir()
    )
    if not recovered_dirs:
        raise RuntimeError(f"no recovered-* directory found under {state_path}")
    latest_copy = recovered_dirs[-1]
    recovered_file = latest_copy / "recovered.txt"
    if not recovered_file.is_file() or "recovered-on-standby" not in recovered_file.read_text(encoding="utf-8"):
        raise RuntimeError(f"restored checkpoint copy missing recovered.txt: {latest_copy}")

    print(f"STANDBY_AUTHORITY={authority}")
    print(f"RESTORED_FROM={restored_from}")
    print(f"NEW_CONFIRMED_AT={new_confirmed_at}")
    print(f"RECOVERED_COPY={latest_copy}")
    print("J09_OK")
    return 0


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else list(argv)
    if not args:
        raise SystemExit(
            "usage: j09.py <setup-coord|setup-standby|submit-and-wait-checkpoint|kill-coordinator|verify-failover-and-recovery> ..."
        )
    cmd, rest = args[0], args[1:]
    if cmd == "setup-coord" and len(rest) == 1:
        return cmd_setup_coord(rest[0])
    if cmd == "setup-standby" and len(rest) == 1:
        return cmd_setup_standby(rest[0])
    if cmd == "submit-and-wait-checkpoint" and len(rest) == 1:
        return cmd_submit_and_wait_checkpoint(rest[0])
    if cmd == "kill-coordinator" and len(rest) == 1:
        return cmd_kill_coordinator(rest[0])
    if cmd == "verify-failover-and-recovery" and len(rest) == 3:
        return cmd_verify_failover_and_recovery(rest[0], rest[1], rest[2])
    raise SystemExit(f"invalid arguments for j09 probe: {args!r}")


if __name__ == "__main__":
    raise SystemExit(main())
