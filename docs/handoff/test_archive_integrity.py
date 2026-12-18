"""Fixture tests for check_archive_integrity.py (Python 3.10+).

Builds small synthetic ZIPs and verifies the checker distinguishes portable
forward-slash member names from raw backslash names and Unicode-path extraction
collisions. This is checker evidence only; it does not validate a release.
"""

import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile
import zlib


SCRIPT = Path(__file__).resolve().parent / "check_archive_integrity.py"


def write_zip(path, entries):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, payload in entries:
            archive.writestr(name, payload)


def unicode_extra(original_raw, unicode_name):
    encoded = unicode_name.encode("utf-8")
    payload = bytes([1]) + struct.pack("<I", zlib.crc32(original_raw) & 0xffffffff) + encoded
    return struct.pack("<HH", 0x7075, len(payload)) + payload


def patch_unicode_paths(path, targets):
    data = bytearray(path.read_bytes())
    with zipfile.ZipFile(path) as archive:
        start_dir = archive.start_dir
        expected = len(archive.infolist())
    eocd_at = data.rfind(b"PK\x05\x06")
    if eocd_at < 0:
        raise ValueError("missing end of central directory")
    cursor = start_dir
    rewritten = bytearray()
    for original, unicode_name in targets.items():
        original_raw = original.encode("utf-8")
        header = bytes(data[cursor:cursor + 46])
        if len(header) != 46 or header[:4] != b"PK\x01\x02":
            raise ValueError("synthetic central-directory fixture is malformed")
        name_len, extra_len, comment_len = struct.unpack_from("<HHH", header, 28)
        total = 46 + name_len + extra_len + comment_len
        record = bytearray(data[cursor:cursor + total])
        if bytes(record[46:46 + name_len]) != original_raw:
            raise ValueError("synthetic central-directory order mismatch")
        insertion = unicode_extra(original_raw, unicode_name)
        insert_at = 46 + name_len
        record[insert_at:insert_at] = insertion
        struct.pack_into("<H", record, 30, extra_len + len(insertion))
        rewritten.extend(record)
        cursor += total
    if cursor != eocd_at:
        raise ValueError("synthetic fixture central directory is not contiguous")
    delta = len(rewritten) - (eocd_at - start_dir)
    patched = data[:start_dir] + rewritten + data[eocd_at:]
    struct.pack_into("<I", patched, len(patched) - 22 + 12, struct.unpack_from("<I", patched, len(patched) - 22 + 12)[0] + delta)
    path.write_bytes(patched)


def run_checker(path, output):
    report = output.with_suffix(".json")
    result = subprocess.run(
        [sys.executable, "-B", str(SCRIPT), str(path), "--json", str(report)],
        capture_output=True, text=True,
    )
    return result, json.loads(report.read_text(encoding="utf-8")) if report.exists() else None


def expect(name, condition, detail):
    if not condition:
        raise AssertionError(f"{name}: {detail}")
    print(f"PASS {name}")


def main():
    temp = Path(tempfile.mkdtemp(prefix="archive-integrity-fixtures-"))
    try:
        positive = temp / "positive-slash.zip"
        write_zip(positive, [("docs/agent-guide.md", b"forward slash")])
        result, report = run_checker(positive, temp / "positive.out")
        expect("positive-forward-slash", result.returncode == 0 and report and report["ok"], result.stdout + result.stderr)

        negative = temp / "negative-backslash.zip"
        write_zip(negative, [(r"docs\agent-guide.md", b"backslash")])
        result, report = run_checker(negative, temp / "negative.out")
        failed_codes = {item["code"] for item in report["checks"] if item["status"] == "failed"} if report else set()
        expect("negative-raw-backslash", result.returncode == 1 and "portable-safe-entry-paths" in failed_codes, result.stdout + result.stderr)

        collision = temp / "unicode-collision.zip"
        write_zip(collision, [("a.txt", b"a"), ("b.txt", b"b")])
        patch_unicode_paths(collision, {"a.txt": "same/overwrite.txt", "b.txt": "same/overwrite.txt"})
        result, report = run_checker(collision, temp / "collision.out")
        failed_codes = {item["code"] for item in report["checks"] if item["status"] == "failed"} if report else set()
        expect("unicode-path-collision", result.returncode == 1 and "no-duplicate-extraction-names" in failed_codes, result.stdout + result.stderr)
    finally:
        shutil.rmtree(temp, ignore_errors=True)
    print("archive-integrity fixtures: 3 passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
