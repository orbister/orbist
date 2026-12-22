"""Self-contained container probe for J07 (remote delegation, interrupt, resume).

Executed on the target host via ``python3 -c <contents> <subcommand> ...args``.
Uses only the Python 3 standard library and Orbist's local Unix-socket wire API.
"""

from __future__ import annotations

import json
import os
import shlex
import shutil
import stat
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

DEFAULT_TIMEOUT = 90.0


from probes.wire import local_socket, wire_call


def init_deterministic_repo(repo_dir: Path) -> None:
    """Create a Git repo with a deterministic root commit SHA across hosts."""
    if repo_dir.exists():
        shutil.rmtree(repo_dir)
    repo_dir.mkdir(parents=True, exist_ok=True)
    (repo_dir / "README.md").write_text("orbist j07 delegation repo\n", encoding="utf-8")
    subprocess.run(["git", "init", "-b", "main"], cwd=repo_dir, check=True, capture_output=True)
    git_commit(repo_dir, "README.md", "init")


def git_commit(repo_dir: Path, filename: str, message: str) -> None:
    env = {
        **os.environ,
        "GIT_TERMINAL_PROMPT": "0",
        "GIT_AUTHOR_NAME": "orbist-test",
        "GIT_AUTHOR_EMAIL": "orbist-test@example.invalid",
        "GIT_AUTHOR_DATE": "1700000000 +0000",
        "GIT_COMMITTER_NAME": "orbist-test",
        "GIT_COMMITTER_EMAIL": "orbist-test@example.invalid",
        "GIT_COMMITTER_DATE": "1700000000 +0000",
    }
    for cmd in (
        ["git", "add", filename],
        ["git", "commit", "-m", message],
    ):
        subprocess.run(cmd, cwd=str(repo_dir), env=env, check=True, capture_output=True, text=True)


