"""Validate physical evidence for the Welcome recovery/bottom-strip respin.

Python 3.10+. This checker encodes the Windows QA minimum respin matrix for
the combined RC4 candidate after rejected 7d8cb2f9 and cap-only 0419f27b/0b602fac.
It validates structured producer/QA evidence; it does not execute Windows GUI
tests.

Expected evidence schema (JSON object):
{
  "candidate_revision": "40 lowercase hex",
  "candidate_tree": "40 lowercase hex",
  "binary": {"bytes": positive integer, "sha256": "64 lowercase hex"},
  "geometry_tests": [{
    "name": "recovery_card_never_crosses_bottom_strip",
    "status": "passed",
    "command": "exact command",
    "exit_code": 0,
    "counts": [0, 1, 2, 4, 8],
    "notice_states": [false, true],
    "scales": [1.0, 1.25, 1.5],
    "compact_heights": [640],
    "reachability_asserted": true
  }],
  "runtime_rows": [{
    "id": "unique row id",
    "viewport_width": 1024,
    "viewport_height": 640,
    "zoom_percent": 100,
    "recovery_rows": 1,
    "notice": true,
    "result": "pass",
    "no_overlap": true,
    "recover_visible": true,
    "dismiss_visible": true,
    "all_rows_reachable": true,
    "capture": "evidence reference/path/URL"
  }],
  "restore_proof": {
    "row_id": "one runtime row id",
    "clicked_recover": true,
    "restored_newest_autosave": true,
    "original_unchanged": true,
    "result": "pass",
    "evidence": "evidence reference/path/URL"
  }
}

Visibility/reachability booleans use the objective QA rubric: dismiss must be
fully visible/recognizable/clickable without scrolling; a single-offer Recover
must be fully visible/recognizable/clickable without scrolling; at least one
multi-row Recover must be fully visible/clickable initially and wheel, keyboard
or equivalent navigation must bring every additional row/action fully into
view, not merely expose clipped pixels.
"""

import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import re
import sys

TOOL = "check_welcome_recovery_successor"
SCHEMA_VERSION = 1
HEX40 = re.compile(r"^[0-9a-f]{40}$")
HEX64 = re.compile(r"^[0-9a-f]{64}$")
REJECTED_7D8 = "7d8cb2f991aa178436334d2e64a0b902f4e5b7e7"
REJECTED_0419 = "0419f27bed343144aa083aaf69d6e5cfc160cbae"
REJECTED_0B60 = "0b602facfc7cc86e0bc7fb0724dc89d666761d3b"
REJECTED_REVISIONS = {REJECTED_7D8, REJECTED_0419, REJECTED_0B60}


def add(checks, code, passed, detail):
    checks.append({"code": code, "detail": detail, "status": "passed" if passed else "failed"})
    return passed


def load_json(path):
    try:
        return json.loads(path.read_text(encoding="utf-8")), None
    except (OSError, json.JSONDecodeError) as exc:
        return None, str(exc)


def valid_identity(evidence):
    revision = evidence.get("candidate_revision", "")
    tree = evidence.get("candidate_tree", "")
    return (HEX40.fullmatch(revision) is not None and HEX40.fullmatch(tree) is not None
            and revision not in REJECTED_REVISIONS)


def valid_binary(evidence):
    binary = evidence.get("binary")
    return (isinstance(binary, dict) and isinstance(binary.get("bytes"), int)
            and binary["bytes"] > 0 and HEX64.fullmatch(str(binary.get("sha256", ""))) is not None)


def geometry_coverage(evidence):
    tests = evidence.get("geometry_tests")
    if not isinstance(tests, list):
        return False
    required_counts = {0, 1, 2, 4, 8}
    required_scales = {1.0, 1.25, 1.5}
    for item in tests:
        if not isinstance(item, dict):
            continue
        counts = set(item.get("counts") or [])
        scales = set(float(x) for x in (item.get("scales") or []))
        notices = set(item.get("notice_states") or [])
        heights = set(item.get("compact_heights") or [])
        if (item.get("name") in {"recovery_card_never_crosses_bottom_strip", "recovery_card_never_crosses_the_strip_at_any_zoom"}
                and item.get("status") == "passed" and item.get("exit_code") == 0
                and required_counts.issubset(counts) and required_scales.issubset(scales)
                and {False, True}.issubset(notices) and 640 in heights
                and item.get("reachability_asserted") is True):
            return True
    return False


