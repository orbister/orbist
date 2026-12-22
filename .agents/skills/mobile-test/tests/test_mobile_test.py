"""Unit tests for .agents/skills/mobile-test library (no real device required)."""

from __future__ import annotations

import json
from pathlib import Path
import os
import struct
import sys
import tempfile
import unittest
from unittest.mock import patch
import zlib

_SCRIPTS_DIR = Path(__file__).resolve().parents[1] / "scripts"
sys.path.insert(0, str(_SCRIPTS_DIR))

from lib import analyzer, apk_cache, checks, config, driver, github_report, journeys  # noqa: E402


def _make_png(path: Path, width: int = 16, height: int = 16, *, uniform: bool = False) -> None:
    def chunk(ctype: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(ctype + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + ctype + data + struct.pack(">I", crc)

    rows = bytearray()
    for y in range(height):
        rows.append(0)
        for x in range(width):
            if uniform:
                rows.extend((0, 0, 0))
            else:
                val = (x * 17 + y * 31) % 256
                rows.extend((val, (val + 40) % 256, (val + 80) % 256))
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    raw = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(rows))) + chunk(b"IEND", b"")
    path.write_bytes(raw)


SAMPLE_XML = """<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>
<hierarchy rotation="0">
  <node index="0" text="" resource-id="dev.orbist.android:id/message-input" class="android.widget.EditText"
        package="dev.orbist.android" content-desc="" clickable="true" enabled="true" focused="true"
        bounds="[32,1200][880,1320]" />
  <node index="1" text="Send" resource-id="dev.orbist.android:id/send-button" class="android.widget.Button"
        package="dev.orbist.android" content-desc="Send" clickable="true" enabled="true" focused="false"
        bounds="[900,1200][1040,1320]" />
  <node index="2" text="Clipped" resource-id="dev.orbist.android:id/bad-clipped" class="android.widget.Button"
        package="dev.orbist.android" content-desc="" clickable="true" enabled="true" focused="false"
        bounds="[1000,100][1150,220]" />
</hierarchy>
"""


