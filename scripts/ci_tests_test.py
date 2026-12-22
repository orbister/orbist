import re
import subprocess
import unittest
from pathlib import Path
from textwrap import dedent
from unittest.mock import patch

if __package__:
    from . import ci_tests
else:
    import ci_tests


class Runners(unittest.TestCase):
    def test_local_runners_are_opt_in_and_exclude_forks(self):
        workflows = Path(__file__).resolve().parents[1] / ".github/workflows"
        ci = (workflows / "ci.yml").read_text()
        for path in workflows.glob("*.yml"):
            workflow = path.read_text()
            if path.name != "release.yml":
                self.assertNotIn("blacksmith-", workflow, path)
            allowed = r"DAT_1\b|DAT_HOME\b"
            if extra := {"ci.yml": "MACOS_ARM", "targeted-test.yml": "TARGETED", "clean-machine-install.yml": "MACOS_ARM"}.get(path.name):
                allowed += rf"|{extra}\b"
            self.assertNotRegex(workflow, rf"vars\.ORBIST_RUNNER_(?!{allowed})", path)
            if path.name == "clean-machine-install.yml":
                for line in workflow.splitlines():
                    if "runs-on:" in line and "vars.ORBIST_RUNNER_MACOS_ARM" in line:
                        self.assertIn("(github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository)", line, path)
            if path.name in {"mobile-ios.yml", "mobile-release.yml"}:
                self.assertIn("runs-on: xcode-27", workflow, path)
        targeted = (workflows / "targeted-test.yml").read_text()
        triggers = targeted.split("\non:\n")[1].split("\npermissions:")[0]
        self.assertEqual(re.findall(r"^  (\w+):", triggers, re.M), ["workflow_dispatch"])
        self.assertIn("if: vars.ORBIST_RUNNER_TARGETED == 'dat-home' && github.repository == 'orbister/orbist'", targeted)
        self.assertNotIn("ORBIST_RUNNER_", (workflows.parents[1] / "scripts/release-setup").read_text())
        routes = [line for line in ci.splitlines() if "runs-on:" in line and "vars." in line]
        self.assertEqual(len(routes), 3)
        for route in routes:
            self.assertIn("(github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository)", route)
        for route in (routes[0], routes[2]):
            self.assertIn("|| 'ubuntu-24.04'", route)
        self.assertIn("vars.ORBIST_RUNNER_DAT_1 == 'dat-1'", routes[0])
        self.assertIn("github.event_name != 'workflow_dispatch' && github.ref_type != 'tag'", routes[0])
        self.assertIn("runs-on: *linux", ci.split("\n  check:")[1])
        self.assertIn("matrix.os == 'macos-15'", routes[1])
        self.assertIn("vars.ORBIST_RUNNER_MACOS_ARM", routes[1])
        self.assertIn("|| 'macos-15'", routes[1])
        self.assertIn("|| 'windows-2025'", routes[1])
        self.assertIn("matrix.first == 'two_machines'", routes[2])
        self.assertIn("vars.ORBIST_RUNNER_DAT_HOME == 'dat-home'", routes[2])
        model = ci.split("\n  model-sweep:")[1].split("\n  journeys:")[0]
        self.assertEqual(model.count("first: two_machines"), 1)
        self.assertIn("CARGO_TARGET_DIR=$HOME/.cache/orbist/model", model)
        self.assertIn("actions/ci-rust-cache\n        if: runner.environment == 'github-hosted'", model)

    def test_platform_runner_expression_routes_macos_and_windows(self):
        ci = (Path(__file__).resolve().parents[1] / ".github/workflows/ci.yml").read_text()
        platform = ci.split("\n  platform:")[1].split("\n  windows-desktop:")[0]
        route = next(line for line in platform.splitlines() if "runs-on:" in line)
        expr = route.split("${{", 1)[1].rsplit("}}", 1)[0].strip()
        py_expr = expr.replace("&&", "and").replace("||", "or")
        for old, new in (
            ("github.event.pull_request.head.repo.full_name", "head_repo"),
            ("github.event_name", "event_name"),
            ("github.repository", "repo"),
            ("vars.ORBIST_RUNNER_MACOS_ARM", "macos_arm"),
            ("matrix.os", "matrix_os"),
        ):
            py_expr = py_expr.replace(old, new)
        cases = (
            ("macos-15", "push", "fork/orbist", "blacksmith-6vcpu-macos-27", "blacksmith-6vcpu-macos-27"),
            ("macos-15", "workflow_dispatch", "fork/orbist", "blacksmith-6vcpu-macos-27", "blacksmith-6vcpu-macos-27"),
            ("macos-15", "schedule", "fork/orbist", "blacksmith-6vcpu-macos-27", "blacksmith-6vcpu-macos-27"),
            ("macos-15", "workflow_call", "fork/orbist", "blacksmith-6vcpu-macos-27", "blacksmith-6vcpu-macos-27"),
            ("macos-15", "pull_request", "org/orbist", "blacksmith-6vcpu-macos-27", "blacksmith-6vcpu-macos-27"),
            ("macos-15", "pull_request", "fork/orbist", "blacksmith-6vcpu-macos-27", "macos-15"),
            ("macos-15", "pull_request", "org/orbist", "", "macos-15"),
            ("macos-15", "push", "org/orbist", "", "macos-15"),
            ("macos-15", "pull_request", "fork/orbist", "", "macos-15"),
            ("windows-2025", "push", "org/orbist", "blacksmith-6vcpu-macos-27", "windows-2025"),
            ("windows-2025", "pull_request", "org/orbist", "blacksmith-6vcpu-macos-27", "windows-2025"),
            ("windows-2025", "pull_request", "fork/orbist", "blacksmith-6vcpu-macos-27", "windows-2025"),
            ("windows-2025", "pull_request", "org/orbist", "", "windows-2025"),
        )
        for matrix_os, event_name, head_repo, macos_arm, expected in cases:
            with self.subTest(matrix_os=matrix_os, event_name=event_name, head_repo=head_repo, macos_arm=macos_arm):
                actual = eval(py_expr, {"__builtins__": {}}, {
                    "matrix_os": matrix_os,
                    "event_name": event_name,
                    "head_repo": head_repo,
                    "repo": "org/orbist",
                    "macos_arm": macos_arm,
                })
                self.assertEqual(actual, expected)


