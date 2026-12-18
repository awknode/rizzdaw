"""Validate a final RC4 source-to-result composition manifest.

Python 3.10+. This checker defines the Release Engineering acceptance contract
for the Windows integrator's combined-candidate manifest. It validates exact
input accounting, artifact/provenance fields, evidence reuse versus
invalidation, and rollback/compatibility evidence references. It does not
replace exact artifact verification.
"""

import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import re
import subprocess
import sys

TOOL = "check_composition_manifest"
SCHEMA_VERSION = 1
HEX40 = re.compile(r"^[0-9a-f]{40}$")
HEX64 = re.compile(r"^[0-9a-f]{64}$")
EXPECTED_INPUTS = {
    "rc3-base": "included",
    "rc4-notices": "included",
    "usability-r3": "included",
    "audio-default": {"included", "excluded"},
    "template-location": {"included", "excluded"},
    "ui-zoom": {"included", "excluded"},
}
REQUIRED_REUSE_IDS = {
    "rc4-notices-payload",
    "posix-archive-producer",
    "dependency-inventory",
    "rune-git-source-review",
    "rc3-compatibility-rollback",
}
DISPOSITIONS = {"reused", "reused-bit-identical", "invalidated", "regenerated", "not-applicable"}


def add(checks, code, passed, detail):
    checks.append({"code": code, "detail": detail, "status": "passed" if passed else "failed"})
    return passed


def load_json(path):
    try:
        return json.loads(path.read_text(encoding="utf-8")), None
    except (OSError, json.JSONDecodeError) as exc:
        return None, str(exc)


