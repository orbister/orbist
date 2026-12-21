#!/usr/bin/env python3
"""Verify the Orbist release matrix and report OS/update signing and store status."""

import argparse
import base64
import binascii
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_STORES = ROOT / "packaging/store-listings.json"
DEFAULT_MINISIGN_PUB = ROOT / "packaging/minisign.pub"

DESKTOP_TARGETS = (
    ("linux", "x86_64", "tar.gz", "deb"),
    ("linux", "arm64", "tar.gz", "deb"),
    ("macos", "x86_64", "tar.gz", "dmg"),
    ("macos", "arm64", "tar.gz", "dmg"),
    ("windows", "x86_64", "zip", "exe"),
    ("windows", "arm64", "zip", "exe"),
)

HEADLESS_TARGETS = (
    ("linux", "x86_64", "tar.gz"),
    ("linux", "arm64", "tar.gz"),
    ("macos", "x86_64", "tar.gz"),
    ("macos", "arm64", "tar.gz"),
)

EXPECTED_KEYS = (
    {(s, a, "desktop") for s, a, _, _ in DESKTOP_TARGETS}
    | {(s, a, "headless") for s, a, _ in HEADLESS_TARGETS}
)

STORE_PATTERNS = {
    "ios": re.compile(r"^https://apps\.apple\.com/(?:[a-z]{2}/)?app/orbist/id[1-9]\d*$"),
    "android": re.compile(r"^https://play\.google\.com/store/apps/details\?id=dev\.orbist\.android$"),
}

STABLE_VERSION_RE = re.compile(r"^v[0-9]+\.[0-9]+\.[0-9]+$")
NIGHTLY_VERSION_RE = re.compile(r"^v[0-9]+\.[0-9]+\.[0-9]+(?:-nightly\.[0-9]{8}\.[0-9]+)?$")


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def valid_minisign_pub(path: Path) -> bool:
    if not path.is_file():
        return False
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    if len(lines) < 2 or not lines[0].startswith("untrusted comment:"):
        return False
    try:
        raw = base64.b64decode(lines[1].strip(), validate=True)
    except (binascii.Error, ValueError):
        return False
    return len(raw) == 42 and raw[:2] == b"RW"


def valid_minisig_file(path: Path) -> bool:
    if not path.is_file() or path.stat().st_size == 0:
        return False
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    if len(lines) < 2 or not lines[0].startswith("untrusted comment:"):
        return False
    try:
        raw = base64.b64decode(lines[1].strip(), validate=True)
    except (binascii.Error, ValueError):
        return False
    return len(raw) == 74 and raw[:2] in (b"RU", b"RW")


def parse_checksums(path: Path) -> dict[str, str]:
    sums: dict[str, str] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        match = re.fullmatch(r"([0-9a-f]{64})  (.+)", line)
        if not match:
            raise ValueError(f"Malformed SHA256SUMS line: {line!r}")
        digest, name = match.groups()
        if name in sums:
            raise ValueError(f"Duplicate SHA256SUMS entry: {name}")
        sums[name] = digest
    return sums


def parse_sidecar(path: Path) -> tuple[str, str, dict[tuple[str, str, str], tuple[str, str]], list[str]]:
    lines = path.read_text(encoding="utf-8").splitlines()
    if not lines:
        raise ValueError("Empty update-manifest.txt")
    header = lines[0].split(" ")
    if len(header) != 4 or header[0] != "orbist-manifest" or header[1] != "1":
        raise ValueError(f"Invalid update-manifest.txt header: {lines[0]!r}")
    channel, version = header[2], header[3]
    entries: dict[tuple[str, str, str], tuple[str, str]] = {}
    duplicates: list[str] = []
    for line in lines[1:]:
        parts = line.split(" ")
        if len(parts) != 5:
            raise ValueError(f"Invalid update-manifest.txt entry: {line!r}")
        system, arch, kind, digest, url = parts
        key = (system, arch, kind)
        if key in entries:
            duplicates.append(f"{system}/{arch} ({kind})")
        entries[key] = (digest, url)
    return channel, version, entries, duplicates