DOCUMENTED_INSTALLER_URLS = frozenset({
    "https://orbister.github.io/orbist/install.sh",
    "https://orbister.github.io/orbist/install.ps1",
})
_DOWNLOAD_RE = re.compile(
    r"(?:^|[;&|(\s])(?:curl|wget|Invoke-WebRequest|iwr|irm|Invoke-RestMethod)\b",
    re.IGNORECASE,
)
_PIPE_EXEC_RE = re.compile(
    r"\|\s*(?:[A-Za-z_][A-Za-z0-9_]*=(?:\"[^\"]*\"|'[^']*'|[^\s]+)\s+)*"
    r"(?:sh|bash|zsh|dash|pwsh|powershell|iex|Invoke-Expression)\b",
    re.IGNORECASE,
)
_UNPACK_OR_EXEC_RE = re.compile(
    r"(?:\bExpand-Archive\b|\bunzip\b|\btar\s+-[a-zA-Z]*x|\bchmod\s+\+x|\bStart-Process\b|"
    r"\bmsiexec\b|\bInvoke-Expression\b|\biex\b|(?:^|[;&\s])&\s*\$|"
    r"(?:^|[;&\s])(?:sh|bash|zsh|dash|pwsh|powershell)\s+(?!-c\b)|(?:^|[;&\s])\./)",
    re.IGNORECASE,
)
_SHA256_VERIFY_RE = re.compile(
    r"(?:Get-FileHash\b[^\n]*-Algorithm\s+SHA256|\bsha256sum\b|\bshasum\s+-a\s+256\b|"
    r"\bhashlib\.sha256\b|\bopenssl\s+dgst\s+-sha256\b)",
    re.IGNORECASE,
)
_SHA256_LITERAL_RE = re.compile(r"\b[0-9a-fA-F]{64}\b")
_URL_RE = re.compile(r"https?://[^\s'\"`)]+")


def _workflow_run_blocks(workflow: str) -> list[tuple[int, str]]:
    blocks: list[tuple[int, str]] = []
    lines = workflow.splitlines()
    i = 0
    while i < len(lines):
        line = lines[i]
        m = re.match(r"^(\s*(?:-\s+)?)run:\s*(.*)$", line)
        if not m:
            i += 1
            continue
        indent = len(line) - len(line.lstrip(" "))
        rest = m.group(2).strip()
        start_line = i + 1
        if rest in ("|", "|-", "|+", ">", ">-", ">+"):
            i += 1
            body: list[str] = []
            while i < len(lines):
                cur = lines[i]
                if cur.strip() == "":
                    body.append("")
                    i += 1
                    continue
                cur_indent = len(cur) - len(cur.lstrip(" "))
                if cur_indent <= indent:
                    break
                body.append(cur)
                i += 1
            blocks.append((start_line, dedent("\n".join(body))))
        else:
            blocks.append((start_line, rest))
            i += 1
    return blocks