def write_fake_worker_claude(bin_dir: Path, marker_path: Path) -> Path:
    """Write a fake claude harness that blocks on attempt 1 and succeeds on attempt 2."""
    if bin_dir.exists():
        shutil.rmtree(bin_dir)
    bin_dir.mkdir(parents=True, exist_ok=True)
    if marker_path.exists():
        marker_path.unlink()
    quoted_marker = shlex.quote(str(marker_path))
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
        f"MARKER={quoted_marker}\n"
        'if [ ! -f "$MARKER" ]; then\n'
        '  printf \'%s\\n\' "$$" > "$MARKER"\n'
        "  read -r _line\n"
        '  echo \'{"type":"system","subtype":"init","session_id":"j07-worker-s1"}\'\n'
        "  while read -r _wait; do :; done\n"
        "  exit 1\n"
        "fi\n"
        "read -r _line\n"
        'echo \'{"type":"system","subtype":"init","session_id":"j07-worker-s2"}\'\n'
        'echo \'{"type":"result","is_error":false,"session_id":"j07-worker-s2",'
        '"result":"delegated-resumed-ok","usage":{"input_tokens":5,"output_tokens":7}}\'\n'
    )
    target = bin_dir / "claude"
    target.write_text(script, encoding="utf-8")
    target.chmod(target.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    return target


def cmd_setup_coord(repo_dir: str, coord_bin_dir: str) -> int:
    init_deterministic_repo(Path(repo_dir))
    bin_path = Path(coord_bin_dir)
    if bin_path.exists():
        shutil.rmtree(bin_path)
    bin_path.mkdir(parents=True, exist_ok=True)
    print(f"REPO_READY={repo_dir}")
    return 0


def cmd_setup_worker(repo_dir: str, worker_bin_dir: str, marker_path: str) -> int:
    init_deterministic_repo(Path(repo_dir))
    write_fake_worker_claude(Path(worker_bin_dir), Path(marker_path))
    print(f"WORKER_FIXTURE_READY={worker_bin_dir}")
    return 0


def cmd_add_project(state_dir: str, repo_dir: str, timeout: float = 30.0) -> int:
    deadline = time.monotonic() + timeout
    reply: dict[str, Any] | None = None
    last_err: Exception | None = None
    while time.monotonic() < deadline:
        try:
            reply = wire_call(
                state_dir,
                {
                    "type": "add_project",
                    "body": {"folder": repo_dir, "goal": "J07 remote delegation"},
                },
            )
            break
        except (OSError, EOFError) as exc:
            last_err = exc
            time.sleep(0.2)
    if reply is None:
        raise RuntimeError(f"failed to reach coordinator local.sock: {last_err}")
    if reply.get("type") != "done":
        raise RuntimeError(f"add_project refused: {reply}")
    view_reply = wire_call(state_dir, {"type": "view"})
    if view_reply.get("type") != "view":
        raise RuntimeError(f"unexpected view reply: {view_reply}")
    projects = view_reply["body"].get("fleet", {}).get("projects", [])
    if not projects:
        raise RuntimeError(f"no projects found after add_project: {view_reply['body'].get('fleet')}")
    project_id = projects[-1]["id"]
    print(f"PROJECT_ID={project_id}")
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


def cmd_delegate_interrupt_resume(
    state_dir: str,
    project_id_raw: str,
    worker_name: str,
    timeout: float = DEFAULT_TIMEOUT,
) -> int:
    project_id = int(project_id_raw)

    # 1. Wait for remote worker to enroll and report its configured project profile.
    def worker_ready(view: dict[str, Any]) -> bool:
        for w in view.get("fleet", {}).get("workers", []):
            if w.get("name") == worker_name and project_id in (w.get("projects") or []):
                return True
        return False

    view = _poll_view(state_dir, worker_ready, timeout=timeout, description=f"worker {worker_name} profile")
    worker_entry = next(
        w for w in view["fleet"]["workers"] if w.get("name") == worker_name
    )
    worker_node = worker_entry["id"]

    # 2. Pin project placement to the remote worker.
    place_reply = wire_call(
        state_dir,
        {
            "type": "fleet",
            "body": {
                "action": "place",
                "project": project_id,
                "placement": {"worker": worker_node},
            },
        },
    )
    if place_reply.get("type") != "done":
        raise RuntimeError(f"fleet place refused: {place_reply}")

    # 3. Submit an Ask targeting the project so it delegates to the remote worker.
    ask_reply = wire_call(
        state_dir,
        {
            "type": "submit",
            "body": {
                "type": "ask",
                "body": {
                    "request": f"j07-ask-{project_id}",
                    "target": {"project": project_id},
                    "capture": {"type": "typed", "body": "execute delegated j07 task"},
                },
            },
        },
    )
    if ask_reply.get("type") != "accepted":
        raise RuntimeError(f"submit ask failed: {ask_reply}")
    task_id = ask_reply["body"]["task"]

    # 4. Wait until the remote worker starts the fake harness for attempt 1.
    def attempt_running(v: dict[str, Any]) -> bool:
        for att in v.get("fleet", {}).get("attempts", []):
            att_id = att.get("id", {})
            if (
                att_id.get("task_id") == task_id
                and att.get("worker") == worker_node
                and att.get("active") is True
                and att.get("state") == "Provider started"
            ):
                return True
        return False

    running_view = _poll_view(
        state_dir,
        attempt_running,
        timeout=timeout,
        description=f"remote attempt running on {worker_name}",
    )
    first_attempt = next(
        att
        for att in running_view["fleet"]["attempts"]
        if att.get("id", {}).get("task_id") == task_id and att.get("active") is True
    )
    first_attempt_ref = first_attempt["id"]

    # 5. Interrupt the running remote attempt via Fleet::Stop.
    stop_reply = wire_call(
        state_dir,
        {
            "type": "fleet",
            "body": {
                "action": "stop",
                "attempt": first_attempt_ref,
            },
        },
    )
    if stop_reply.get("type") != "done":
        raise RuntimeError(f"fleet stop refused: {stop_reply}")

    # 6. Wait for the interrupted attempt to settle as Stopped / Failed.
    def attempt_stopped(v: dict[str, Any]) -> bool:
        for run in v.get("runs", []):
            if run.get("task") == task_id and run.get("status") == "failed":
                return "Stopped" in str(run.get("detail", ""))
        return False

    _poll_view(
        state_dir,
        attempt_stopped,
        timeout=timeout,
        description=f"attempt {first_attempt_ref} stopped",
    )

    # 7. Resume the interrupted task via Retry.
    retry_reply = wire_call(
        state_dir,
        {"type": "retry", "body": {"task": task_id}},
    )
    if retry_reply.get("type") != "done":
        raise RuntimeError(f"retry refused: {retry_reply}")

    # 8. Wait for the resumed remote attempt to land with the expected fake-harness result.
    def task_landed(v: dict[str, Any]) -> bool:
        for run in v.get("runs", []):
            if run.get("task") == task_id and run.get("status") == "landed":
                detail = str(run.get("detail", ""))
                return "delegated-resumed-ok" in detail
        return False

    landed_view = _poll_view(
        state_dir,
        task_landed,
        timeout=timeout,
        description=f"resumed task {task_id} landed on {worker_name}",
    )
    completed_attempts = [
        att
        for att in landed_view.get("fleet", {}).get("attempts", [])
        if att.get("id", {}).get("task_id") == task_id
        and att.get("worker") == worker_node
        and att.get("id", {}).get("attempt_id") != first_attempt_ref["attempt_id"]
        and att.get("state") == "Completed"
    ]
    if not completed_attempts:
        raise RuntimeError(
            f"expected a second completed attempt on {worker_node}; attempts={landed_view.get('fleet', {}).get('attempts')}"
        )

    print(f"TASK_ID={task_id}")
    print(f"DELEGATED_WORKER={worker_name}")
    print(f"INTERRUPTED_ATTEMPT={first_attempt_ref['attempt_id']}")
    print(f"RESUMED_ATTEMPT={completed_attempts[-1]['id']['attempt_id']}")
    print("RESUMED_RESULT=delegated-resumed-ok")
    print("J07_OK")
    return 0


RULE_ACTION = "Run the scheduled J07 check"


def declare_rule(repo_dir: str, clock: str) -> str:
    repo = Path(repo_dir)
    path = repo / ".orbist/rules/1.txt"
    path.parent.mkdir(parents=True, exist_ok=True)
    declaration = f"When every day at {clock}, {RULE_ACTION}"
    path.write_text(declaration, encoding="utf-8")
    git_commit(repo, ".orbist/rules/1.txt", "Approve J07 automation")
    return declaration


def run_pinned_rule(state: str, repo: str, project_id: str, worker_name: str, clock: str) -> int:
    project = int(project_id)
    declaration = declare_rule(repo, clock)
    fleet = wire_call(state, {"type": "view"})["body"]["fleet"]
    worker = next(w for w in fleet["workers"] if w["name"] == worker_name)
    account = next(a for p, d, a in worker["rule_agents"] if p == project and d == "claude")
    previous = {a["id"]["task_id"] for a in fleet["attempts"]}
    here = wire_call(state, {"type": "fleet", "body": {
        "action": "place", "project": project, "placement": "here",
    }})
    if here["type"] != "done":
        raise RuntimeError(f"project pin refused: {here}")

    def edit(rule: int, action: str, body: Any) -> dict[str, Any]:
        return wire_call(state, {"type": "edit_rule", "body": {
            "rule": rule, "edit": {"type": action, "body": body},
        }})

    created = edit(0, "create_draft", {
        "name": "J07 scheduled", "project": project, "when": f"every day at {clock}",
        "what": RULE_ACTION, "only_if": "", "minutes": 30, "zone": "UTC",
        "device": worker["id"], "harness": "claude", "account": account,
    })
    if created.get("type") != "output" or created["body"]["id"] != 1:
        raise RuntimeError(f"expected first rule in the fresh coordinator: {created}")
    approved = edit(1, "approve", declaration)
    if approved["type"] != "done":
        raise RuntimeError(f"rule approval refused: {approved}")

    def completed(view: dict[str, Any]) -> bool:
        return any(
            a["id"]["task_id"] not in previous and a["project"] == project
            and a["worker"] == worker["id"] and a["state"] == "Completed"
            and (a.get("started") or {}).get("driver") == "claude"
            for a in view["fleet"]["attempts"]
        )

    _poll_view(state, completed, timeout=120, description="scheduled task on pinned Claude worker")
    print(f"RULE_COMPLETED={worker_name}/claude")
    return 0


def cmd_verify_marker(marker_path: str) -> int:
    path = Path(marker_path)
    if not path.is_file() or not path.read_text(encoding="utf-8").strip():
        raise RuntimeError(f"worker execution marker missing or empty: {marker_path}")
    print(f"MARKER_VERIFIED={path.read_text(encoding='utf-8').strip()}")
    return 0


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else list(argv)
    if not args:
        raise SystemExit("usage: j07.py <setup-coord|setup-worker|add-project|delegate-interrupt-resume|verify-marker> ...")
    cmd, rest = args[0], args[1:]
    if cmd == "setup-coord" and len(rest) == 2:
        return cmd_setup_coord(rest[0], rest[1])
    if cmd == "setup-worker" and len(rest) == 3:
        return cmd_setup_worker(rest[0], rest[1], rest[2])
    if cmd == "add-project" and len(rest) == 2:
        return cmd_add_project(rest[0], rest[1])
    if cmd == "delegate-interrupt-resume" and len(rest) == 3:
        return cmd_delegate_interrupt_resume(rest[0], rest[1], rest[2])
    if cmd == "declare-rule" and len(rest) == 1:
        clock = time.strftime("%H:%M", time.gmtime(time.time() + 90))
        declare_rule(rest[0], clock)
        print(f"RULE_CLOCK={clock}")
        return 0
    if cmd == "run-rule" and len(rest) == 5:
        return run_pinned_rule(*rest)
    if cmd == "verify-marker" and len(rest) == 1:
        return cmd_verify_marker(rest[0])
    raise SystemExit(f"invalid arguments for j07 probe: {args!r}")


if __name__ == "__main__":
    raise SystemExit(main())
