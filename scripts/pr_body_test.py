import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import pr_body

RAW = "https://raw.githubusercontent.com/orbister/orbist/c2c09ba66a09b0bd5dde4a5f04a0c45807dfc2fd"


class Closing(unittest.TestCase):
    def test_closing_an_issue_with_open_criteria_fails(self):
        body = ("Closes #290 and #291\n\n### #290 Usage & costs\n- [x] Today and week\n\n"
                "### #291 Accounts\n- [x] Host CLI versions\n- [ ] Verify Custom API layout\n")
        self.assertEqual(pr_body.closing(body), [
            "Closes #291, but 1 of its criteria are unticked. Finish them or write 'Part of #291'."])

    def test_a_finished_issue_needs_a_closing_line(self):
        body = "### #260\n- [x] Recorded launches\n\n## #268\n- [x] Two workspaces\n\nPart of #268"
        self.assertEqual(pr_body.closing(body), [
            "Every criterion of #260 is ticked. Add 'Closes #260' or 'Part of #260'."])

    def test_a_closing_line_needs_a_checklist(self):
        self.assertEqual(pr_body.closing("Fixes #269\n\n## Changes\n- [x] Journeys"), [
            "Closes #269, but no heading names #269 with its acceptance checklist."])

    def test_matching_lines_pass(self):
        self.assertEqual(pr_body.closing("Closes #7\n\n## #7\n- [x] Done\n\n## #8\n- [ ] Later"), [])


class Evidence(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(folder.name)
        self.git("init", "-q", "-b", "main")
        self.commit("README.md", "start")
        self.git("switch", "-q", "-c", "themes")
        self.captured = self.commit("crates/desktop/src/theme.rs", "catppuccin")

    def git(self, *args):
        command = ["git", "-c", "user.name=Test", "-c", "user.email=test@example.org", *args]
        return subprocess.run(command, check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, path, text):
        Path(path).parent.mkdir(parents=True, exist_ok=True)
        Path(path).write_text(text)
        self.git("add", ".")
        self.git("commit", "-q", "-m", "change")
        return self.git("rev-parse", "HEAD")

    def problems(self, text):
        return pr_body.evidence(f"## Visual evidence\n\n{text}\n", "themes", "main")

    def image(self):
        return f"![Mocha]({RAW}/pr-334/{self.captured}/mocha.png)"

    def test_a_contrast_fix_after_the_capture_fails(self):
        self.commit("crates/desktop/tests/themes.rs", "a test")
        self.assertEqual(self.problems(self.image()), [])
        self.commit("crates/desktop/src/theme.rs", "lift contrast")
        short = self.captured[:8]
        reason = (f"captured at {short}, before 1 interface files changed, such as crates/desktop/src/theme.rs. "
                  "Capture it again.")
        self.assertEqual(self.problems(f"{self.image()} pinned to `{short}`"),
                         [f"mocha.png: {reason}", f"The evidence section: {reason}"])

    def test_merging_main_keeps_the_capture(self):
        self.git("switch", "-q", "main")
        self.commit("crates/desktop/src/pages.rs", "another page")
        self.git("switch", "-q", "themes")
        self.git("merge", "-q", "--no-edit", "main")
        self.assertEqual(self.problems(self.image()), [])

    def test_a_capture_from_another_history_fails(self):
        self.assertEqual(self.problems("Rendered at `374da059` just before the contrast lift."), [
            "The evidence section: captured at 374da059, which is not on this branch. Capture it again."])

    def test_an_image_must_name_its_commit(self):
        self.assertEqual(self.problems(f"![Mocha]({RAW}/pr-334/mocha.png)"), [
            "1 images do not name the commit they show, such as mocha.png. Upload them under pr-NUMBER/COMMIT/."])

    def test_other_sections_may_name_any_commit(self):
        body = "## Prior art\nt3code `7b7b325c`\n\n## Visual evidence\nNone. Images at `evidence@c2c09ba6`\n"
        self.assertEqual(pr_body.evidence(body, "themes", "main"), [])


if __name__ == "__main__":
    unittest.main()