def git_object(repo, revision, kind):
    try:
        result = subprocess.run(
            ["git", "rev-parse", f"{revision}^{{{kind}}}"],
            cwd=repo, capture_output=True, text=True, timeout=5,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    return result.stdout.strip() if result.returncode == 0 else None


def nonblank(value):
    return isinstance(value, str) and bool(value.strip())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("--json", type=Path)
    parser.add_argument("--repo-root", type=Path, help="optional repository used to verify input revisions/trees")
    args = parser.parse_args()
    if not args.manifest.is_file():
        print("ERROR: manifest must be a file", file=sys.stderr)
        return 2
    if args.json and args.json.resolve() == args.manifest.resolve():
        print("ERROR: --json must not overwrite the input manifest", file=sys.stderr)
        return 2
    if args.repo_root and not args.repo_root.is_dir():
        print("ERROR: --repo-root must be a directory", file=sys.stderr)
        return 2

    checks = []
    ok = True
    data, error = load_json(args.manifest)
    ok &= add(checks, "manifest-json-readable", data is not None,
              "manifest JSON is readable" if data is not None else f"manifest JSON is unreadable: {error}")
    if not isinstance(data, dict):
        data = {}

    release = data.get("release") if isinstance(data.get("release"), dict) else {}
    ok &= add(checks, "release-version", release.get("version") == "0.9.1", "manifest declares release version 0.9.1")
    candidate_rev = release.get("candidate_revision")
    candidate_tree = release.get("candidate_tree")
    ok &= add(checks, "candidate-revision-shape", isinstance(candidate_rev, str) and HEX40.match(candidate_rev) is not None,
              "final candidate revision is an exact lowercase commit hash")
    ok &= add(checks, "candidate-tree-shape", isinstance(candidate_tree, str) and HEX40.match(candidate_tree) is not None,
              "final candidate tree is an exact lowercase tree hash")
    ok &= add(checks, "publication-hold-preserved", release.get("publication_hold") is True,
              "manifest preserves publication HOLD pending owner authorization")
    if args.repo_root and isinstance(candidate_rev, str) and HEX40.match(candidate_rev):
        actual_tree = git_object(args.repo_root, candidate_rev, "tree")
        tree_ok = actual_tree == candidate_tree
        ok &= add(checks, "candidate-tree-matches-git", tree_ok,
                  "candidate revision/tree match git object evidence" if tree_ok else f"candidate tree mismatch or object missing: {actual_tree}")

    inputs = data.get("inputs") if isinstance(data.get("inputs"), list) else []
    by_id = {}
    shape_ok = True
    decisions = {}
    for item in inputs:
        if not isinstance(item, dict):
            shape_ok = False
            continue
        ident = item.get("id")
        if not nonblank(ident) or ident in by_id:
            shape_ok = False
            continue
        by_id[ident] = item
        decision = item.get("include_decision")
        decisions[ident] = decision
        for field in ("role", "revision", "tree", "evidence"):
            if not nonblank(item.get(field)):
                shape_ok = False
        if decision == "included":
            if not (isinstance(item.get("revision"), str) and HEX40.match(item["revision"])):
                shape_ok = False
            if not (isinstance(item.get("tree"), str) and HEX40.match(item["tree"])):
                shape_ok = False
    ok &= add(checks, "input-row-shape", shape_ok, "input rows are unique and carry role, exact included revision/tree, and evidence")
    missing = sorted(set(EXPECTED_INPUTS) - set(by_id))
    ok &= add(checks, "expected-inputs-accounted", not missing,
              "all expected RC4 inputs are included or explicitly excluded" if not missing else "unaccounted inputs: " + ", ".join(missing))
    decision_ok = True
    for ident, expected in EXPECTED_INPUTS.items():
        if ident not in decisions:
            continue
        allowed = {expected} if isinstance(expected, str) else expected
        if decisions[ident] not in allowed:
            decision_ok = False
    ok &= add(checks, "input-decisions-valid", decision_ok,
              "RC3/notices/R3 are included and post-R2 inputs are explicitly included or excluded")
    if args.repo_root:
        git_ok = True
        for ident, item in by_id.items():
            if item.get("include_decision") != "included":
                continue
            tree = git_object(args.repo_root, item.get("revision", ""), "tree")
            if tree != item.get("tree"):
                git_ok = False
        ok &= add(checks, "input-trees-match-git", git_ok, "included input revisions/trees match git object evidence")

    composition = data.get("composition") if isinstance(data.get("composition"), dict) else {}
    order = composition.get("integration_order")
    order_ok = isinstance(order, list) and order and all(isinstance(x, str) and x in by_id for x in order)
    ok &= add(checks, "integration-order", order_ok, "composition names a nonempty integration order using declared input ids")
    for flag in ("lockfiles_changed", "dependency_manifests_changed", "product_code_changed"):
        ok &= add(checks, flag.replace("_", "-"), isinstance(composition.get(flag), bool), f"composition declares {flag} as boolean")
    conflicts = composition.get("conflict_resolutions")
    conflict_ok = isinstance(conflicts, list) and all(
        isinstance(row, dict) and nonblank(row.get("path")) and nonblank(row.get("resolution")) and nonblank(row.get("evidence"))
        for row in conflicts
    )
    ok &= add(checks, "conflict-resolutions", conflict_ok, "every conflicting path has resolution and review evidence")
    extras = composition.get("extra_files")
    extras_ok = isinstance(extras, list) and all(
        isinstance(row, dict) and nonblank(row.get("path")) and nonblank(row.get("source")) and nonblank(row.get("reason"))
        for row in extras
    )
    ok &= add(checks, "extra-files-accounted", extras_ok, "every extra file has source and reason")

    artifact = data.get("artifact") if isinstance(data.get("artifact"), dict) else {}
    artifact_sha = artifact.get("sha256")
    artifact_shape = (nonblank(artifact.get("filename")) and isinstance(artifact.get("bytes"), int)
                      and artifact.get("bytes", 0) > 0 and isinstance(artifact_sha, str) and HEX64.match(artifact_sha))
    ok &= add(checks, "artifact-identity", bool(artifact_shape), "artifact carries filename, positive byte count and exact lowercase SHA-256")
    producer = artifact.get("producer") if isinstance(artifact.get("producer"), dict) else {}
    producer_ok = (nonblank(producer.get("script")) and nonblank(producer.get("command"))
                   and isinstance(producer.get("revision"), str) and HEX40.match(producer.get("revision", ""))
                   and producer.get("raw_member_names") == "posix-forward-slash")
    ok &= add(checks, "producer-provenance", bool(producer_ok), "artifact producer script, exact revision, command and POSIX raw-name policy are recorded")
    repack = artifact.get("deterministic_repack") if isinstance(artifact.get("deterministic_repack"), dict) else {}
    repack_ok = repack.get("performed") is True and repack.get("sha256") == artifact_sha and nonblank(repack.get("evidence"))
    ok &= add(checks, "deterministic-repack", bool(repack_ok), "independent deterministic repack matches the exact artifact hash")

    reuse = data.get("evidence_reuse") if isinstance(data.get("evidence_reuse"), list) else []
    reuse_rows = {}
    reuse_shape = True
    for row in reuse:
        if not isinstance(row, dict) or not nonblank(row.get("id")) or row.get("id") in reuse_rows:
            reuse_shape = False
            continue
        reuse_rows[row["id"]] = row
        if row.get("disposition") not in DISPOSITIONS or not nonblank(row.get("evidence")) or not nonblank(row.get("reason")):
            reuse_shape = False
        if row.get("disposition") == "reused-bit-identical" and not nonblank(row.get("comparison")):
            reuse_shape = False
    ok &= add(checks, "evidence-reuse-row-shape", reuse_shape, "evidence rows are unique, reasoned and use controlled reuse dispositions")
    missing_reuse = sorted(REQUIRED_REUSE_IDS - set(reuse_rows))
    ok &= add(checks, "required-evidence-reuse-accounted", not missing_reuse,
              "required prior-evidence classes are explicitly reused or invalidated" if not missing_reuse else "missing evidence accounting: " + ", ".join(missing_reuse))
    dep_row = reuse_rows.get("dependency-inventory", {})
    deps_changed = composition.get("lockfiles_changed") is True or composition.get("dependency_manifests_changed") is True
    dep_ok = dep_row.get("disposition") in {"invalidated", "regenerated"} if deps_changed else dep_row.get("disposition") in {"reused", "reused-bit-identical", "invalidated", "regenerated"}
    ok &= add(checks, "dependency-evidence-consistency", bool(dep_ok), "dependency evidence disposition is consistent with lockfile/manifest changes")

    rollback = data.get("rollback") if isinstance(data.get("rollback"), dict) else {}
    rollback_ok = all(nonblank(rollback.get(field)) for field in ("compatibility_evidence", "upgrade_rollback_evidence", "scope"))
    ok &= add(checks, "rollback-compatibility-accounted", bool(rollback_ok), "manifest references compatibility, upgrade/rollback evidence and scope boundary")
    missing_evidence = data.get("missing_evidence")
    missing_ok = isinstance(missing_evidence, list) and all(
        isinstance(row, dict) and nonblank(row.get("id")) and nonblank(row.get("owner")) and nonblank(row.get("acceptance_criteria"))
        for row in missing_evidence
    )
    ok &= add(checks, "missing-evidence-actions", missing_ok, "every missing evidence item names owner and acceptance criteria")

    report = {
        "schema_version": SCHEMA_VERSION,
        "tool": TOOL,
        "generated_utc": datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z"),
        "manifest": str(args.manifest),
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
    print(f"{'ok' if ok else 'failed'}: {report['passed_count']} passed, {report['failed_count']} failed")
    print("NOTE: this validates composition/provenance accounting only; exact artifact verification remains separate")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
