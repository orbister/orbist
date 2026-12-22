import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import finished_captures


class FinishedCaptures(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(folder.name)
        self.git("init", "-q", "-b", "main")
        self.commit("README.md")
        self.rendered = self.commit("crates/desktop/src/theme.rs")

    def git(self, *args):
        command = ["git", "-c", "user.name=Test", "-c", "user.email=test@example.org", *args]
        return subprocess.check_output(command, text=True).strip()

    def commit(self, *paths):
        for path in paths:
            Path(path).parent.mkdir(parents=True, exist_ok=True)
            with open(path, "a") as file:
                file.write("change\n")
        self.git("add", ".")
        self.git("commit", "-q", "-m", "change")
        return self.git("rev-parse", "HEAD")

    def finished(self, *uploaded):
        return finished_captures.finished("HEAD", lambda commit: commit in uploaded)

    def test_verdict_commits_and_marking_ready_reuse_the_captures(self):
        self.assertEqual(self.finished(self.rendered), self.rendered)
        self.commit(finished_captures.VERDICTS + "mocha.md")
        self.commit(finished_captures.VERDICTS + "dracula.md")
        self.assertEqual(self.finished(self.rendered), self.rendered)
        self.assertEqual(self.finished(), "")

    def test_any_other_change_renders_again(self):
        self.commit(finished_captures.VERDICTS + "mocha.md", "crates/desktop/src/theme.rs")
        self.assertEqual(self.finished(self.rendered), "")
        latest = self.commit("design/gpui-redesign/visual-states.toml")
        self.commit(finished_captures.VERDICTS + "mocha.md")
        self.assertEqual(self.finished(self.rendered), "")
        self.assertEqual(self.finished(latest), latest)

    def test_merging_main_renders_again(self):
        self.git("switch", "-q", "-c", "branch")
        self.commit(finished_captures.VERDICTS + "mocha.md")
        self.git("switch", "-q", "main")
        self.commit("crates/desktop/src/pages.rs")
        self.git("switch", "-q", "branch")
        self.git("merge", "-q", "--no-edit", "main")
        self.assertEqual(self.finished(self.rendered), "")

    def test_a_failed_lookup_renders_again(self):
        with patch.dict("os.environ", GITHUB_REPOSITORY="orbister/orbist"), \
                patch("urllib.request.urlopen", side_effect=OSError):
            self.assertEqual(finished_captures.finished("HEAD"), "")


if __name__ == "__main__":
    unittest.main()
