"""Validate release ZIP structural integrity and exact artifact identity.

Python 3.10+. Checks ZIP readability, CRC integrity, portable/safe entry paths,
and an optional externally supplied sender/expected SHA-256.
"""

import argparse
from collections import Counter
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import sys
import zipfile
import zlib

TOOL = "check_archive_integrity"
SCHEMA_VERSION = 1
HEX64 = re.compile(r"^[0-9a-fA-F]{64}$")
DRIVE = re.compile(r"^[A-Za-z]:")
WINDOWS_FORBIDDEN = set('<>:"|?*')
WINDOWS_RESERVED = {"con", "prn", "aux", "nul", *(f"com{i}" for i in range(1, 10)), *(f"lpt{i}" for i in range(1, 10))}


def sha256_file(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def add(checks, code, passed, detail):
    checks.append({"code": code, "detail": detail, "status": "passed" if passed else "failed"})
    return passed


def unsafe_path(name):
    if "\\" in name:
        return "backslash separator"
    if name.startswith("/") or DRIVE.match(name):
        return "absolute path"
    parts = PurePosixPath(name).parts
    if ".." in parts:
        return "parent traversal"
    for part in parts:
        if any(char in WINDOWS_FORBIDDEN or ord(char) < 32 for char in part):
            return "Windows-forbidden character"
        if part.endswith((" ", ".")):
            return "trailing space or dot"
        stem = part.split(".", 1)[0].lower()
        if stem in WINDOWS_RESERVED:
            return "Windows reserved device name"
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("zip", type=Path, help="release ZIP artifact")
    parser.add_argument("--expected-sha256", help="expected sender/provenance SHA-256")
    parser.add_argument("--json", type=Path, help="write machine-readable result")
    args = parser.parse_args()

    if args.expected_sha256 and not HEX64.fullmatch(args.expected_sha256):
        print("ERROR: --expected-sha256 must be 64 hex characters", file=sys.stderr)
        return 2
    if not args.zip.exists() or not args.zip.is_file():
        print("ERROR: ZIP artifact must be an existing regular file", file=sys.stderr)
        return 2

    checks = []
    ok = True
    actual_hash = sha256_file(args.zip)
    entries = []
    testzip_result = None
    crc_error = None
    zip_error = None
    try:
        with zipfile.ZipFile(args.zip) as archive:
            entries = archive.infolist()
            try:
                testzip_result = archive.testzip()
            except (zipfile.BadZipFile, zlib.error) as exc:
                crc_error = str(exc)
    except (OSError, zipfile.BadZipFile, NotImplementedError, RuntimeError) as exc:
        zip_error = str(exc)

    ok &= add(checks, "zip-readable", zip_error is None, "ZIP central directory is readable" if zip_error is None else f"ZIP is not readable: {zip_error}")
    if zip_error is None:
        nonempty = bool(entries)
        ok &= add(checks, "central-directory-nonempty", nonempty, f"{len(entries)} central-directory entries" if nonempty else "ZIP has no entries")
        unsafe = []
        for info in entries:
            reason = unsafe_path(info.filename)
            if reason:
                unsafe.append(f"{info.filename} ({reason})")
        ok &= add(checks, "portable-safe-entry-paths", not unsafe, "all entry paths are portable relative paths" if not unsafe else "unsafe/non-portable entries: " + "; ".join(unsafe[:20]))
        name_counts = Counter(info.filename for info in entries)
        duplicates = sorted(name for name, count in name_counts.items() if count > 1)
        ok &= add(checks, "no-duplicate-exact-names", not duplicates, "no duplicate exact central-directory names" if not duplicates else "duplicate exact names: " + "; ".join(duplicates[:20]))
        crc_ok = testzip_result is None and crc_error is None
        detail = "all compressed members pass CRC/decompression validation" if crc_ok else (f"member decompression error: {crc_error}" if crc_error else f"first corrupt member: {testzip_result}")
        ok &= add(checks, "payload-crc", crc_ok, detail)
    if args.expected_sha256:
        expected = args.expected_sha256.lower()
        match = actual_hash == expected
        ok &= add(checks, "expected-sha256", match, "ZIP SHA-256 matches expected provenance hash" if match else f"ZIP SHA-256 mismatch: actual {actual_hash}, expected {expected}")

    report = {
        "schema_version": SCHEMA_VERSION,
        "tool": TOOL,
        "generated_utc": datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z"),
        "zip": str(args.zip),
        "zip_bytes": args.zip.stat().st_size,
        "zip_sha256": actual_hash,
        "expected_sha256": args.expected_sha256.lower() if args.expected_sha256 else None,
        "entry_count": len(entries),
        "checks": checks,
        "passed_count": sum(1 for item in checks if item["status"] == "passed"),
        "failed_count": sum(1 for item in checks if item["status"] == "failed"),
        "ok": ok,
    }
    if args.json:
        if args.json.exists() and args.json.resolve() == args.zip.resolve():
            print("ERROR: --json must not overwrite the ZIP", file=sys.stderr)
            return 2
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    for item in checks:
        print(("PASS" if item["status"] == "passed" else "FAIL") + f" {item['code']}: {item['detail']}")
    print(f"{'ok' if ok else 'failed'}: {report['passed_count']} passed, {report['failed_count']} failed")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
