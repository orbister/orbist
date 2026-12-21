"""Unit tests for J06 and J08 journey definitions and standalone probes."""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import unittest
from pathlib import Path
from typing import Any, Callable

SKILL_DIR = Path(__file__).resolve().parent.parent
PROBES_DIR = SKILL_DIR / "scripts" / "probes"
JOURNEYS_DIR = SKILL_DIR / "journeys"
sys.path.insert(0, str(SKILL_DIR / "scripts"))

from lib.journeys import (  # noqa: E402
    extract_captures,
    find_unresolved_placeholders,
    load_journeys,
    probe_source,
    resolve_journey,
)


def _recv_exact(conn: socket.socket, n: int) -> bytes:
    buf = bytearray()
    while len(buf) < n:
        chunk = conn.recv(n - len(buf))
        if not chunk:
            raise EOFError("closed")
        buf.extend(chunk)
    return bytes(buf)


class FakeLocalSocketServer:
    """Minimal Unix socket server speaking Orbist's 4-byte BE length + JSON protocol."""

    def __init__(self, state_dir: Path, handler: Callable[[dict[str, Any]], dict[str, Any]]) -> None:
        self.state_dir = state_dir
        self.handler = handler
        direct = state_dir / "local.sock"
        if len(os.fsencode(direct)) < 108:
            self.sock_path = direct
        else:
            digest = hashlib.sha256(os.fsencode(state_dir)).hexdigest()[:16]
            parent = Path(f"/tmp/orbist-{os.getuid()}")
            parent.mkdir(mode=0o700, exist_ok=True)
            self.sock_path = parent / f"{digest}.sock"
        self.sock_path.unlink(missing_ok=True)
        self._sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self._sock.bind(str(self.sock_path))
        self._sock.listen(8)
        self._sock.settimeout(0.1)
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._serve, daemon=True)
        self._thread.start()

    def _serve(self) -> None:
        while not self._stop.is_set():
            try:
                conn, _ = self._sock.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            with conn:
                try:
                    (length,) = struct.unpack(">I", _recv_exact(conn, 4))
                    req = json.loads(_recv_exact(conn, length).decode("utf-8"))
                    reply = self.handler(req)
                    raw = json.dumps(reply).encode("utf-8")
                    conn.sendall(struct.pack(">I", len(raw)) + raw)
                except (EOFError, OSError, ValueError):
                    continue

    def close(self) -> None:
        self._stop.set()
        self._sock.close()
        self._thread.join(timeout=2.0)
        self.sock_path.unlink(missing_ok=True)


def _run_probe(probe_name: str, *args: str, timeout: float = 10.0) -> subprocess.CompletedProcess[str]:
    source = probe_source(probe_name)
    return subprocess.run(
        [sys.executable, "-c", source, *args],
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )


