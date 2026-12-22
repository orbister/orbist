"""Unit tests for J07 and J09 journey definitions and host probes."""

from __future__ import annotations

import contextlib
import io
import json
import os
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from typing import Any, Callable

SKILL_DIR = Path(__file__).resolve().parent.parent
PROBES_DIR = SKILL_DIR / "scripts" / "probes"
sys.path.insert(0, str(SKILL_DIR / "scripts"))

from lib.journeys import (  # noqa: E402
    allocate_journey_ports,
    extract_captures,
    find_unresolved_placeholders,
    load_journeys,
    probe_source,
    resolve_journey,
)
from probes import j07, j09, wire  # noqa: E402


class FakeWireServer:
    """Minimal Unix-socket server speaking Orbist's length-prefixed JSON local API."""

    def __init__(self, state_dir: Path, handler: Callable[[dict[str, Any]], dict[str, Any] | None]) -> None:
        self.state_dir = state_dir
        self.sock_path = wire.local_socket(state_dir)
        self.sock_path.parent.mkdir(parents=True, exist_ok=True)
        if self.sock_path.exists():
            self.sock_path.unlink()
        self._handler = handler
        self._stop = threading.Event()
        self.requests: list[dict[str, Any]] = []
        self._sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self._sock.bind(str(self.sock_path))
        self._sock.listen(16)
        self._sock.settimeout(0.1)
        self._thread = threading.Thread(target=self._serve, daemon=True)

    def start(self) -> None:
        self._thread.start()

    def stop(self) -> None:
        self._stop.set()
        self._thread.join(timeout=3.0)
        self._sock.close()
        if self.sock_path.exists():
            self.sock_path.unlink()

    def _serve(self) -> None:
        while not self._stop.is_set():
            try:
                conn, _ = self._sock.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            with conn:
                conn.settimeout(5.0)
                try:
                    header = wire._recv_exact(conn, 4)
                    length = struct.unpack("!I", header)[0]
                    body = wire._recv_exact(conn, length)
                    req = json.loads(body.decode("utf-8"))
                    self.requests.append(req)
                    reply = self._handler(req)
                    if reply is None:
                        continue  # Simulate transient socket drop
                    out = json.dumps(reply, separators=(",", ":")).encode("utf-8")
                    conn.sendall(struct.pack("!I", len(out)) + out)
                except (OSError, EOFError):
                    continue


