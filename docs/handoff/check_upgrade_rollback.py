#!/usr/bin/env python3
"""Verify cross-version project upgrade and safe-rollback behavior.

Usage:
  py -3 -B docs/handoff/check_upgrade_rollback.py OLD_CLI NEW_CLI PROJECT WORKDIR --json REPORT.json

The checker copies the project directory into an empty work directory, uses the
new CLI to write a recipe-updated sibling project, validates and compares that
project with both CLIs, then uses the old CLI to write a rollback sibling and
validates/compares it with both CLIs. The default recipe is a same-value master
volume rewrite, proving cross-version save/load/format compatibility without
changing user audio; --upgrade-recipe can supply a release-specific recipe when
a stronger write path is required. The checker executes packaged binaries and
is therefore opt-in release evidence, normally run on Windows with exact
artifact CLIs. Python 3.10+ is sufficient.
"""

import argparse
import hashlib
import json
import shutil
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path


def utcnow():
    return datetime.now(timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z")


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def inside(path, root):
    try:
        path.relative_to(root)
        return True
    except ValueError:
        return False


class StepFailure(Exception):
    def __init__(self, check):
        super().__init__(check.get("error") or f"step failed: {check['name']}")
        self.check = check


def run_step(name, command, output_dir, timeout):
    step_dir = output_dir / "steps" / name
    step_dir.mkdir(parents=True, exist_ok=False)
    rendered = [str(part) for part in command]
    write_json(step_dir / "command.json", {"argv": rendered, "cwd": str(Path.cwd())})
    try:
        result = subprocess.run(rendered, capture_output=True, timeout=timeout)
        exit_code = result.returncode
        stdout = result.stdout
        stderr = result.stderr
        error = None
    except (OSError, subprocess.TimeoutExpired) as exc:
        exit_code = None
        stdout = getattr(exc, "stdout", None) or b""
        stderr = getattr(exc, "stderr", None) or b""
        error = str(exc)
    (step_dir / "stdout.log").write_bytes(stdout)
    (step_dir / "stderr.log").write_bytes(stderr)
    check = {
        "name": name,
        "status": "passed" if exit_code == 0 and error is None else "failed",
        "exit_code": exit_code,
        "stdout_sha256": hashlib.sha256(stdout).hexdigest(),
        "stderr_sha256": hashlib.sha256(stderr).hexdigest(),
        "log_dir": str(step_dir),
    }
    if error is not None:
        check["error"] = error
    elif exit_code != 0:
        check["error"] = f"exit {exit_code}"
    if check["status"] == "failed":
        raise StepFailure(check)
    return check, stdout


def record_step(name, status, output_dir, detail=None):
    check = {"name": name, "status": status}
    if detail:
        check["error"] = detail
    if status == "failed":
        step_dir = output_dir / "steps" / name
        step_dir.mkdir(parents=True, exist_ok=True)
        write_json(step_dir / "result.json", check)
    return check


def parse_info(name, stdout, output_dir):
    try:
        return json.loads(stdout.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise StepFailure(record_step(name + "-parse", "failed", output_dir, f"info stdout is not JSON: {exc}"))


def master_volume(info):
    try:
        return info["master"]["volume_db"]
    except (KeyError, TypeError):
        return 0


def write_recipe(path, volume_db):
    recipe = {"version": 1, "actions": [{"op": "master", "volume_db": volume_db}]}
    path.write_text(json.dumps(recipe, separators=(",", ":")) + "\n", encoding="utf-8")


def compare_info(name, old_info, new_info, output_dir):
    if old_info != new_info:
        detail = {"old": old_info, "new": new_info}
        step_dir = output_dir / "steps" / name
        step_dir.mkdir(parents=True, exist_ok=True)
        write_json(step_dir / "diff-inputs.json", detail)
        raise StepFailure(record_step(name, "failed", output_dir, "old/new CLI info JSON differs"))
    return record_step(name, "passed", output_dir)


def validate_inputs(args):
    old_cli = args.old_cli.resolve()
    new_cli = args.new_cli.resolve()
    project = args.project.resolve()
    workdir = args.workdir.resolve()
    if not old_cli.is_file():
        raise ValueError(f"old CLI is not a file: {old_cli}")
    if not new_cli.is_file():
        raise ValueError(f"new CLI is not a file: {new_cli}")
    if not project.is_file():
        raise ValueError(f"project is not a file: {project}")
    if not (project.name.endswith(".rizz") or project.name.endswith(".rizz.json")):
        raise ValueError("project must be a .rizz or .rizz.json file")
    if args.upgrade_recipe and not args.upgrade_recipe.is_file():
        raise ValueError(f"--upgrade-recipe is not a file: {args.upgrade_recipe}")
    if inside(workdir, project.parent):
        raise ValueError("WORKDIR must be outside the source project directory")
    workdir.mkdir(parents=True, exist_ok=True)
    if any(workdir.iterdir()):
        raise ValueError(f"WORKDIR must be empty: {workdir}")
    if args.json:
        report = args.json.resolve()
        if report in {old_cli, new_cli, project} or inside(report, project.parent):
            raise ValueError("--json must not overwrite the input project, its source directory, or either CLI")
    if args.timeout <= 0:
        raise ValueError("--timeout must be positive")
    return old_cli, new_cli, project, workdir


def verify(args):
    old_cli, new_cli, project, workdir = validate_inputs(args)
    checks = []
    try:
        input_root = workdir / "input"
        shutil.copytree(project.parent, input_root, symlinks=True)
        source = input_root / project.name
        if not source.is_file():
            raise ValueError(f"copied project is missing: {source}")
        recipe = workdir / "master-volume-recipe.json"
        upgraded = "upgrade-new-write.rizz"
        rollback = "rollback-old-write.rizz"

        source_hash_before = sha256_file(source)
        check, _ = run_step("old-validate-source", [old_cli, "validate", source], workdir, args.timeout)
        checks.append(check)
        check, _ = run_step("new-validate-source", [new_cli, "validate", source], workdir, args.timeout)
        checks.append(check)

        check, stdout = run_step("old-info-source", [old_cli, "info", source], workdir, args.timeout)
        checks.append(check)
        old_source_info = parse_info("old-info-source", stdout, workdir)
        check, stdout = run_step("new-info-source", [new_cli, "info", source], workdir, args.timeout)
        checks.append(check)
        new_source_info = parse_info("new-info-source", stdout, workdir)
        checks.append(compare_info("source-info-consistency", old_source_info, new_source_info, workdir))

        write_recipe(recipe, master_volume(new_source_info))
        upgrade_recipe = args.upgrade_recipe.resolve() if args.upgrade_recipe else recipe
        check, _ = run_step("new-apply-upgrade", [new_cli, "apply", source, upgrade_recipe, source.parent / upgraded], workdir, args.timeout)
        checks.append(check)
        upgraded_path = source.parent / upgraded
        if not upgraded_path.is_file():
            raise StepFailure(record_step("new-apply-output", "failed", workdir, "new CLI did not create upgrade-new-write.rizz"))
        checks.append(record_step("new-apply-output", "passed", workdir))
        if sha256_file(source) != source_hash_before:
            raise StepFailure(record_step("source-not-mutated", "failed", workdir, "source project hash changed during new-cli apply"))
        checks.append(record_step("source-not-mutated", "passed", workdir))

        check, _ = run_step("new-validate-upgraded", [new_cli, "validate", upgraded_path], workdir, args.timeout)
        checks.append(check)
        check, _ = run_step("old-validate-upgraded", [old_cli, "validate", upgraded_path], workdir, args.timeout)
        checks.append(check)
        check, stdout = run_step("old-info-upgraded", [old_cli, "info", upgraded_path], workdir, args.timeout)
        checks.append(check)
        old_upgraded_info = parse_info("old-info-upgraded", stdout, workdir)
        check, stdout = run_step("new-info-upgraded", [new_cli, "info", upgraded_path], workdir, args.timeout)
        checks.append(check)
        new_upgraded_info = parse_info("new-info-upgraded", stdout, workdir)
        checks.append(compare_info("upgraded-info-consistency", old_upgraded_info, new_upgraded_info, workdir))

        write_recipe(recipe, master_volume(old_upgraded_info))
        check, _ = run_step("old-apply-rollback", [old_cli, "apply", upgraded_path, recipe, upgraded_path.parent / rollback], workdir, args.timeout)
        checks.append(check)
        rollback_path = source.parent / rollback
        if not rollback_path.is_file():
            raise StepFailure(record_step("old-rollback-output", "failed", workdir, "old CLI did not create rollback-old-write.rizz"))
        checks.append(record_step("old-rollback-output", "passed", workdir))
        check, _ = run_step("old-validate-rollback", [old_cli, "validate", rollback_path], workdir, args.timeout)
        checks.append(check)
        check, _ = run_step("new-validate-rollback", [new_cli, "validate", rollback_path], workdir, args.timeout)
        checks.append(check)
        check, stdout = run_step("old-info-rollback", [old_cli, "info", rollback_path], workdir, args.timeout)
        checks.append(check)
        old_rollback_info = parse_info("old-info-rollback", stdout, workdir)
        check, stdout = run_step("new-info-rollback", [new_cli, "info", rollback_path], workdir, args.timeout)
        checks.append(check)
        new_rollback_info = parse_info("new-info-rollback", stdout, workdir)
        checks.append(compare_info("rollback-info-consistency", old_rollback_info, new_rollback_info, workdir))
    except StepFailure as exc:
        checks.append(exc.check)
    except (OSError, ValueError, shutil.Error) as exc:
        checks.append(record_step("setup", "failed", workdir, str(exc)))

    failed = [check for check in checks if check["status"] == "failed"]
    passed = [check for check in checks if check["status"] == "passed"]
    report = {
        "schema_version": 1,
        "tool": "check_upgrade_rollback",
        "generated_utc": utcnow(),
        "ok": not failed and len(passed) == 20,
        "old_cli": str(old_cli),
        "new_cli": str(new_cli),
        "project": str(project),
        "workdir": str(workdir),
        "passed_count": len(passed),
        "failed_count": len(failed),
        "expected_passed_count": 20,
        "checks": checks,
        "boundary": "project-format upgrade/rollback evidence only; installer, shell integration, GUI recovery dialogs, hardware and user-data migration are outside this checker",
    }
    if args.json:
        write_json(args.json, report)
    else:
        write_json(workdir / "upgrade-rollback.json", report)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("old_cli", type=Path)
    parser.add_argument("new_cli", type=Path)
    parser.add_argument("project", type=Path)
    parser.add_argument("workdir", type=Path)
    parser.add_argument("--json", type=Path)
    parser.add_argument("--upgrade-recipe", type=Path)
    parser.add_argument("--timeout", type=float, default=120.0)
    args = parser.parse_args()
    try:
        report = verify(args)
    except (OSError, ValueError) as exc:
        print(f"FAIL: {exc}", file=sys.stderr)
        return 2
    print(
        f"check_upgrade_rollback: {'passed' if report['ok'] else 'failed'} "
        f"({report['passed_count']} passed, {report['failed_count']} failed)"
    )
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