def check_store_listings(path: Path) -> tuple[dict[str, dict[str, str | None]], list[str]]:
    errors: list[str] = []
    if not path.is_file():
        return {}, [f"Missing store listings file: {path}"]
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        return {}, [f"Invalid JSON in store listings file {path}: {exc}"]
    if not isinstance(data, dict):
        return {}, [f"Expected JSON object in store listings file: {path}"]
    report: dict[str, dict[str, str | None]] = {}
    for key, pattern in STORE_PATTERNS.items():
        url = data.get(key)
        if url is None:
            report[key] = {
                "status": "pending",
                "url": None,
                "owner_action": f"Publish {key} store listing and record HTTPS URL in packaging/store-listings.json",
            }
        elif isinstance(url, str) and pattern.fullmatch(url):
            report[key] = {"status": "listed", "url": url, "owner_action": None}
        else:
            errors.append(f"Invalid {key} store listing URL: {url!r}")
            report[key] = {"status": "invalid", "url": str(url), "owner_action": None}
    return report, errors


def os_signing_status(system: str, signed: bool, minisig_present: bool) -> tuple[str, str | None]:
    if system == "linux":
        return ("checksum+minisign" if minisig_present else "checksum (minisign at publish)"), None
    if system == "macos":
        if signed:
            return "configured (codesign/notarytool in build; unverified here)", None
        return (
            "unsigned",
            "Set DESKTOP_SIGNING=true with Apple Developer ID and notarization secrets",
        )
    if system == "windows":
        if signed:
            return "configured (signtool in build; unverified here)", None
        return (
            "unsigned",
            "Set DESKTOP_SIGNING=true with Windows code-signing certificate secrets",
        )
    raise ValueError(f"Unknown OS: {system}")


def check_archive_layout(path: Path, system: str) -> str | None:
    if system == "windows":
        try:
            with zipfile.ZipFile(path) as zf:
                names = zf.namelist()
                if names != ["orbist.exe"]:
                    return f"Unexpected zip entries in {path.name}: {names!r}"
                if zf.getinfo("orbist.exe").file_size == 0:
                    return f"Empty orbist.exe in {path.name}"
                return None
        except zipfile.BadZipFile as exc:
            return f"Corrupt zip archive {path.name}: {exc}"
    try:
        with tarfile.open(path, "r:gz") as tf:
            members = tf.getmembers()
            if len(members) != 1 or members[0].name != "orbist" or not members[0].isfile():
                return f"Unexpected tar entries in {path.name}: {[m.name for m in members]!r}"
            if members[0].size == 0:
                return f"Empty orbist binary in {path.name}"
            return None
    except (tarfile.TarError, OSError) as exc:
        return f"Corrupt tar.gz archive {path.name}: {exc}"