def runtime_rows(evidence):
    rows = evidence.get("runtime_rows")
    return rows if isinstance(rows, list) else []


def row_key(row):
    return (row.get("viewport_width"), row.get("viewport_height"), row.get("zoom_percent"),
            row.get("notice"), row.get("recovery_rows"))


def expected_matrix():
    keys = []
    for notice in (True, False):
        for zoom in (100, 125, 150):
            for rows in (1, 4):
                keys.append((1024, 640, zoom, notice, rows))
    for notice in (True, False):
        for zoom in (100, 125):
            for rows in (1, 4):
                keys.append((1280, 800, zoom, notice, rows))
    return keys


def matrix_coverage(evidence):
    rows = runtime_rows(evidence)
    matched = []
    problems = []
    for width, height, zoom, notice, minimum_rows in expected_matrix():
        candidates = [row for row in rows if isinstance(row, dict)
                      and row.get("viewport_width") == width
                      and row.get("viewport_height") == height
                      and row.get("zoom_percent") == zoom
                      and row.get("notice") is notice
                      and isinstance(row.get("recovery_rows"), int)
                      and ((minimum_rows == 1 and row["recovery_rows"] == 1)
                           or (minimum_rows == 4 and row["recovery_rows"] >= 4))]
        if not candidates:
            problems.append(f"missing {width}x{height} zoom {zoom} notice={notice} rows={minimum_rows}")
            continue
        row = candidates[0]
        row_ok = (row.get("result") == "pass" and row.get("no_overlap") is True
                  and row.get("recover_visible") is True and row.get("dismiss_visible") is True
                  and (row["recovery_rows"] == 1 or row.get("all_rows_reachable") is True))
        if row_ok:
            matched.append((width, height, zoom, notice, minimum_rows))
        else:
            problems.append(f"failed/incomplete {width}x{height} zoom {zoom} notice={notice} rows={row.get('recovery_rows')}")
    return len(matched) == len(expected_matrix()), problems


def valid_restore(evidence, rows):
    proof = evidence.get("restore_proof")
    if not isinstance(proof, dict):
        return False
    row_ids = {row.get("id") for row in rows if isinstance(row, dict)}
    return (proof.get("row_id") in row_ids and proof.get("clicked_recover") is True
            and proof.get("restored_newest_autosave") is True
            and proof.get("original_unchanged") is True and proof.get("result") == "pass"
            and bool(proof.get("evidence")))


def check(evidence):
    checks = []
    ok = True
    ok &= add(checks, "candidate-identity", valid_identity(evidence),
              "exact full lowercase candidate revision/tree are present and are not rejected 7d8cb2f9")
    ok &= add(checks, "binary-identity", valid_binary(evidence),
              "exact respin binary byte count and lowercase SHA-256 are present")
    ok &= add(checks, "geometry-regression-coverage", geometry_coverage(evidence),
              "recovery_card_never_crosses_bottom_strip passes across required counts, notice states, compact heights and scales, with reachability asserted")
    matrix_ok, matrix_problems = matrix_coverage(evidence)
    detail = "all 20 required runtime matrix rows pass with no overlap, visible actions and multi-row reachability"
    if matrix_problems:
        detail += "; gaps: " + "; ".join(matrix_problems[:4])
    ok &= add(checks, "physical-runtime-matrix", matrix_ok, detail)
    rows = runtime_rows(evidence)
    ok &= add(checks, "recover-click-restore-proof", valid_restore(evidence, rows),
              "at least one runtime row clicks Recover and proves newest-autosave restore while leaving the original unchanged")
    return checks, ok


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence", type=Path)
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    evidence, error = load_json(args.evidence)
    if error:
        print(f"ERROR: cannot load evidence JSON: {error}", file=sys.stderr)
        return 2
    checks, ok = check(evidence)
    report = {
        "schema_version": SCHEMA_VERSION,
        "tool": TOOL,
        "generated_utc": datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z"),
        "candidate_revision": evidence.get("candidate_revision"),
        "candidate_tree": evidence.get("candidate_tree"),
        "checks": checks,
        "passed_count": sum(1 for item in checks if item["status"] == "passed"),
        "failed_count": sum(1 for item in checks if item["status"] == "failed"),
        "ok": ok,
    }
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    for item in checks:
        print(("PASS" if item["status"] == "passed" else "FAIL") + f" {item['code']}: {item['detail']}")
    print(f"welcome-recovery-successor: {report['passed_count']} passed, {report['failed_count']} failed")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