class JourneyDefinitionsTest(unittest.TestCase):
    def _discovered_commands(self) -> dict[str, dict[str, Any]]:
        common_node = ["--node", "--name", "--state", "--bind", "--port", "--pin"]
        return {
            "{headless} remote-key": {"options": ["--state"]},
            "{headless} coordinator": {
                "options": [*common_node, "--offer", "--standby", "--witness"]
            },
            "{headless} worker": {"options": [*common_node, "--join", "--once"]},
            "{headless} worker-configure": {
                "options": [
                    "--state",
                    "--folder",
                    "--project",
                    "--driver",
                    "--account",
                    "--grant",
                ]
            },
            "{headless} standby": {"options": [*common_node, "--home", "--peer"]},
            "{headless} witness": {"options": [*common_node, "--home", "--peer"]},
        }

    def test_j07_and_j09_resolve_ready_and_reference_existing_probes(self) -> None:
        journeys = {j["id"]: j for j in load_journeys(SKILL_DIR / "journeys")}
        discovered = self._discovered_commands()
        for jid, probe_name in (("J07", "probe:j07"), ("J09", "probe:j09")):
            journey = journeys[jid]
            res = resolve_journey(journey, discovered)
            self.assertEqual(res["status"], "ready", f"{jid} resolution failed: {res}")
            self.assertEqual(res["unresolved_flags"], [])
            probe_steps = [
                s
                for s in res["resolved_steps"]
                if s.get("action") == "exec" and s["command"][0] == probe_name
            ]
            self.assertGreaterEqual(len(probe_steps), 3, f"{jid} should invoke {probe_name}")
            probe_file = PROBES_DIR / f"{probe_name.split(':', 1)[1]}.py"
            self.assertTrue(probe_file.is_file(), f"missing probe file {probe_file}")

    def test_j07_placeholders_and_captures_chain_cleanly(self) -> None:
        journeys = {j["id"]: j for j in load_journeys(SKILL_DIR / "journeys")}
        j07_def = journeys["J07"]
        ctx = {
            "headless": "orbist-headless",
            "coordinator": "c1",
            "worker": "c3",
            "coordinator_ip": "172.18.0.2",
            "worker_ip": "172.18.0.4",
            **allocate_journey_ports(6, 0),
        }
        sample_outputs = {
            "coord-remote-key": "A" * 44 + "\n",
            "worker-remote-key": "B" * 44 + "\n",
            "start-coordinator-with-offer": "offer c3 tok_j07_abc\nlistening 172.18.0.2:14060\n",
            "add-project-on-coordinator": "PROJECT_ID=1\n",
            "declare-worker-rule": "RULE_CLOCK=09:17\n",
        }
        for step in j07_def["steps"]:
            if step["action"] != "exec":
                continue
            tokens = [
                tok.replace("{", "{").format(**ctx)
                if False
                else tok
                for tok in step["command"]
            ]
            expanded = []
            for tok in tokens:
                for k, v in ctx.items():
                    tok = tok.replace(f"{{{k}}}", v)
                expanded.append(tok)
            self.assertEqual(
                find_unresolved_placeholders(expanded),
                [],
                f"unresolved placeholders in J07 step {step['id']}: {expanded}",
            )
            if step["id"] in sample_outputs and "capture" in step:
                captured, errs = extract_captures(step["capture"], sample_outputs[step["id"]], ctx)
                self.assertEqual(errs, [], f"capture failed for {step['id']}: {errs}")
                ctx.update(captured)

    def test_j09_placeholders_and_captures_chain_cleanly(self) -> None:
        journeys = {j["id"]: j for j in load_journeys(SKILL_DIR / "journeys")}
        j09_def = journeys["J09"]
        # Session bindings include the absolute workspace path across separate hosts.
        members = {s["host"]: s["command"] for s in j09_def["steps"] if s.get("background")}
        self.assertEqual(set(members), {"coordinator", "standby", "witness"})
        roots = {cmd[cmd.index("discover:--state") + 1] for cmd in members.values()}
        self.assertEqual(len(roots), 1)
        ports = allocate_journey_ports(8, 0)
        ctx = {
            "headless": "orbist-headless",
            "coordinator": "c1",
            "standby": "c2",
            "witness": "c3",
            "coordinator_pid": "4321",
            "coordinator_ip": "172.18.0.2",
            "standby_ip": "172.18.0.3",
            "witness_ip": "172.18.0.4",
            "coordinator_addr": f"172.18.0.2:{ports['coordinator_port']}",
            "standby_addr": f"172.18.0.3:{ports['standby_port']}",
            "witness_addr": f"172.18.0.4:{ports['witness_port']}",
            **ports,
        }
        sample_outputs = {
            "coord-remote-key": "A" * 44 + "\n",
            "standby-remote-key": "B" * 44 + "\n",
            "witness-remote-key": "C" * 44 + "\n",
            "submit-and-wait-checkpoint": "TASK_ID=t1\nCONFIRMED_AT=1700000123\n",
        }
        for step in j09_def["steps"]:
            if step["action"] != "exec":
                continue
            expanded = []
            for tok in step["command"]:
                for k, v in ctx.items():
                    tok = tok.replace(f"{{{k}}}", v)
                expanded.append(tok)
            self.assertEqual(
                find_unresolved_placeholders(expanded),
                [],
                f"unresolved placeholders in J09 step {step['id']}: {expanded}",
            )
            if step["id"] in sample_outputs and "capture" in step:
                captured, errs = extract_captures(step["capture"], sample_outputs[step["id"]], ctx)
                self.assertEqual(errs, [], f"capture failed for {step['id']}: {errs}")
                ctx.update(captured)


