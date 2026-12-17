"""Generate a dependency/license inventory for the RizzDAW release binaries.

Python 3.10+. The inventory is derived from `cargo metadata --locked` and
`Cargo.lock`; license policy enforcement remains the existing cargo-deny gate.
"""

import argparse
from collections import Counter, deque
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import subprocess
import sys


ROOT_PACKAGES = ("rizzdaw", "rizzdaw-cli")
TARGET_TRIPLES = (
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
    "aarch64-apple-darwin",
)
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"
UNKNOWN = None


def target_facts(triple):
    arch, vendor, os_env = triple.split("-", 2)
    parts = os_env.split("-")
    os_name = parts[0]
    env = parts[1] if len(parts) > 1 else ""
    if os_name == "darwin":
        os_name = "macos"
    windows = os_name == "windows"
    unix = not windows
    family = "windows" if windows else "unix"
    return {
        "target_arch": arch,
        "target_vendor": vendor,
        "target_os": os_name,
        "target_env": env,
        "target_abi": "",
        "target_endian": "little",
        "target_pointer_width": "64",
        "target_family": family,
        "target_has_atomic": {"64", "ptr"},
        "windows": windows,
        "unix": unix,
    }


def cfg_tokens(expression):
    tokens = []
    index = 0
    while index < len(expression):
        if expression[index].isspace():
            index += 1
        elif expression[index] in "(),=":
            tokens.append(expression[index])
            index += 1
        elif expression[index] == '"':
            end = expression.find('"', index + 1)
            if end < 0:
                raise ValueError("unterminated cfg string")
            tokens.append(expression[index:end + 1])
            index = end + 1
        else:
            end = index + 1
            while end < len(expression) and (expression[end].isalnum() or expression[end] in "_-"):
                end += 1
            tokens.append(expression[index:end])
            index = end
    return tokens


class CfgParser:
    def __init__(self, expression):
        self.tokens = cfg_tokens(expression)
        self.index = 0

    def take(self, expected=None):
        if self.index >= len(self.tokens):
            raise ValueError("unexpected end of cfg expression")
        token = self.tokens[self.index]
        if expected is not None and token != expected:
            raise ValueError(f"expected {expected!r}, got {token!r}")
        self.index += 1
        return token

    def parse(self):
        result = self.expr()
        if self.index != len(self.tokens):
            raise ValueError("trailing cfg tokens")
        return result

    def expr(self):
        token = self.take()
        if token in {"all", "any", "not"}:
            self.take("(")
            values = []
            if self.tokens[self.index] != ")":
                while True:
                    values.append(self.expr())
                    if self.tokens[self.index] != ",":
                        break
                    self.take(",")
            self.take(")")
            return (token, values)
        if self.index < len(self.tokens) and self.tokens[self.index] == "=":
            self.take("=")
            value = self.take()
            return ("atom", (token, value.strip('"')))
        return ("atom", (token, None))


def tri_not(value):
    return UNKNOWN if value is UNKNOWN else not value


def tri_all(values):
    if any(value is False for value in values):
        return False
    if any(value is UNKNOWN for value in values):
        return UNKNOWN
    return True


def tri_any(values):
    if any(value is True for value in values):
        return True
    if any(value is UNKNOWN for value in values):
        return UNKNOWN
    return False


def eval_cfg_tree(tree, facts):
    kind, value = tree
    if kind == "all":
        return tri_all([eval_cfg_tree(item, facts) for item in value])
    if kind == "any":
        return tri_any([eval_cfg_tree(item, facts) for item in value])
    if kind == "not":
        return tri_not(eval_cfg_tree(value[0], facts))
    key, expected = value
    if key in {"windows", "unix"} and expected is None:
        return facts[key]
    if expected is None or key not in facts:
        return UNKNOWN
    actual = facts[key]
    if isinstance(actual, set):
        return expected in actual
    return actual == expected


def cfg_matches_target(target_expression, triple):
    if target_expression is None:
        return True
    if not target_expression.startswith("cfg("):
        return target_expression == triple
    try:
        tree = CfgParser(target_expression[4:-1]).parse()
    except ValueError:
        return True
    return eval_cfg_tree(tree, target_facts(triple)) is not False


def cfg_matches_any_target(target_expression, targets):
    return any(cfg_matches_target(target_expression, triple) for triple in targets)


