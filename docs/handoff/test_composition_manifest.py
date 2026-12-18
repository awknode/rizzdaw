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
        revision, tree = {
            "rc3-base": ("ade891149c697030cdfde09803f814e01df3aea9", "0791f229611c7080d7b42bb38e301d26bf5cb711"),
            "rc4-notices": ("5d9d135c8208e25f34d82620c402f4c2a929adff", "089fcb7ad8bb5225a3ac34dfc68b35344a802374"),
            "usability-r3": ("344b566b6339cfd0cbb62a1b6538f52cf0aca3e4", "99de671513a7d4d93299a62de36d7b8ee3124867"),
            "audio-default": ("3e601ccdd32655072dbadeec56d13bb061024ccd", "7bd8e36341d3fdfeb8171c49b8b2b753ff2f5e65"),
            "template-location": ("f575e12fe06ee34df38252339dd1d4b58cb2d3eb", "b59907967f5922838e30e2f9613ba6d93956028a"),
            "ui-zoom": ("cd13478def4e20f13527809556d20b49c7e7984e", "bdbd2bea4c418d1d24c8b4c1282fbf6e8bcd3903"),
        }[ident]
        inputs.append({
            "id": ident,
            "role": ident,
            "revision": revision,
            "tree": tree,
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
            "payload_source_revision": ZERO40,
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

        invalid = valid_manifest()
        invalid["inputs"][3]["include_decision"] = "included"
        result, report = run(invalid, tmp, "order-contradiction")
        failed = {row["code"] for row in report.get("checks", []) if row["status"] == "failed"}
        expect("integration-order-contradiction", result.returncode == 1 and "integration-order" in failed, result.stdout + result.stderr)

        invalid = valid_manifest()
        invalid["evidence_reuse"][0]["disposition"] = "reused"
        result, report = run(invalid, tmp, "plain-reuse")
        failed = {row["code"] for row in report.get("checks", []) if row["status"] == "failed"}
        expect("plain-payload-reuse-rejected", result.returncode == 1 and "payload-producer-reuse-comparison" in failed, result.stdout + result.stderr)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    print("composition-manifest fixtures: 5 passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