class ProbeJ07Tests(unittest.TestCase):
    def test_rule_bytes_and_default_branch_match_on_both_hosts(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            heads = []
            for host in ("worker", "home"):
                repo = Path(tmp) / host
                j07.init_deterministic_repo(repo)
                declared = j07.declare_rule(str(repo), "09:17")
                self.assertEqual(declared, "When every day at 09:17, Run the scheduled J07 check")
                self.assertEqual(subprocess.check_output(
                    ["git", "show", "main:.orbist/rules/1.txt"], cwd=repo
                ), declared.encode())
                heads.append(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo))
            self.assertEqual(heads[0], heads[1])

    def test_pinned_rule_uses_the_advertised_worker_profile(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            j07.init_deterministic_repo(repo)
            worker = {"id": "node", "name": "c3", "rule_agents": [[1, "claude", "system-claude"]]}
            attempts = [{"id": {"task_id": "old"}}]

            def handler(req: dict[str, Any]) -> dict[str, Any]:
                if req["type"] == "view":
                    return {"type": "view", "body": {"fleet": {"workers": [worker], "attempts": attempts}}}
                if req["type"] == "edit_rule":
                    if req["body"]["edit"]["type"] == "create_draft":
                        return {"type": "output", "body": {"id": 1}}
                    attempts.append({
                        "id": {"task_id": "new"}, "project": 1, "worker": "node",
                        "state": "Completed", "started": {"driver": "claude"},
                    })
                return {"type": "done"}

            server = FakeWireServer(Path(tmp), handler)
            server.start()
            try:
                self.assertEqual(j07.run_pinned_rule(tmp, str(repo), "1", "c3", "09:17"), 0)
            finally:
                server.stop()
            self.assertEqual(server.requests[1]["body"]["placement"], "here")
            pin = server.requests[2]["body"]["edit"]["body"]
            self.assertEqual((pin["device"], pin["harness"], pin["account"]), ("node", "claude", "system-claude"))
            self.assertEqual(server.requests[3]["body"]["edit"]["body"], (repo / ".orbist/rules/1.txt").read_text())

    def test_deterministic_repos_match_root_commit_and_fake_worker_harness(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            coord_repo = root / "coord-repo"
            coord_bin = root / "coord-bin"
            worker_repo = root / "worker-repo"
            worker_bin = root / "worker-bin"
            marker = root / "marker"

            # Execute via python3 -c <contents> exactly as the runner will.
            source = probe_source("j07")
            p1 = subprocess.run(
                [sys.executable, "-c", source, "setup-coord", str(coord_repo), str(coord_bin)],
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertIn("REPO_READY=", p1.stdout)
            self.assertEqual(list(coord_bin.iterdir()), [])

            p2 = subprocess.run(
                [
                    sys.executable,
                    "-c",
                    source,
                    "setup-worker",
                    str(worker_repo),
                    str(worker_bin),
                    str(marker),
                ],
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertIn("WORKER_FIXTURE_READY=", p2.stdout)

            rev_coord = subprocess.check_output(
                ["git", "--no-replace-objects", "rev-list", "--max-parents=0", "HEAD"],
                cwd=str(coord_repo),
                text=True,
            ).strip()
            rev_worker = subprocess.check_output(
                ["git", "--no-replace-objects", "rev-list", "--max-parents=0", "HEAD"],
                cwd=str(worker_repo),
                text=True,
            ).strip()
            self.assertEqual(rev_coord, rev_worker)

            claude = worker_bin / "claude"
            self.assertEqual(
                subprocess.check_output([str(claude), "--version"], text=True).strip(),
                "claude 9.9",
            )
            self.assertEqual(
                subprocess.check_output([str(claude), "auth", "status", "--json"], text=True).strip(),
                '{"loggedIn":true}',
            )

            # Attempt 1 creates marker, prints init, exits non-zero when stdin closes.
            run1 = subprocess.run([str(claude)], input="prompt1\n", capture_output=True, text=True)
            self.assertNotEqual(run1.returncode, 0)
            self.assertIn('"session_id":"j07-worker-s1"', run1.stdout)
            self.assertTrue(marker.is_file())

            # Attempt 2 sees marker and returns delegated-resumed-ok.
            run2 = subprocess.run([str(claude)], input="prompt2\n", capture_output=True, text=True, check=True)
            self.assertIn('"result":"delegated-resumed-ok"', run2.stdout)

            # verify-marker succeeds via python3 -c
            p3 = subprocess.run(
                [sys.executable, "-c", source, "verify-marker", str(marker)],
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertIn("MARKER_VERIFIED=", p3.stdout)

    def test_delegate_interrupt_resume_wire_flow(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            state = Path(tmp) / "coord"
            state.mkdir()
            phase = {"stage": "init"}

            def handler(req: dict[str, Any]) -> dict[str, Any]:
                rtype = req["type"]
                if rtype == "add_project":
                    phase["project_added"] = True
                    return {"type": "done"}
                if rtype == "fleet":
                    body = req["body"]
                    if body["action"] == "place":
                        phase["placed"] = body["placement"]
                        return {"type": "done"}
                    if body["action"] == "stop":
                        phase["stopped_attempt"] = body["attempt"]
                        phase["stage"] = "stopped"
                        return {"type": "done"}
                if rtype == "submit":
                    phase["stage"] = "running"
                    return {"type": "accepted", "body": {"task": "t1"}}
                if rtype == "retry":
                    phase["stage"] = "landed"
                    return {"type": "done"}
                if rtype == "view":
                    attempts: list[dict[str, Any]] = []
                    runs: list[dict[str, Any]] = []
                    if phase["stage"] == "running":
                        attempts.append(
                            {
                                "id": {"task_id": "t1", "attempt_id": "a1"},
                                "project": 1,
                                "active": True,
                                "worker": "node-c3",
                                "state": "Provider started",
                            }
                        )
                        runs.append({"task": "t1", "status": "working", "detail": "Provider started · c3"})
                    elif phase["stage"] == "stopped":
                        attempts.append(
                            {
                                "id": {"task_id": "t1", "attempt_id": "a1"},
                                "project": 1,
                                "active": False,
                                "worker": "node-c3",
                                "state": "Stopped",
                            }
                        )
                        runs.append({"task": "t1", "status": "failed", "detail": "Stopped · c3"})
                    elif phase["stage"] == "landed":
                        attempts.extend(
                            [
                                {
                                    "id": {"task_id": "t1", "attempt_id": "a1"},
                                    "project": 1,
                                    "active": False,
                                    "worker": "node-c3",
                                    "state": "Stopped",
                                },
                                {
                                    "id": {"task_id": "t1", "attempt_id": "a2"},
                                    "project": 1,
                                    "active": False,
                                    "worker": "node-c3",
                                    "state": "Completed",
                                },
                            ]
                        )
                        runs.append(
                            {
                                "task": "t1",
                                "status": "landed",
                                "detail": "Completed · node-c3  delegated-resumed-ok",
                            }
                        )
                    return {
                        "type": "view",
                        "body": {
                            "fleet": {
                                "projects": [{"id": 1}] if phase.get("project_added") else [],
                                "workers": [{"id": "node-c3", "name": "c3", "projects": [1]}],
                                "attempts": attempts,
                            },
                            "runs": runs,
                        },
                    }
                return {"type": "refused", "body": {"reason": f"unexpected {req}"}}

            server = FakeWireServer(state, handler)
            server.start()
            try:
                buf = io.StringIO()
                with contextlib.redirect_stdout(buf):
                    self.assertEqual(j07.cmd_add_project(str(state), "/tmp/repo", timeout=5.0), 0)
                self.assertIn("PROJECT_ID=1", buf.getvalue())

                buf = io.StringIO()
                with contextlib.redirect_stdout(buf):
                    self.assertEqual(
                        j07.cmd_delegate_interrupt_resume(str(state), "1", "c3", timeout=5.0),
                        0,
                    )
                out = buf.getvalue()
                self.assertIn("DELEGATED_WORKER=c3", out)
                self.assertIn("INTERRUPTED_ATTEMPT=a1", out)
                self.assertIn("RESUMED_ATTEMPT=a2", out)
                self.assertIn("RESUMED_RESULT=delegated-resumed-ok", out)
                self.assertIn("J07_OK", out)
                self.assertEqual(phase["placed"], {"worker": "node-c3"})
                self.assertEqual(phase["stopped_attempt"], {"task_id": "t1", "attempt_id": "a1"})
            finally:
                server.stop()


class ProbeJ09Tests(unittest.TestCase):
    def test_fake_harnesses_enforce_resume_session(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            coord_bin = root / "coord-bin"
            standby_bin = root / "standby-bin"
            work_coord = root / "work-coord"
            work_standby = root / "work-standby"
            work_coord.mkdir()
            work_standby.mkdir()

            source = probe_source("j09")
            subprocess.run(
                [sys.executable, "-c", source, "setup-coord", str(coord_bin)],
                check=True,
                capture_output=True,
                text=True,
            )
            subprocess.run(
                [sys.executable, "-c", source, "setup-standby", str(standby_bin)],
                check=True,
                capture_output=True,
                text=True,
            )

            # Coordinator fake claude writes checkpoint-artifact.txt and emits init.
            c_run = subprocess.run(
                [str(coord_bin / "claude")],
                cwd=str(work_coord),
                input="hello\n",
                capture_output=True,
                text=True,
            )
            self.assertIn('"session_id":"j09-session"', c_run.stdout)
            self.assertEqual((work_coord / "checkpoint-artifact.txt").read_text(encoding="utf-8"), "from-coordinator\n")

            # Standby fake claude MUST fail without --resume j09-session.
            s_bad = subprocess.run(
                [str(standby_bin / "claude")],
                cwd=str(work_standby),
                input="hello\n",
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(s_bad.returncode, 0)

            # Standby fake claude succeeds with --resume j09-session and writes recovered.txt.
            s_ok = subprocess.run(
                [str(standby_bin / "claude"), "--resume", "j09-session"],
                cwd=str(work_standby),
                input="hello\n",
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertIn('"result":"recovered-after-kill"', s_ok.stdout)
            self.assertEqual((work_standby / "recovered.txt").read_text(encoding="utf-8"), "recovered-on-standby\n")

    def test_kill_only_launched_coordinator(self):
        with self.assertRaises(ValueError):
            j09.cmd_kill_coordinator("-1")
        with subprocess.Popen(["sleep", "30"]) as proc:
            try:
                buf = io.StringIO()
                with contextlib.redirect_stdout(buf):
                    self.assertEqual(j09.cmd_kill_coordinator(str(proc.pid), timeout=5), 0)
                self.assertIn(f"KILLED_COORDINATOR_PID={proc.pid}", buf.getvalue())
                self.assertEqual(proc.wait(timeout=5), -9)
            finally:
                if proc.poll() is None:
                    proc.kill()

    def test_submit_checkpoint_and_standby_failover_recovery_wire_flow(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            coord_state = Path(tmp) / "coord"
            standby_state = Path(tmp) / "standby"
            coord_state.mkdir()
            standby_state.mkdir()

            coord_views = {"count": 0}

            def coord_handler(req: dict[str, Any]) -> dict[str, Any]:
                if req["type"] == "records":
                    point = {"captured_at": 1700000100, "files": {"checkpoint-artifact.txt": "hash"},
                             "evidence": {"provider_session": "j09-session" if coord_views["count"] > 2 else None}}
                    return {"type": "records", "body": {"records": [{"key": "t1", "value": point}]}}
                if req["type"] == "submit":
                    return {"type": "accepted", "body": {"task": "t1"}}
                if req["type"] == "view":
                    coord_views["count"] += 1
                    confirmed = 1700000100 if coord_views["count"] >= 2 else None
                    return {
                        "type": "view",
                        "body": {
                            "fleet": {"authority": 1},
                            "runs": [
                                {
                                    "task": "t1",
                                    "status": "working",
                                    "detail": "",
                                    "recovery": {"confirmed_at": confirmed, "restored_from": None},
                                }
                            ],
                        },
                    }
                return {"type": "refused", "body": {"reason": "unexpected"}}

            standby_calls = {"views": 0}

            def standby_handler(req: dict[str, Any]) -> dict[str, Any] | None:
                if req["type"] == "view":
                    standby_calls["views"] += 1
                    if standby_calls["views"] == 1:
                        return None  # Simulate socket rebind drop during failover
                    if standby_calls["views"] == 2:
                        return {"type": "view", "body": {"fleet": {"authority": None}, "runs": []}}
                    return {
                        "type": "view",
                        "body": {
                            "fleet": {"authority": 2},
                            "runs": [
                                {
                                    "task": "t1",
                                    "status": "landed",
                                    "detail": "recovered-after-kill",
                                    "recovery": {
                                        "confirmed_at": 1700000250,
                                        "restored_from": 1700000100,
                                    },
                                }
                            ],
                        },
                    }
                if req["type"] == "restore_checkpoint":
                    self.assertEqual(req["body"], {"task": "t1", "at": 1700000250})
                    copy_dir = standby_state / "recovered-abc123"
                    copy_dir.mkdir(parents=True, exist_ok=True)
                    (copy_dir / "recovered.txt").write_text("recovered-on-standby\n", encoding="utf-8")
                    return {"type": "done"}
                return {"type": "refused", "body": {"reason": "unexpected"}}

            coord_srv = FakeWireServer(coord_state, coord_handler)
            standby_srv = FakeWireServer(standby_state, standby_handler)
            coord_srv.start()
            standby_srv.start()
            try:
                buf = io.StringIO()
                with contextlib.redirect_stdout(buf):
                    self.assertEqual(j09.cmd_submit_and_wait_checkpoint(str(coord_state), timeout=5.0), 0)
                    self.assertGreater(coord_views["count"], 2)
                self.assertIn("TASK_ID=t1", buf.getvalue())
                self.assertIn("CONFIRMED_AT=1700000100", buf.getvalue())

                buf = io.StringIO()
                with contextlib.redirect_stdout(buf):
                    self.assertEqual(
                        j09.cmd_verify_failover_and_recovery(str(standby_state), "t1", "1700000100", timeout=5.0),
                        0,
                    )
                out = buf.getvalue()
                self.assertIn("STANDBY_AUTHORITY=2", out)
                self.assertIn("RESTORED_FROM=1700000100", out)
                self.assertIn("RECOVERED_COPY=", out)
                self.assertIn("J09_OK", out)
            finally:
                coord_srv.stop()
                standby_srv.stop()

    def test_verify_failover_rejects_mismatched_restored_from(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            standby_state = Path(tmp) / "standby"
            standby_state.mkdir()

            def bad_handler(req: dict[str, Any]) -> dict[str, Any]:
                return {
                    "type": "view",
                    "body": {
                        "fleet": {"authority": 2},
                        "runs": [
                            {
                                "task": "t1",
                                "status": "landed",
                                "detail": "recovered-after-kill",
                                "recovery": {
                                    "confirmed_at": 1700000250,
                                    "restored_from": None,
                                },
                            }
                        ],
                    },
                }

            srv = FakeWireServer(standby_state, bad_handler)
            srv.start()
            try:
                with self.assertRaisesRegex(RuntimeError, "expected restored_from=1700000100"):
                    j09.cmd_verify_failover_and_recovery(str(standby_state), "t1", "1700000100", timeout=5.0)
            finally:
                srv.stop()


if __name__ == "__main__":
    unittest.main()
