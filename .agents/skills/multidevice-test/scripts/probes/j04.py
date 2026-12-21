"""Self-contained container probe for J04: effective config per computer and vault/canary secret trace.

Usage (expanded on remote host via `python3 -c <contents> ...args`):
  j04.py coord <coord_state_dir> <worker_name> <canary>
  j04.py worker <worker_state_dir> <canary>
"""

from __future__ import annotations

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
SECRET_NAME = "j04-canary"
CHECK_SCOPE = "Check secret · /bin/sh test"


def _die(msg: str) -> None:
    print(json.dumps({"ok": False, "error": msg}), file=sys.stderr)
    raise SystemExit(1)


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


def _setting_by_key(cfg: dict[str, Any], key: str) -> dict[str, Any] | None:
    for item in cfg.get("settings", []):
        if isinstance(item, dict) and item.get("key") == key:
            return item
    return None


def _run_coord(state_dir: Path, worker_name: str, canary: str) -> dict[str, Any]:
    canary_bytes = canary.encode("utf-8")
    if not canary_bytes:
        _die("canary must be non-empty")
    sock_path = _local_socket(state_dir)
    if not sock_path.exists():
        _die(f"coordinator local socket missing: {sock_path}")

    worker_node = _wait_for_worker(sock_path, worker_name, canary_bytes)

    coord_cfg = _require_type(
        _local_call(sock_path, {"type": "machine_configuration", "body": {"node": ""}}),
        "machine_configuration",
        "coord machine_configuration",
        canary_bytes,
    )
    _assert_no_canary_in_obj(coord_cfg, canary_bytes, "coord machine_configuration")

    worker_cfg = _require_type(
        _local_call(sock_path, {"type": "machine_configuration", "body": {"node": worker_node}}),
        "machine_configuration",
        "worker machine_configuration",
        canary_bytes,
    )
    _assert_no_canary_in_obj(worker_cfg, canary_bytes, "worker machine_configuration")

    if coord_cfg.get("node") == worker_cfg.get("node"):
        _die("coordinator and worker machine configurations unexpectedly share node key")
    if worker_cfg.get("machine") != worker_name:
        _die(f"worker machine label mismatch: {worker_cfg.get('machine')!r}")

    # Raw secret passed as Credential must be policy-clamped, never echoed verbatim.
    clamped_cfg = _require_type(
        _local_call(
            sock_path,
            {
                "type": "edit_machine_setting",
                "body": {"node": "", "key": "Credential", "value": canary},
            },
        ),
        "machine_configuration",
        "edit_machine_setting raw credential",
        canary_bytes,
    )
    _assert_no_canary_in_obj(clamped_cfg, canary_bytes, "edit_machine_setting raw credential")
    cred_clamped = _setting_by_key(clamped_cfg, "Credential")
    if not cred_clamped or cred_clamped.get("value") != "vault://restricted":
        _die(f"raw credential was not clamped to vault://restricted: {cred_clamped}")
    if not cred_clamped.get("policy_limit"):
        _die("clamped credential setting missing policy_limit explanation")

    # Valid vault reference is accepted cleanly without a policy clamp.
    vault_ref = f"vault://{SECRET_NAME}"
    ref_cfg = _require_type(
        _local_call(
            sock_path,
            {
                "type": "edit_machine_setting",
                "body": {"node": "", "key": "Credential", "value": vault_ref},
            },
        ),
        "machine_configuration",
        "edit_machine_setting vault ref",
        canary_bytes,
    )
    _assert_no_canary_in_obj(ref_cfg, canary_bytes, "edit_machine_setting vault ref")
    cred_ref = _setting_by_key(ref_cfg, "Credential")
    if not cred_ref or cred_ref.get("value") != vault_ref:
        _die(f"vault reference edit did not stick: {cred_ref}")
    if cred_ref.get("policy_limit"):
        _die(f"valid vault reference unexpectedly policy-clamped: {cred_ref.get('policy_limit')}")
    if ref_cfg.get("desired_revision") == clamped_cfg.get("desired_revision"):
        _die("credential revision did not advance after valid vault reference edit")

    # Worker sandbox override is clamped without changing coordinator Environment.
    coord_env_before = _setting_by_key(ref_cfg, "Environment")
    worker_env_cfg = _require_type(
        _local_call(
            sock_path,
            {
                "type": "edit_machine_setting",
                "body": {"node": worker_node, "key": "Environment", "value": "danger-full-access"},
            },
        ),
        "machine_configuration",
        "edit_machine_setting worker sandbox",
        canary_bytes,
    )
    _assert_no_canary_in_obj(worker_env_cfg, canary_bytes, "edit_machine_setting worker sandbox")
    worker_env = _setting_by_key(worker_env_cfg, "Environment")
    if not worker_env or worker_env.get("value") != "workspace-write":
        _die(f"worker Environment was not clamped to workspace-write: {worker_env}")
    if not worker_env.get("policy_limit"):
        _die("worker Environment clamp missing policy_limit explanation")

    coord_cfg_after = _require_type(
        _local_call(sock_path, {"type": "machine_configuration", "body": {"node": ""}}),
        "machine_configuration",
        "coord machine_configuration after worker edit",
        canary_bytes,
    )
    coord_env_after = _setting_by_key(coord_cfg_after, "Environment")
    if coord_env_before and coord_env_after and coord_env_after.get("value") != coord_env_before.get("value"):
        _die("worker Environment edit leaked onto coordinator configuration")

    # Push a real device setting from coordinator to worker and wait for convergence.
    dev_before = _require_type(
        _local_call(sock_path, {"type": "device_config", "body": {"device": worker_node}}),
        "output",
        "worker device_config before",
        canary_bytes,
    )
    base_rev = int(dev_before.get("revision", {}).get("desired", 0))
    set_reply = _require_type(
        _local_call(
            sock_path,
            {
                "type": "set_device_setting",
                "body": {
                    "device": worker_node,
                    "key": "cap",
                    "value": "two",
                    "base_revision": base_rev,
                },
            },
        ),
        "output",
        "set_device_setting cap=two",
        canary_bytes,
    )
    _assert_no_canary_in_obj(set_reply, canary_bytes, "set_device_setting cap=two")
    desired_rev = int(set_reply.get("revision", {}).get("desired", 0))
    if desired_rev != base_rev + 1:
        _die(f"expected desired revision {base_rev + 1}, got {desired_rev}")

    deadline = time.monotonic() + 35.0
    converged: dict[str, Any] | None = None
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
            int(rev.get("applied", -1)) == desired_rev
            and not rev.get("failed", False)
            and rev.get("installed", {}).get("cap") == "two"
            and cur.get("settings", {}).get("Cap", {}).get("desired") == "Two"
        ):
            converged = cur
            break
        time.sleep(0.5)
    if converged is None:
        _die(f"worker did not apply cap=two within 35s (last revision: {last_rev})")

    # Store real canary in vault, inject into child via CheckSecret, inspect disclosure event.
    _require_type(
        _local_call(
            sock_path,
            {"type": "store_credential", "body": {"name": SECRET_NAME, "value": canary}},
        ),
        "done",
        "store_credential",
        canary_bytes,
    )

    engine_records = _require_type(
        _local_call(sock_path, {"type": "records", "body": {"scope": "engine"}}),
        "records",
        "engine records",
        canary_bytes,
    )
    _assert_no_canary_in_obj(engine_records, canary_bytes, "engine records")
    rec_list = engine_records.get("records", []) if isinstance(engine_records, dict) else []
    if not any(isinstance(r, dict) and r.get("key") == f"desktop/secret/{SECRET_NAME}" for r in rec_list):
        _die(f"secret metadata missing from engine records for {SECRET_NAME}")

    _require_type(
        _local_call(sock_path, {"type": "check_secret", "body": {"name": SECRET_NAME}}),
        "done",
        "check_secret",
        canary_bytes,
    )

    vault_dir = state_dir / "vault"
    source_path = vault_dir / f".source-desktop-{SECRET_NAME}"
    sealed_path = vault_dir / f".sealed-desktop-{SECRET_NAME}"
    if not source_path.is_file():
        _die("vault source marker file missing after store_credential")
    vault_mode = source_path.read_text(encoding="utf-8", errors="replace").strip()
    if vault_mode == "sealed" and not sealed_path.is_file():
        _die("vault marked sealed but sealed ciphertext file is missing")
    if vault_mode not in ("sealed", "native"):
        _die(f"unexpected vault source mode: {vault_mode!r}")

    reads_path = vault_dir / ".reads"
    if not reads_path.is_file():
        _die("vault disclosure log (.reads) missing after check_secret")
    reads = json.loads(reads_path.read_text(encoding="utf-8"))
    if not any(
        isinstance(e, dict) and e.get("name") == SECRET_NAME and e.get("scope") == CHECK_SCOPE
        for e in reads
    ):
        _die("vault disclosure log missing matching check_secret event")

    status_reply = _require_type(
        _local_call(sock_path, {"type": "status"}),
        "status",
        "status",
        canary_bytes,
    )
    _assert_no_canary_in_obj(status_reply, canary_bytes, "status")

    scanned, hits = _scan_dir_for_canary(state_dir, canary_bytes)
    if hits:
        _die(f"canary leaked on coordinator disk in: {', '.join(hits[:10])}")

    # Remove secret and verify child check is now refused.
    _require_type(
        _local_call(sock_path, {"type": "remove_secret", "body": {"name": SECRET_NAME}}),
        "done",
        "remove_secret",
        canary_bytes,
    )
    _require_type(
        _local_call(sock_path, {"type": "check_secret", "body": {"name": SECRET_NAME}}),
        "refused",
        "check_secret after remove",
        canary_bytes,
    )

    return {
        "ok": True,
        "mode": "coord",
        "worker_node_present": bool(worker_node),
        "credential_clamped": cred_clamped.get("value"),
        "credential_ref": cred_ref.get("value"),
        "worker_env_clamped": worker_env.get("value"),
        "device_cap_desired_rev": desired_rev,
        "device_cap_applied_rev": int(converged["revision"]["applied"]),
        "vault_mode": vault_mode,
        "disclosure_events": len(reads),
        "removed_check_refused": True,
        "scanned_files": scanned,
        "canary_leaks": 0,
    }


def _run_worker(state_dir: Path, canary: str) -> dict[str, Any]:
    canary_bytes = canary.encode("utf-8")
    if not canary_bytes:
        _die("canary must be non-empty")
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

    scanned, hits = _scan_dir_for_canary(state_dir, canary_bytes)
    if hits:
        _die(f"canary leaked on worker disk in: {', '.join(hits[:10])}")

    return {
        "ok": True,
        "mode": "worker",
        "device_cap_installed": cap_value,
        "scanned_files": scanned,
        "canary_leaks": 0,
    }


def main(argv: list[str]) -> int:
    if len(argv) == 5 and argv[1] == "coord":
        summary = _run_coord(Path(argv[2]), argv[3], argv[4])
    elif len(argv) == 4 and argv[1] == "worker":
        summary = _run_worker(Path(argv[2]), argv[3])
    else:
        _die("usage: j04.py coord <state_dir> <worker_name> <canary> | worker <state_dir> <canary>")
        return 2
    print(json.dumps(summary))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