class MobileTestUnitTests(unittest.TestCase):
    def test_parse_uiautomator_xml_and_selectors(self) -> None:
        snap = driver.parse_uiautomator_xml(
            SAMPLE_XML,
            viewport=driver.Rect(0, 0, 1080, 2400),
            density=440,
            orientation="portrait",
            keyboard=driver.Rect(0, 1450, 1080, 950),
        )
        self.assertEqual(snap.platform, "android")
        self.assertEqual(len(snap.nodes), 3)
        inp = snap.by_id("message-input")
        self.assertIsNotNone(inp)
        assert inp is not None
        self.assertEqual(inp.ref, "@e1")
        self.assertTrue(inp.editable)
        self.assertTrue(inp.focused)
        self.assertEqual(snap.by_ref("@e2").short_id, "send-button")  # type: ignore[union-attr]
        self.assertEqual(snap.by_text("send").short_id, "send-button")  # type: ignore[union-attr]

    def test_parse_agent_device_snapshot_ios(self) -> None:
        payload = {
            "data": {
                "viewport": {"width": 393, "height": 852},
                "nodes": [
                    {
                        "ref": "e1",
                        "identifier": "open-sample",
                        "label": "Look around a sample",
                        "role": "button",
                        "rect": {"x": 20, "y": 400, "width": 353, "height": 64},
                        "hittable": True,
                    }
                ],
            }
        }
        snap = driver.parse_agent_device_snapshot(payload, platform="ios", density=3)
        self.assertEqual(snap.platform, "ios")
        self.assertEqual(snap.backend, "agent-device")
        self.assertEqual(snap.viewport.width, 393)
        node = snap.by_id("open-sample")
        self.assertIsNotNone(node)
        assert node is not None
        self.assertEqual(node.ref, "@e1")

    def test_checks_detect_keyboard_occlusion_and_clipping(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            png = Path(td) / "shot.png"
            _make_png(png, 16, 16, uniform=False)
            # Keyboard overlaps message-input (bottom=1320 > kb.y=1250)
            snap = driver.parse_uiautomator_xml(
                SAMPLE_XML,
                viewport=driver.Rect(0, 0, 1080, 2400),
                density=440,
                keyboard=driver.Rect(0, 1250, 1080, 1150),
            )
            results = {
                r.name: r
                for r in checks.run_step_checks(
                    snap,
                    png,
                    required_tags=("message-input", "send-button"),
                    expect_keyboard_clear_tags=("message-input",),
                )
            }
            self.assertTrue(results["screenshot_valid"].passed)
            self.assertTrue(results["tag_present:message-input"].passed)
            self.assertFalse(results["controls_within_viewport"].passed)
            self.assertFalse(results["keyboard_clear"].passed)

            # Blank PNG fails validity
            blank = Path(td) / "blank.png"
            _make_png(blank, 16, 16, uniform=True)
            self.assertFalse(checks.inspect_png(blank)["valid"])

    def test_redaction_strips_pairing_codes_and_tokens(self) -> None:
        raw = "orbist://join?as=view&at=127.0.0.1:8443&key=deadbeef1234&code=secret999 token=abcdef123456"
        redacted = config.redact(raw)
        self.assertNotIn("secret999", redacted)
        self.assertNotIn("deadbeef1234", redacted)
        self.assertNotIn("abcdef123456", redacted)

    def test_report_html_and_compare_runs(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            run_a = base / "run-a"
            run_b = base / "run-b"
            for rd, passed in ((run_a, True), (run_b, False)):
                (rd / "steps").mkdir(parents=True)
                png = rd / "steps" / "001-M01-join.png"
                _make_png(png, 16, 16, uniform=False)
                snap_json = rd / "steps" / "001-M01-join.snapshot.json"
                snap_json.write_text(json.dumps({"viewport": {"x": 0, "y": 0, "width": 1080, "height": 2400}, "nodes": []}))
                manifest = {
                    "run_id": rd.name,
                    "started_at": "2026-12-16T00:00:00Z",
                    "finished_at": "2026-12-16T00:00:10Z",
                    "duration_s": 10.0,
                    "git_sha": "abc1234",
                    "device": {"platform": "android", "model": "Redmi Note 14", "backend": "agent-device"},
                    "journeys": [
                        {
                            "id": "M01",
                            "title": "Sample",
                            "spec_cases": ["I07"],
                            "status": "pass" if passed else "fail",
                            "duration_s": 5.0,
                            "steps": [
                                {
                                    "name": "join",
                                    "orientation": "portrait",
                                    "screenshot": "steps/001-M01-join.png",
                                    "screenshot_sha256": analyzer.sha256_file(png),
                                    "snapshot": "steps/001-M01-join.snapshot.json",
                                    "checks": [
                                        {"name": "tag_present:open-sample", "passed": passed, "severity": "high", "detail": "test"}
                                    ],
                                }
                            ],
                        }
                    ],
                }
                out = analyzer.write_run_reports(rd, manifest)
                self.assertTrue(out["report"].is_file())
                self.assertTrue(out["gallery"].is_file())
                self.assertIn("Orbist Mobile Test", out["gallery"].read_text(encoding="utf-8"))

            diff = analyzer.compare_runs(run_a, run_b)
            self.assertTrue(diff["has_regressions"])
            self.assertEqual(len(diff["regressions"]), 1)

    def test_fingerprint_deterministic_and_journey_selection(self) -> None:
        fp1 = apk_cache.compute_android_fingerprint()
        fp2 = apk_cache.compute_android_fingerprint()
        self.assertEqual(fp1, fp2)
        self.assertEqual(len(fp1), 16)
        default_j = journeys.select_journeys()
        self.assertEqual([j.id for j in default_j], ["M01", "M02", "M03", "M04", "M05", "M06"])
        all_j = journeys.select_journeys(include_manual=True)
        self.assertEqual(len(all_j), 7)
        with self.assertRaises(ValueError):
            journeys.select_journeys(["NOPE"])

    def test_scroll_clipped_button_ignored_in_touch_target_check(self) -> None:
        snap = driver.Snapshot(
            platform="android",
            viewport=driver.Rect(0, 0, 1080, 2400),
            density=450,
            orientation="portrait",
            keyboard=None,
            nodes=(
                driver.SnapshotNode(
                    ref="@e1",
                    resource_id="card-sample",
                    text="",
                    content_desc="",
                    class_name="scroll-area",
                    package="dev.orbist.android",
                    bounds=driver.Rect(45, 424, 990, 500),
                    clickable=False,
                    editable=False,
                    enabled=True,
                    focused=False,
                    checked=False,
                ),
                driver.SnapshotNode(
                    ref="@e2",
                    resource_id="card-action-beds",
                    text="",
                    content_desc="",
                    class_name="button",
                    package="dev.orbist.android",
                    bounds=driver.Rect(452, 913, 549, 11),
                    clickable=True,
                    editable=False,
                    enabled=True,
                    focused=False,
                    checked=False,
                ),
            ),
        )
        results = {r.name: r for r in checks.run_step_checks(snap)}
        self.assertTrue(results["touch_target_size"].passed)

    def test_github_report_dry_run_and_remove_local(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            rd = base / "20261215-202525Z"
            (rd / "steps").mkdir(parents=True)
            png = rd / "steps" / "001-M01-sample.png"
            _make_png(png, 16, 16, uniform=False)
            snap_json = rd / "steps" / "001-M01-sample.snapshot.json"
            snap_json.write_text(json.dumps({"viewport": {"x": 0, "y": 0, "width": 1080, "height": 2400}, "nodes": []}))
            manifest = {
                "run_id": "20261215-202525Z",
                "started_at": "2026-12-15T20:25:25Z",
                "finished_at": "2026-12-15T20:28:32Z",
                "duration_s": 186.2,
                "git_sha": "af73274",
                "device": {"platform": "android", "manufacturer": "Xiaomi", "model": "24117RN76O", "transport": "usb"},
                "journeys": [
                    {
                        "id": "M01",
                        "title": "Sample isolation",
                        "spec_cases": ["I07"],
                        "status": "pass",
                        "duration_s": 55.0,
                        "steps": [
                            {
                                "name": "sample",
                                "captured_at": "2026-12-15T20:26:00Z",
                                "duration_ms": 1200,
                                "orientation": "portrait",
                                "screenshot": "steps/001-M01-sample.png",
                                "snapshot": "steps/001-M01-sample.snapshot.json",
                                "checks": [
                                    {"name": "touch_target_size", "passed": False, "severity": "low", "detail": "small targets: activity-key(135x86px<101px)"}
                                ],
                            }
                        ],
                    }
                ],
            }
            (rd / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
            dry = github_report.publish_and_report(rd, repo="datamonsterr/orbist", dry_run=True, remove_local=True)
            self.assertTrue(dry["dry_run"])
            self.assertEqual(dry["round_id"], "20261215T202525Z")
            self.assertEqual(dry["findings_count"], 1)
            self.assertIn("round_issue", dry["plan"])
            self.assertEqual(len(dry["plan"]["findings"]), 1)
            self.assertIn(".png", dry["plan"]["findings"][0]["create_payload"]["body"])
            self.assertTrue(rd.is_dir())  # dry_run never deletes local run

            removed = github_report.remove_local_runs(base)
            self.assertEqual(removed, [str(rd)])
            self.assertFalse(rd.exists())

    def test_android_driver_saves_and_restores_settings_on_close(self) -> None:
        calls: list[list[str]] = []

        def fake_run(argv, **kwargs):
            cmd = list(argv)
            calls.append(cmd)
            joined = " ".join(cmd)
            if "settings get system accelerometer_rotation" in joined:
                return {"exit_code": 0, "stdout": "0\n", "stderr": "", "timed_out": False}
            if "settings get system user_rotation" in joined:
                return {"exit_code": 0, "stdout": "2\n", "stderr": "", "timed_out": False}
            if "settings get global stay_on_while_plugged_in" in joined:
                return {"exit_code": 0, "stdout": "0\n", "stderr": "", "timed_out": False}
            if joined.endswith("cmd uimode night"):
                return {"exit_code": 0, "stdout": "Night mode: no\n", "stderr": "", "timed_out": False}
            return {"exit_code": 0, "stdout": "", "stderr": "", "timed_out": False}

        with patch.object(config, "run_cmd", side_effect=fake_run), patch.object(driver.time, "sleep"):
            drv = driver.AndroidDriver("usb-serial", "/usr/bin/adb")
            drv.wake_and_keep_awake()
            drv.set_orientation("landscape")
            drv.set_orientation("portrait")
            drv.set_dark_mode(True)
            drv.set_dark_mode(False)
            drv.reverse_port(8443)
            calls.clear()
            drv.close()
            # Second close must be idempotent.
            after_first = list(calls)
            drv.close()

        self.assertEqual(calls, after_first)
        joined_restore = [" ".join(c) for c in calls]
        self.assertTrue(any("reverse --remove tcp:8443" in c for c in joined_restore), joined_restore)
        self.assertTrue(any("settings put system accelerometer_rotation 0" in c for c in joined_restore), joined_restore)
        self.assertTrue(any("settings put system user_rotation 2" in c for c in joined_restore), joined_restore)
        self.assertTrue(any("settings put global stay_on_while_plugged_in 0" in c for c in joined_restore), joined_restore)
        self.assertTrue(any("cmd uimode night no" in c for c in joined_restore), joined_restore)
        self.assertFalse(any("accelerometer_rotation 1" in c for c in joined_restore), joined_restore)

    def test_agent_device_driver_close_restores_saved_settings(self) -> None:
        calls: list[list[str]] = []

        def fake_run(argv, **kwargs):
            cmd = list(argv)
            calls.append(cmd)
            joined = " ".join(cmd)
            if "settings get system accelerometer_rotation" in joined:
                return {"exit_code": 0, "stdout": "0\n", "stderr": "", "timed_out": False}
            if "settings get system user_rotation" in joined:
                return {"exit_code": 0, "stdout": "0\n", "stderr": "", "timed_out": False}
            if joined.endswith("cmd uimode night"):
                return {"exit_code": 0, "stdout": "Night mode: auto\n", "stderr": "", "timed_out": False}
            return {"exit_code": 0, "stdout": "", "stderr": "", "timed_out": False}

        with patch.object(config, "run_cmd", side_effect=fake_run), patch.object(driver.time, "sleep"):
            sidecar = driver.AndroidDriver("usb-serial", "/usr/bin/adb")
            ad = driver.AgentDeviceDriver(
                platform="android",
                serial="usb-serial",
                agent_device_bin="/usr/bin/agent-device",
                adb_sidecar=sidecar,
            )
            ad.set_orientation("landscape")
            ad.set_dark_mode(True)
            calls.clear()
            ad.close()

        joined_restore = [" ".join(c) for c in calls]
        self.assertTrue(any("settings put system accelerometer_rotation 0" in c for c in joined_restore), joined_restore)
        self.assertTrue(any("cmd uimode night auto" in c for c in joined_restore), joined_restore)
        self.assertFalse(any("accelerometer_rotation 1" in c for c in joined_restore), joined_restore)

    def test_android_driver_restricts_mutations_to_orbist_packages(self) -> None:
        with self.assertRaises(ValueError):
            driver.AndroidDriver("usb-serial", "/usr/bin/adb", package="com.example.other")
        ok_main = driver.AndroidDriver("usb-serial", "/usr/bin/adb", package=config.ANDROID_PACKAGE)
        ok_test = driver.AndroidDriver("usb-serial", "/usr/bin/adb", package=f"{config.ANDROID_PACKAGE}.test")
        self.assertEqual(ok_main.package, "dev.orbist.android")
        self.assertEqual(ok_test.package, "dev.orbist.android.test")

    def test_find_adb_skips_box_adb_shim_when_sdk_adb_exists(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            shim_dir = root / "bin"
            shim_dir.mkdir()
            box_adb = shim_dir / "box-adb"
            box_adb.write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
            box_adb.chmod(0o755)
            (shim_dir / "adb").symlink_to(box_adb)

            sdk_dir = root / "sdk"
            pt = sdk_dir / "platform-tools"
            pt.mkdir(parents=True)
            real_adb = pt / "adb"
            real_adb.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            real_adb.chmod(0o755)

            env = {
                "PATH": str(shim_dir),
                "ANDROID_HOME": str(sdk_dir),
                "HOME": str(root),
            }
            with patch.dict(os.environ, env, clear=True):
                self.assertEqual(config.find_adb(), str(real_adb))

    def test_phone_addr_reads_env_or_local_config_and_errors_clearly_when_unset(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            state = root / "state"
            state.mkdir()
            env = {"ORBIST_MOBILE_TEST_STATE_DIR": str(state)}
            with patch.dict(os.environ, env, clear=True), patch.object(config, "repo_root", return_value=root):
                self.assertIsNone(config.phone_addr())
                with (
                    patch.object(config, "find_adb", return_value="/usr/bin/adb"),
                    patch.object(driver, "list_adb_devices", return_value=[]),
                    self.assertRaises(RuntimeError) as ctx,
                ):
                    driver.AndroidDriver.connect_auto()
                self.assertIn("ORBIST_PHONE_ADDR", str(ctx.exception))

                (state / "local.env").write_text("ORBIST_PHONE_ADDR=192.0.2.10:5555\n", encoding="utf-8")
                self.assertEqual(config.phone_addr(), "192.0.2.10:5555")

            with patch.dict(os.environ, {**env, "ORBIST_PHONE_ADDR": "192.0.2.10:5555"}, clear=True):
                self.assertEqual(config.phone_addr(), "192.0.2.10:5555")


if __name__ == "__main__":
    unittest.main()
