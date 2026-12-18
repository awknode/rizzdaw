"""Focused fixtures for check_welcome_recovery_successor.py (Python 3.10+)."""

import copy
import importlib.util
from pathlib import Path
import sys

MODULE_PATH = Path(__file__).resolve().parent / "check_welcome_recovery_successor.py"
spec = importlib.util.spec_from_file_location("check_welcome_recovery_successor", MODULE_PATH)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


def valid_evidence():
    rows = []
    for notice in (True, False):
        for zoom in (100, 125, 150):
            for count in (1, 4):
                rows.append({
                    "id": f"compact-{zoom}-{count}-{'notice' if notice else 'plain'}",
                    "viewport_width": 1024,
                    "viewport_height": 640,
                    "zoom_percent": zoom,
                    "recovery_rows": count,
                    "notice": notice,
                    "result": "pass",
                    "no_overlap": True,
                    "recover_visible": True,
                    "dismiss_visible": True,
                    "all_rows_reachable": True,
                    "capture": "capture-reference",
                })
    for notice in (True, False):
        for zoom in (100, 125):
            for count in (1, 4):
                rows.append({
                    "id": f"standard-{zoom}-{count}-{'notice' if notice else 'plain'}",
                    "viewport_width": 1280,
                    "viewport_height": 800,
                    "zoom_percent": zoom,
                    "recovery_rows": count,
                    "notice": notice,
                    "result": "pass",
                    "no_overlap": True,
                    "recover_visible": True,
                    "dismiss_visible": True,
                    "all_rows_reachable": True,
                    "capture": "capture-reference",
                })
    return {
        "candidate_revision": "1" * 40,
        "candidate_tree": "2" * 40,
        "binary": {"bytes": 63128576, "sha256": "a" * 64},
        "geometry_tests": [{
            "name": "recovery_card_never_crosses_bottom_strip",
            "status": "passed",
            "command": "cargo test recovery_card_never_crosses_bottom_strip",
            "exit_code": 0,
            "counts": [0, 1, 2, 4, 8],
            "notice_states": [False, True],
            "scales": [1.0, 1.25, 1.5],
            "compact_heights": [640],
            "reachability_asserted": True,
        }],
        "runtime_rows": rows,
        "restore_proof": {
            "row_id": "compact-100-1-notice",
            "clicked_recover": True,
            "restored_newest_autosave": True,
            "original_unchanged": True,
            "result": "pass",
            "evidence": "restore-reference",
        },
    }


def check(evidence):
    return module.check(evidence)[1]


def expect(name, condition):
    if not condition:
        raise AssertionError(name)
    print(f"PASS {name}")


def main():
    valid = valid_evidence()
    expect("valid-complete-evidence-accepted", check(valid))

    rejected = copy.deepcopy(valid)
    rejected["candidate_revision"] = module.REJECTED_7D8
    expect("rejected-7d8-revision-fails", not check(rejected))

    rejected0419 = copy.deepcopy(valid)
    rejected0419["candidate_revision"] = module.REJECTED_0419
    expect("rejected-0419-revision-fails", not check(rejected0419))

    rejected0b60 = copy.deepcopy(valid)
    rejected0b60["candidate_revision"] = module.REJECTED_0B60
    expect("rejected-0b602fac-revision-fails", not check(rejected0b60))

    missing_row = copy.deepcopy(valid)
    missing_row["runtime_rows"] = [row for row in missing_row["runtime_rows"] if row["id"] != "compact-150-4-notice"]
    expect("missing-compact-150-four-row-fails", not check(missing_row))

    overlap = copy.deepcopy(valid)
    overlap["runtime_rows"][0]["no_overlap"] = False
    expect("overlap-row-fails", not check(overlap))

    unreachable = copy.deepcopy(valid)
    for row in unreachable["runtime_rows"]:
        if row["id"] == "compact-125-4-notice":
            row["all_rows_reachable"] = False
    expect("unreachable-four-row-fails", not check(unreachable))

    alternate_name = copy.deepcopy(valid)
    alternate_name["geometry_tests"][0]["name"] = "recovery_card_never_crosses_the_strip_at_any_zoom"
    expect("implementor-geometry-test-name-accepted", check(alternate_name))

    hidden_dismiss = copy.deepcopy(valid)
    hidden_dismiss["runtime_rows"][0]["dismiss_visible"] = False
    expect("hidden-dismiss-row-fails", not check(hidden_dismiss))

    missing_geometry = copy.deepcopy(valid)
    missing_geometry["geometry_tests"][0]["counts"] = [1, 4]
    expect("incomplete-geometry-counts-fail", not check(missing_geometry))

    no_restore = copy.deepcopy(valid)
    no_restore["restore_proof"]["clicked_recover"] = False
    expect("missing-recover-click-fails", not check(no_restore))

    print("welcome-recovery-successor fixtures: 11 passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