class J06ProbeTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = Path(tempfile.mkdtemp(prefix="orbist-j06-test-"))

    def tearDown(self) -> None:
        shutil.rmtree(self.tmp, ignore_errors=True)

    def test_j06_journey_resolves_and_uses_live_daemon_and_probes(self) -> None:
        journeys = {j["id"]: j for j in load_journeys(JOURNEYS_DIR)}
        j06 = journeys["J06"]
        discovered = {
            "{headless} coordinator": {
                "options": ["--node", "--name", "--state", "--bind", "--port", "--offer", "--pin"]
            },
            "{headless} worker": {
                "options": ["--node", "--name", "--state", "--bind", "--port", "--pin", "--join", "--once"]
            },
            "{headless} remote-key": {"options": ["--state"]},
        }
        res = resolve_journey(j06, discovered)
        self.assertEqual(res["status"], "ready", res)
        steps = {s["id"]: s for s in res["resolved_steps"]}
        self.assertTrue(steps["worker-live-heartbeat"]["background"])
        self.assertNotIn("--once", steps["worker-live-heartbeat"]["command"])
        for sid in ("verify-worker-live", "verify-worker-stale", "verify-worker-recovered"):
            self.assertEqual(steps[sid]["command"][0], "probe:j06")
        self.assertEqual(
            steps["drop-worker-network"]["args"], ["drop-peer", "{coordinator_ip}"]
        )
        self.assertEqual(steps["restore-worker-network"]["args"], ["clear"])

        # Ensure capture regexes match real probe output shapes and no stray placeholders remain
        ctx = {
            "headless": "orbist-headless",
            "coordinator": "c1",
            "worker": "c3",
            "coordinator_ip": "172.18.0.2",
            "coordinator_port": "14060",
            "worker_ip": "172.18.0.4",
            "worker_port": "14061",
            "coord_fp": "A" * 43,
            "worker_fp": "B" * 43,
            "pairing_token": "tok123",
            "live_contact_ms": "10000",
            "stale_contact_ms": "12000",
        }
        for step in res["resolved_steps"]:
            cmd = [arg.format(**ctx) for arg in step.get("command", [])]
            self.assertEqual(find_unresolved_placeholders(cmd), [])

        captured, errs = extract_captures(
            steps["verify-worker-live"]["capture"],
            json.dumps({"ok": True, "phase": "live", "health": "connected", "live_contact_ms": 15000}),
        )
        self.assertEqual(errs, [])
        self.assertEqual(captured, {"live_contact_ms": "15000"})

        captured, errs = extract_captures(
            steps["verify-worker-stale"]["capture"],
            json.dumps({"ok": True, "phase": "stale", "health": "unreachable", "stale_contact_ms": 15000}),
        )
        self.assertEqual(errs, [])
        self.assertEqual(captured, {"stale_contact_ms": "15000"})

    def test_j06_live_stale_recovered_transitions(self) -> None:
        calls = 0

        def handler(req: dict[str, Any]) -> dict[str, Any]:
            nonlocal calls
            assert req == {"type": "status"}
            calls += 1
            if calls == 1:
                member = {
                    "name": "c3",
                    "role": "worker",
                    "health": "connected",
                    "last_contact_ms": 10_000,
                    "last_failure": None,
                    "last_failure_ms": None,
                }
                now_ms = 11_000
            else:
                member = {
                    "name": "c3",
                    "role": "worker",
                    "health": "connected",
                    "last_contact_ms": 15_000,
                    "last_failure": None,
                    "last_failure_ms": None,
                }
                now_ms = 16_000
            return {"type": "status", "body": {"now_ms": now_ms, "members": [member]}}

        srv = FakeLocalSocketServer(self.tmp, handler)
        try:
            proc = _run_probe("j06", "live", str(self.tmp), "c3", "5")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            live = json.loads(proc.stdout)
            self.assertEqual(live["phase"], "live")
            self.assertEqual(live["health"], "connected")
            self.assertEqual(live["first_contact_ms"], 10_000)
            self.assertEqual(live["live_contact_ms"], 15_000)
        finally:
            srv.close()

        stale_calls = 0

        def stale_handler(_req: dict[str, Any]) -> dict[str, Any]:
            nonlocal stale_calls
            stale_calls += 1
            if stale_calls == 1:
                return {
                    "type": "status",
                    "body": {
                        "now_ms": 25_000,
                        "members": [
                            {
                                "name": "c3",
                                "role": "worker",
                                "health": "connected",
                                "last_contact_ms": 15_000,
                                "last_failure": None,
                                "last_failure_ms": None,
                            }
                        ],
                    },
                }
            return {
                "type": "status",
                "body": {
                    "now_ms": 36_000,
                    "members": [
                        {
                            "name": "c3",
                            "role": "worker",
                            "health": "unreachable",
                            "last_contact_ms": 15_000,
                            "last_failure": "no heartbeat for 21s",
                            "last_failure_ms": None,
                        }
                    ],
                },
            }

        srv = FakeLocalSocketServer(self.tmp, stale_handler)
        try:
            proc = _run_probe("j06", "stale", str(self.tmp), "c3", "15000", "5")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            stale = json.loads(proc.stdout)
            self.assertEqual(stale["phase"], "stale")
            self.assertEqual(stale["health"], "unreachable")
            self.assertEqual(stale["stale_contact_ms"], 15_000)
            self.assertGreater(stale["age_ms"], 15_000)
            self.assertIn("no heartbeat", stale["last_failure"])
        finally:
            srv.close()

        rec_calls = 0

        def recovered_handler(_req: dict[str, Any]) -> dict[str, Any]:
            nonlocal rec_calls
            rec_calls += 1
            contact = 15_000 if rec_calls == 1 else 42_000
            return {
                "type": "status",
                "body": {
                    "now_ms": 43_000,
                    "members": [
                        {
                            "name": "c3",
                            "role": "worker",
                            "health": "connected",
                            "last_contact_ms": contact,
                            "last_failure": "no heartbeat for 21s",
                            "last_failure_ms": None,
                        }
                    ],
                },
            }

        srv = FakeLocalSocketServer(self.tmp, recovered_handler)
        try:
            proc = _run_probe("j06", "recovered", str(self.tmp), "c3", "15000", "5")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            rec = json.loads(proc.stdout)
            self.assertEqual(rec["phase"], "recovered")
            self.assertEqual(rec["health"], "connected")
            self.assertEqual(rec["recovered_contact_ms"], 42_000)
            self.assertGreater(rec["delta_ms"], 0)
        finally:
            srv.close()

    def test_j06_live_fails_if_heartbeat_never_advances(self) -> None:
        def handler(_req: dict[str, Any]) -> dict[str, Any]:
            return {
                "type": "status",
                "body": {
                    "now_ms": 11_000,
                    "members": [
                        {
                            "name": "c3",
                            "role": "worker",
                            "health": "connected",
                            "last_contact_ms": 10_000,
                            "last_failure": None,
                            "last_failure_ms": None,
                        }
                    ],
                },
            }

        srv = FakeLocalSocketServer(self.tmp, handler)
        try:
            proc = _run_probe("j06", "live", str(self.tmp), "c3", "1.2")
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("timed out", proc.stderr)
        finally:
            srv.close()

    def test_j06_long_state_path_uses_hash_fallback_socket(self) -> None:
        long_dir = self.tmp / ("a" * 50) / ("b" * 50)
        long_dir.mkdir(parents=True)
        self.assertGreaterEqual(len(os.fsencode(long_dir / "local.sock")), 108)
        calls = 0

        def handler(_req: dict[str, Any]) -> dict[str, Any]:
            nonlocal calls
            calls += 1
            return {
                "type": "status",
                "body": {
                    "now_ms": 20_000,
                    "members": [
                        {
                            "name": "c3",
                            "role": "worker",
                            "health": "connected",
                            "last_contact_ms": 10_000 if calls == 1 else 15_000,
                            "last_failure": None,
                            "last_failure_ms": None,
                        }
                    ],
                },
            }

        srv = FakeLocalSocketServer(long_dir, handler)
        try:
            proc = _run_probe("j06", "live", str(long_dir), "c3", "5")
            self.assertEqual(proc.returncode, 0, proc.stderr)
        finally:
            srv.close()


