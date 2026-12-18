"""Statically verify release-critical source effects in a combined 0.9.1 composition.

Python 3.10+. This complements check_composition_manifest.py: the manifest
records integrator evidence, while this checker independently inspects the
candidate git tree for the input pins and release-critical path effects that
must not be lost by merge or cherry-pick mistakes.
"""

import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

TOOL = "check_composition_source"
HEX40 = re.compile(r"^[0-9a-f]{40}$")
EXPECTED_INPUTS = {
    "rc3-base": "ade891149c697030cdfde09803f814e01df3aea9",
    "rc4-notices": "5d9d135c8208e25f34d82620c402f4c2a929adff",
    "usability-input": "",
    "audio-default": "3e601ccdd32655072dbadeec56d13bb061024ccd",
    "template-location": "7fa3a32ea377890267934d8a916f73958790ff7b",
    "ui-zoom": "cd13478def4e20f13527809556d20b49c7e7984e",
}
REQUIRED_TEST = "open_adopts_save_target_and_saves_in_place"


def add(checks, code, passed, detail):
    checks.append({"code": code, "detail": detail, "status": "passed" if passed else "failed"})
    return passed


def git(repo, args, text=True):
    result = subprocess.run(["git", *args], cwd=repo, capture_output=True, text=text, timeout=10)
    return result


def git_stdout(repo, args):
    result = git(repo, args)
    return result.stdout.strip() if result.returncode == 0 else None


def git_file(repo, revision, path):
    result = git(repo, ["show", f"{revision}:{path}"], text=False)
    if result.returncode != 0:
        return None
    try:
        return result.stdout.decode("utf-8")
    except UnicodeDecodeError:
        return None


def method_region(source, marker):
    start = source.find(marker)
    if start < 0:
        return ""
    end = source.find("\n    }\n", start)
    return source[start:] if end < 0 else source[start:end + len("\n    }\n")]


def opens_selected_checkpoint(content):
    if content is None:
        return False
    if re.search(r"Transition::Open\s*\([^)]*(?:\.checkpoint|recent_candidate)", content, re.DOTALL):
        return True
    bindings = re.findall(
        r"(?:let\s+(?:mut\s+)?|if\s+let\s+Some\(\s*)([A-Za-z_][A-Za-z0-9_]*)\s*\)?\s*=\s*([^;]+?)(?:;|\{)",
        content,
        re.DOTALL,
    )
    direct_checkpoint_indices = {
        index for index, (name, rhs) in enumerate(bindings)
        if "recent_candidate" in rhs or ".checkpoint" in rhs
    }

    def simple_checkpoint_alias(rhs, name):
        compact = re.sub(r"\s+", "", rhs).removesuffix("?")
        return compact in {
            name,
            name + ".clone()",
            name + ".as_ref()",
            name + ".to_path_buf()",
            "Some(" + name + ")",
        }

    trusted_checkpoint_indices = set(direct_checkpoint_indices)
    changed = True
    while changed:
        changed = False
        for index, (name, rhs) in enumerate(bindings):
            prior_sources = {
                bindings[source_index][0]
                for source_index in trusted_checkpoint_indices
                if source_index < index
            }
            if index not in trusted_checkpoint_indices and any(
                simple_checkpoint_alias(rhs, source) for source in prior_sources
            ):
                trusted_checkpoint_indices.add(index)
                changed = True
    trusted_checkpoint_vars = {bindings[index][0] for index in trusted_checkpoint_indices}
    untrusted_names = {
        name for index, (name, _) in enumerate(bindings)
        if index not in trusted_checkpoint_indices
    }
    trusted_checkpoint_vars -= untrusted_names
    return any(
        re.search(r"Transition::Open\s*\([^)]*\b" + re.escape(name) + r"\b", content, re.DOTALL)
        for name in trusted_checkpoint_vars
    )