def _unverified_workflow_downloads(workflow: str) -> list[str]:
    violations: list[str] = []
    for start_line, block in _workflow_run_blocks(workflow):
        stripped = "\n".join(
            line for line in block.splitlines() if not line.lstrip().startswith("#")
        )
        dl_match = _DOWNLOAD_RE.search(stripped)
        if not dl_match:
            continue
        urls = [u.rstrip(".,;:") for u in _URL_RE.findall(stripped)]
        if not urls:
            continue
        if all(u in DOCUMENTED_INSTALLER_URLS for u in urls):
            continue
        non_installer = [u for u in urls if u not in DOCUMENTED_INSTALLER_URLS]
        pipe_exec = _PIPE_EXEC_RE.search(stripped)
        unpack_exec = _UNPACK_OR_EXEC_RE.search(stripped)
        if not pipe_exec and not unpack_exec:
            continue
        if pipe_exec:
            violations.append(
                f"line {start_line}: pipes downloaded content to shell without hash check ({non_installer[0]})"
            )
            continue
        has_hash_literal = bool(_SHA256_LITERAL_RE.search(stripped))
        verify_match = _SHA256_VERIFY_RE.search(stripped)
        if not has_hash_literal or not verify_match:
            violations.append(
                f"line {start_line}: downloads and runs/extracts {non_installer[0]} without pinned SHA-256 verification"
            )
            continue
        assert unpack_exec is not None
        if verify_match.start() > unpack_exec.start():
            violations.append(
                f"line {start_line}: verifies SHA-256 after extracting/running {non_installer[0]}"
            )
    return violations


