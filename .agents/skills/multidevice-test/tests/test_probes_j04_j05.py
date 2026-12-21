"""Unit tests for J04 and J05 journey definitions and self-contained probe scripts."""

from __future__ import annotations

import base64
import hashlib
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import unittest
from typing import Any, Callable

SKILL_DIR = Path(__file__).resolve().parent.parent
PROBES_DIR = SKILL_DIR / "scripts" / "probes"
JOURNEYS_DIR = SKILL_DIR / "journeys"
sys.path.insert(0, str(SKILL_DIR / "scripts"))

from lib.journeys import (  # noqa: E402
    find_unresolved_placeholders,
    human_tiers,
    load_journeys,
    resolve_journey,
)

CANARY = "ORBIST-CANARY-unit-test-9f3e21"
WORKER_NODE = "node-worker-c3"
COORD_NODE = "node-coord-c1"
WORKER_NAME = "c3"


def _pi_reference(provider: str) -> str:
    digest = hashlib.sha256(provider.encode("utf-8")).digest()
    return "api-" + base64.urlsafe_b64encode(digest).rstrip(b"=").decode("ascii")


def _recv_exact(conn: socket.socket, n: int) -> bytes:
    buf = bytearray()
    while len(buf) < n:
        chunk = conn.recv(n - len(buf))
        if not chunk:
            raise EOFError("closed")
        buf.extend(chunk)
    return bytes(buf)


class MockLocalServer:
    """Minimal Unix socket server speaking Orbist's 4-byte BE framed JSON local wire API."""

    def __init__(self, state_dir: Path, handler: Callable[[dict[str, Any]], dict[str, Any]]) -> None:
        self.sock_path = state_dir / "local.sock"
        self.handler = handler
        self.requests: list[dict[str, Any]] = []
        self._stop = threading.Event()
        self._srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self._srv.bind(str(self.sock_path))
        self._srv.listen(8)
        self._srv.settimeout(0.1)
        self._thread = threading.Thread(target=self._serve, daemon=True)

    def start(self) -> "MockLocalServer":
        self._thread.start()
        return self

    def close(self) -> None:
        self._stop.set()
        self._thread.join(timeout=2.0)
        self._srv.close()
        if self.sock_path.exists():
            self.sock_path.unlink()

    def __enter__(self) -> "MockLocalServer":
        return self.start()

    def __exit__(self, *exc: Any) -> None:
        self.close()

    def _serve(self) -> None:
        while not self._stop.is_set():
            try:
                conn, _ = self._srv.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            with conn:
                conn.settimeout(2.0)
                try:
                    length = struct.unpack("!I", _recv_exact(conn, 4))[0]
                    req = json.loads(_recv_exact(conn, length).decode("utf-8"))
                    self.requests.append(req)
                    reply = self.handler(req)
                    payload = json.dumps(reply).encode("utf-8")
                    conn.sendall(struct.pack("!I", len(payload)) + payload)
                except (EOFError, OSError, ValueError):
                    continue


def _run_probe(probe_name: str, args: list[str]) -> subprocess.CompletedProcess[str]:
    source = (PROBES_DIR / f"{probe_name}.py").read_text(encoding="utf-8")
    # Execute identically to the runner: python3 -c <contents> ...args with isolated env.
    env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin")}
    return subprocess.run(
        [sys.executable, "-c", source, *args],
        capture_output=True,
        text=True,
        env=env,
        timeout=20,
    )


