"""Fixture tests for check_composition_manifest.py (Python 3.10+)."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

SCRIPT = Path(__file__).resolve().parent / "check_composition_manifest.py"
ZERO40 = "0" * 40
ONE40 = "1" * 40
SHA = "a" * 64


def valid_manifest():
    inputs = []
    for ident in ("rc3-base", "rc4-notices", "usability-r3", "audio-default", "template-location", "ui-zoom"):
        inputs.append({
            "id": ident,
            "role": ident,
            "revision": ZERO40,
            "tree": ONE40,
            "include_decision": "included" if ident in {"rc3-base", "rc4-notices", "usability-r3"} else "excluded",
            "evidence": "integrator composition evidence",
        })
    return {
        "schema_version": 1,
        "release": {"version": "0.9.1", "candidate_revision": ZERO40, "candidate_tree": ONE40, "variant": "release", "publication_hold": True},
        "inputs": inputs,
        "composition": {
            "integration_order": ["rc3-base", "rc4-notices", "usability-r3"],
            "lockfiles_changed": False,
            "dependency_manifests_changed": False,
            "product_code_changed": True,
            "conflict_resolutions": [],
            "extra_files": [],
        },
        "artifact": {
            "filename": "rizzdaw-0.9.1-rc4-final.zip",
            "bytes": 1,
            "sha256": SHA,
            "producer": {"script": "scripts/zip_package.py", "revision": ZERO40, "command": "python scripts/zip_package.py payload out.zip", "raw_member_names": "posix-forward-slash"},
            "deterministic_repack": {"performed": True, "sha256": SHA, "evidence": "independent repack evidence"},
        },
        "evidence_reuse": [
            {"id": "rc4-notices-payload", "evidence": "prior", "disposition": "reused-bit-identical", "comparison": "517/517 payload equality", "reason": "unchanged payload"},
            {"id": "posix-archive-producer", "evidence": "prior", "disposition": "regenerated", "reason": "new final artifact"},
            {"id": "dependency-inventory", "evidence": "prior", "disposition": "reused", "reason": "locks unchanged"},
            {"id": "rune-git-source-review", "evidence": "prior", "disposition": "reused", "reason": "graph unchanged"},
            {"id": "rc3-compatibility-rollback", "evidence": "prior", "disposition": "invalidated", "reason": "final artifact differs"},
        ],
        "rollback": {"compatibility_evidence": "pending final verifier", "upgrade_rollback_evidence": "pending final verifier", "scope": "0.9.0 CLI project compatibility"},
        "missing_evidence": [{"id": "final-interactive", "owner": "Windows integrator", "acceptance_criteria": "documented final hardware/GUI pass"}],
    }


def run(manifest, tmp, name):
    src = tmp / f"{name}.json"
    out = tmp / f"{name}-result.json"
    src.write_text(json.dumps(manifest), encoding="utf-8")
    result = subprocess.run([sys.executable, "-B", str(SCRIPT), str(src), "--json", str(out)], capture_output=True, text=True)
    report = json.loads(out.read_text(encoding="utf-8")) if out.exists() else {}
    return result, report


def expect(name, condition, detail):
    if not condition:
        raise AssertionError(f"{name}: {detail}")
    print(f"PASS {name}")


def main():
    tmp = Path(tempfile.mkdtemp(prefix="composition-manifest-fixtures-"))
    try:
        result, report = run(valid_manifest(), tmp, "valid")
        expect("valid-composition", result.returncode == 0 and report.get("ok"), result.stdout + result.stderr)

        invalid = valid_manifest()
        invalid["inputs"] = [row for row in invalid["inputs"] if row["id"] != "ui-zoom"]
        result, report = run(invalid, tmp, "missing-input")
        failed = {row["code"] for row in report.get("checks", []) if row["status"] == "failed"}
        expect("missing-input-accounting", result.returncode == 1 and "expected-inputs-accounted" in failed, result.stdout + result.stderr)

        invalid = valid_manifest()
        invalid["composition"]["lockfiles_changed"] = True
        result, report = run(invalid, tmp, "dependency-stale")
        failed = {row["code"] for row in report.get("checks", []) if row["status"] == "failed"}
        expect("dependency-reuse-consistency", result.returncode == 1 and "dependency-evidence-consistency" in failed, result.stdout + result.stderr)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    print("composition-manifest fixtures: 3 passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
