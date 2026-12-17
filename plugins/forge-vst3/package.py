#!/usr/bin/env python3
"""Assemble a distributable Forge.vst3 bundle without inventing validation.

The script only packages explicitly supplied module binaries. It checks platform
magic and required exported-entry strings, copies licenses, and records hashes
plus any caller-supplied parity report in a manifest. It never treats packaging
or compilation as host compatibility evidence.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import re
import tempfile
from datetime import datetime, timezone

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parents[1]
CLASS_ID = "52495a5a464f52474553594e00000001"
EXPORTS = {
    "linux": [b"GetPluginFactory", b"ModuleEntry", b"ModuleExit"],
    "windows": [b"GetPluginFactory"],
}
MAGICS = {"linux": b"\x7fELF", "windows": b"MZ"}
MODULE_NAMES = {"linux": "Forge.so", "windows": "Forge.vst3"}
OS_SUFFIXES = {"linux": "linux", "windows": "win"}

NOTICE_CRATES = ["blake3", "rustfft", "serde_json", "vst3"]


def validate_notices(path: Path) -> None:
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as error:
        raise ValueError(f"cannot read third-party notices {path}: {error}") from error
    missing = [
        crate
        for crate in NOTICE_CRATES
        if not re.search(rf"`?{re.escape(crate)} [0-9]", text)
    ]
    if missing:
        raise ValueError(f"third-party notices {path} are missing dependencies {missing}")


def generate_notices(destination: Path) -> None:
    command = [
        "cargo",
        "about",
        "generate",
        "--locked",
        "--fail",
        "--workspace",
        "--output-file",
        str(destination),
        str(REPO / "scripts/notices.hbs"),
    ]
    try:
        result = subprocess.run(
            command,
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
    except OSError as error:
        raise ValueError(f"cannot run cargo-about: {error}") from error
    if result.returncode != 0:
        detail = (result.stderr or result.stdout).strip().splitlines()
        suffix = f": {detail[-1]}" if detail else ""
        raise ValueError(f"cargo-about failed{suffix}")
    validate_notices(destination)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def source_commit() -> str:
    try:
        out = subprocess.run(
            ["git", "rev-parse", "HEAD"],
            cwd=REPO,
            check=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
        )
        return out.stdout.strip()
    except Exception:
        return "unknown"


def module_architecture(platform: str, head: bytes) -> str:
    if platform == "linux":
        machine = int.from_bytes(head[18:20], "little")
        architectures = {0x3E: "x86_64", 0xB7: "aarch64"}
    else:
        pe = int.from_bytes(head[0x3C:0x40], "little")
        if len(head) < pe + 6 or head[pe : pe + 4] != b"PE\0\0":
            raise ValueError("windows module has no valid PE header")
        machine = int.from_bytes(head[pe + 4 : pe + 6], "little")
        architectures = {0x8664: "x86_64", 0xAA64: "arm64"}
    try:
        return architectures[machine]
    except KeyError as error:
        raise ValueError(f"unsupported {platform} module architecture 0x{machine:x}") from error


def validate_module(path: Path, platform: str) -> str:
    if not path.is_file():
        raise ValueError(f"{platform} module does not exist: {path}")
    needles = EXPORTS[platform]
    remaining = set(needles)
    overlap = max(len(name) for name in needles) - 1
    tail = b""
    with path.open("rb") as handle:
        head = handle.read(4096)
        if not head.startswith(MAGICS[platform]):
            raise ValueError(f"{platform} module has the wrong binary format: {path}")
        try:
            architecture = module_architecture(platform, head)
        except ValueError as error:
            raise ValueError(f"{path}: {error}") from error
        first = True
        while remaining:
            chunk = head if first else handle.read(1024 * 1024)
            first = False
            if not chunk:
                break
            haystack = tail + chunk
            remaining = {name for name in remaining if name not in haystack}
            tail = haystack[-overlap:]
    if remaining:
        missing = sorted(name.decode() for name in remaining)
        raise ValueError(f"{platform} module is missing exports {missing}: {path}")
    return architecture


def output_path(path: Path) -> Path:
    """Make an output path absolute while preserving its final symlink component.

    Lexical abspath normalization is wrong for `symlink/../name`: the filesystem
    resolves the symlink before the parent traversal. Resolve the parent with
    filesystem semantics, but do not resolve the leaf itself; an output symlink
    must be detected and refused rather than silently retargeted.
    """
    path = Path(path)
    if not path.is_absolute():
        path = Path.cwd() / path
    if path.name in {"", ".", ".."}:
        return path.resolve()
    return path.parent.resolve() / path.name


def input_path(path: Path) -> Path:
    path = Path(path)
    if not path.is_absolute():
        path = Path.cwd() / path
    return path.resolve()


def copy_module(staging: Path, source: Path, platform: str) -> dict:
    architecture = validate_module(source, platform)
    relative = Path(f"Contents/{architecture}-{OS_SUFFIXES[platform]}") / MODULE_NAMES[platform]
    destination = staging / "Forge.vst3" / relative
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, destination)
    return {
        "source": str(source),
        "architecture": architecture,
        "bundle_path": str(relative).replace(os.sep, "/"),
        "sha256": sha256(source),
        "bytes": source.stat().st_size,
    }


def replace_output(build_root: Path, output: Path) -> None:
    backup = output.with_name(output.name + ".previous-" + build_root.name.rsplit(".", 1)[-1])
    if output.exists():
        output.rename(backup)
    else:
        backup = None
    try:
        shutil.move(str(build_root), str(output))
    except Exception:
        if backup is not None and not output.exists():
            backup.rename(output)
        raise
    if backup is not None:
        shutil.rmtree(backup)


def copy_text(staging: Path, name: str, text: str) -> None:
    (staging / name).write_text(text, encoding="utf-8", newline="\n")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--linux", type=Path, help="Linux libforge_vst3.so to package")
    parser.add_argument("--windows", type=Path, help="Windows forge_vst3.dll to package")
    parser.add_argument("--parity-report", type=Path, help="fresh forge-parity-report.json evidence")
    parser.add_argument(
        "--third-party-notices",
        type=Path,
        help="pregenerated cargo-about THIRD_PARTY_LICENSES.md; generated with cargo-about when omitted",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=ROOT / "target/forge-vst3-dist",
        help="package output directory (replaced only when generated or --force)",
    )
    parser.add_argument("--force", action="store_true", help="replace a non-generated output directory")
    args = parser.parse_args()
    # Make subprocess paths absolute without following output symlinks: replacing
    # a symlink must never mean replacing the directory it points to.
    args.output = output_path(args.output)
    if args.parity_report:
        args.parity_report = input_path(args.parity_report)
    if args.third_party_notices:
        args.third_party_notices = input_path(args.third_party_notices)

    supplied = {"linux": args.linux, "windows": args.windows}
    supplied = {platform: path for platform, path in supplied.items() if path}
    if not supplied:
        parser.error("supply at least one of --linux or --windows")

    if args.output.is_symlink():
        print(f"refusing to replace symlink output directory: {args.output}", file=sys.stderr)
        return 2

    if args.output.exists() and not args.force and not (args.output / ".forge-vst3-package-output").exists():
        print(
            f"refusing to replace non-generated output directory: {args.output}",
            file=sys.stderr,
        )
        return 2

    report = None
    report_hash = None
    if args.parity_report:
        try:
            report = json.loads(args.parity_report.read_text(encoding="utf-8"))
            report_hash = sha256(args.parity_report)
        except (OSError, json.JSONDecodeError) as error:
            print(f"cannot read parity report {args.parity_report}: {error}", file=sys.stderr)
            return 2

    supplied_notices = None
    if args.third_party_notices:
        try:
            validate_notices(args.third_party_notices)
            supplied_notices = args.third_party_notices
        except ValueError as error:
            print(str(error), file=sys.stderr)
            return 2

    args.output.parent.mkdir(parents=True, exist_ok=True)
    build_root = Path(tempfile.mkdtemp(prefix=args.output.name + ".tmp-", dir=args.output.parent))
    try:
        staging = build_root / "staging"
        staging.mkdir()

        modules = {}
        try:
            for platform, path in supplied.items():
                modules[platform] = copy_module(staging, path.resolve(), platform)
        except ValueError as error:
            print(f"package validation failed: {error}", file=sys.stderr)
            return 2

        for license_name in ["LICENSE-APACHE", "LICENSE-MIT"]:
            shutil.copy2(REPO / license_name, staging / license_name)

        notices = build_root / "THIRD_PARTY_LICENSES.md"
        try:
            if supplied_notices:
                shutil.copy2(supplied_notices, notices)
                validate_notices(notices)
                notices_source = "caller_supplied"
            else:
                generate_notices(notices)
                notices_source = "cargo_about_generate"
        except ValueError as error:
            print(f"cannot prepare third-party notices: {error}", file=sys.stderr)
            return 2
        shutil.copy2(notices, staging / "THIRD_PARTY_LICENSES.md")

        validation = {"status": "not_supplied"}
        if report is not None:
            validation = {
                "status": "caller_supplied",
                "report_path": str(args.parity_report),
                "report_sha256": report_hash,
                "report_source_commit": report.get("source_commit"),
                "runtime_fingerprint": report.get("forge_runtime", {}).get("fingerprint"),
                "runtime_revision": report.get("forge_runtime", {}).get("revision"),
                "audio_comparison_count": len(report.get("audio_comparisons", [])),
                "note": "report freshness and execution context remain the caller's responsibility",
            }

        commit = source_commit()
        if validation.get("status") == "caller_supplied":
            validation["source_commit_matches_package"] = validation.get("report_source_commit") == commit

        manifest = {
            "format_version": 1,
            "plugin": "Forge",
            "vendor": "RizzDAW",
            "vst3_class_id": CLASS_ID,
            "scan_id": f"vst3:{CLASS_ID}",
            "source_commit": commit,
            "generated_utc": datetime.now(timezone.utc).isoformat(),
            "modules": modules,
            "third_party_notices": {
                "file": "THIRD_PARTY_LICENSES.md",
                "sha256": sha256(notices),
                "source": notices_source,
            },
            "validation": validation,
            "limitations": [
                "package assembly is not host compatibility evidence",
                "Windows MSVC/actual-host validation is authoritative for Windows release",
                "macOS modules, signing and notarization are not included",
            ],
        }
        copy_text(
            staging,
            "README.txt",
            "Forge VST3\n\n"
            "Copy the Forge.vst3 directory into your platform's VST3 plug-in folder.\n"
            "This package preserves the canonical RizzDAW Forge synthesizer runtime.\n"
            "See manifest.json for module hashes and validation metadata.\n",
        )
        (staging / "manifest.json").write_text(
            json.dumps(manifest, indent=2) + "\n", encoding="utf-8"
        )
        archive_base = build_root / "Forge-vst3"
        zip_path = shutil.make_archive(str(archive_base), "zip", staging)
        tar_path = shutil.make_archive(str(archive_base), "gztar", staging)
        (build_root / ".forge-vst3-package-output").write_text(
            "generated by forge-vst3 package.py\n", encoding="utf-8"
        )
        replace_output(build_root, args.output)
        print(json.dumps({
            "bundle": str(args.output / "staging/Forge.vst3"),
            "zip": str(args.output / Path(zip_path).name),
            "tar_gz": str(args.output / Path(tar_path).name),
            "manifest": str(args.output / "staging/manifest.json"),
        }, indent=2))
        build_root = None
    finally:
        if build_root is not None and build_root.exists():
            shutil.rmtree(build_root)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