class WorkflowSupplyChain(unittest.TestCase):
    def test_workflows_pin_downloaded_executables_by_sha256(self):
        workflows = Path(__file__).resolve().parents[1] / ".github/workflows"
        for path in sorted(workflows.glob("*.yml")):
            with self.subTest(workflow=path.name):
                self.assertEqual(_unverified_workflow_downloads(path.read_text()), [], path.name)

    def test_download_verifier_catches_unpinned_and_allows_pinned_or_installer(self):
        unpinned_zip = dedent("""\
            steps:
              - run: |
                  Invoke-WebRequest -Uri 'https://example.com/tool.zip' -OutFile $zip
                  Expand-Archive -Path $zip -DestinationPath $dest -Force
        """)
        self.assertTrue(_unverified_workflow_downloads(unpinned_zip))

        pipe_shell = dedent("""\
            steps:
              - run: |
                  curl -fsSL https://example.com/setup.sh | sh
        """)
        self.assertTrue(_unverified_workflow_downloads(pipe_shell))

        save_and_run = dedent("""\
            steps:
              - run: |
                  curl -fsSL https://example.com/setup.sh -o /tmp/setup.sh
                  sh /tmp/setup.sh
        """)
        self.assertTrue(_unverified_workflow_downloads(save_and_run))

        verify_after_extract = dedent("""\
            steps:
              - run: |
                  Invoke-WebRequest -Uri 'https://example.com/tool.zip' -OutFile $zip
                  Expand-Archive -Path $zip -DestinationPath $dest -Force
                  $expected = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'
                  Get-FileHash -LiteralPath $zip -Algorithm SHA256
        """)
        self.assertTrue(_unverified_workflow_downloads(verify_after_extract))

        pinned_zip = dedent("""\
            steps:
              - run: |
                  Invoke-WebRequest -Uri 'https://example.com/tool.zip' -OutFile $zip
                  $expected = '37b600344e20c19314b2e82813db2bfdcc408b77b876f7727889dbd46d539479'
                  $actual = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
                  if ($actual -ne $expected) { throw 'mismatch' }
                  Expand-Archive -Path $zip -DestinationPath $dest -Force
        """)
        self.assertEqual(_unverified_workflow_downloads(pinned_zip), [])

        documented_installer = dedent("""\
            steps:
              - run: |
                  curl -fsSL https://orbister.github.io/orbist/install.sh | sh -s -- --yes
              - run: |
                  Invoke-WebRequest -Uri 'https://orbister.github.io/orbist/install.ps1' -OutFile $script
                  & $script -Yes
        """)
        self.assertEqual(_unverified_workflow_downloads(documented_installer), [])

    def test_clean_machine_install_hardening(self):
        workflow = (
            Path(__file__).resolve().parents[1] / ".github/workflows/clean-machine-install.yml"
        ).read_text()
        self.assertNotIn("sleep 3", workflow)
        self.assertNotIn("Start-Sleep -Seconds 3", workflow)
        macos_job = workflow.split("\n  macos:\n", 1)[1].split("\n  windows:\n", 1)[0]
        windows_job = workflow.split("\n  windows:\n", 1)[1]
        self.assertNotIn("|| true", macos_job)
        self.assertIn("clean-install (coordinator): connected", macos_job)
        self.assertIn("clean-install \\(coordinator\\): connected", windows_job)

        for label, job in (("macos", macos_job), ("windows", windows_job)):
            with self.subTest(job=label):
                self.assertIn(".claude", job)
                self.assertIn(".codex", job)
                self.assertIn(".gemini", job)
                self.assertIn("orbist-kept-project", job)
                self.assertIn("checkout-leases", job)
                self.assertIn("traces", job)
                self.assertIn("coordinator", job)
                self.assertIn("worker", job)
        self.assertIn("--modify-path", macos_job)
        self.assertIn("orbist PATH", macos_job)
        self.assertIn("LaunchAgents", macos_job)
        self.assertIn("Orbist.app", macos_job)
        self.assertIn("schtasks", windows_job)
        self.assertIn("Start Menu", windows_job)
        self.assertIn("GetEnvironmentVariable('Path'", windows_job)
        self.assertIn("minisign-win64", windows_job)

        resolve_job = workflow.split("\n  resolve:\n", 1)[1].split("\n  macos:\n", 1)[0]
        self.assertIn("more than 3 days old", resolve_job)
        py_match = re.search(r"python3 - <<'PY'\n(.*?)\n\s+PY", resolve_job, re.DOTALL)
        self.assertIsNotNone(py_match, "resolve job must check nightly age with python3")
        assert py_match is not None
        checker = dedent(py_match.group(1))
        stale = subprocess.run(
            ["python3", "-c", checker],
            env={
                "TAG": "v0.1.1-nightly.20261215.1",
                "PUBLISHED_AT": "2026-12-15T08:00:00Z",
                "NOW_UTC": "2026-12-19T08:01:00Z",
            },
            capture_output=True,
            text=True,
        )
        self.assertNotEqual(stale.returncode, 0)
        self.assertIn("2026-12-15", stale.stdout + stale.stderr)
        fresh = subprocess.run(
            ["python3", "-c", checker],
            env={
                "TAG": "v0.1.1-nightly.20261218.1",
                "PUBLISHED_AT": "2026-12-18T08:00:00Z",
                "NOW_UTC": "2026-12-19T08:01:00Z",
            },
            capture_output=True,
            text=True,
        )
        self.assertEqual(fresh.returncode, 0, fresh.stdout + fresh.stderr)