class J08ProbeTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = Path(tempfile.mkdtemp(prefix="orbist-j08-test-"))

    def tearDown(self) -> None:
        shutil.rmtree(self.tmp, ignore_errors=True)

    def test_j08_journey_resolves_and_preserves_order_and_netfault(self) -> None:
        journeys = {j["id"]: j for j in load_journeys(JOURNEYS_DIR)}
        j08 = journeys["J08"]
        discovered = {
            "{headless} coordinator": {
                "options": ["--node", "--name", "--state", "--bind", "--port", "--standby", "--witness", "--pin"]
            },
            "{headless} standby": {
                "options": ["--node", "--name", "--state", "--bind", "--port", "--home", "--peer", "--pin"]
            },
            "{headless} witness": {
                "options": ["--node", "--name", "--state", "--bind", "--port", "--home", "--peer", "--pin"]
            },
            "{headless} remote-key": {"options": ["--state"]},
        }
        res = resolve_journey(j08, discovered)
        self.assertEqual(res["status"], "ready", res)
        ids = [s["id"] for s in res["resolved_steps"]]
        self.assertLess(ids.index("start-standby"), ids.index("start-coordinator"))
        self.assertLess(ids.index("start-witness"), ids.index("start-coordinator"))
        self.assertLess(ids.index("verify-replicated"), ids.index("partition-coordinator"))
        self.assertLess(ids.index("verify-standby-replica"), ids.index("partition-coordinator"))
        self.assertLess(ids.index("partition-coordinator"), ids.index("verify-standby-promoted"))
        self.assertLess(ids.index("verify-standby-promoted"), ids.index("verify-old-home-fenced"))
        self.assertLess(ids.index("verify-old-home-fenced"), ids.index("heal-partition"))
        self.assertLess(ids.index("heal-partition"), ids.index("verify-old-home-redirects"))
        self.assertLess(ids.index("verify-old-home-redirects"), ids.index("verify-post-failover-write"))

        steps = {s["id"]: s for s in res["resolved_steps"]}
        for sid in (
            "verify-replicated",
            "verify-standby-replica",
            "verify-standby-promoted",
            "verify-old-home-fenced",
            "verify-old-home-redirects",
            "verify-post-failover-write",
        ):
            self.assertEqual(steps[sid]["command"][0], "probe:j08")

        ctx = {
            "headless": "orbist-headless",
            "coordinator": "c1",
            "standby": "c2",
            "witness": "c3",
            "coordinator_ip": "172.18.0.2",
            "coordinator_port": "14080",
            "coordinator_addr": "172.18.0.2:14080",
            "standby_ip": "172.18.0.3",
            "standby_port": "14082",
            "standby_addr": "172.18.0.3:14082",
            "witness_ip": "172.18.0.4",
            "witness_port": "14083",
            "witness_addr": "172.18.0.4:14083",
            "port_base": "14080",
            "coord_fp": "A" * 43,
            "standby_fp": "B" * 43,
            "witness_fp": "C" * 43,
            "pre_generation": "1",
            "pre_commit_index": "3",
            "new_generation": "2",
        }
        for step in res["resolved_steps"]:
            cmd = [arg.format(**ctx) for arg in step.get("command", [])]
            self.assertEqual(find_unresolved_placeholders(cmd), [])

        captured, errs = extract_captures(
            steps["verify-replicated"]["capture"],
            json.dumps({"ok": True, "phase": "replicated", "pre_generation": 1, "pre_commit_index": 3}),
        )
        self.assertEqual(errs, [])
        self.assertEqual(captured, {"pre_generation": "1", "pre_commit_index": "3"})

        captured, errs = extract_captures(
            steps["verify-standby-promoted"]["capture"],
            json.dumps({"ok": True, "phase": "promoted", "new_generation": 2}),
        )
        self.assertEqual(errs, [])
        self.assertEqual(captured, {"new_generation": "2"})

    def test_j08_replicated_replica_and_promoted(self) -> None:
        workspaces = [{"id": "default", "name": "Default"}]
        commit_index = 2

        def coord_handler(req: dict[str, Any]) -> dict[str, Any]:
            nonlocal commit_index
            if req["type"] == "view":
                return {
                    "type": "view",
                    "body": {
                        "workspaces": workspaces,
                        "fleet": {
                            "authority": 1,
                            "standby": {
                                "active": "c1",
                                "standby": "c2",
                                "witness": "c3",
                                "witness_reachable": True,
                                "last_confirmed_ms": 1000,
                                "standby_behind": 0,
                                "commit_index": commit_index,
                                "tip": commit_index,
                            },
                        },
                    },
                }
            if req["type"] == "create_workspace":
                name = req["body"]["name"]
                workspaces.append({"id": name, "name": name})
                commit_index += 1
                return {"type": "output", "body": {"id": name, "name": name}}
            raise AssertionError(f"unexpected request {req}")

        srv = FakeLocalSocketServer(self.tmp, coord_handler)
        try:
            proc = _run_probe("j08", "replicated", str(self.tmp), "c1", "c2", "c3", "j08-pre", "5")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            rep = json.loads(proc.stdout)
            self.assertEqual(rep["pre_generation"], 1)
            self.assertEqual(rep["pre_commit_index"], 3)
            self.assertEqual(rep["workspace"], "j08-pre")
        finally:
            srv.close()

        def standby_handler(_req: dict[str, Any]) -> dict[str, Any]:
            return {
                "type": "view",
                "body": {
                    "workspaces": workspaces,
                    "fleet": {
                        "authority": None,
                        "standby": {"active": "c1", "commit_index": 3, "standby_behind": 0},
                    },
                },
            }

        srv = FakeLocalSocketServer(self.tmp, standby_handler)
        try:
            proc = _run_probe("j08", "replica", str(self.tmp), "c1", "c2", "j08-pre", "3", "5")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertEqual(json.loads(proc.stdout)["phase"], "replica")
        finally:
            srv.close()

        promoted_calls = 0

        def promoted_handler(_req: dict[str, Any]) -> dict[str, Any]:
            nonlocal promoted_calls
            promoted_calls += 1
            if promoted_calls == 1:
                return {
                    "type": "view",
                    "body": {
                        "workspaces": workspaces,
                        "fleet": {"authority": None, "standby": {"active": "c1"}},
                    },
                }
            return {
                "type": "view",
                "body": {
                    "workspaces": workspaces,
                    "fleet": {
                        "authority": 2,
                        "standby": {
                            "active": "c2",
                            "commit_index": 3,
                            "election": {
                                "deposed": "c1",
                                "votes": ["c2", "c3"],
                                "won": True,
                                "required": 2,
                                "stale": False,
                            },
                        },
                    },
                },
            }

        srv = FakeLocalSocketServer(self.tmp, promoted_handler)
        try:
            proc = _run_probe("j08", "promoted", str(self.tmp), "c1", "c2", "c3", "1", "j08-pre", "5")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            prom = json.loads(proc.stdout)
            self.assertEqual(prom["new_generation"], 2)
            self.assertEqual(prom["deposed"], "c1")
            self.assertEqual(prom["votes"], ["c2", "c3"])
        finally:
            srv.close()

    def test_j08_fenced_redirected_and_split_brain_detection(self) -> None:
        # Fenced passes after retrying transient unreplicated refusal
        fenced_calls = 0

        def fenced_handler(_req: dict[str, Any]) -> dict[str, Any]:
            nonlocal fenced_calls
            fenced_calls += 1
            if fenced_calls == 1:
                return {"type": "refused", "body": {"reason": "could not replicate change"}}
            return {
                "type": "refused",
                "body": {"reason": "the home holds an older authority generation"},
            }

        srv = FakeLocalSocketServer(self.tmp, fenced_handler)
        try:
            proc = _run_probe("j08", "fenced", str(self.tmp), "c2", "j08-fenced", "5")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            fenced = json.loads(proc.stdout)
            self.assertEqual(fenced["phase"], "fenced")
            self.assertIs(fenced["refused"], True)
        finally:
            srv.close()

        # Split-brain: old home accepts write -> MUST fail immediately
        def split_brain_handler(req: dict[str, Any]) -> dict[str, Any]:
            return {"type": "output", "body": {"id": req["body"]["name"], "name": req["body"]["name"]}}

        srv = FakeLocalSocketServer(self.tmp, split_brain_handler)
        try:
            proc = _run_probe("j08", "fenced", str(self.tmp), "c2", "j08-bad", "5")
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("split-brain", proc.stderr)
        finally:
            srv.close()

        # Redirected requires "not leader" + new leader name
        redir_calls = 0

        def redirect_handler(_req: dict[str, Any]) -> dict[str, Any]:
            nonlocal redir_calls
            redir_calls += 1
            if redir_calls == 1:
                return {
                    "type": "refused",
                    "body": {"reason": "the home holds an older authority generation"},
                }
            return {
                "type": "refused",
                "body": {"reason": "not leader, current coordinator is c2"},
            }

        srv = FakeLocalSocketServer(self.tmp, redirect_handler)
        try:
            proc = _run_probe("j08", "redirected", str(self.tmp), "c2", "j08-redir", "5")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            redir = json.loads(proc.stdout)
            self.assertIs(redir["refused"], True)
            self.assertIn("c2", redir["reason"])
        finally:
            srv.close()

        # Non-refusal / non-fencing reply must not satisfy fenced check
        def unrelated_refusal_handler(_req: dict[str, Any]) -> dict[str, Any]:
            return {"type": "refused", "body": {"reason": "busy"}}

        srv = FakeLocalSocketServer(self.tmp, unrelated_refusal_handler)
        try:
            proc = _run_probe("j08", "fenced", str(self.tmp), "c2", "j08-busy", "0.3")
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn("timed out", proc.stderr)
        finally:
            srv.close()

    def test_j08_postwrite_retries_transient_and_waits_for_old_home_catchup(self) -> None:
        workspaces = [{"id": "j08-pre", "name": "j08-pre"}]
        write_attempts = 0
        behind_checks = 0

        def handler(req: dict[str, Any]) -> dict[str, Any]:
            nonlocal write_attempts, behind_checks
            if req["type"] == "create_workspace":
                write_attempts += 1
                if write_attempts == 1:
                    return {"type": "refused", "body": {"reason": "change was not replicated"}}
                name = req["body"]["name"]
                workspaces.append({"id": name, "name": name})
                return {"type": "output", "body": {"id": name, "name": name}}
            behind_checks += 1
            behind = 1 if (len(workspaces) == 2 and behind_checks <= 2) else 0
            return {
                "type": "view",
                "body": {
                    "workspaces": workspaces,
                    "fleet": {
                        "authority": 2,
                        "standby": {"active": "c2", "commit_index": 5, "standby_behind": behind},
                    },
                },
            }

        srv = FakeLocalSocketServer(self.tmp, handler)
        try:
            proc = _run_probe("j08", "postwrite", str(self.tmp), "c2", "2", "j08-pre", "j08-post", "5")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            out = json.loads(proc.stdout)
            self.assertEqual(out["phase"], "postwrite")
            self.assertEqual(out["standby_behind"], 0)
            self.assertEqual(write_attempts, 2)
        finally:
            srv.close()


if __name__ == "__main__":
    unittest.main()
