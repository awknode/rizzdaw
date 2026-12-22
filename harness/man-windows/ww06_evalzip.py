# ww06_evalzip.py - WSP1 WW06: private portable staging as ONE consolidated
# evaluation ZIP: licenses/notices, quickstart, limitations, exact hashes,
# clean extraction test, private custody. No public artifacts.
import json
import os
import shutil
import subprocess
import sys
import time
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manlaunch as ml
from rinspect import Inspect

ROOT = r"C:\Users\kyle\scratch\man-ws"
PIN = "ba9bed13d8d36c919f6b9d786eb4b9828583b1f8"
TREE = "c4f6ac2d5a7d0c7217fc105f9fbace6cc843cf01"


def sha256_file(p):
    import hashlib
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "experimental", "rune", "target", "release", "studio.exe")
    here = os.path.dirname(os.path.abspath(__file__))
    staging = os.path.join(here, "staging-wsp1", "rizzdaw-studio-wsp1-eval")
    extract = os.path.join(here, "work-ww06", "extract")
    zippath = os.path.join(here, "staging-wsp1", "rizzdaw-studio-wsp1-eval.zip")
    shutil.rmtree(os.path.join(here, "staging-wsp1"), ignore_errors=True)
    shutil.rmtree(os.path.join(here, "work-ww06"), ignore_errors=True)
    os.makedirs(staging, exist_ok=True)

    hdr = ml.evidence_header(studio, "none", "none", "no audio needed for staging")
    result = {"header": hdr, "card": "WW06", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:400]})
        safe = str(detail)[:130].encode("ascii", "replace").decode("ascii")
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, safe), flush=True)

    try:
        head = subprocess.run(["git", "-C", ROOT, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
        tree = subprocess.run(["git", "-C", ROOT, "rev-parse", "HEAD^{tree}"], capture_output=True, text=True).stdout.strip()
        step("pin-provenance", head == PIN and tree == TREE, "HEAD=%s tree=%s" % (head, tree))

        # assemble the portable folder
        exe_dst = os.path.join(staging, "studio.exe")
        shutil.copyfile(studio, exe_dst)

        # notices: reuse the harness-generated notices if fresh for this tree;
        # cargo-about is dependency-complete per workspace lockfile
        notices = os.path.join(here, "work-ww06-notices", "NOTICES.txt")
        if os.path.exists(notices):
            shutil.copyfile(notices, os.path.join(staging, "NOTICES.txt"))

        # quickstart: first-run.md is the pin's own launch/usage doc
        shutil.copyfile(os.path.join(ROOT, "docs", "first-run.md"), os.path.join(staging, "QUICKSTART.md"))
        shutil.copyfile(os.path.join(ROOT, "docs", "compose.md"), os.path.join(staging, "COMPOSE-GUIDE.md"))
        shutil.copyfile(os.path.join(ROOT, "LICENSE-APACHE"), os.path.join(staging, "LICENSE-APACHE"))
        shutil.copyfile(os.path.join(ROOT, "LICENSE-MIT"), os.path.join(staging, "LICENSE-MIT"))

        # limitations: honest machine-eval disclosure (written by the integrator)
        limitations = os.path.join(staging, "LIMITATIONS.txt")
        with open(limitations, "w", encoding="utf-8", newline="\n") as f:
            f.write("RizzDAW Studio - WSP1 private engineering evaluation\n")
            f.write("pin: %s\n" % PIN)
            f.write("tree: %s\n" % TREE)
            f.write("features: workspace-experimental,manifold-experimental\n\n")
            f.write("CUSTODY: PRIVATE engineering evaluation only. Not a release. Not for distribution.\n\n")
            f.write("Known limitations of this evaluation build:\n")
            f.write("- Unsigned binary: Windows SmartScreen may prompt on first launch. This is expected.\n")
            f.write("- Experimental workspace compose/mix surfaces are engineering previews, not final UI.\n")
            f.write("- Physical MIDI event flow untested on the qualification machine (no loopback hardware).\n")
            f.write("- Projects saved with this build may not open in older releases; keep backups.\n")
            f.write("- Metronome recording click renders to the Windows system default output device\n")
            f.write("  rather than the application-selected output (architectural observation, logged\n")
            f.write("  upstream for device-routing investigation).\n")

        with open(os.path.join(staging, "STAGING.txt"), "w", encoding="utf-8", newline="\n") as f:
            f.write("RizzDAW Studio WSP1 - private consolidated evaluation\n")
            f.write("pin: %s\n" % PIN)
            f.write("custody: PRIVATE - engineering evaluation, not a release, not for distribution\n")
            f.write("contents: studio.exe (unsigned portable), NOTICES.txt, QUICKSTART.md, COMPOSE-GUIDE.md,\n")
            f.write("          LIMITATIONS.txt, LICENSE-APACHE, LICENSE-MIT, SHA256SUMS.txt\n")
        step("assemble", os.path.exists(exe_dst), "files=%s" % sorted(os.listdir(staging)))

        # manifest
        manifest = {}
        for f in sorted(os.listdir(staging)):
            if f == "SHA256SUMS.txt":
                continue
            p = os.path.join(staging, f)
            if os.path.isfile(p):
                manifest[f] = {"sha256": sha256_file(p), "bytes": os.path.getsize(p)}
        with open(os.path.join(staging, "SHA256SUMS.txt"), "w", encoding="utf-8", newline="\n") as f:
            for name, info in sorted(manifest.items()):
                f.write("%s  %s\n" % (info["sha256"], name))
        step("manifest", len(manifest) >= 7, "entries=%d" % len(manifest))
        result["manifest"] = manifest

        same = manifest["studio.exe"]["sha256"] == sha256_file(studio)
        step("binary-identity", same, "sha256=%s bytes=%d" % (manifest["studio.exe"]["sha256"][:16], manifest["studio.exe"]["bytes"]))

        nbytes = os.path.getsize(os.path.join(staging, "NOTICES.txt")) if os.path.exists(os.path.join(staging, "NOTICES.txt")) else 0
        step("notices-present", nbytes > 100000, "bytes=%d" % nbytes)

        # consolidated ZIP - deterministic order, no extra attrs
        with zipfile.ZipFile(zippath, "w", zipfile.ZIP_DEFLATED) as z:
            for name in sorted(os.listdir(staging)):
                p = os.path.join(staging, name)
                if os.path.isfile(p):
                    z.write(p, "rizzdaw-studio-wsp1-eval/" + name)
        zip_sha = sha256_file(zippath)
        zip_bytes = os.path.getsize(zippath)
        result["zip"] = {"path": zippath, "sha256": zip_sha, "bytes": zip_bytes}
        step("zip-built", os.path.exists(zippath), "sha256=%s bytes=%d" % (zip_sha[:16], zip_bytes))

        # clean extraction test from the ZIP itself
        os.makedirs(extract, exist_ok=True)
        with zipfile.ZipFile(zippath) as z:
            z.extractall(extract)
        exedir = os.path.join(extract, "rizzdaw-studio-wsp1-eval")
        mismatches = []
        for name, info in manifest.items():
            p = os.path.join(exedir, name)
            if not os.path.exists(p) or sha256_file(p) != info["sha256"]:
                mismatches.append(name)
        step("extraction-hashes", not mismatches, "mismatches=%s" % mismatches)

        # launch smoke the EXTRACTED copy
        profile = os.path.join(ml.PROFILES, "ww06")
        shutil.rmtree(profile, ignore_errors=True)
        os.makedirs(profile, exist_ok=True)
        pipe = "manww06-%d" % os.getpid()
        xexe = os.path.join(exedir, "studio.exe")
        proc = ml.launch(xexe, pipe, profile)
        time.sleep(4)
        try:
            insp = Inspect(pipe, connect_timeout=30)
            rows = ml.tree_rows(insp)
            welcome = any(k and k.startswith("welcome-") for k, _ in rows)
            step("extracted-launch", welcome, "welcome surface=%s" % welcome)
            try:
                insp.quit()
            except Exception:
                pass
            time.sleep(1.5)
        except Exception as e:
            step("extracted-launch", False, repr(e)[:200])
        ml.shutdown(proc, None)

        result["notes"].append("private consolidated evaluation zip; no public links, binaries or captures")
        result["notes"].append("M1 WI12 staging and accepted 0.9.2 release preserved separately and untouched")

        ok = all(s["ok"] for s in result["steps"])
        result["verdict"] = "PASS" if ok else "FAIL"
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])

    out = os.path.join(here, "evidence", "ww06-evalzip.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=1)
    print(json.dumps({"verdict": result["verdict"]}))
    print("evidence: " + out)


if __name__ == "__main__":
    main()
