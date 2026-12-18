"""Validate exact evidence for the template-location successor correction.

Python 3.10+. This is an acceptance-evidence checker for the Windows-owned
successor over dbef78e2 that prepares the project home for New projects before
opening the chooser. It verifies exact git identity/ancestry, static source
effect shape, required regression-test presence, and the physical evidence
matrix requested by the owner. It does not execute Windows GUI tests.
"""

import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import re
import subprocess
import sys

TOOL = "check_template_location_successor"
SCHEMA_VERSION = 1
HEX40 = re.compile(r"^[0-9a-f]{40}$")
BASE_REVISION = "dbef78e2648715077db70e86d5e25525b2e9f67b"
BASE_TREE = "de43f42588433b22e4ded63c35d5483a8f420d6e"
REQUIRED_TEST = "open_adopts_save_target_and_saves_in_place"
REQUIRED_PHYSICAL_ROWS = {
    "welcome_new_absent_home",
    "welcome_new_existing_home",
    "welcome_new_obstructed_home_visible_failure",
    "mru_install_not_selected",
    "cancel_no_install_writes",
    "sibling_project_take_location",
    "ordinary_save_as",
    "in_place_save_regression",
}


def add(checks, code, passed, detail):
    checks.append({"code": code, "detail": detail, "status": "passed" if passed else "failed"})
    return passed


def load_json(path):
    try:
        return json.loads(path.read_text(encoding="utf-8")), None
    except (OSError, json.JSONDecodeError) as exc:
        return None, str(exc)


def git(repo, args, text=True):
    return subprocess.run(["git", *args], cwd=repo, capture_output=True, text=text, timeout=10)


def git_stdout(repo, args):
    result = git(repo, args)
    return result.stdout.strip() if result.returncode == 0 else None


def is_ancestor(repo, ancestor, descendant):
    return git(repo, ["merge-base", "--is-ancestor", ancestor, descendant]).returncode == 0


def git_file(repo, revision, path):
    result = git(repo, ["show", f"{revision}:{path}"], text=False)
    if result.returncode != 0:
        return None
    try:
        return result.stdout.decode("utf-8")
    except UnicodeDecodeError:
        return None


def function_region(source, marker):
    start = source.find(marker)
    if start < 0:
        return ""
    opening = source.find("{", start)
    if opening < 0:
        return ""
    depth = 0
    for pos in range(opening, len(source)):
        if source[pos] == "{":
            depth += 1
        elif source[pos] == "}":
            depth -= 1
            if depth == 0:
                return source[start:pos + 1]
    return source[start:]