def is_ancestor(repo, ancestor, descendant):
    return git(repo, ["merge-base", "--is-ancestor", ancestor, descendant]).returncode == 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo-root", type=Path, required=True)
    parser.add_argument("--candidate-revision", required=True)
    parser.add_argument("--expected-usability-input", required=True)
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    if not args.repo_root.is_dir():
        print("ERROR: --repo-root must be a directory", file=sys.stderr)
        return 2
    candidate = args.candidate_revision.lower()
    expected_usability = args.expected_usability_input.lower()
    if not HEX40.fullmatch(candidate) or not HEX40.fullmatch(expected_usability):
        print("ERROR: candidate and usability successor input revisions must be full lowercase hexadecimal commits", file=sys.stderr)
        return 2

    checks = []
    ok = True
    tree = git_stdout(args.repo_root, ["rev-parse", f"{candidate}^{{tree}}"])
    ok &= add(checks, "candidate-revision-readable", tree is not None,
              f"candidate revision resolves to tree {tree}" if tree else "candidate revision does not resolve in repo")

    inputs = dict(EXPECTED_INPUTS)
    inputs["usability-input"] = expected_usability
    for ident, revision in inputs.items():
        present = git_stdout(args.repo_root, ["rev-parse", f"{revision}^{{commit}}"]) is not None
        ancestor = present and tree is not None and is_ancestor(args.repo_root, revision, candidate)
        relation = "ancestor" if ancestor else "non-ancestor/cherry-picked"
        ok &= add(checks, f"input-tip-readable-{ident}", present,
                  f"{ident} input {revision} is readable ({relation}); path effects below prove inclusion" if present else f"{ident} input {revision} is missing")

    package = git_file(args.repo_root, candidate, "scripts/package.ps1")
    readme_template = git_file(args.repo_root, candidate, "scripts/package-readme.md")
    ok &= add(checks, "readme-script-present", package is not None and readme_template is not None,
              "README generation script and template are present")
    if package is not None and readme_template is not None:
        branch_free = "@BRANCH@" not in package and "@BRANCH@" not in readme_template and "--abbrev-ref" not in package
        ok &= add(checks, "readme-branch-independent", branch_free,
                  "README provenance does not render checkout-local branch state")
        commit_date = git_stdout(args.repo_root, ["show", "-s", "--format=%cI", candidate])
        if tree and commit_date:
            rendered = (readme_template.replace("@REVISION@", candidate).replace("@TREE@", tree)
                        .replace("@DATE@", commit_date).replace("@VARIANT@", "release"))
            payload = rendered.encode("utf-8")
            digest = hashlib.sha256(payload).hexdigest()
            reproducible = "@BRANCH@" not in rendered and not re.search(r"@[A-Z]+@", rendered)
            ok &= add(checks, "readme-lf-model-render", reproducible,
                      f"LF README model renders without placeholders: {len(payload)} bytes sha256 {digest}")

    session = git_file(args.repo_root, candidate, "experimental/rune/src/studio/session.rs")
    studio = git_file(args.repo_root, candidate, "experimental/rune/src/bin/studio.rs")
    audio = git_file(args.repo_root, candidate, "experimental/rune/src/controller/audio.rs")
    score = git_file(args.repo_root, candidate, "experimental/rune/src/studio/score.rs")
    layout = git_file(args.repo_root, candidate, "experimental/rune/src/studio/layout.rs")
    menus = git_file(args.repo_root, candidate, "experimental/rune/src/studio/menus.rs")
    mixer = git_file(args.repo_root, candidate, "experimental/rune/src/bin/mixer.rs")
    welcome = git_file(args.repo_root, candidate, "experimental/rune/src/studio/welcome.rs")
    controller_recovery = git_file(args.repo_root, candidate, "experimental/rune/src/controller/recovery.rs")
    for name, content in (("session", session), ("studio", studio), ("audio", audio), ("score", score), ("layout", layout), ("menus", menus), ("mixer", mixer), ("welcome", welcome)):
        ok &= add(checks, f"source-file-{name}", content is not None, f"{name} source file is readable at candidate")

    if session is not None:
        lines = session.splitlines()
        test_line = next((i for i, line in enumerate(lines) if f"fn {REQUIRED_TEST}" in line), None)
        test_enabled = test_line is not None and test_line > 0 and lines[test_line - 1].strip() == "#[test]"
        ok &= add(checks, "template-in-place-save-test-enabled", test_enabled,
                  f"#[test] immediately precedes {REQUIRED_TEST}")
        production_session = session.split("#[cfg(test)]", 1)[0]
        production_lines = production_session.splitlines()
        recents_sites = sum(
            1 for index, line in enumerate(production_lines)
            if "save_as_verified(&path)" in line
            and any("recents.record(&path)" in following for following in production_lines[index:index + 10])
        )
        ok &= add(checks, "save-as-recents-effects", recents_sites >= 2,
                  f"session records recents in {recents_sites} verified Save As success paths")
        ok &= add(checks, "template-location-dialog-effect", "fn dialog_directory(new: bool" in session,
                  "template-location dialog directory correction is present")
    if studio is not None:
        ok &= add(checks, "usability-recovery-invalidation-effect", 'invalidate_memos_by_prefix("welcome-screen")' in studio,
                  "Usability recovery scan invalidates the memoized welcome screen")
    if welcome is not None:
        scan_region = method_region(welcome, "pub fn scan_recovery")
        legacy_scan = '.contains(".rune_")' in scan_region and '.ends_with(".rizz")' in scan_region
        legacy_selection = ".or(scanned)" in welcome or ("w.recovery" in welcome and "welcome-recover" in welcome)
        recency_metadata = "modified()" in scan_region or "mtime" in scan_region.lower()
        lowered_scan = scan_region.lower()
        direct_newest = recency_metadata and re.search(
            r"(?:mtime|modified|time|timestamp)[^;\n]{0,80}>\s*(?:newest|latest|best)"
            r"|(?:newest|latest|best)[^;\n]{0,80}<\s*(?:mtime|modified|time|timestamp)",
            lowered_scan,
        ) is not None
        legacy_ordering = direct_newest or any(token in scan_region for token in ("sort_by", "sort_unstable", "max_by"))
        controller_parser = (controller_recovery is not None
                             and all(token in controller_recovery for token in (
                                 "fn checkpoint_parts", "pub fn recent_offers", "newest_edit",
                                 "sort_unstable_by", "read_preserving", "modified", "generation")))
        uses_controller_selector = controller_parser and any(
            content is not None and ("recent_offers" in content or "recent_candidate" in content)
            for content in (welcome, studio)
        )
        integrated_flow = uses_controller_selector and any(
            opens_selected_checkpoint(content) for content in (welcome, studio)
        )
        scan_effect = legacy_scan or integrated_flow
        ordering_effect = (integrated_flow or (legacy_scan and recency_metadata and legacy_ordering))
        selection_effect = integrated_flow or legacy_selection
        ok &= add(checks, "usability-cross-project-recovery-scan", scan_effect,
                  "cross-project recovery discovery is present either through the integrated controller selector or a welcome-side scan")
        ok &= add(checks, "usability-cross-project-recovery-selection", selection_effect,
                  "the recovery surface uses the integrated selected-path flow or consumes scanned cross-project checkpoints")
        ok &= add(checks, "usability-checkpoint-recency-ordering-mechanism", scan_effect and ordering_effect,
                  "checkpoint discovery uses verified parsing plus generation/mtime ordering in the integrated controller flow, or explicit recency ordering in a welcome-side implementation, rather than directory enumeration; runtime QA remains authoritative for newest/intended selection")
    if audio is not None and score is not None and mixer is not None:
        audio_effect = "fn start_recovering" in audio and "Audio::start_recovering" in audio
        null_guard = all('RIZZ_AUDIO' in content and 'cfg!(test)' in content for content in (score, mixer))
        ok &= add(checks, "audio-default-effects", audio_effect and null_guard,
                  "silent-boot audio fallback and hermetic RIZZ_AUDIO guard effects are present in Studio and mixer entry points")
    if layout is not None and studio is not None:
        zoom_effect = "pub ui_zoom" in layout and "cx.zoom(s.ui_zoom)" in studio
        ok &= add(checks, "ui-zoom-effects", zoom_effect,
                  "UI zoom layout persistence and application effects are present")
    if menus is not None:
        ok &= add(checks, "collect-save-menu-effect", "collect-save" in menus,
                  "Collect and save menu registration is present")

    report = {
        "schema_version": 1,
        "tool": TOOL,
        "generated_utc": datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z"),
        "candidate_revision": candidate,
        "candidate_tree": tree,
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
    print(f"composition-source: {report['passed_count']} passed, {report['failed_count']} failed")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