class Scope(unittest.TestCase):
    def setUp(self):
        edges = {
            "desktop": ["headless"], "headless": ["engine"], "engine": ["fleet"],
            "fleet": ["engine"], "sim": [], "xtask": [], "policy": [], "routing": ["policy"],
        }
        for name in ci_tests.SUITES["core"]:
            edges.setdefault(name.removeprefix("orbist-"), [])
        self.metadata = {"workspace_root": "/repo", "packages": [
            {"name": name if name == "xtask" else "orbist-" + name,
             "manifest_path": f"/repo/crates/{name}/Cargo.toml",
             "dependencies": [{"name": "orbist-" + dep} for dep in deps]}
            for name, deps in edges.items()
        ]}

    def select(self, *paths):
        return ci_tests.selection(self.metadata, paths)

    def test_interface_and_capture_changes_render_even_without_journeys(self):
        for path in ("crates/desktop/src/ui/mod.rs", "crates/desktop/locales/de.yml",
                     "design/gpui-redesign/visual-states.toml", "design/gpui-redesign/verdicts/main-rest.md"):
            self.assertTrue(self.select(path)["run_captures"], path)
        for paths in ((), ("docs/product.md",), ("crates/engine/src/lib.rs",)):
            self.assertFalse(self.select(*paths)["run_captures"], paths)

    def test_only_journeys_skip_docs_and_native_sources(self):
        expected = dict(self.select(), run_journeys=False)
        for path in ("docs/product.md", "docs/infinitary-coverage.md", "docs/adr/example.md",
                     "ios/Infinitary/InfinitaryApp/CardLogView.swift", "android/app/src/main/App.kt",
                     "android/kit/src/test/PhoneTest.kt", "scripts/test-ios-phone", "CHANGELOG.md"):
            with self.subTest(path=path):
                self.assertEqual(self.select(path), expected)
                self.assertEqual(self.select(path, "crates/sim/src/lib.rs"), expected)
                self.assertEqual(self.select(path, "crates/fleet/src/lib.rs"), self.select())

    def test_journey_inputs_override_irrelevant_paths(self):
        for path in ("docs/acceptance.md", "docs/generate-infinitary-coverage.py", "docs/assets/data.md",
                     "android/build.gradle.kts", "ios/Infinitary/InfinitaryKit/Package.swift",
                     ".agents/skills/multidevice-test/scripts/ci-journeys", ".github/workflows/journeys.yml",
                     "crates/sim/build.rs", "crates/sim/unknown", "unknown.md"):
            with self.subTest(path=path):
                self.assertTrue(self.select(path, "README.md")["run_journeys"])

    def test_transitive_dependents_and_cycles(self):
        self.assertEqual(self.select("crates/fleet/src/lib.rs"), self.select())
        selected = self.select("crates/desktop/src/lib.rs")
        self.assertEqual(selected["suites"], ["app"])
        self.assertEqual(selected["platform"], [])
        for key in ("run_windows", "run_release", "run_journeys"):
            self.assertTrue(selected[key])
        for key in ("run_model", "run_platform"):
            self.assertFalse(selected[key])
        selected = self.select("crates/headless/src/lib.rs", "crates/sim/tests/a.rs")
        self.assertEqual(selected["suites"], ["core", "app"])
        self.assertEqual([job["suite"] for job in selected["platform"]], ["app", "app"])
        self.assertEqual([key for key, value in self.select("docs/development.md").items() if value], ["full"])

    def test_proofs_follow_linux_core(self):
        for package in ci_tests.SUITES["core"]:
            with self.subTest(package=package):
                selected = self.select(f"crates/{package.removeprefix('orbist-')}/src/lib.rs")
                self.assertTrue(selected["run_proofs"])
                self.assertCountEqual(selected["proof_groups"], ci_tests.proof_groups())
        for path in ("crates/desktop/src/lib.rs", "docs/development.md"):
            self.assertFalse(self.select(path)["run_proofs"])
            self.assertEqual(self.select(path)["proof_groups"], [])

    def test_kani_groups_cover_the_linux_core_inventory_exactly_once(self):
        groups = ci_tests.proof_groups()
        self.assertCountEqual([p for members in groups.values() for p in members], ci_tests.SUITES["core"])
        for manifest in ("[one]\np = ['*']", "[one]\np = ['*']\nq = ['*']\n[two]\np = ['*']",
                         "[one]\np = ['*']\nq = ['*']\napp = ['*']", "[one]\np = ['*']\nq = ['*']\n[two]"):
            with patch.object(ci_tests, "SUITES", {"core": {"p": "", "q": ""}}), \
                    patch.object(Path, "read_text", return_value=manifest), self.assertRaises(SystemExit):
                ci_tests.proof_groups()

    def test_shared_unknown_or_unavailable_inputs_run_everything(self):
        def tests(*paths):
            return {key: value for key, value in self.select(*paths).items() if key != "run_captures"}

        full = tests()
        self.assertEqual(len(full["platform"]), 6)
        self.assertTrue(all(full.values()))
        for path in ("Cargo.lock", "Cargo.toml", "rust-toolchain", "rust-toolchain.toml", ".cargo/config",
                     ".config/nextest.toml", ".github/actions/tool", "scripts/check", "packaging/app",
                     "fixtures/test", "assets/pic", "unknown", "docs/acceptance.md",
                     "crates/removed/src/lib.rs", "crates/desktop/assets/pic", "crates/sim/tests/fixtures/data",
                     "crates/sim/Cargo.toml"):
            with self.subTest(path=path):
                self.assertEqual(tests("crates/sim/src/lib.rs", path), full)

    def test_a_draft_runs_only_the_fast_jobs_and_check_rejects_it(self):
        ready = self.select("crates/desktop/src/lib.rs")
        draft = ci_tests.draft_selection(ready)
        self.assertEqual({key for key in draft if draft[key] != ready[key]},
                         {"platform", "full", "run_platform", "run_windows", "run_model", "run_release", "run_journeys",
                          "run_proofs", "proof_groups"}
                         & {key for key in ready if ready[key]})
        self.assertEqual((draft["run_linux"], draft["run_captures"], draft["suites"]), (True, True, ready["suites"]))
        workflow = (Path(__file__).resolve().parents[1] / ".github/workflows/ci.yml").read_text()
        script = dedent(workflow.split("Verify required job results\n        run: |\n")[1].split("\n\n")[0])
        for key, value in draft.items():
            script = script.replace("${{ needs.scope.outputs." + key + " }}", str(value).lower())
        for job in ("scope", "lint", "linux"):
            script = script.replace("${{ needs." + job + ".result }}", "success")
        script = re.sub(r"\$\{\{ needs\.[a-z-]+\.result }}", "skipped", script)
        for state in ("true", "false", ""):
            check = script.replace("${{ github.event.pull_request.draft }}", state)
            self.assertNotIn("${{", check)
            self.assertNotEqual(subprocess.run(["bash", "-ec", check], stdout=subprocess.DEVNULL).returncode, 0, state)

    def test_pull_request_workflows_cancel_old_runs_and_restart_when_ready(self):
        full = "!github.event.pull_request.draft || contains(github.event.pull_request.labels.*.name, 'full-ci')"
        for path in (Path(__file__).resolve().parents[1] / ".github/workflows").glob("*.yml"):
            workflow = path.read_text()
            if "\n  pull_request:" not in workflow:
                continue
            with self.subTest(path=path.name):
                block = workflow.split("\nconcurrency:\n", 1)[1].split("\n\n", 1)[0]
                self.assertRegex(block, r"github\.ref\b|pull_request\.number")
                self.assertRegex(block, r"cancel-in-progress: (true|\$\{\{ github\.event_name == 'pull_request' }})")
                if path.name in {"android-device.yml", "pr-body.yml"}:
                    continue
                types = workflow.split("\n  pull_request:", 1)[1].split("types: [", 1)[1].split("]", 1)[0].split(", ")
                self.assertEqual(set(types), {"opened", "reopened", "synchronize", "ready_for_review",
                                              "converted_to_draft", "labeled"})
                self.assertIn(full, " ".join(workflow.split()))

    def test_check_requires_the_selected_jobs_and_rejects_missing_flags(self):
        workflow = (Path(__file__).resolve().parents[1] / ".github/workflows/ci.yml").read_text()
        script = workflow.split("Verify required job results\n        run: |\n")[1].split("\n\n")[0]
        script = dedent(script)
        for path in ("unknown", "docs/development.md", "docs/product.md", "crates/desktop/src/lib.rs"):
            flags = self.select(path)
            check = script
            for key, value in flags.items():
                check = check.replace("${{ needs.scope.outputs." + key + " }}", str(value).lower())
            for job, key in {"scope": None, "lint": None, "linux": "run_linux", "platform": "run_platform",
                             "windows-desktop": "run_windows", "model-sweep": "run_model", "journeys": "run_journeys",
                             "release-build": "run_release", "release-boundary": "run_release",
                             "proofs": "run_proofs"}.items():
                result = "success" if not key or flags[key] else "skipped"
                check = check.replace("${{ needs." + job + ".result }}", result)
            draft = check.replace("${{ github.event.pull_request.draft }}", "true")
            self.assertNotEqual(subprocess.run(["bash", "-ec", draft], stdout=subprocess.DEVNULL).returncode, 0)
            check = check.replace("${{ github.event.pull_request.draft }}", "false")
            self.assertNotIn("${{", check)
            subprocess.run(["bash", "-ec", check], check=True)
            for invalid in (check.replace("success", "skipped", 1),
                            check.replace('verify_result "true" "success"', 'verify_result "true" "skipped"'),
                            check.replace('verify_result "false"', 'verify_result ""')):
                if invalid != check:
                    self.assertNotEqual(subprocess.run(["bash", "-ec", invalid]).returncode, 0)

    @patch("subprocess.check_output")
    def test_only_pr_uses_diff_and_includes_both_sides_of_renames(self, diff):
        with patch.dict("os.environ", CHECK_BASE="abc") as env:
            for event in ("schedule", "push", "workflow_dispatch", "workflow_call"):
                env["GITHUB_EVENT_NAME"] = event
                self.assertEqual(ci_tests.changed_files(), [])
            env["GITHUB_EVENT_NAME"] = "pull_request"
            env["CHECK_BASE"] = "000"
            self.assertEqual(ci_tests.changed_files(), [])
            diff.assert_not_called()
            env["CHECK_BASE"] = "abc"
            diff.return_value = b"old\0new\nname\0"
            self.assertEqual(ci_tests.changed_files(), ["old", "new\nname"])
            diff.assert_called_once_with(["git", "diff", "--name-only", "--no-renames", "-z", "abc", "HEAD", "--"])
            diff.side_effect = ci_tests.subprocess.CalledProcessError(128, "git")
            self.assertEqual(ci_tests.changed_files(), [])


