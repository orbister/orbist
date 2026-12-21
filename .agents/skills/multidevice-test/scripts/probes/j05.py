"""Self-contained container probe for J05: synced credential references (tokens never leave device).

Usage (expanded on remote host via `python3 -c <contents> ...args`):
  j05.py coord <coord_state_dir> <worker_name> <canary>
  j05.py worker <worker_state_dir> <canary>
"""

from __future__ import annotations

import base64
import hashlib
import json
import os
from pathlib import Path
import socket
import struct
import sys
import time
from typing import Any

UNIX_PATH_LIMIT = 108
MAX_FRAME_BYTES = 16 << 20
PROVIDER_NAME = "OpenRouter"
PROVIDER_VALUE = "open_router"


def _die(msg: str) -> None:
    print(json.dumps({"ok": False, "error": msg}), file=sys.stderr)
    raise SystemExit(1)


def _pi_reference(provider: str) -> str:
    digest = hashlib.sha256(provider.encode("utf-8")).digest()
    encoded = base64.urlsafe_b64encode(digest).rstrip(b"=").decode("ascii")
    return f"api-{encoded}"


def _local_socket(state_dir: Path) -> Path:
    direct = state_dir / "local.sock"
    if len(os.fsencode(str(direct))) < UNIX_PATH_LIMIT:
        return direct
    digest = hashlib.sha256(os.fsencode(str(state_dir))).digest()[:8].hex()
    return Path("/tmp") / f"orbist-{os.getuid()}" / f"{digest}.sock"


def _recv_exact(sock: socket.socket, n: int) -> bytes:
    buf = bytearray()
    while len(buf) < n:
        chunk = sock.recv(n - len(buf))
        if not chunk:
            raise EOFError("local socket closed before frame completed")
        buf.extend(chunk)
    return bytes(buf)


def _local_call(sock_path: Path, request: dict[str, Any], timeout: float = 15.0) -> dict[str, Any]:
    payload = json.dumps(request).encode("utf-8")
    frame = struct.pack("!I", len(payload)) + payload
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
        sock.settimeout(timeout)
        sock.connect(str(sock_path))
        sock.sendall(frame)
        length = struct.unpack("!I", _recv_exact(sock, 4))[0]
        if length > MAX_FRAME_BYTES:
            raise ValueError(f"reply frame too large: {length}")
        body = _recv_exact(sock, length)
    return json.loads(body.decode("utf-8"))


def _reply_type(reply: dict[str, Any]) -> str:
    return str(reply.get("type", ""))


def _require_type(reply: dict[str, Any], expected: str, label: str, canary_bytes: bytes) -> Any:
    if _reply_type(reply) != expected:
        raw = json.dumps(reply)
        reason = reply.get("body", {}).get("reason", "") if isinstance(reply.get("body"), dict) else ""
        if canary_bytes and canary_bytes.decode("utf-8", "ignore") in str(reason):
            reason = "[redacted]"
        if canary_bytes and canary_bytes.decode("utf-8", "ignore") in raw:
            _die(f"{label}: expected reply {expected}, got {_reply_type(reply)} (and reply leaked canary)")
        _die(f"{label}: expected reply {expected}, got {_reply_type(reply)}: {reason}")
    return reply.get("body")


def _assert_no_canary_in_obj(obj: Any, canary_bytes: bytes, label: str) -> None:
    if not canary_bytes:
        _die("canary must be non-empty")
    encoded = json.dumps(obj, sort_keys=True).encode("utf-8")
    if canary_bytes in encoded:
        _die(f"canary leaked in wire reply: {label}")


def _scan_dir_for_canary(root: Path, canary_bytes: bytes) -> tuple[int, list[str]]:
    if not canary_bytes:
        _die("canary must be non-empty")
    scanned = 0
    hits: list[str] = []
    if not root.exists():
        return 0, hits
    for dirpath, _dirnames, filenames in os.walk(root):
        for fname in filenames:
            fpath = Path(dirpath) / fname
            try:
                st = os.lstat(fpath)
            except FileNotFoundError:
                continue
            if (st.st_mode & 0o170000) != 0o100000:
                continue
            try:
                data = fpath.read_bytes()
            except OSError:
                continue
            scanned += 1
            if canary_bytes in data:
                hits.append(str(fpath.relative_to(root)))
    return scanned, hits