def verify_matrix(
    dist: Path,
    version: str,
    signed: bool,
    store_listings: Path = DEFAULT_STORES,
    minisign_pub: Path = DEFAULT_MINISIGN_PUB,
    require_signed: bool = False,
    require_minisig: bool = False,
    apk_expected: str = "auto",
) -> dict:
    errors: list[str] = []
    rows: list[dict] = []

    pub_ok = valid_minisign_pub(minisign_pub)
    if not pub_ok:
        errors.append(f"Missing or invalid minisign public key: {minisign_pub}")
    minisign_bin = shutil.which("minisign")

    sums_path = dist / "SHA256SUMS"
    sums: dict[str, str] = {}
    if not sums_path.is_file():
        errors.append("Missing SHA256SUMS")
    else:
        try:
            sums = parse_checksums(sums_path)
        except ValueError as exc:
            errors.append(str(exc))

    manifest_path = dist / "update-manifest.json"
    sidecar_path = dist / "update-manifest.txt"
    manifest_artifacts: dict[tuple[str, str, str], dict] = {}
    sidecar_artifacts: dict[tuple[str, str, str], tuple[str, str]] = {}
    channel = "unknown"

    if not manifest_path.is_file():
        errors.append("Missing update-manifest.json")
    else:
        try:
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        except json.JSONDecodeError as exc:
            errors.append(f"Invalid JSON in update-manifest.json: {exc}")
            manifest = {}
        if type(manifest.get("schemaVersion")) is not int or manifest.get("schemaVersion") != 1:
            errors.append(f"update-manifest.json invalid schemaVersion: {manifest.get('schemaVersion')!r}")
        channel = manifest.get("channel", "unknown")
        if channel not in ("stable", "nightly"):
            errors.append(f"update-manifest.json invalid channel: {channel!r}")
        elif channel == "stable" and not STABLE_VERSION_RE.fullmatch(version):
            errors.append(f"Stable channel version {version!r} does not match vX.Y.Z")
        elif channel == "nightly" and not NIGHTLY_VERSION_RE.fullmatch(version):
            errors.append(f"Nightly channel version {version!r} has invalid format")
        if manifest.get("version") != version:
            errors.append(f"update-manifest.json version {manifest.get('version')!r} != {version!r}")
        for item in manifest.get("artifacts", []):
            key = (item.get("os"), item.get("arch"), item.get("kind", "desktop"))
            if key in manifest_artifacts:
                errors.append(f"update-manifest.json duplicate target {key[0]}/{key[1]} ({key[2]})")
            manifest_artifacts[key] = item
        for key in sorted(set(manifest_artifacts) - EXPECTED_KEYS):
            errors.append(f"update-manifest.json unexpected target {key[0]}/{key[1]} ({key[2]})")

    if not sidecar_path.is_file():
        errors.append("Missing update-manifest.txt")
    else:
        try:
            sc_channel, sc_version, sidecar_artifacts, dupes = parse_sidecar(sidecar_path)
            for dupe in dupes:
                errors.append(f"update-manifest.txt duplicate target {dupe}")
            if sc_version != version:
                errors.append(f"update-manifest.txt version {sc_version!r} != {version!r}")
            if manifest_path.is_file() and sc_channel != channel:
                errors.append(f"update-manifest.txt channel {sc_channel!r} != {channel!r}")
            for key in sorted(set(sidecar_artifacts) - EXPECTED_KEYS):
                errors.append(f"update-manifest.txt unexpected target {key[0]}/{key[1]} ({key[2]})")
        except ValueError as exc:
            errors.append(str(exc))

    checked_files: set[str] = set()

    def check_file(name: str) -> tuple[bool, str | None]:
        checked_files.add(name)
        path = dist / name
        if not path.is_file() or path.stat().st_size == 0:
            errors.append(f"Missing or empty release file: {name}")
            return False, None
        actual = sha256_file(path)
        expected = sums.get(name)
        if expected is None:
            errors.append(f"SHA256SUMS missing entry for {name}")
            return False, actual
        if expected != actual:
            errors.append(f"SHA256 mismatch for {name}: expected {expected}, got {actual}")
            return False, actual
        return True, actual

    def check_minisig(name: str) -> bool:
        sig = dist / f"{name}.minisig"
        if not sig.exists():
            if require_minisig:
                errors.append(f"Missing minisign sidecar: {sig.name} (--require-minisig)")
            return False
        if not valid_minisig_file(sig):
            errors.append(f"Invalid minisign sidecar format: {sig.name}")
            return False
        if minisign_bin and pub_ok and (dist / name).is_file():
            res = subprocess.run(
                [minisign_bin, "-Vm", str(dist / name), "-p", str(minisign_pub)],
                capture_output=True,
                text=True,
                timeout=30,
            )
            if res.returncode != 0:
                errors.append(f"Minisign verification failed for {name}: {res.stderr.strip() or res.stdout.strip()}")
                return False
        return True

    meta_files = ("update-manifest.json", "update-manifest.txt", f"orbist-{version}-source.tar.gz")
    signed_sidecars = 0
    total_signable = 0
    for meta in meta_files:
        check_file(meta)
        total_signable += 1
        if check_minisig(meta):
            signed_sidecars += 1

    for system, arch, ext, installer_ext in DESKTOP_TARGETS:
        archive = f"orbist-{version}-{system}-{arch}.{ext}"
        installer = f"orbist-{version}-{system}-{arch}.{installer_ext}"
        arch_ok, arch_sha = check_file(archive)
        inst_ok, _ = check_file(installer)

        key = (system, arch, "desktop")
        m_item = manifest_artifacts.get(key)
        s_item = sidecar_artifacts.get(key)
        if not m_item:
            errors.append(f"update-manifest.json missing desktop target {system}/{arch}")
        else:
            if arch_sha and m_item.get("sha256") != arch_sha:
                errors.append(f"update-manifest.json digest mismatch for {archive}")
            m_url = m_item.get("url", "")
            if not isinstance(m_url, str) or not m_url.startswith("https://") or not m_url.endswith(f"/{archive}"):
                errors.append(f"update-manifest.json invalid URL for {archive}: {m_url!r}")
        if not s_item:
            errors.append(f"update-manifest.txt missing desktop target {system}/{arch}")
        else:
            if arch_sha and s_item[0] != arch_sha:
                errors.append(f"update-manifest.txt digest mismatch for {archive}")
            if m_item and s_item[1] != m_item.get("url"):
                errors.append(f"update-manifest.txt URL mismatch for {archive}: {s_item[1]!r} != {m_item.get('url')!r}")

        if arch_ok:
            arch_err = check_archive_layout(dist / archive, system)
            if arch_err:
                errors.append(arch_err)

        sig_arch = check_minisig(archive)
        sig_inst = check_minisig(installer)
        total_signable += 2
        present_sigs = int(sig_arch) + int(sig_inst)
        signed_sidecars += present_sigs

        sign_state, owner_action = os_signing_status(system, signed, present_sigs == 2)
        if require_signed and sign_state == "unsigned":
            errors.append(f"Target {system}/{arch} desktop is unsigned (--require-signed)")

        rows.append({
            "target": f"{system}/{arch}",
            "kind": "desktop",
            "archive": archive,
            "installer": installer,
            "checksum_ok": arch_ok and inst_ok,
            "os_signing": sign_state,
            "minisig": "present" if present_sigs == 2 else ("partial" if present_sigs else "pending publish"),
            "owner_action": owner_action,
        })

    for system, arch, ext in HEADLESS_TARGETS:
        archive = f"orbist-{version}-{system}-{arch}-headless.{ext}"
        arch_ok, arch_sha = check_file(archive)
        key = (system, arch, "headless")
        m_item = manifest_artifacts.get(key)
        s_item = sidecar_artifacts.get(key)
        if not m_item:
            errors.append(f"update-manifest.json missing headless target {system}/{arch}")
        else:
            if arch_sha and m_item.get("sha256") != arch_sha:
                errors.append(f"update-manifest.json digest mismatch for {archive}")
            m_url = m_item.get("url", "")
            if not isinstance(m_url, str) or not m_url.startswith("https://") or not m_url.endswith(f"/{archive}"):
                errors.append(f"update-manifest.json invalid URL for {archive}: {m_url!r}")
        if not s_item:
            errors.append(f"update-manifest.txt missing headless target {system}/{arch}")
        else:
            if arch_sha and s_item[0] != arch_sha:
                errors.append(f"update-manifest.txt digest mismatch for {archive}")
            if m_item and s_item[1] != m_item.get("url"):
                errors.append(f"update-manifest.txt URL mismatch for {archive}: {s_item[1]!r} != {m_item.get('url')!r}")

        if arch_ok:
            arch_err = check_archive_layout(dist / archive, system)
            if arch_err:
                errors.append(arch_err)

        total_signable += 1
        has_sig = check_minisig(archive)
        if has_sig:
            signed_sidecars += 1

        sign_state, owner_action = os_signing_status(system, signed, has_sig)
        if require_signed and sign_state == "unsigned":
            errors.append(f"Target {system}/{arch} headless is unsigned (--require-signed)")

        rows.append({
            "target": f"{system}/{arch}",
            "kind": "headless",
            "archive": archive,
            "installer": None,
            "checksum_ok": arch_ok,
            "os_signing": sign_state,
            "minisig": "present" if has_sig else "pending publish",
            "owner_action": owner_action,
        })

    apk_name = f"orbist-{version}-android.apk"
    apk_path = dist / apk_name
    apk_exists = apk_path.is_file() and apk_path.stat().st_size > 0
    if apk_expected == "true" and not apk_exists:
        errors.append(f"Expected Android APK {apk_name} (--apk true) but file is missing or empty")
    elif apk_expected == "false" and apk_exists:
        errors.append(f"Unexpected Android APK {apk_name} (--apk false)")

    if apk_exists:
        apk_ok, _ = check_file(apk_name)
        total_signable += 1
        if check_minisig(apk_name):
            signed_sidecars += 1
        android_status = {
            "present": True,
            "checksum_ok": apk_ok,
            "signing": "present (apksigner verified in android job)",
            "owner_action": None,
        }
    else:
        android_status = {
            "present": False,
            "checksum_ok": None,
            "signing": "skipped",
            "owner_action": "Configure ANDROID_KEYSTORE_BASE64, ANDROID_KEYSTORE_PASSWORD, ANDROID_KEY_ALIAS, ANDROID_KEY_PASSWORD",
        }

    for name, expected in sums.items():
        if name in checked_files:
            continue
        path = dist / name
        if not path.is_file() or path.stat().st_size == 0:
            errors.append(f"SHA256SUMS references missing or empty file: {name}")
        elif sha256_file(path) != expected:
            errors.append(f"SHA256 mismatch for {name}")

    stores, store_errors = check_store_listings(store_listings)
    errors.extend(store_errors)

    owner_actions = []
    for action in (
        *(row["owner_action"] for row in rows),
        android_status["owner_action"],
        *(entry["owner_action"] for entry in stores.values()),
    ):
        if action and action not in owner_actions:
            owner_actions.append(action)

    return {
        "version": version,
        "channel": channel,
        "desktop_signing_enabled": signed,
        "minisign_public_key_committed": pub_ok,
        "minisig_sidecars": f"{signed_sidecars}/{total_signable}",
        "targets": rows,
        "android_apk": android_status,
        "store_listings": stores,
        "owner_actions": owner_actions,
        "errors": errors,
        "ok": len(errors) == 0,
    }


