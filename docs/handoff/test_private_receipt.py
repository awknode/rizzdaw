"""Fixture tests for check_private_receipt.py (Python 3.10+)."""

import copy
import json
from pathlib import Path
import subprocess
import sys
import tempfile

SCRIPT = Path(__file__).resolve().parent / "check_private_receipt.py"
SHA = "a" * 64
REV = "1" * 40
TREE = "2" * 40


def record():
    events = []
    stages = ("BUILD_COMPLETE", "ARTIFACT_HASHED", "TRANSFER_INITIATED", "AVAILABLE_TO_RECEIVER",
              "RECEIVER_HASH_VERIFIED", "VERIFICATION_CLAIMED", "VERIFICATION_COMPLETE", "ACCEPTED")
    for i, stage in enumerate(stages):
        actor = "Windows Integrator" if i < 2 else "Release Engineering" if i == 2 else "Windows Verification"
        row = {"stage": stage, "actor": actor, "evidence": f"evidence {stage}", "sha256": SHA}
        if stage == "RECEIVER_HASH_VERIFIED":
            row.update(observed_bytes=10, observed_sha256=SHA)
        if i >= 5:
            row["scope"] = "final verification scope"
        events.append(row)
    return {
        "sender": "Windows Integrator",
        "delivery_owner": "Release Engineering",
        "receiver": "Windows Verification",
        "mechanism": "Private Devin attachment",
        "artifact": {"product": "RizzDAW Studio", "profile": "final", "platform": "Windows x64",
                     "revision": REV, "tree": TREE, "name": "final.zip", "bytes": 10, "sha256": SHA},
        "events": events,
    }


def run(data, *args):
    with tempfile.TemporaryDirectory(prefix="private-receipt-") as td:
        path = Path(td) / "record.json"
        path.write_text(json.dumps(data), encoding="utf-8")
        return subprocess.run([sys.executable, "-B", str(SCRIPT), str(path), *args], capture_output=True, text=True)


def expect(name, condition, detail):
    if not condition:
        raise AssertionError(f"{name}: {detail}")
    print(f"PASS {name}")


def main():
    valid = record()
    result = run(valid, "--require-complete", "--expected-receiver", "Windows Verification",
                 "--expected-revision", REV, "--expected-tree", TREE, "--expected-sha256", SHA, "--expected-bytes", "10")
    expect("valid-complete-receipt", result.returncode == 0 and '"event_count": 8' in result.stdout, result.stdout + result.stderr)

    invalid = copy.deepcopy(valid)
    invalid["events"] = invalid["events"][:5]
    result = run(invalid, "--require-complete")
    expect("incomplete-receipt-rejected", result.returncode == 2 and "eight-stage" in result.stderr, result.stdout + result.stderr)

    invalid = copy.deepcopy(valid)
    invalid["events"][4]["actor"] = "Release Engineering"
    result = run(invalid)
    expect("wrong-witness-rejected", result.returncode == 2 and "wrong witness" in result.stderr, result.stdout + result.stderr)

    invalid = copy.deepcopy(valid)
    invalid["events"][-1]["sha256"] = "b" * 64
    result = run(invalid)
    expect("changed-artifact-rejected", result.returncode == 2 and "artifact changed" in result.stderr, result.stdout + result.stderr)

    invalid = copy.deepcopy(valid)
    invalid["artifact"]["tree"] = "3" * 40
    result = run(invalid, "--expected-tree", TREE)
    expect("wrong-tree-rejected", result.returncode == 2 and "artifact tree mismatch" in result.stderr, result.stdout + result.stderr)

    invalid = copy.deepcopy(valid)
    invalid["receiver"] = "Windows Integrator"
    result = run(invalid)
    expect("nonindependent-receiver-rejected", result.returncode == 2 and "independent receiver" in result.stderr, result.stdout + result.stderr)

    result = run(valid, "--expected-receiver", "Wrong Receiver")
    expect("expected-receiver-mismatch-rejected", result.returncode == 2 and "receiver mismatch" in result.stderr, result.stdout + result.stderr)

    invalid = copy.deepcopy(valid)
    invalid["events"][-1]["stage"] = "REJECTED"
    result = run(invalid, "--require-complete")
    expect("rejected-verdict-not-accepted", result.returncode == 2 and "final ACCEPTED" in result.stderr, result.stdout + result.stderr)

    invalid = copy.deepcopy(valid)
    invalid["events"][6]["scope"] = "different scope"
    result = run(invalid)
    expect("changed-scope-rejected", result.returncode == 2 and "verification scope changed" in result.stderr, result.stdout + result.stderr)

    print("private-receipt fixtures: 9 passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
