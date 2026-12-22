# WI12 - private staging handoff: assemble the portable folder, verify a clean
# extraction byte-for-byte, and launch smoke the extracted copy.
import json
import os
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manlaunch as ml
from rinspect import Inspect

ROOT = r"C:\Users\kyle\scratch\man-int"
PIN = "3471c1f3642d70a0233f6630fbb2756d05f8e5cc"


def sha256_file(p):
    import hashlib
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else ml.default_studio_path()
    here = os.path.dirname(os.path.abspath(__file__))
    staging = os.path.join(here, "staging", "studio-m1")
    extract = os.path.join(here, "work-wi12", "extract")
    shutil.rmtree(os.path.join(here, "staging"), ignore_errors=True)
    shutil.rmtree(os.path.join(here, "work-wi12"), ignore_errors=True)
    os.makedirs(staging, exist_ok=True)

    hdr = ml.evidence_header(studio, "none", "none", "no audio needed for staging")
    result = {"header": hdr, "card": "WI12", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:400]})
        safe = str(detail)[:130].encode("ascii", "replace").decode("ascii")
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, safe), flush=True)

    try:
        # pin provenance
        head = subprocess.run(["git", "-C", ROOT, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
        step("pin-provenance", head == PIN, "HEAD=%s" % head)

        # assemble the portable folder
        exe_dst = os.path.join(staging, "studio.exe")
        shutil.copyfile(studio, exe_dst)
        notices_src = os.path.join(here, "work-wi12-notices", "NOTICES.txt")
        if not os.path.exists(notices_src):
            notices_src = os.path.join(here, "work-wi12", "..", "work-wi12", "NOTICES.txt")
        # notices were generated into work-wi12 before it was cleaned; regenerate path fallback
        cand = [
            os.path.join(here, "work-wi12-notices", "NOTICES.txt"),
            os.path.join(here, "work-wi12", "NOTICES.txt"),
        ]
        notices = None
        for c in cand:
            if os.path.exists(c):
                notices = c
                break
        files_copied = ["studio.exe"]
        if notices:
            shutil.copyfile(notices, os.path.join(staging, "NOTICES.txt"))
            files_copied.append("NOTICES.txt")
        shutil.copyfile(os.path.join(ROOT, "docs", "studio-m1-player.md"), os.path.join(staging, "PLAYER-GUIDE.md"))
        shutil.copyfile(os.path.join(ROOT, "LICENSE-APACHE"), os.path.join(staging, "LICENSE-APACHE"))
        shutil.copyfile(os.path.join(ROOT, "LICENSE-MIT"), os.path.join(staging, "LICENSE-MIT"))
        files_copied += ["PLAYER-GUIDE.md", "LICENSE-APACHE", "LICENSE-MIT"]

        with open(os.path.join(staging, "STAGING.txt"), "w", encoding="utf-8", newline="\n") as f:
            f.write("RizzDAW Studio M1 - private development staging\n")
            f.write("pin: %s\n" % PIN)
            f.write("feature: manifold-experimental\n")
            f.write("custody: PRIVATE - not a public release, not for distribution\n")
            f.write("contents: studio.exe (unsigned portable binary), NOTICES.txt (third-party licenses),\n")
            f.write("          PLAYER-GUIDE.md, LICENSE-APACHE, LICENSE-MIT, SHA256SUMS.txt\n")
        files_copied.append("STAGING.txt")
        step("assemble", os.path.exists(exe_dst), "files=%s" % files_copied)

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
        step("manifest", len(manifest) >= 5, "entries=%d" % len(manifest))
        result["manifest"] = manifest

        # binary identity matches the WI07-verified build artifact
        same = manifest["studio.exe"]["sha256"] == sha256_file(studio)
        step("binary-identity", same, "sha256=%s bytes=%d" % (manifest["studio.exe"]["sha256"][:16], manifest["studio.exe"]["bytes"]))

        # notices coverage sanity
        nbytes = os.path.getsize(os.path.join(staging, "NOTICES.txt")) if os.path.exists(os.path.join(staging, "NOTICES.txt")) else 0
        step("notices-present", nbytes > 100000, "bytes=%d" % nbytes)

        # clean extraction: copy the folder elsewhere, verify hashes, launch smoke
        os.makedirs(extract, exist_ok=True)
        shutil.copytree(staging, os.path.join(extract, "studio-m1"))
        exedir = os.path.join(extract, "studio-m1")
        mismatches = []
        for name, info in manifest.items():
            p = os.path.join(exedir, name)
            if not os.path.exists(p) or sha256_file(p) != info["sha256"]:
                mismatches.append(name)
        step("extraction-hashes", not mismatches, "mismatches=%s" % mismatches)

        # launch smoke the EXTRACTED copy
        profile = os.path.join(ml.PROFILES, "wi12")
        shutil.rmtree(profile, ignore_errors=True)
        os.makedirs(profile, exist_ok=True)
        pipe = "manwi12-%d" % os.getpid()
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

        # unsigned disclosure
        result["notes"].append("binary is unsigned; SmartScreen may prompt on first launch - documented in STAGING.txt custody note")
        result["notes"].append("private custody only; no public packaging or release packaging performed")
        result["staging_path"] = staging

        ok = all(s["ok"] for s in result["steps"])
        result["verdict"] = "PASS" if ok else "FAIL"
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])

    out = os.path.join(here, "evidence", "wi12-staging.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=1)
    print(json.dumps({"verdict": result["verdict"]}))
    print("evidence: " + out)


if __name__ == "__main__":
    main()
