#!/usr/bin/env python3
"""Print commit=SHA when CI already rendered the interface of the given commit, else commit=.

A commit that only records verdicts looks like its parent, so walk back over such commits to the
newest one with a finished visual-SHA artifact. Any lookup failure means the captures are rendered."""

import json
import os
import subprocess
import sys
import urllib.request

VERDICTS = "design/gpui-redesign/verdicts/"


def git(*args):
    return subprocess.check_output(["git", *args], text=True).split("\n")[:-1]


def uploaded(commit):
    repository = os.environ["GITHUB_REPOSITORY"]
    api = os.getenv("GITHUB_API_URL", "https://api.github.com")
    try:
        url = f"{api}/repos/{repository}/actions/artifacts?name=visual-{commit}"
        with urllib.request.urlopen(url, timeout=10) as reply:
            return any(not artifact["expired"] for artifact in json.load(reply)["artifacts"])
    except (OSError, ValueError, KeyError):
        return False


def finished(head, uploaded=uploaded):
    for commit in git("rev-list", "--first-parent", "--max-count=20", head):
        if uploaded(commit):
            return commit
        parents = git("rev-list", "--parents", "--max-count=1", commit)[0].split()[1:]
        if len(parents) != 1:
            return ""
        changed = git("diff", "--name-only", "--no-renames", parents[0], commit)
        if any(not path.startswith(VERDICTS) for path in changed):
            return ""
    return ""


if __name__ == "__main__":
    print(f"commit={finished(sys.argv[1])}")
