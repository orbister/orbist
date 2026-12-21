#!/usr/bin/env python3
"""Verify the Orbist release matrix and report OS/update signing and store status."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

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

STORE_PATTERNS = {
    "ios": re.compile(r"^https://apps\.apple\.com/(?:[a-z]{2}/)?app/orbist/id[1-9]\d*$"),
    "android": re.compile(r"^https://play\.google\.com/store/apps/details\?id=dev\.orbist\.android$"),
}


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def parse_checksums(path: Path) -> dict[str, str]:
    sums: dict[str, str] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        match = re.fullmatch(r"([0-9a-f]{64})  (.+)", line)
        if not match:
            raise ValueError(f"Malformed SHA256SUMS line: {line!r}")
        digest, name = match.groups()
        sums[name] = digest
    return sums


def parse_sidecar(path: Path) -> tuple[str, str, dict[tuple[str, str, str], tuple[str, str]]]:
    lines = path.read_text(encoding="utf-8").splitlines()
    if not lines:
        raise ValueError("Empty update-manifest.txt")
    header = lines[0].split(" ")
    if len(header) != 4 or header[0] != "orbist-manifest" or header[1] != "1":
        raise ValueError(f"Invalid update-manifest.txt header: {lines[0]!r}")
    channel, version = header[2], header[3]
    entries: dict[tuple[str, str, str], tuple[str, str]] = {}
    for line in lines[1:]:
        parts = line.split(" ")
        if len(parts) != 5:
            raise ValueError(f"Invalid update-manifest.txt entry: {line!r}")
        system, arch, kind, digest, url = parts
        entries[(system, arch, kind)] = (digest, url)
    return channel, version, entries


def check_store_listings(path: Path) -> tuple[dict[str, dict[str, str | None]], list[str]]:
    errors: list[str] = []
    if not path.is_file():
        return {}, [f"Missing store listings file: {path}"]
    data = json.loads(path.read_text(encoding="utf-8"))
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


def os_signing_status(system: str, signed: bool) -> tuple[str, str | None]:
    if system == "linux":
        return "checksum+minisign", None
    if system == "macos":
        if signed:
            return "signed+notarized", None
        return (
            "unsigned",
            "Set DESKTOP_SIGNING=true with Apple Developer ID and notarization secrets",
        )
    if system == "windows":
        if signed:
            return "signed (Authenticode)", None
        return (
            "unsigned",
            "Set DESKTOP_SIGNING=true with Windows code-signing certificate secrets",
        )
    raise ValueError(f"Unknown OS: {system}")


def verify_matrix(
    dist: Path,
    version: str,
    signed: bool,
    store_listings: Path = DEFAULT_STORES,
    minisign_pub: Path = DEFAULT_MINISIGN_PUB,
    require_signed: bool = False,
) -> dict:
    errors: list[str] = []
    rows: list[dict] = []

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
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        channel = manifest.get("channel", "unknown")
        if manifest.get("version") != version:
            errors.append(f"update-manifest.json version {manifest.get('version')!r} != {version!r}")
        for item in manifest.get("artifacts", []):
            key = (item["os"], item["arch"], item.get("kind", "desktop"))
            manifest_artifacts[key] = item

    if not sidecar_path.is_file():
        errors.append("Missing update-manifest.txt")
    else:
        try:
            sc_channel, sc_version, sidecar_artifacts = parse_sidecar(sidecar_path)
            if sc_version != version:
                errors.append(f"update-manifest.txt version {sc_version!r} != {version!r}")
            if manifest_path.is_file() and sc_channel != channel:
                errors.append(f"update-manifest.txt channel {sc_channel!r} != {channel!r}")
        except ValueError as exc:
            errors.append(str(exc))

    def check_file(name: str) -> tuple[bool, str | None]:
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

    for meta in ("update-manifest.json", "update-manifest.txt", f"orbist-{version}-source.tar.gz"):
        check_file(meta)

    signed_sidecars = 0
    total_signable = 0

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
        elif arch_sha and m_item.get("sha256") != arch_sha:
            errors.append(f"update-manifest.json digest mismatch for {archive}")
        if not s_item:
            errors.append(f"update-manifest.txt missing desktop target {system}/{arch}")
        elif arch_sha and s_item[0] != arch_sha:
            errors.append(f"update-manifest.txt digest mismatch for {archive}")

        sign_state, owner_action = os_signing_status(system, signed)
        if require_signed and sign_state == "unsigned":
            errors.append(f"Target {system}/{arch} desktop is unsigned (--require-signed)")

        minisig_files = [dist / f"{archive}.minisig", dist / f"{installer}.minisig"]
        total_signable += 2
        present_sigs = sum(1 for p in minisig_files if p.is_file() and p.stat().st_size > 0)
        signed_sidecars += present_sigs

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
        elif arch_sha and m_item.get("sha256") != arch_sha:
            errors.append(f"update-manifest.json digest mismatch for {archive}")
        if not s_item:
            errors.append(f"update-manifest.txt missing headless target {system}/{arch}")
        elif arch_sha and s_item[0] != arch_sha:
            errors.append(f"update-manifest.txt digest mismatch for {archive}")

        sign_state, owner_action = os_signing_status(system, signed)
        if require_signed and sign_state == "unsigned":
            errors.append(f"Target {system}/{arch} headless is unsigned (--require-signed)")

        total_signable += 1
        has_sig = (dist / f"{archive}.minisig").is_file() and (dist / f"{archive}.minisig").stat().st_size > 0
        if has_sig:
            signed_sidecars += 1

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
    if apk_path.is_file() and apk_path.stat().st_size > 0:
        apk_ok, _ = check_file(apk_name)
        android_status = {
            "present": True,
            "checksum_ok": apk_ok,
            "signing": "signed (apksigner)",
            "owner_action": None,
        }
    else:
        android_status = {
            "present": False,
            "checksum_ok": None,
            "signing": "skipped",
            "owner_action": "Configure ANDROID_KEYSTORE_BASE64, ANDROID_KEYSTORE_PASSWORD, ANDROID_KEY_ALIAS, ANDROID_KEY_PASSWORD",
        }

    pub_ok = minisign_pub.is_file() and "untrusted comment:" in minisign_pub.read_text(encoding="utf-8")
    if not pub_ok:
        errors.append(f"Missing or invalid minisign public key: {minisign_pub}")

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
    parser.add_argument("--store-listings", type=Path, default=DEFAULT_STORES)
    parser.add_argument("--minisign-pub", type=Path, default=DEFAULT_MINISIGN_PUB)
    parser.add_argument("--require-signed", action="store_true",
                        help="Fail if macOS or Windows targets are unsigned")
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