def sha256_file(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        while True:
            block = stream.read(1024 * 1024)
            if not block:
                break
            digest.update(block)
    return digest.hexdigest()


def toml_string(value):
    value = value.strip()
    try:
        parsed = json.loads(value)
    except ValueError:
        return None
    return parsed if isinstance(parsed, str) else None


def load_lock_checksums(path):
    """Parse the stable string fields of Cargo.lock [[package]] entries."""
    entries = []
    current = None
    for line in path.read_text(encoding="utf-8").splitlines():
        stripped = line.strip()
        if stripped == "[[package]]":
            if current is not None:
                entries.append(current)
            current = {}
            continue
        if current is None or not stripped or stripped.startswith("#"):
            continue
        if stripped.startswith("["):
            continue
        key, separator, value = stripped.partition("=")
        if not separator:
            continue
        key = key.strip()
        if key in {"name", "version", "source", "checksum"}:
            parsed = toml_string(value)
            if parsed is not None:
                current[key] = parsed
    if current is not None:
        entries.append(current)

    checksums = {}
    duplicates = []
    for entry in entries:
        key = (entry.get("name"), entry.get("version"), entry.get("source"))
        if key in checksums:
            duplicates.append(key)
        checksums[key] = entry.get("checksum")
    return checksums, duplicates


def cargo_metadata(root):
    command = ["cargo", "metadata", "--locked", "--format-version", "1"]
    result = subprocess.run(command, cwd=root, text=True, capture_output=True)
    if result.returncode:
        raise ValueError("cargo metadata failed: " + result.stderr.strip())
    return json.loads(result.stdout)


def cargo_version(root):
    result = subprocess.run(["cargo", "--version"], cwd=root, text=True, capture_output=True)
    return result.stdout.strip() if result.returncode == 0 else None


def dependency_scopes(metadata, root_names, include_dev=False, targets=TARGET_TRIPLES):
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    workspace = set(metadata["workspace_members"])
    roots = sorted(
        package_id for package_id in workspace
        if packages[package_id]["name"] in root_names
    )
    missing = sorted(set(root_names) - {packages[package_id]["name"] for package_id in roots})
    if missing:
        raise ValueError("workspace root packages not found: " + ", ".join(missing))

    scopes = {package_id: {"root"} for package_id in roots}
    queue = deque((package_id, "root") for package_id in roots)
    while queue:
        package_id, current_scope = queue.popleft()
        node = nodes.get(package_id)
        if node is None:
            continue
        for dep in node.get("deps", []):
            edge_scopes = set()
            for dep_kind in dep.get("dep_kinds", []):
                if not cfg_matches_any_target(dep_kind.get("target"), targets):
                    continue
                kind = dep_kind.get("kind")
                if kind is None:
                    edge_scopes.add("runtime")
                elif kind == "build":
                    edge_scopes.add("build")
                elif kind == "dev" and include_dev:
                    edge_scopes.add("dev")
            for edge_scope in edge_scopes:
                if current_scope in {"build", "dev"} or edge_scope in {"build", "dev"}:
                    child_scope = "dev" if current_scope == "dev" or edge_scope == "dev" else "build"
                else:
                    child_scope = "runtime"
                child_scopes = scopes.setdefault(dep["pkg"], set())
                if child_scope not in child_scopes:
                    child_scopes.add(child_scope)
                    queue.append((dep["pkg"], child_scope))
    return packages, workspace, roots, scopes


def source_kind(package, workspace):
    if package["id"] in workspace:
        return "workspace"
    source = package.get("source")
    if source is None:
        return "path"
    if source.startswith("registry+"):
        return "registry"
    if source.startswith("git+"):
        return "git"
    return "other"


def relative_package_path(package, root):
    manifest = package.get("manifest_path")
    if not manifest:
        return None
    try:
        path = Path(manifest).resolve().parent
        return path.relative_to(root.resolve()).as_posix()
    except (OSError, ValueError):
        return None


def build_inventory(root, root_names=ROOT_PACKAGES, include_dev=False):
    root = root.resolve()
    metadata = cargo_metadata(root)
    packages, workspace, roots, scopes = dependency_scopes(metadata, root_names, include_dev)
    checksums, duplicate_lock_entries = load_lock_checksums(root / "Cargo.lock")

    findings = []
    rows = []
    for package_id in sorted(scopes, key=lambda item: (packages[item]["name"], packages[item]["version"], item)):
        package = packages[package_id]
        kind = source_kind(package, workspace)
        source_key = (package["name"], package["version"], package.get("source"))
        checksum = checksums.get(source_key)
        license_expression = package.get("license")
        if not license_expression and not package.get("license_file"):
            findings.append({
                "severity": "error",
                "code": "missing-license-metadata",
                "package": f"{package['name']} {package['version']}",
                "detail": "dependency has neither license nor license_file metadata",
            })
        if kind == "registry" and not checksum:
            findings.append({
                "severity": "error",
                "code": "missing-lock-checksum",
                "package": f"{package['name']} {package['version']}",
                "detail": "registry dependency has no checksum in Cargo.lock",
            })
        if kind not in {"workspace", "path", "registry"}:
            findings.append({
                "severity": "error",
                "code": "unexpected-source-kind",
                "package": f"{package['name']} {package['version']}",
                "detail": f"dependency source kind {kind!r} requires explicit release review",
            })
        rows.append({
            "name": package["name"],
            "version": package["version"],
            "scopes": sorted(scopes[package_id]),
            "source_kind": kind,
            "source": package.get("source"),
            "path": relative_package_path(package, root),
            "license": license_expression,
            "license_file_present": bool(package.get("license_file")),
            "checksum": checksum,
            "repository": package.get("repository"),
            "homepage": package.get("homepage"),
            "description": package.get("description"),
        })

    for key in sorted(duplicate_lock_entries):
        findings.append({
            "severity": "error",
            "code": "duplicate-lock-entry",
            "package": f"{key[0]} {key[1]}",
            "detail": "Cargo.lock contains duplicate package identity",
        })

    license_counts = Counter(row["license"] or "<license-file-only>" for row in rows)
    version_counts = Counter(row["name"] for row in rows)
    multiple_versions = {
        name: sorted(row["version"] for row in rows if row["name"] == name)
        for name, count in sorted(version_counts.items()) if count > 1
    }
    errors = sum(item["severity"] == "error" for item in findings)
    return {
        "schema_version": 1,
        "tool": "inventory_dependencies",
        "generated_utc": datetime.now(timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z"),
        "root_package_names": list(root_names),
        "target_triples": list(TARGET_TRIPLES),
        "target_filtering": "conservative union; unrecognized cfg atoms are treated as unknown and retained",
        "include_dev_dependencies": include_dev,
        "cargo_version": cargo_version(root),
        "cargo_lock_sha256": sha256_file(root / "Cargo.lock"),
        "license_policy": {
            "authoritative_gate": "cargo deny check licenses bans advisories",
            "policy_file": "deny.toml",
            "note": "This inventory records license metadata; it does not replace cargo-deny evaluation.",
        },
        "package_count": len(rows),
        "scope_counts": dict(sorted(Counter(scope for row in rows for scope in row["scopes"]).items())),
        "license_counts": dict(sorted(license_counts.items())),
        "multiple_versions": multiple_versions,
        "findings": findings,
        "packages": rows,
        "ok": errors == 0,
    }


def cell(value):
    if value is None:
        return "—"
    if isinstance(value, list):
        return "<br>".join(cell(item) for item in value)
    return str(value).replace("|", "\\|") or "—"


def table(headers, rows):
    lines = ["| " + " | ".join(headers) + " |",
             "| " + " | ".join("---" for _ in headers) + " |"]
    for row in rows:
        lines.append("| " + " | ".join(cell(value) for value in row) + " |")
    return "\n".join(lines)


def render_markdown(report):
    verdict = "INVENTORY COMPLETE" if report["ok"] else "INVENTORY FAILED"
    lines = [
        "# RizzDAW dependency and license inventory",
        "",
        f"**{verdict}** — metadata/checksum completeness as of {report['generated_utc']}. "
        "This is not a license-compliance approval; cargo-deny remains the authoritative policy gate.",
        "",
        table(["Field", "Value"], [
            ("Root packages", report["root_package_names"]),
            ("Target triples", report["target_triples"]),
            ("Cargo", report["cargo_version"]),
            ("Cargo.lock SHA-256", f"`{report['cargo_lock_sha256']}`"),
            ("Packages", report["package_count"]),
            ("Dependency scopes", [f"{key}: {value}" for key, value in report["scope_counts"].items()]),
            ("Policy gate", report["license_policy"]["authoritative_gate"]),
        ]),
        "",
        "## License expression counts",
        "",
        table(["License expression", "Packages"], sorted(report["license_counts"].items())),
        "",
        "## Findings",
        "",
    ]
    if report["findings"]:
        lines.extend([
            table(["Severity", "Code", "Package", "Detail"],
                  [(item["severity"], item["code"], item["package"], item["detail"])
                   for item in report["findings"]]),
            "",
        ])
    else:
        lines.extend(["No missing license metadata, missing checksums, duplicate lock entries, or unexpected source kinds.", ""])
    lines.extend([
        "## Packages with multiple versions",
        "",
    ])
    if report["multiple_versions"]:
        lines.append(table(["Package", "Versions"], sorted(report["multiple_versions"].items())))
    else:
        lines.append("None.")
    lines.extend([
        "",
        "The complete machine-readable package list is in the JSON inventory. cargo-deny remains the authoritative license/advisory/ban gate.",
        "",
    ])
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path.cwd(), help="workspace root containing Cargo.lock")
    parser.add_argument("--json", type=Path, help="write machine-readable inventory")
    parser.add_argument("--markdown", type=Path, help="write human-readable summary")
    parser.add_argument("--include-dev", action="store_true", help="include dev-dependency closure")
    parser.add_argument("--root-package", action="append", dest="root_packages",
                        help="workspace binary package to inventory; repeatable")
    args = parser.parse_args()
    root_names = tuple(args.root_packages or ROOT_PACKAGES)
    try:
        report = build_inventory(args.root, root_names, args.include_dev)
    except (OSError, ValueError, json.JSONDecodeError) as exc:
        print(f"FAIL: {exc}", file=sys.stderr)
        return 2

    payload = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(payload, encoding="utf-8")
    else:
        print(payload, end="")
    if args.markdown:
        args.markdown.parent.mkdir(parents=True, exist_ok=True)
        args.markdown.write_text(render_markdown(report), encoding="utf-8")
    errors = sum(item["severity"] == "error" for item in report["findings"])
    print(f"inventory_dependencies: {errors} errors, {report['package_count']} packages", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
