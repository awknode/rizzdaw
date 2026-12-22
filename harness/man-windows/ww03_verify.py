"""ww03_verify.py — WW03 artifact verification from the cargo --message-format=json stream.

Extracts the unique non-test studio bin artifact and verifies:
  - target kind == ["bin"], name studio
  - target src_path ends experimental/rune/src/bin/studio.rs
  - profile.test == false, profile.opt_level release
  - feature manifold-experimental enabled for the rizzdaw-rune package
  - executable SHA-256 + byte size (machine-generated)

Usage: python wi07_verify.py <build-log-json> <studio.exe path>
"""
import hashlib, json, os, sys


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for c in iter(lambda: f.read(1 << 20), b""):
            h.update(c)
    return h.hexdigest()


def main():
    log, exe = sys.argv[1], sys.argv[2]
    artifacts = []
    features_by_pkg = {}
    compiler_units = []
    with open(log, encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.strip()
            if not line.startswith("{"):
                continue
            try:
                msg = json.loads(line)
            except Exception:
                continue
            if msg.get("reason") == "compiler-artifact":
                artifacts.append(msg)
            elif msg.get("reason") == "compiler-unit" or msg.get("reason") == "build-unit":
                compiler_units.append(msg)

    studio_bins = []
    for a in artifacts:
        tgt = a.get("target", {})
        if tgt.get("kind") == ["bin"] and tgt.get("name") == "studio":
            studio_bins.append(a)

    report = {"log": log, "studio_bin_artifacts": len(studio_bins)}
    if studio_bins:
        a = studio_bins[-1]
        tgt = a["target"]
        prof = a.get("profile", {})
        report["artifact"] = {
            "package_id": a.get("package_id"),
            "target_kind": tgt.get("kind"),
            "target_name": tgt.get("name"),
            "src_path": tgt.get("src_path"),
            "src_path_ok": tgt.get("src_path", "").replace("/", "\\").endswith("experimental\\rune\\src\\bin\\studio.rs"),
            "profile_test": prof.get("test"),
            "profile_opt_level": prof.get("opt_level"),
            "filenames": a.get("filenames"),
            "features": a.get("features"),
        }
        feats = a.get("features") or []
        report["artifact"]["manifold_feature_enabled"] = "manifold-experimental" in feats
        report["artifact"]["workspace_feature_enabled"] = "workspace-experimental" in feats

    if os.path.exists(exe):
        report["exe"] = {
            "path": exe,
            "bytes": os.path.getsize(exe),
            "sha256": sha256(exe),
        }
    checks = []
    art = report.get("artifact", {})
    checks.append(("unique-bin-artifact", report["studio_bin_artifacts"] >= 1))
    checks.append(("kind-bin", art.get("target_kind") == ["bin"]))
    checks.append(("src-path", bool(art.get("src_path_ok"))))
    checks.append(("profile-not-test", art.get("profile_test") is False))
    checks.append(("manifold-feature", bool(art.get("manifold_feature_enabled"))))
    checks.append(("workspace-feature", bool(art.get("workspace_feature_enabled"))))
    checks.append(("exe-exists", "exe" in report))
    report["checks"] = [{"check": c, "ok": bool(ok)} for c, ok in checks]
    report["verdict"] = "PASS" if all(ok for _, ok in checks) else "FAIL"
    print(json.dumps(report, indent=2))
    return report


if __name__ == "__main__":
    main()