class JourneySchemaTests(unittest.TestCase):
    def test_j04_and_j05_use_probes_and_resolve_ready(self) -> None:
        journeys = {j["id"]: j for j in load_journeys(JOURNEYS_DIR)}
        discovered = {
            "{headless} coordinator": {
                "options": ["--node", "--name", "--state", "--bind", "--port", "--offer", "--pin"]
            },
            "{headless} worker": {
                "options": ["--node", "--name", "--state", "--bind", "--port", "--pin", "--join"]
            },
            "{headless} remote-key": {"options": ["--state"]},
        }
        known_placeholders = {
            "headless",
            "coordinator",
            "worker",
            "coordinator_ip",
            "worker_ip",
            "coordinator_port",
            "worker_port",
            "coord_fp",
            "worker_fp",
            "pairing_token",
            "canary",
        }
        for jid, probe_tok in (("J04", "probe:j04"), ("J05", "probe:j05")):
            j = journeys[jid]
            res = resolve_journey(j, discovered)
            self.assertEqual(res["status"], "ready", f"{jid} failed resolve: {res}")
            self.assertEqual(res["unresolved_flags"], [])
            probe_steps = [
                s for s in j["steps"] if s["action"] == "exec" and s["command"][0] == probe_tok
            ]
            self.assertEqual(len(probe_steps), 2, f"{jid} should run coord and worker probes")
            # Worker must run in background (no --once) so coordinator config syncs live.
            worker_step = next(s for s in j["steps"] if s["id"] == "start-worker")
            self.assertTrue(worker_step.get("background"))
            self.assertEqual(worker_step.get("ready_regex"), "enrolled")
            self.assertNotIn("discover:--once", worker_step["command"])
            # All placeholders must be known runner placeholders or captures.
            for step in j["steps"]:
                if step["action"] == "exec":
                    found = {p.strip("{}") for p in find_unresolved_placeholders(step["command"])}
                    self.assertTrue(found <= known_placeholders, f"{jid}/{step['id']}: {found - known_placeholders}")
                    self.assertIn("{canary}", step.get("expect", {}).get("stdout_not_contains", []))
                    self.assertIn("{canary}", step.get("expect", {}).get("stderr_not_contains", []))

        self.assertEqual(human_tiers(journeys["J05"]), ["real"])

    def test_probe_scripts_are_compact_and_stdlib_only(self) -> None:
        for name in ("j04.py", "j05.py"):
            path = PROBES_DIR / name
            self.assertTrue(path.is_file(), name)
            raw = path.read_bytes()
            self.assertLess(len(raw), 24_000, f"{name} unexpectedly large: {len(raw)} bytes")


