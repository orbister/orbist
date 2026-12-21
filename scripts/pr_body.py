#!/usr/bin/env python3
"""Check a pull request body: evidence is current and closing lines match the checklist.

Run `python3 scripts/pr_body.py NUMBER` locally with the branch checked out and origin/main fetched.
CI reads the body from the event and needs the head commit with full history."""

import json
import os
import re
import subprocess
import sys

APPEARANCE = ["crates/desktop/src/ui", "crates/desktop/src/pages.rs", "crates/desktop/src/keys.rs",
              "crates/desktop/src/brand.rs", "crates/desktop/src/card.rs", "crates/desktop/src/layout.rs",
              "crates/desktop/src/theme.rs", "crates/desktop/src/themes.rs", "crates/desktop/locales",
              "crates/desktop/assets"]
CLOSES = re.compile(r"\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?):?\s+((?:[\w.-]+/[\w.-]+)?#\d+"
                    r"(?:\s*(?:,|and)\s*(?:[\w.-]+/[\w.-]+)?#\d+)*)", re.I)
PART = re.compile(r"\bpart of\s+#(\d+)", re.I)
IMAGE = re.compile(r"https://raw\.githubusercontent\.com/[^\s)\"'>]+")
PINNED = re.compile(r"/pr-\d+/([0-9a-f]{7,40})/")


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True)


def sections(body):
    """(heading, text) for every heading and the text before the next one."""
    parts = re.split(r"(?m)^(#{1,6} .*)$", re.sub(r"(?s)<!--.*?-->|```.*?```", "", body))
    return [("", parts[0]), *zip(parts[1::2], parts[2::2])]


def closing(body):
    """Problems between closing lines and the per-issue checklists."""
    closed = {number for match in CLOSES.finditer(body) for number in re.findall(r"#(\d+)", match[1])}
    open_items, done_items = {}, {}
    for heading, text in sections(body):
        for number in re.findall(r"#(\d+)", heading.lstrip("#")):
            for mark in re.findall(r"(?m)^\s*[-*] \[([ xX])\]", text):
                items = open_items if mark == " " else done_items
                items[number] = items.get(number, 0) + 1
    problems = []
    for number in sorted(closed, key=int):
        if number in open_items:
            problems.append(f"Closes #{number}, but {open_items[number]} of its criteria are unticked. "
                            f"Finish them or write 'Part of #{number}'.")
        elif number not in done_items:
            problems.append(f"Closes #{number}, but no heading names #{number} with its acceptance checklist.")
    for number in sorted(set(done_items) - set(open_items) - closed - set(PART.findall(body)), key=int):
        problems.append(f"Every criterion of #{number} is ticked. Add 'Closes #{number}' or 'Part of #{number}'.")
    return problems


def captures(body):
    """(image or None, commit) for each capture and commit named in an evidence section."""
    found = []
    for heading, text in sections(body):
        if "evidence" not in heading.lower():
            continue
        for url in IMAGE.findall(text):
            pin = PINNED.search(url)
            found.append((url.rsplit("/", 1)[-1], pin and pin[1]))
        prose = re.sub(r"https?://\S+|@[0-9a-f]{7,40}\b", "", heading + "\n" + text)
        found += [(None, commit) for commit in re.findall(r"`([0-9a-f]{7,40})`", prose)]
    return found


def changed_since(commit, head, base):
    """None when the commit is not on this branch, else interface files its later commits changed."""
    if git("merge-base", "--is-ancestor", commit, base).returncode == 0:
        return []
    if git("merge-base", "--is-ancestor", commit, head).returncode:
        return None
    log = git("log", "--no-merges", "--format=", "--name-only", f"{commit}..{head}", f"^{base}", "--", *APPEARANCE)
    if log.returncode:
        raise SystemExit(log.stderr.strip())
    return sorted({line for line in log.stdout.splitlines() if line})


def evidence(body, head, base):
    problems, unpinned = [], []
    for image, commit in dict.fromkeys(captures(body)):
        if commit is None:
            unpinned.append(image)
            continue
        changed = changed_since(commit, head, base)
        name = image or "The evidence section"
        if changed is None:
            problems.append(f"{name}: captured at {commit[:8]}, which is not on this branch. Capture it again.")
        elif changed:
            problems.append(f"{name}: captured at {commit[:8]}, before {len(changed)} interface files changed, "
                            f"such as {changed[0]}. Capture it again.")
    if unpinned:
        problems.append(f"{len(unpinned)} images do not name the commit they show, such as {unpinned[0]}. "
                        "Upload them under pr-NUMBER/COMMIT/.")
    return problems


def main():
    if len(sys.argv) == 2 and sys.argv[1].isdigit():
        view = subprocess.run(["gh", "pr", "view", sys.argv[1], "--json", "body"],
                              check=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        body, head = json.loads(view.stdout)["body"], "HEAD"
    elif len(sys.argv) == 1 and "GITHUB_EVENT_PATH" in os.environ:
        with open(os.environ["GITHUB_EVENT_PATH"], encoding="utf-8") as event:
            pull = json.load(event)["pull_request"]
        body, head = pull["body"] or "", pull["head"]["sha"]
    else:
        raise SystemExit("Usage: scripts/pr_body.py NUMBER")
    problems = closing(body) + evidence(body, head, "origin/main")
    for problem in problems:
        print(problem)
    print(f"{len(problems)} problems in the pull request body.")
    return bool(problems)


if __name__ == "__main__":
    sys.exit(main())