class Shards(unittest.TestCase):
    def test_rejects_unassigned_stale_and_duplicate_targets(self):
        packages = [{"name": "p", "targets": [{"kind": ["test"], "test": True, "name": "new"}]}]
        with patch.object(ci_tests, "SUITES", {"one": {"p": "new"}}):
            ci_tests.check(packages)
            for inventory in ["", "old", "new new"]:
                with self.subTest(inventory=inventory), self.assertRaises(SystemExit):
                    ci_tests.SUITES["one"]["p"] = inventory
                    ci_tests.check(packages)

    def test_each_os_covers_every_required_package_once(self):
        platform_packages = {
            "orbist-engine", "orbist-fleet", "orbist-net", "orbist-protocol",
            "orbist-store", "orbist-headless", "xtask",
        }
        self.assertEqual(set(ci_tests.SUITES), {"core", "app"})
        self.assertEqual(set(ci_tests.PLATFORM["darwin"]), {"core", "fleet", "app"})
        self.assertEqual(set(ci_tests.PLATFORM["win32"]), {"core", "fleet", "app"})
        for platform in ("linux", "darwin", "win32"):
            selected = []
            suites = ci_tests.SUITES if platform == "linux" else ci_tests.PLATFORM[platform]
            for suite in suites:
                tests, docs = ci_tests.commands(suite, platform)
                self.assertFalse(any(arg.startswith("--test-threads") for arg in tests))
                self.assertEqual(tests[:6], ["cargo", "nextest", "run", "--locked", "--profile", "ci"])
                self.assertEqual(docs[:5], ["cargo", "test", "--locked", "--no-fail-fast", "--doc"])
                self.assertEqual(tests[6:6 + len(docs[5:])], docs[5:])
                selected.extend(docs[i + 1] for i, arg in enumerate(docs) if arg == "-p")
                if platform != "linux" and "xtask" in docs:
                    self.assertEqual(tests[tests.index("-E") + 1], "not package(=xtask) | binary(=n08_installers)")
                else:
                    self.assertNotIn("-E", tests)
            expected = {p for group in ci_tests.SUITES.values() for p in group} if platform == "linux" else platform_packages
            self.assertCountEqual(selected, expected)

    def test_macos_engine_has_a_dedicated_runner(self):
        self.assertEqual(ci_tests.PLATFORM["darwin"]["core"], {"orbist-engine"})
        self.assertEqual(ci_tests.PLATFORM["darwin"]["fleet"], {"orbist-fleet", "orbist-net", "orbist-protocol"})

    def test_windows_fleet_has_a_dedicated_runner(self):
        tests, docs = ci_tests.commands("fleet", "win32")
        self.assertEqual(docs[5:], ["-p", "orbist-fleet"])
        self.assertEqual(tests[6:], ["-p", "orbist-fleet"])

    def test_live_journeys_reuse_the_build_and_select_only_one_binary(self):
        for platform in ("linux", "darwin", "win32"):
            live = "package(=orbist-engine) & binary(=n03_accounts)"
            tests, docs = ci_tests.commands("core", platform, live)
            self.assertIn("orbist-engine", docs)
            self.assertEqual(tests[6:], docs[5:] + ["-E", live, "--test-threads=1"])


if __name__ == "__main__":
    unittest.main()
