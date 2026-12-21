"""Advertise a local mock login, select its reference on the home, verify worker installation."""

import json
import os
from pathlib import Path
import subprocess
import sys
import time


from probes.wire import local_socket, wire_call


def setup(state, canary):
    repo = state / "repo"
    repo.mkdir()
    subprocess.run(["git", "init", "-q"], cwd=repo, check=True)
    subprocess.run(["git", "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid",
                    "commit", "--allow-empty", "-qm", "fixture"], cwd=repo, check=True)
    provider = state.with_name(state.name + "-provider")
    provider.mkdir(mode=0o700)
    (provider / "token").write_text(canary)
    codex = provider / "codex"
    codex.write_text('#!/bin/sh\ntest -s "$(dirname "$0")/token" && echo "codex 0.142.0"\n')
    codex.chmod(0o700)
    subprocess.run([codex, "--version"], check=True)


def check_disk(state, canary):
    for path in state.rglob("*"):
        if path.is_file() and not path.is_symlink():
            with path.open("rb") as stream:
                tail = b""
                while block := stream.read(65536):
                    if canary in tail + block:
                        raise RuntimeError(f"provider token leaked in {path.name}")
                    tail = block[-len(canary):]


def select(state, worker, canary):
    def request(kind, body=None, expected="output"):
        reply = wire_call(state, {"type": kind, "body": body} if body else {"type": kind})
        if canary in json.dumps(reply).encode():
            raise RuntimeError(f"provider token leaked in {kind}")
        if reply["type"] != expected:
            raise RuntimeError(f"{kind} expected {expected}, got {reply['type']}")
        return reply["body"]

    deadline = time.monotonic() + 35
    while True:
        devices = request("view", expected="view")["fleet"]["devices"]
        node = next((d["node"] for d in devices if d["name"] == worker and d["online"]), None)
        if node:
            config = request("device_config", {"device": node})
            if config["references"].get("SystemCodex"):
                break
        if time.monotonic() >= deadline:
            raise TimeoutError(f"{worker} did not advertise system-codex")
        time.sleep(0.25)

    base = config["revision"]["desired"]
    setting = {"device": node, "key": "reference", "base_revision": base}
    request("set_device_setting", dict(setting, value="system_claude"), "refused")
    change = request("set_device_setting", dict(setting, value="system_codex"))
    if change["revision"]["desired"] != base + 1:
        raise RuntimeError("reference selection did not advance the desired revision")
    while True:
        revision = request("device_config", {"device": node})["revision"]
        if revision["applied"] == base + 1 and revision["installed"].get("reference") == "system_codex":
            break
        if time.monotonic() >= deadline:
            raise TimeoutError(f"{worker} did not acknowledge system-codex at revision {base + 1}")
        time.sleep(0.25)
    print(f"{worker} acknowledged system-codex at revision {base + 1}")


def verify_worker(state, canary):
    if (state.with_name(state.name + "-provider") / "token").read_bytes() != canary:
        raise RuntimeError("mock login lost its local token")
    if (state / "settings/device.Reference").read_text().strip() != "SystemCodex":
        raise RuntimeError("worker did not install system-codex")
    print("worker installed system-codex")


if __name__ == "__main__":
    mode, directory, *args, secret = sys.argv[1:]
    state = Path(directory)
    if mode == "setup":
        setup(state, secret)
    else:
        canary = secret.encode()
        if mode == "coord":
            select(state, *args, canary)
        elif mode == "worker":
            verify_worker(state, canary)
        else:
            raise ValueError(mode)
        check_disk(state, canary)