class ProbeJ04Tests(unittest.TestCase):
    def _make_handler(
        self,
        coord_dir: Path,
        *,
        clamp_raw_cred: bool = True,
        write_reads: bool = True,
        refuse_after_remove: bool = True,
        leak_in_view: bool = False,
    ) -> Callable[[dict[str, Any]], dict[str, Any]]:
        state = {
            "coord_rev": 1,
            "worker_rev": 1,
            "coord_cred": ("system", None),
            "worker_env": ("default", None),
            "cap_desired": 0,
            "cap_applied": 0,
            "cap_polls": 0,
            "secret_stored": False,
        }

        def handle(req: dict[str, Any]) -> dict[str, Any]:
            rtype = req["type"]
            body = req.get("body") or {}
            if rtype == "view":
                extra = CANARY if leak_in_view else ""
                return {
                    "type": "view",
                    "body": {
                        "fleet": {
                            "devices": [
                                {"name": WORKER_NAME, "node": WORKER_NODE, "online": True, "note": extra}
                            ]
                        }
                    },
                }
            if rtype == "status":
                return {"type": "status", "body": {"now_ms": 1000, "members": []}}
            if rtype == "machine_configuration":
                target = body.get("node", "")
                if target == WORKER_NODE:
                    val, lim = state["worker_env"]
                    env_row: dict[str, Any] = {"key": "Environment", "value": val}
                    if lim:
                        env_row["policy_limit"] = lim
                    return {
                        "type": "machine_configuration",
                        "body": {
                            "node": WORKER_NODE,
                            "machine": WORKER_NAME,
                            "desired_revision": f"rev {state['worker_rev']}",
                            "applied_revision": f"rev {state['worker_rev']}",
                            "settings": [env_row],
                        },
                    }
                val, lim = state["coord_cred"]
                cred_row: dict[str, Any] = {"key": "Credential", "value": val}
                if lim:
                    cred_row["policy_limit"] = lim
                return {
                    "type": "machine_configuration",
                    "body": {
                        "node": COORD_NODE,
                        "machine": "c1",
                        "desired_revision": f"rev {state['coord_rev']}",
                        "applied_revision": f"rev {state['coord_rev']}",
                        "settings": [cred_row, {"key": "Environment", "value": "default"}],
                    },
                }
            if rtype == "edit_machine_setting":
                target = body["node"]
                key = body["key"]
                val = body["value"]
                if target == "" and key == "Credential":
                    state["coord_rev"] += 1
                    if val.startswith("vault://"):
                        state["coord_cred"] = (val, None)
                    elif clamp_raw_cred:
                        state["coord_cred"] = (
                            "vault://restricted",
                            "Credentials must use a vault reference or system login",
                        )
                    else:
                        state["coord_cred"] = (val, None)
                    return handle({"type": "machine_configuration", "body": {"node": ""}})
                if target == WORKER_NODE and key == "Environment":
                    state["worker_rev"] += 1
                    state["worker_env"] = (
                        "workspace-write",
                        "Clamped to workspace-write by harness sandbox limit",
                    )
                    return handle({"type": "machine_configuration", "body": {"node": WORKER_NODE}})
                return {"type": "refused", "body": {"reason": "unexpected edit"}}
            if rtype == "device_config":
                if state["cap_desired"] > state["cap_applied"]:
                    state["cap_polls"] += 1
                    if state["cap_polls"] >= 2:
                        state["cap_applied"] = state["cap_desired"]
                installed = {"cap": "two"} if state["cap_applied"] > 0 else {}
                values = {"cap": "two"} if state["cap_desired"] > 0 else {}
                cap_setting: dict[str, Any] = {"value": "2" if state["cap_applied"] else "1"}
                if state["cap_desired"] > 0:
                    cap_setting["desired"] = "Two"
                return {
                    "type": "output",
                    "body": {
                        "target": WORKER_NODE,
                        "settings": {"Cap": cap_setting},
                        "revision": {
                            "desired": state["cap_desired"],
                            "applied": state["cap_applied"],
                            "values": values,
                            "installed": installed,
                            "failed": False,
                        },
                    },
                }
            if rtype == "set_device_setting":
                state["cap_desired"] += 1
                return {
                    "type": "output",
                    "body": {
                        "target": WORKER_NODE,
                        "revision": {
                            "desired": state["cap_desired"],
                            "applied": state["cap_applied"],
                            "values": {"cap": body["value"]},
                            "installed": {},
                            "failed": False,
                        },
                    },
                }
            if rtype == "store_credential":
                self.assertEqual(body["value"], CANARY)
                state["secret_stored"] = True
                vault = coord_dir / "vault"
                vault.mkdir(parents=True, exist_ok=True)
                (vault / f".source-desktop-{body['name']}").write_text("sealed", encoding="utf-8")
                (vault / f".sealed-desktop-{body['name']}").write_bytes(b"ORBISTVAULT\x01ciphertext")
                return {"type": "done"}
            if rtype == "records":
                recs = []
                if state["secret_stored"]:
                    recs.append(
                        {
                            "scope": "engine",
                            "key": "desktop/secret/j04-canary",
                            "value": {"name": "j04-canary", "use_note": "not in use", "protected": False},
                        }
                    )
                return {"type": "records", "body": {"records": recs}}
            if rtype == "check_secret":
                if not state["secret_stored"]:
                    if refuse_after_remove:
                        return {"type": "refused", "body": {"reason": "Secret check failed"}}
                    return {"type": "done"}
                if write_reads:
                    reads_path = coord_dir / "vault" / ".reads"
                    reads_path.write_text(
                        json.dumps(
                            [
                                {
                                    "name": body["name"],
                                    "scope": "Check secret · /bin/sh test",
                                    "seconds": 1700000000,
                                }
                            ]
                        ),
                        encoding="utf-8",
                    )
                return {"type": "done"}
            if rtype == "remove_secret":
                state["secret_stored"] = False
                return {"type": "done"}
            return {"type": "refused", "body": {"reason": f"unexpected {rtype}"}}

        return handle

    def test_j04_coord_and_worker_happy_path(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            coord_dir = Path(tmp) / "coord"
            worker_dir = Path(tmp) / "worker"
            coord_dir.mkdir()
            (worker_dir / "settings").mkdir(parents=True)
            (worker_dir / "settings" / "device.Cap").write_text("Two", encoding="utf-8")
            with MockLocalServer(coord_dir, self._make_handler(coord_dir)):
                res = _run_probe("j04", ["coord", str(coord_dir), WORKER_NAME, CANARY])
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertNotIn(CANARY, res.stdout + res.stderr)
            summary = json.loads(res.stdout)
            self.assertTrue(summary["ok"])
            self.assertEqual(summary["vault_mode"], "sealed")
            self.assertEqual(summary["canary_leaks"], 0)
            self.assertTrue(summary["removed_check_refused"])

            wres = _run_probe("j04", ["worker", str(worker_dir), CANARY])
            self.assertEqual(wres.returncode, 0, wres.stderr)
            self.assertNotIn(CANARY, wres.stdout + wres.stderr)
            self.assertEqual(json.loads(wres.stdout)["device_cap_installed"], "Two")

    def test_j04_rejects_canary_leaks_and_missing_invariants(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            # Leak in wire reply
            coord_dir = Path(tmp) / "leak_wire"
            coord_dir.mkdir()
            with MockLocalServer(coord_dir, self._make_handler(coord_dir, leak_in_view=True)):
                res = _run_probe("j04", ["coord", str(coord_dir), WORKER_NAME, CANARY])
            self.assertNotEqual(res.returncode, 0)
            self.assertNotIn(CANARY, res.stdout + res.stderr)

            # Raw credential not clamped
            coord_dir2 = Path(tmp) / "no_clamp"
            coord_dir2.mkdir()
            with MockLocalServer(coord_dir2, self._make_handler(coord_dir2, clamp_raw_cred=False)):
                res = _run_probe("j04", ["coord", str(coord_dir2), WORKER_NAME, CANARY])
            self.assertNotEqual(res.returncode, 0)
            self.assertNotIn(CANARY, res.stdout + res.stderr)

            # Missing .reads disclosure event
            coord_dir3 = Path(tmp) / "no_reads"
            coord_dir3.mkdir()
            with MockLocalServer(coord_dir3, self._make_handler(coord_dir3, write_reads=False)):
                res = _run_probe("j04", ["coord", str(coord_dir3), WORKER_NAME, CANARY])
            self.assertNotEqual(res.returncode, 0)
            self.assertIn(".reads", res.stderr)

            # Check succeeds after remove
            coord_dir4 = Path(tmp) / "no_remove_refuse"
            coord_dir4.mkdir()
            with MockLocalServer(coord_dir4, self._make_handler(coord_dir4, refuse_after_remove=False)):
                res = _run_probe("j04", ["coord", str(coord_dir4), WORKER_NAME, CANARY])
            self.assertNotEqual(res.returncode, 0)

            # Plaintext canary leaked on coordinator disk
            coord_dir5 = Path(tmp) / "disk_leak"
            coord_dir5.mkdir()
            (coord_dir5 / "leaked.log").write_text(f"oops {CANARY}", encoding="utf-8")
            with MockLocalServer(coord_dir5, self._make_handler(coord_dir5)):
                res = _run_probe("j04", ["coord", str(coord_dir5), WORKER_NAME, CANARY])
            self.assertNotEqual(res.returncode, 0)
            self.assertNotIn(CANARY, res.stdout + res.stderr)

            # Plaintext canary leaked on worker disk
            worker_dir = Path(tmp) / "worker_leak"
            (worker_dir / "settings").mkdir(parents=True)
            (worker_dir / "settings" / "device.Cap").write_text("Two", encoding="utf-8")
            (worker_dir / "debug.log").write_text(CANARY, encoding="utf-8")
            wres = _run_probe("j04", ["worker", str(worker_dir), CANARY])
            self.assertNotEqual(wres.returncode, 0)
            self.assertNotIn(CANARY, wres.stdout + wres.stderr)


class ProbeJ05Tests(unittest.TestCase):
    def _make_handler(
        self,
        coord_dir: Path,
        *,
        expose_on_worker: bool = False,
        allow_on_worker: bool = False,
        keep_after_remove: bool = False,
    ) -> Callable[[dict[str, Any]], dict[str, Any]]:
        pi_ref = _pi_reference("OpenRouter")
        state: dict[str, Any] = {
            "has_key": False,
            "coord_rev": 0,
            "coord_ref": "automatic",
            "worker_desired": 0,
            "worker_applied": 0,
            "worker_polls": 0,
        }

        def handle(req: dict[str, Any]) -> dict[str, Any]:
            rtype = req["type"]
            body = req.get("body") or {}
            if rtype == "view":
                return {
                    "type": "view",
                    "body": {
                        "fleet": {
                            "devices": [{"name": WORKER_NAME, "node": WORKER_NODE, "online": True}]
                        }
                    },
                }
            if rtype == "status":
                return {"type": "status", "body": {"now_ms": 1000, "members": []}}
            if rtype == "machine_configuration":
                return {"type": "machine_configuration", "body": {"node": body.get("node", ""), "settings": []}}
            if rtype == "device_config":
                dev = body.get("device")
                if dev is None:
                    return {
                        "type": "output",
                        "body": {
                            "target": COORD_NODE,
                            "references": {"OpenRouter": state["has_key"]},
                            "revision": {
                                "desired": state["coord_rev"],
                                "applied": state["coord_rev"],
                                "values": {"reference": state["coord_ref"]} if state["coord_rev"] else {},
                                "installed": {"reference": state["coord_ref"]} if state["coord_rev"] else {},
                                "failed": False,
                            },
                        },
                    }
                if state["worker_desired"] > state["worker_applied"]:
                    state["worker_polls"] += 1
                    if state["worker_polls"] >= 2:
                        state["worker_applied"] = state["worker_desired"]
                refs = {"SystemCodex": False, "SystemClaude": False, "SystemAgy": False}
                if expose_on_worker and state["has_key"]:
                    refs["OpenRouter"] = True
                return {
                    "type": "output",
                    "body": {
                        "target": WORKER_NODE,
                        "references": refs,
                        "revision": {
                            "desired": state["worker_desired"],
                            "applied": state["worker_applied"],
                            "values": {"cap": "two"} if state["worker_desired"] else {},
                            "installed": {"cap": "two"} if state["worker_applied"] else {},
                            "failed": False,
                        },
                    },
                }
            if rtype == "set_device_setting":
                dev = body.get("device")
                key = body["key"]
                val = body["value"]
                if dev is None and key == "reference":
                    if val == "open_router" and not state["has_key"]:
                        return {"type": "refused", "body": {"reason": "unsupported setting"}}
                    if body["base_revision"] != state["coord_rev"]:
                        return {"type": "refused", "body": {"reason": "stale revision"}}
                    state["coord_rev"] += 1
                    state["coord_ref"] = val
                    return handle({"type": "device_config", "body": {"device": None}})
                if dev == WORKER_NODE and key == "reference":
                    if allow_on_worker and val == "open_router":
                        return handle({"type": "device_config", "body": {"device": WORKER_NODE}})
                    return {"type": "refused", "body": {"reason": "unsupported setting"}}
                if dev == WORKER_NODE and key == "cap":
                    state["worker_desired"] += 1
                    return handle({"type": "device_config", "body": {"device": WORKER_NODE}})
                return {"type": "refused", "body": {"reason": "unsupported setting"}}
            if rtype == "pi_key":
                self.assertEqual(body["provider"], "OpenRouter")
                self.assertEqual(body["key"], CANARY)
                state["has_key"] = True
                vault = coord_dir / "vault"
                vault.mkdir(parents=True, exist_ok=True)
                (vault / f".source-desktop-{pi_ref}").write_text("sealed", encoding="utf-8")
                (vault / f".sealed-desktop-{pi_ref}").write_bytes(b"ORBISTVAULT\x01sealed-pi-key")
                return {"type": "done"}
            if rtype == "records":
                recs = []
                if state["has_key"]:
                    recs.append(
                        {
                            "scope": "engine",
                            "key": f"desktop/secret/{pi_ref}",
                            "value": {"name": pi_ref, "use_note": "OpenRouter", "protected": True},
                        }
                    )
                return {"type": "records", "body": {"records": recs}}
            if rtype == "remove_secret":
                if not keep_after_remove:
                    state["has_key"] = False
                return {"type": "done"}
            return {"type": "refused", "body": {"reason": f"unexpected {rtype}"}}

        return handle

    def test_j05_coord_and_worker_happy_path(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            coord_dir = Path(tmp) / "coord"
            worker_dir = Path(tmp) / "worker"
            coord_dir.mkdir()
            (worker_dir / "settings").mkdir(parents=True)
            (worker_dir / "settings" / "device.Cap").write_text("Two", encoding="utf-8")
            with MockLocalServer(coord_dir, self._make_handler(coord_dir)):
                res = _run_probe("j05", ["coord", str(coord_dir), WORKER_NAME, CANARY])
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertNotIn(CANARY, res.stdout + res.stderr)
            summary = json.loads(res.stdout)
            self.assertTrue(summary["ok"])
            self.assertTrue(summary["worker_refused_coord_ref"])
            self.assertTrue(summary["worker_refused_unadvertised_ref"])
            self.assertTrue(summary["removed_ref_refused"])
            self.assertEqual(summary["canary_leaks"], 0)

            wres = _run_probe("j05", ["worker", str(worker_dir), CANARY])
            self.assertEqual(wres.returncode, 0, wres.stderr)
            self.assertNotIn(CANARY, wres.stdout + wres.stderr)
            self.assertFalse(json.loads(wres.stdout)["worker_has_coord_pi_ref"])

    def test_j05_rejects_foreign_ref_and_worker_vault_leak(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            coord_dir = Path(tmp) / "expose"
            coord_dir.mkdir()
            with MockLocalServer(coord_dir, self._make_handler(coord_dir, expose_on_worker=True)):
                res = _run_probe("j05", ["coord", str(coord_dir), WORKER_NAME, CANARY])
            self.assertNotEqual(res.returncode, 0)

            coord_dir2 = Path(tmp) / "allow"
            coord_dir2.mkdir()
            with MockLocalServer(coord_dir2, self._make_handler(coord_dir2, allow_on_worker=True)):
                res = _run_probe("j05", ["coord", str(coord_dir2), WORKER_NAME, CANARY])
            self.assertNotEqual(res.returncode, 0)

            coord_dir3 = Path(tmp) / "keep_removed"
            coord_dir3.mkdir()
            with MockLocalServer(coord_dir3, self._make_handler(coord_dir3, keep_after_remove=True)):
                res = _run_probe("j05", ["coord", str(coord_dir3), WORKER_NAME, CANARY])
            self.assertNotEqual(res.returncode, 0)

            # Worker holds coordinator's Pi vault reference
            worker_dir = Path(tmp) / "worker_ref"
            (worker_dir / "settings").mkdir(parents=True)
            (worker_dir / "settings" / "device.Cap").write_text("Two", encoding="utf-8")
            (worker_dir / "vault").mkdir(parents=True)
            (worker_dir / "vault" / f".sealed-desktop-{_pi_reference('OpenRouter')}").write_bytes(b"x")
            wres = _run_probe("j05", ["worker", str(worker_dir), CANARY])
            self.assertNotEqual(wres.returncode, 0)


if __name__ == "__main__":
    unittest.main()