def render_markdown(report: dict) -> str:
    lines = [
        f"### Release matrix verification ({report['version']} · {report['channel']})",
        "",
        f"- **Desktop OS signing (`DESKTOP_SIGNING`)**: {'enabled' if report['desktop_signing_enabled'] else 'disabled (unsigned notice attached)'}",
        f"- **Minisign public key (`packaging/minisign.pub`)**: {'committed' if report['minisign_public_key_committed'] else 'missing'}",
        f"- **Minisign sidecars in dist**: {report['minisig_sidecars']}",
        f"- **Android APK**: {report['android_apk']['signing']}",
        "",
        "| Target | Kind | Archive & Installer | SHA-256 | OS signing | Minisign |",
        "| --- | --- | --- | --- | --- | --- |",
    ]
    for row in report["targets"]:
        bundle = row["archive"] if not row["installer"] else f"{row['archive']}, {row['installer']}"
        sha = "verified" if row["checksum_ok"] else "FAILED"
        lines.append(
            f"| `{row['target']}` | {row['kind']} | `{bundle}` | {sha} | {row['os_signing']} | {row['minisig']} |"
        )
    lines.extend(["", "| Store | Status | Listing |", "| --- | --- | --- |"])
    for store, info in report["store_listings"].items():
        listing = info["url"] or "pending (unavailable fallback)"
        lines.append(f"| {store} | {info['status']} | {listing} |")
    if report["owner_actions"]:
        lines.extend(["", "**Owner actions remaining:**"])
        for action in report["owner_actions"]:
            lines.append(f"- {action}")
    if report["errors"]:
        lines.extend(["", "**Verification errors:**"])
        for error in report["errors"]:
            lines.append(f"- {error}")
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dir", type=Path, required=True, help="Assembled release distribution directory")
    parser.add_argument("--version", required=True, help="Release tag version (e.g. v0.1.0)")
    parser.add_argument("--signed", choices=("true", "false"), default="false",
                        help="Whether DESKTOP_SIGNING was enabled for this build")
    parser.add_argument("--apk", choices=("auto", "true", "false"), default="auto",
                        help="Whether an Android APK is expected in dist")
    parser.add_argument("--store-listings", type=Path, default=DEFAULT_STORES)
    parser.add_argument("--minisign-pub", type=Path, default=DEFAULT_MINISIGN_PUB)
    parser.add_argument("--require-signed", action="store_true",
                        help="Fail if macOS or Windows targets are unsigned")
    parser.add_argument("--require-minisig", action="store_true",
                        help="Fail if any signable release asset lacks a valid .minisig sidecar")
    parser.add_argument("--json", action="store_true", help="Print JSON report to stdout")
    parser.add_argument("--markdown-out", type=Path, help="Append Markdown summary to this file")
    args = parser.parse_args()

    report = verify_matrix(
        dist=args.dir,
        version=args.version,
        signed=args.signed == "true",
        store_listings=args.store_listings,
        minisign_pub=args.minisign_pub,
        require_signed=args.require_signed,
        require_minisig=args.require_minisig,
        apk_expected=args.apk,
    )
    markdown = render_markdown(report)
    if args.markdown_out:
        with args.markdown_out.open("a", encoding="utf-8") as handle:
            handle.write(markdown)
    if args.json:
        print(json.dumps(report, indent=2))
    else:
        sys.stdout.write(markdown)
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
