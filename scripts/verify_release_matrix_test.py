#!/usr/bin/env python3
import base64
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile

SCRIPTS = Path(__file__).resolve().parent
SCRIPT = SCRIPTS / "verify-release-matrix.py"
VERSION = "v0.1.2"


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def make_tar_gz(binary: bytes) -> bytes:
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as tf:
        info = tarfile.TarInfo("orbist")
        info.size = len(binary)
        info.mode = 0o755
        tf.addfile(info, io.BytesIO(binary))
    return buf.getvalue()


def make_zip(binary: bytes, entry: str = "orbist.exe") -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as zf:
        zf.writestr(entry, binary)
    return buf.getvalue()


def make_minisign_pub() -> str:
    raw = b"RW" + b"\x11" * 40
    return f"untrusted comment: orbist release key\n{base64.b64encode(raw).decode('ascii')}\n"


def make_minisig() -> str:
    raw = b"RW" + b"\x22" * 72
    return f"untrusted comment: signature\n{base64.b64encode(raw).decode('ascii')}\n"


class VerifyReleaseMatrixTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.dist = self.root / "dist"
        self.dist.mkdir()
        self.stores = self.root / "store-listings.json"
        self.stores.write_text('{ "ios": null, "android": null }\n', encoding="utf-8")
        self.pub = self.root / "minisign.pub"
        self.pub.write_text(make_minisign_pub(), encoding="utf-8")
        self.env = {k: v for k, v in os.environ.items() if k != "PATH"}
        self.env["PATH"] = str(self.root / "empty-path")
        (self.root / "empty-path").mkdir()

    def build_matrix(self, include_apk=False, include_minisig=False):
        for p in self.dist.iterdir():
            p.unlink()
        artifacts = []
        sidecar = [f"orbist-manifest 1 stable {VERSION}"]
        sums = []

        def put(name: str, body: bytes):
            (self.dist / name).write_bytes(body)
            digest = sha256(body)
            sums.append(f"{digest}  {name}")
            if include_minisig:
                (self.dist / f"{name}.minisig").write_text(make_minisig(), encoding="utf-8")
            return digest

        for system, arch, ext, inst_ext in (
            ("linux", "x86_64", "tar.gz", "deb"),
            ("linux", "arm64", "tar.gz", "deb"),
            ("macos", "x86_64", "tar.gz", "dmg"),
            ("macos", "arm64", "tar.gz", "dmg"),
            ("windows", "x86_64", "zip", "exe"),
            ("windows", "arm64", "zip", "exe"),
        ):
            archive = f"orbist-{VERSION}-{system}-{arch}.{ext}"
            installer = f"orbist-{VERSION}-{system}-{arch}.{inst_ext}"
            archive_bytes = make_zip(b"pe-binary") if system == "windows" else make_tar_gz(b"unix-binary")
            digest = put(archive, archive_bytes)
            put(installer, f"installer-{system}-{arch}".encode())
            url = f"https://github.com/orbister/orbist/releases/download/{VERSION}/{archive}"
            artifacts.append({"os": system, "arch": arch, "kind": "desktop", "sha256": digest, "url": url})
            sidecar.append(f"{system} {arch} desktop {digest} {url}")

        for system, arch in (
            ("linux", "x86_64"),
            ("linux", "arm64"),
            ("macos", "x86_64"),
            ("macos", "arm64"),
        ):
            archive = f"orbist-{VERSION}-{system}-{arch}-headless.tar.gz"
            digest = put(archive, make_tar_gz(b"headless-binary"))
            url = f"https://github.com/orbister/orbist/releases/download/{VERSION}/{archive}"
            artifacts.append({"os": system, "arch": arch, "kind": "headless", "sha256": digest, "url": url})
            sidecar.append(f"{system} {arch} headless {digest} {url}")

        put(f"orbist-{VERSION}-source.tar.gz", make_tar_gz(b"source-tarball"))
        if include_apk:
            put(f"orbist-{VERSION}-android.apk", b"apk-payload")

        manifest = {
            "schemaVersion": 1,
            "version": VERSION,
            "channel": "stable",
            "artifacts": artifacts,
        }
        put("update-manifest.json", (json.dumps(manifest, indent=2) + "\n").encode("utf-8"))
        put("update-manifest.txt", ("\n".join(sidecar) + "\n").encode("ascii"))
        (self.dist / "SHA256SUMS").write_text("\n".join(sums) + "\n", encoding="utf-8")

    def run_verify(self, *extra):
        return subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--dir", str(self.dist),
                "--version", VERSION,
                "--store-listings", str(self.stores),
                "--minisign-pub", str(self.pub),
                *extra,
            ],
            capture_output=True,
            text=True,
            env=self.env,
            timeout=30,
        )

    def test_unsigned_matrix_reports_signing_status_and_owner_actions(self):
        self.build_matrix()
        summary = self.root / "summary.md"
        result = self.run_verify("--signed", "false", "--apk", "false", "--json", "--markdown-out", str(summary))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        report = json.loads(result.stdout)
        self.assertTrue(report["ok"])
        self.assertFalse(report["desktop_signing_enabled"])
        self.assertEqual(report["minisig_sidecars"], "0/19")
        self.assertEqual(len(report["targets"]), 10)
        by_target = {(t["target"], t["kind"]): t for t in report["targets"]}
        self.assertEqual(by_target[("linux/x86_64", "desktop")]["os_signing"], "checksum (minisign at publish)")
        self.assertEqual(by_target[("macos/arm64", "desktop")]["os_signing"], "unsigned")
        self.assertEqual(by_target[("windows/x86_64", "desktop")]["os_signing"], "unsigned")
        self.assertEqual(report["android_apk"]["signing"], "skipped")
        self.assertEqual(report["store_listings"]["ios"]["status"], "pending")
        self.assertEqual(report["store_listings"]["android"]["status"], "pending")
        self.assertTrue(report["owner_actions"])
        md = summary.read_text(encoding="utf-8")
        self.assertIn("### Release matrix verification", md)
        self.assertIn("Owner actions remaining:", md)

    def test_require_signed_and_minisig_report_truthful_labels(self):
        self.build_matrix(include_apk=True, include_minisig=True)
        unsigned = self.run_verify("--signed", "false", "--require-signed")
        self.assertNotEqual(unsigned.returncode, 0)
        self.assertIn("--require-signed", unsigned.stdout)

        signed = self.run_verify("--signed", "true", "--apk", "true", "--require-signed", "--require-minisig", "--json")
        self.assertEqual(signed.returncode, 0, signed.stdout + signed.stderr)
        report = json.loads(signed.stdout)
        self.assertEqual(report["minisig_sidecars"], "20/20")
        self.assertEqual(report["android_apk"]["signing"], "present (apksigner verified in android job)")
        by_target = {(t["target"], t["kind"]): t for t in report["targets"]}
        self.assertEqual(by_target[("linux/x86_64", "desktop")]["os_signing"], "checksum+minisign")
        self.assertIn("unverified here", by_target[("macos/arm64", "desktop")]["os_signing"])
        self.assertIn("unverified here", by_target[("windows/arm64", "desktop")]["os_signing"])

    def test_missing_target_apk_mismatch_or_tampered_checksum_fails(self):
        self.build_matrix()
        missing_apk = self.run_verify("--apk", "true")
        self.assertNotEqual(missing_apk.returncode, 0)
        self.assertIn("Expected Android APK", missing_apk.stdout)

        (self.dist / f"orbist-{VERSION}-windows-arm64.exe").unlink()
        missing = self.run_verify()
        self.assertNotEqual(missing.returncode, 0)
        self.assertIn("Missing or empty release file", missing.stdout)

        self.build_matrix()
        tampered = self.dist / f"orbist-{VERSION}-linux-x86_64.tar.gz"
        tampered.write_bytes(b"tampered")
        bad = self.run_verify()
        self.assertNotEqual(bad.returncode, 0)
        self.assertIn("SHA256 mismatch", bad.stdout)

    def test_duplicate_manifest_entry_or_bad_minisig_fails(self):
        self.build_matrix(include_minisig=True)
        (self.dist / "update-manifest.json.minisig").write_text("garbage\n", encoding="utf-8")
        bad_sig = self.run_verify()
        self.assertNotEqual(bad_sig.returncode, 0)
        self.assertIn("Invalid minisign sidecar format", bad_sig.stdout)

        self.build_matrix()
        m_path = self.dist / "update-manifest.json"
        data = json.loads(m_path.read_text(encoding="utf-8"))
        data["artifacts"].append(dict(data["artifacts"][0]))
        m_path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        bad_dup = self.run_verify()
        self.assertNotEqual(bad_dup.returncode, 0)
        self.assertIn("duplicate target", bad_dup.stdout)

    def test_invalid_store_listing_url_fails(self):
        self.build_matrix()
        self.stores.write_text('{ "ios": "https://example.com/fake", "android": null }\n', encoding="utf-8")
        bad = self.run_verify()
        self.assertNotEqual(bad.returncode, 0)
        self.assertIn("Invalid ios store listing URL", bad.stdout)

        self.stores.write_text(
            json.dumps({
                "ios": "https://apps.apple.com/us/app/orbist/id1234567890",
                "android": "https://play.google.com/store/apps/details?id=dev.orbist.android",
            }),
            encoding="utf-8",
        )
        good = self.run_verify("--json")
        self.assertEqual(good.returncode, 0, good.stdout + good.stderr)
        report = json.loads(good.stdout)
        self.assertEqual(report["store_listings"]["ios"]["status"], "listed")
        self.assertEqual(report["store_listings"]["android"]["status"], "listed")


if __name__ == "__main__":
    unittest.main()