def substantive(value):
    return isinstance(value, str) and bool(value.strip()) and "<" not in value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence", type=Path)
    parser.add_argument("--repo-root", type=Path, required=True)
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    if not args.evidence.is_file():
        print("ERROR: evidence must be a file", file=sys.stderr)
        return 2
    if not args.repo_root.is_dir():
        print("ERROR: --repo-root must be a directory", file=sys.stderr)
        return 2
    if args.json and args.json.resolve() == args.evidence.resolve():
        print("ERROR: --json must not overwrite input evidence", file=sys.stderr)
        return 2

    checks = []
    ok = True
    data, error = load_json(args.evidence)
    ok &= add(checks, "evidence-json-readable", data is not None,
              "successor evidence JSON is readable" if data is not None else f"successor evidence JSON is unreadable: {error}")
    if not isinstance(data, dict):
        data = {}

    successor = data.get("successor") if isinstance(data.get("successor"), dict) else {}
    revision = successor.get("revision")
    tree = successor.get("tree")
    revision_shape = isinstance(revision, str) and HEX40.fullmatch(revision) is not None
    tree_shape = isinstance(tree, str) and HEX40.fullmatch(tree) is not None
    ok &= add(checks, "successor-identity-shape", revision_shape and tree_shape,
              "successor carries exact lowercase full commit and tree IDs")
    ok &= add(checks, "successor-evidence-reference", substantive(successor.get("evidence")),
              "successor evidence names a substantive integrator/QA evidence reference")

    base = data.get("base") if isinstance(data.get("base"), dict) else {}
    ok &= add(checks, "retained-base-pin", base.get("revision") == BASE_REVISION and base.get("tree") == BASE_TREE,
              "evidence explicitly retains dbef78e2/de43f425 as the superseded input base pending disposition")

    if revision_shape and tree_shape:
        actual_tree = git_stdout(args.repo_root, ["rev-parse", f"{revision}^{{tree}}"])
        ok &= add(checks, "successor-tree-matches-git", actual_tree == tree,
                  "successor revision resolves in git to the declared tree")
        actual_base_tree = git_stdout(args.repo_root, ["rev-parse", f"{BASE_REVISION}^{{tree}}"])
        ok &= add(checks, "base-tree-matches-git", actual_base_tree == BASE_TREE,
                  "retained dbef78e2 base revision resolves to the expected tree")
        ancestor = actual_tree == tree and is_ancestor(args.repo_root, BASE_REVISION, revision)
        ok &= add(checks, "base-ancestor-retained", ancestor,
                  "successor is built over dbef78e2 and retains it as an ancestor")

        session = git_file(args.repo_root, revision, "experimental/rune/src/studio/session.rs")
        ok &= add(checks, "session-source-readable", session is not None,
                  "candidate successor session.rs is readable")
        if session is not None:
            lines = session.splitlines()
            test_line = next((i for i, line in enumerate(lines) if f"fn {REQUIRED_TEST}" in line), None)
            test_enabled = test_line is not None and test_line > 0 and lines[test_line - 1].strip() == "#[test]"
            ok &= add(checks, "in-place-test-retained", test_enabled,
                      f"#[test] immediately precedes {REQUIRED_TEST}")
            production_session = session.split("#[cfg(test)]", 1)[0]
            precreation_ok = "create_dir_all" in production_session and "projects_dir" in production_session
            ok &= add(checks, "new-project-home-precreation-source-effect", precreation_ok,
                      "production session source contains a project-home creation mechanism; physical rows below prove the New-only behavior and failure handling")
    else:
        ok &= add(checks, "successor-tree-matches-git", False, "successor revision/tree shape is invalid")
        ok &= add(checks, "base-tree-matches-git", False, "base tree cannot be validated without a valid successor identity")
        ok &= add(checks, "base-ancestor-retained", False, "base ancestry cannot be validated without a valid successor identity")
        ok &= add(checks, "session-source-readable", False, "successor source cannot be read without a valid revision")
        ok &= add(checks, "in-place-test-retained", False, "in-place test cannot be inspected without a valid revision")
        ok &= add(checks, "new-project-home-precreation-source-effect", False, "precreation effect cannot be inspected without a valid revision")

    physical = data.get("physical_matrix") if isinstance(data.get("physical_matrix"), dict) else {}
    missing = sorted(REQUIRED_PHYSICAL_ROWS - set(physical))
    row_shape = not missing
    for key in REQUIRED_PHYSICAL_ROWS & set(physical):
        row = physical.get(key)
        if not isinstance(row, dict) or row.get("status") != "passed" or not substantive(row.get("evidence")):
            row_shape = False
    ok &= add(checks, "physical-matrix-complete", row_shape,
              "all requested Welcome/Ctrl+N, absent/existing/obstructed home, install-MRU, cancel/no-write, sibling media, Save As and in-place rows pass with substantive evidence"
              if row_shape else "missing or incomplete physical rows: " + (", ".join(missing) if missing else "one or more rows are not passed/substantive"))

    effects = data.get("source_effects") if isinstance(data.get("source_effects"), dict) else {}
    effect_shape = all(substantive(effects.get(key)) for key in ("project_home_precreation", "failure_visible", "save_as_rules_preserved"))
    ok &= add(checks, "source-effect-evidence-shape", effect_shape,
              "evidence explicitly accounts for project-home precreation, visible failure behavior and preserved Save As directory rules")

    report = {
        "schema_version": SCHEMA_VERSION,
        "tool": TOOL,
        "generated_utc": datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z"),
        "evidence": str(args.evidence),
        "checks": checks,
        "passed_count": sum(1 for row in checks if row["status"] == "passed"),
        "failed_count": sum(1 for row in checks if row["status"] == "failed"),
        "ok": ok,
    }
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    for row in checks:
        print(("PASS" if row["status"] == "passed" else "FAIL") + f" {row['code']}: {row['detail']}")
    print(f"{'ok' if ok else 'failed'}: {report['passed_count']} passed, {report['failed_count']} failed")
    print("NOTE: this validates successor evidence and static source shape only; it does not execute Windows GUI tests")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