def _wait_for_worker(sock_path: Path, worker_name: str, canary_bytes: bytes, timeout: float = 25.0) -> str:
    deadline = time.monotonic() + timeout
    last_devices: list[str] = []
    while time.monotonic() < deadline:
        reply = _local_call(sock_path, {"type": "view"})
        body = _require_type(reply, "view", "view", canary_bytes)
        _assert_no_canary_in_obj(body, canary_bytes, "view")
        devices = body.get("fleet", {}).get("devices", []) if isinstance(body, dict) else []
        last_devices = [f"{d.get('name')}:{d.get('online')}" for d in devices if isinstance(d, dict)]
        for dev in devices:
            if isinstance(dev, dict) and dev.get("name") == worker_name and dev.get("online") is True:
                node = dev.get("node")
                if isinstance(node, str) and node:
                    return node
        time.sleep(0.25)
    _die(f"worker {worker_name!r} did not appear online within {timeout}s (seen: {last_devices})")
    raise AssertionError("unreachable")


def _run_coord(state_dir: Path, worker_name: str, canary: str) -> dict[str, Any]:
    canary_bytes = canary.encode("utf-8")
    if not canary_bytes:
        _die("canary must be non-empty")
    sock_path = _local_socket(state_dir)
    if not sock_path.exists():
        _die(f"coordinator local socket missing: {sock_path}")

    worker_node = _wait_for_worker(sock_path, worker_name, canary_bytes)
    pi_ref = _pi_reference(PROVIDER_NAME)

    # Initial state: reference absent on both coordinator and worker; selection refused.
    coord_initial = _require_type(
        _local_call(sock_path, {"type": "device_config", "body": {"device": None}}),
        "output",
        "coord device_config initial",
        canary_bytes,
    )
    if coord_initial.get("references", {}).get(PROVIDER_NAME, False) is not False:
        _die(f"expected {PROVIDER_NAME} reference absent before pi_key")
    coord_rev = int(coord_initial.get("revision", {}).get("desired", 0))

    worker_initial = _require_type(
        _local_call(sock_path, {"type": "device_config", "body": {"device": worker_node}}),
        "output",
        "worker device_config initial",
        canary_bytes,
    )
    if PROVIDER_NAME in worker_initial.get("references", {}):
        _die(f"worker unexpectedly exposes coordinator Pi reference {PROVIDER_NAME}")
    if worker_initial.get("references", {}).get("SystemCodex", False) is not False:
        _die("worker unexpectedly advertises SystemCodex without local opt-in")
    worker_rev = int(worker_initial.get("revision", {}).get("desired", 0))

    _require_type(
        _local_call(
            sock_path,
            {
                "type": "set_device_setting",
                "body": {
                    "device": None,
                    "key": "reference",
                    "value": PROVIDER_VALUE,
                    "base_revision": coord_rev,
                },
            },
        ),
        "refused",
        "coord select absent reference",
        canary_bytes,
    )

    # Store real canary token via PiKey; only reference metadata should be exposed.
    _require_type(
        _local_call(
            sock_path,
            {"type": "pi_key", "body": {"provider": PROVIDER_NAME, "key": canary}},
        ),
        "done",
        "pi_key",
        canary_bytes,
    )

    coord_after_key = _require_type(
        _local_call(sock_path, {"type": "device_config", "body": {"device": None}}),
        "output",
        "coord device_config after pi_key",
        canary_bytes,
    )
    _assert_no_canary_in_obj(coord_after_key, canary_bytes, "coord device_config after pi_key")
    if coord_after_key.get("references", {}).get(PROVIDER_NAME) is not True:
        _die(f"expected {PROVIDER_NAME} reference available after pi_key")

    worker_after_key = _require_type(
        _local_call(sock_path, {"type": "device_config", "body": {"device": worker_node}}),
        "output",
        "worker device_config after pi_key",
        canary_bytes,
    )
    _assert_no_canary_in_obj(worker_after_key, canary_bytes, "worker device_config after pi_key")
    if PROVIDER_NAME in worker_after_key.get("references", {}):
        _die(f"coordinator Pi reference {PROVIDER_NAME} leaked to worker references")

    # Coordinator accepts its own stored reference and applies immediately.
    coord_selected = _require_type(
        _local_call(
            sock_path,
            {
                "type": "set_device_setting",
                "body": {
                    "device": None,
                    "key": "reference",
                    "value": PROVIDER_VALUE,
                    "base_revision": coord_rev,
                },
            },
        ),
        "output",
        "coord select stored reference",
        canary_bytes,
    )
    _assert_no_canary_in_obj(coord_selected, canary_bytes, "coord select stored reference")
    sel_rev = coord_selected.get("revision", {})
    if (
        sel_rev.get("values", {}).get("reference") != PROVIDER_VALUE
        or sel_rev.get("installed", {}).get("reference") != PROVIDER_VALUE
        or sel_rev.get("applied") != sel_rev.get("desired")
        or sel_rev.get("failed", False)
    ):
        _die(f"coordinator failed to apply stored reference: {sel_rev}")

    # Worker refuses coordinator's Pi reference and any unadvertised system reference.
    _require_type(
        _local_call(
            sock_path,
            {
                "type": "set_device_setting",
                "body": {
                    "device": worker_node,
                    "key": "reference",
                    "value": PROVIDER_VALUE,
                    "base_revision": worker_rev,
                },
            },
        ),
        "refused",
        "worker refuse coordinator pi reference",
        canary_bytes,
    )
    _require_type(
        _local_call(
            sock_path,
            {
                "type": "set_device_setting",
                "body": {
                    "device": worker_node,
                    "key": "reference",
                    "value": "system_codex",
                    "base_revision": worker_rev,
                },
            },
        ),
        "refused",
        "worker refuse unadvertised system_codex",
        canary_bytes,
    )

    # Confirm reference metadata (api-<hash>) exists without raw canary bytes.
    engine_records = _require_type(
        _local_call(sock_path, {"type": "records", "body": {"scope": "engine"}}),
        "records",
        "engine records",
        canary_bytes,
    )
    _assert_no_canary_in_obj(engine_records, canary_bytes, "engine records")
    rec_list = engine_records.get("records", []) if isinstance(engine_records, dict) else []
    secret_entry = next(
        (r for r in rec_list if isinstance(r, dict) and r.get("key") == f"desktop/secret/{pi_ref}"),
        None,
    )
    if secret_entry is None:
        _die(f"expected secret metadata for {pi_ref} in engine records")
    if secret_entry.get("value", {}).get("protected") is not True:
        _die("stored Pi reference metadata should be marked protected")
    if secret_entry.get("value", {}).get("use_note") != PROVIDER_NAME:
        _die("stored Pi reference metadata has unexpected use_note")

    # Sync a real non-secret device setting to the worker over LAN and wait for convergence.
    cap_reply = _require_type(
        _local_call(
            sock_path,
            {
                "type": "set_device_setting",
                "body": {
                    "device": worker_node,
                    "key": "cap",
                    "value": "two",
                    "base_revision": worker_rev,
                },
            },
        ),
        "output",
        "worker set_device_setting cap=two",
        canary_bytes,
    )
    desired_worker_rev = int(cap_reply.get("revision", {}).get("desired", 0))
    deadline = time.monotonic() + 35.0
    converged = False
    last_rev: dict[str, Any] = {}
    while time.monotonic() < deadline:
        cur = _require_type(
            _local_call(sock_path, {"type": "device_config", "body": {"device": worker_node}}),
            "output",
            "worker device_config poll",
            canary_bytes,
        )
        _assert_no_canary_in_obj(cur, canary_bytes, "worker device_config poll")
        rev = cur.get("revision", {})
        last_rev = rev
        if (
            int(rev.get("applied", -1)) == desired_worker_rev
            and not rev.get("failed", False)
            and rev.get("installed", {}).get("cap") == "two"
        ):
            converged = True
            break
        time.sleep(0.5)
    if not converged:
        _die(f"worker did not apply cap=two within 35s (last revision: {last_rev})")

    # Verify vault sealing and zero plaintext canary anywhere on coordinator wire or disk.
    vault_dir = state_dir / "vault"
    source_path = vault_dir / f".source-desktop-{pi_ref}"
    sealed_path = vault_dir / f".sealed-desktop-{pi_ref}"
    if not source_path.is_file():
        _die("vault source marker missing for stored Pi reference")
    vault_mode = source_path.read_text(encoding="utf-8", errors="replace").strip()
    if vault_mode == "sealed" and not sealed_path.is_file():
        _die("vault marked sealed for Pi reference but sealed file is missing")
    if vault_mode not in ("sealed", "native"):
        _die(f"unexpected vault source mode: {vault_mode!r}")

    for label, req in [
        ("status", {"type": "status"}),
        ("coord_machine_config", {"type": "machine_configuration", "body": {"node": ""}}),
        ("worker_machine_config", {"type": "machine_configuration", "body": {"node": worker_node}}),
    ]:
        rep = _local_call(sock_path, req)
        _assert_no_canary_in_obj(rep, canary_bytes, label)

    scanned, hits = _scan_dir_for_canary(state_dir, canary_bytes)
    if hits:
        _die(f"canary leaked on coordinator disk in: {', '.join(hits[:10])}")

    # Clear reference, remove secret, confirm reference disappears and selection is refused again.
    coord_cleared = _require_type(
        _local_call(
            sock_path,
            {
                "type": "set_device_setting",
                "body": {
                    "device": None,
                    "key": "reference",
                    "value": "automatic",
                    "base_revision": int(sel_rev.get("desired", 0)),
                },
            },
        ),
        "output",
        "coord clear reference",
        canary_bytes,
    )
    cleared_rev = int(coord_cleared.get("revision", {}).get("desired", 0))
    _require_type(
        _local_call(sock_path, {"type": "remove_secret", "body": {"name": pi_ref}}),
        "done",
        "remove_secret pi_ref",
        canary_bytes,
    )
    coord_after_remove = _require_type(
        _local_call(sock_path, {"type": "device_config", "body": {"device": None}}),
        "output",
        "coord device_config after remove",
        canary_bytes,
    )
    if coord_after_remove.get("references", {}).get(PROVIDER_NAME, False) is not False:
        _die(f"{PROVIDER_NAME} reference remained available after remove_secret")
    _require_type(
        _local_call(
            sock_path,
            {
                "type": "set_device_setting",
                "body": {
                    "device": None,
                    "key": "reference",
                    "value": PROVIDER_VALUE,
                    "base_revision": cleared_rev,
                },
            },
        ),
        "refused",
        "coord select removed reference",
        canary_bytes,
    )

    return {
        "ok": True,
        "mode": "coord",
        "reference_id_prefix": "api-",
        "coord_selected_ref": PROVIDER_VALUE,
        "worker_refused_coord_ref": True,
        "worker_refused_unadvertised_ref": True,
        "worker_cap_applied_rev": desired_worker_rev,
        "vault_mode": vault_mode,
        "removed_ref_refused": True,
        "scanned_files": scanned,
        "canary_leaks": 0,
    }


