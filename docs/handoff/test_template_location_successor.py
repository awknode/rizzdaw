"""Fixture tests for check_template_location_successor.py (Python 3.10+)."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

SCRIPT = Path(__file__).resolve().parent / "check_template_location_successor.py"
REPO = Path(__file__).resolve().parents[2]
BASE = "dbef78e2648715077db70e86d5e25525b2e9f67b"
BASE_TREE = "de43f42588433b22e4ded63c35d5483a8f420d6e"
ROWS = (
    "welcome_new_absent_home",
    "welcome_new_existing_home",
    "welcome_new_obstructed_home_visible_failure",
    "mru_install_not_selected",
    "cancel_no_install_writes",
    "sibling_project_take_location",
    "ordinary_save_as",
    "in_place_save_regression",
)


def git(repo, *args):
    return subprocess.run(["git", *args], cwd=repo, capture_output=True, text=True, check=True)


def make_successor(tmp):
    worktree = tmp / "wt"
    subprocess.run(["git", "worktree", "add", "--detach", str(worktree), BASE], cwd=REPO,
                   capture_output=True, text=True, check=True)
    path = worktree / "experimental/rune/src/studio/session.rs"
    source = path.read_text(encoding="utf-8")
    marker = "pub fn save_dialog(s: &mut Studio, tx: &mut Tx, new: bool) {\n    super::link::before_chooser(s);"
    replacement = marker + """
    if new {
        if let Err(error) = std::fs::create_dir_all(crate::projects_dir()) {
            s.notice = format!("Could not prepare project home: {error}");
            return;
        }
    }"""
    if marker not in source:
        raise AssertionError("save_dialog marker missing")
    path.write_text(source.replace(marker, replacement, 1), encoding="utf-8")
    git(worktree, "add", "experimental/rune/src/studio/session.rs")
    git(worktree, "commit", "-m", "fixture successor")
    revision = git(worktree, "rev-parse", "HEAD").stdout.strip()
    tree = git(worktree, "rev-parse", "HEAD^{tree}").stdout.strip()
    return worktree, revision, tree


def evidence(revision, tree):
    return {
        "schema_version": 1,
        "successor": {"revision": revision, "tree": tree, "evidence": "Windows integrator physical evidence log"},
        "base": {"revision": BASE, "tree": BASE_TREE},
        "source_effects": {
            "project_home_precreation": "New-project path prepares project home before chooser",
            "failure_visible": "obstructed home is surfaced visibly rather than silently using install/MRU",
            "save_as_rules_preserved": "ordinary Save As directory rules unchanged",
        },
        "physical_matrix": {key: {"status": "passed", "evidence": f"physical evidence for {key}"} for key in ROWS},
    }


def run(data, tmp, name):
    src = tmp / f"{name}.json"
    out = tmp / f"{name}-result.json"
    src.write_text(json.dumps(data), encoding="utf-8")
    result = subprocess.run([sys.executable, "-B", str(SCRIPT), str(src), "--repo-root", str(REPO), "--json", str(out)],
                            capture_output=True, text=True)
    report = json.loads(out.read_text(encoding="utf-8")) if out.exists() else {}
    return result, report


def expect(name, condition, detail):
    if not condition:
        raise AssertionError(f"{name}: {detail}")
    print(f"PASS {name}")


def main():
    tmp = Path(tempfile.mkdtemp(prefix="template-successor-fixtures-"))
    worktree = None
    try:
        worktree, revision, tree = make_successor(tmp)
        valid = evidence(revision, tree)
        result, report = run(valid, tmp, "valid")
        expect("valid-successor-evidence", result.returncode == 0 and report.get("ok"), result.stdout + result.stderr)

        invalid = evidence(revision, tree)
        invalid["physical_matrix"].pop("cancel_no_install_writes")
        result, report = run(invalid, tmp, "missing-cancel-row")
        failed = {row["code"] for row in report.get("checks", []) if row["status"] == "failed"}
        expect("missing-cancel-row-rejected", result.returncode == 1 and "physical-matrix-complete" in failed, result.stdout + result.stderr)

        invalid = evidence(revision, tree)
        invalid["physical_matrix"]["welcome_new_obstructed_home_visible_failure"]["status"] = "not_run"
        result, report = run(invalid, tmp, "unrun-obstructed-row")
        failed = {row["code"] for row in report.get("checks", []) if row["status"] == "failed"}
        expect("unrun-obstructed-row-rejected", result.returncode == 1 and "physical-matrix-complete" in failed, result.stdout + result.stderr)

        invalid = evidence(BASE, BASE_TREE)
        result, report = run(invalid, tmp, "base-as-successor")
        failed = {row["code"] for row in report.get("checks", []) if row["status"] == "failed"}
        expect("uncorrected-base-rejected", result.returncode == 1 and "new-project-home-precreation-source-effect" in failed, result.stdout + result.stderr)

        invalid = evidence(revision, tree)
        invalid["base"]["revision"] = "7fa3a32ea377890267934d8a916f73958790ff7b"
        result, report = run(invalid, tmp, "wrong-base-pin")
        failed = {row["code"] for row in report.get("checks", []) if row["status"] == "failed"}
        expect("wrong-base-pin-rejected", result.returncode == 1 and "retained-base-pin" in failed, result.stdout + result.stderr)
    finally:
        if worktree is not None:
            subprocess.run(["git", "worktree", "remove", "--force", str(worktree)], cwd=REPO,
                           capture_output=True, text=True)
        shutil.rmtree(tmp, ignore_errors=True)
    print("template-location-successor fixtures: 5 passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