def _run_worker(state_dir: Path, canary: str) -> dict[str, Any]:
    canary_bytes = canary.encode("utf-8")
    if not canary_bytes:
        _die("canary must be non-empty")
    pi_ref = _pi_reference(PROVIDER_NAME)
    cap_path = state_dir / "settings" / "device.Cap"
    deadline = time.monotonic() + 15.0
    cap_value = ""
    while time.monotonic() < deadline:
        if cap_path.is_file():
            cap_value = cap_path.read_text(encoding="utf-8", errors="replace").strip()
            if cap_value == "Two":
                break
        time.sleep(0.25)
    if cap_value != "Two":
        _die(f"expected worker settings/device.Cap == 'Two', got {cap_value!r}")

    # Worker must never hold coordinator's Pi vault reference or raw canary bytes.
    vault_dir = state_dir / "vault"
    if vault_dir.exists():
        for name in os.listdir(vault_dir):
            if pi_ref in name:
                _die("coordinator Pi vault entry appeared on worker")

    scanned, hits = _scan_dir_for_canary(state_dir, canary_bytes)
    if hits:
        _die(f"canary leaked on worker disk in: {', '.join(hits[:10])}")

    return {
        "ok": True,
        "mode": "worker",
        "device_cap_installed": cap_value,
        "worker_has_coord_pi_ref": False,
        "scanned_files": scanned,
        "canary_leaks": 0,
    }


def main(argv: list[str]) -> int:
    if len(argv) == 5 and argv[1] == "coord":
        summary = _run_coord(Path(argv[2]), argv[3], argv[4])
    elif len(argv) == 4 and argv[1] == "worker":
        summary = _run_worker(Path(argv[2]), argv[3])
    else:
        _die("usage: j05.py coord <state_dir> <worker_name> <canary> | worker <state_dir> <canary>")
        return 2
    print(json.dumps(summary))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
