# ww08_grouprestore.py - WW08: cold no-flag launch and joined group restore
# through Welcome. Session A floats the Mixer and joins Devices into the group,
# quits cleanly; session B cold-launches with no flags and no project argument,
# opens the project through the Welcome surface, and verifies the joined
# mixer+devices float group restores as a native window group.
import json
import os
import shutil
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manlaunch as ml
from rinspect import Inspect

PIN = "debfe99ba9591aed14dbd84bd218b80e4f99baa6"

def native_close(pid):
    """Post WM_CLOSE to the process's visible windows - the real user quit
    path. The inspect quit verb does not drive process termination at this
    pin (verified: bare Welcome stays alive after insp.quit() while WM_CLOSE
    exits 0); window close carries the same layout-flush teardown."""
    import subprocess
    subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                    r"C:\Users\kyle\AppData\Local\Temp\closemain.ps1", "-ProcessId", str(pid)],
                   capture_output=True, text=True, timeout=30)



def clean(s):
    return (s or "").encode("ascii", "replace").decode("ascii")


def type_text(insp, text, dt=0.07):
    for ch in text:
        insp.event({"type": "key", "name": ch})
        time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch})
        time.sleep(dt)


def fwin(insp, needle="float-mixer"):
    ws = insp.call("windows", {}).get("windows", [])
    return next((w.get("key") for w in ws if needle in (w.get("key") or "")), None)


def ftree(insp, fw):
    return str(insp.call("tree", {"window": fw}))


def ftap(insp, key, fw, settle=1.5, allow_close=False):
    try:
        insp.event({"type": "tap", "key": key, "window": fw})
    except Exception as e:
        if not (allow_close and "closed while waiting" in str(e)):
            raise
    time.sleep(settle)


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else r"C:\Users\kyle\scratch\man-ws\experimental\rune\target\release\studio.exe"
    here = os.path.dirname(os.path.abspath(__file__))
    profile = os.path.join(ml.PROFILES, "ww08")
    pipe = "manww08-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(here, "work-ww08")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WW08.rizz")

    hdr = ml.evidence_header(studio, pipe, profile, "no audio needed for window restore")
    result = {"header": hdr, "card": "WW08", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:400]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, clean(str(detail))[:130]), flush=True)

    # ---------- session A: build the joined float group ----------
    proc = ml.launch(studio, pipe, profile)
    time.sleep(4)
    insp = None
    try:
        insp = Inspect(pipe, connect_timeout=30)
        ml.tap(insp, "welcome-template-0", settle=1.0)
        t0 = time.time()
        while time.time() - t0 < 25:
            try:
                insp.event({"type": "file-dialog", "path": projpath})
            except Exception:
                pass
            if os.path.exists(projpath):
                break
            time.sleep(0.8)
        step("project-create", os.path.exists(projpath), "created=%s" % os.path.exists(projpath))
        time.sleep(2.5)

        # float the mixer, join devices - verified mechanics from WW04;
        # wait for the arrange surface first: the project file appears before
        # the UI transition completes
        t0 = time.time()
        while time.time() - t0 < 15 and "bottom-tab-mixer" not in ml.keys(insp):
            time.sleep(0.6)
        ml.tap_retry(insp, "bottom-tab-mixer", settle=1.5)
        time.sleep(1.2)
        fw = None
        for attempt in range(3):
            ml.tap_retry(insp, "bottom-float", settle=2.5)
            time.sleep(2.5)
            fw = fwin(insp)
            if fw:
                break
            ws = insp.call("windows", {}).get("windows", [])
            stray = next((w.get("key") for w in ws if (w.get("key") or "").startswith("float-")), None)
            if stray:
                ftap(insp, "float-dock", stray, settle=2, allow_close=True)
                time.sleep(1.5)
                ml.tap(insp, "bottom-tab-mixer", settle=1.5)
                time.sleep(1.2)
        step("mixer-floated", bool(fw), "window=%s" % fw)

        joined = False
        if fw:
            ftap(insp, "float-add-devices", fw, settle=3)
            joined = "float-redock-devices" in ftree(insp, fw)
        step("devices-joined", joined, "joined=%s" % joined)

        # native close (the real user path) so layout persistence flushes
        native_close(proc.pid)
        t0 = time.time()
        while time.time() - t0 < 12:
            if proc.poll() is not None:
                break
            time.sleep(0.5)
        step("clean-quit", proc.poll() is not None, "exit=%s" % proc.poll())
    except Exception as e:
        step("sessionA-exception", False, repr(e)[:200])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass
    insp = None
    time.sleep(2.5)

    # ---------- session B: cold no-flag launch, open through Welcome ----------
    pipe2 = pipe + "-b"
    proc2 = ml.launch(studio, pipe2, profile)  # no project argument, no flags
    proc = proc2
    time.sleep(5)
    try:
        insp = Inspect(pipe2, connect_timeout=30)
        rows = ml.tree_rows(insp)
        welcome = any(k and k.startswith("welcome-") for k, _ in rows)
        step("cold-welcome", welcome, "welcome surface=%s" % welcome)

        # open the project through the Welcome surface recents or open flow
        ks = ml.keys(insp)
        recents = [k for k in ks if k and "recent" in k]
        result["notes"].append("welcome keys: %s" % sorted(k for k in ks if k and k.startswith("welcome"))[:12])
        opened = False
        if recents:
            ml.tap(insp, recents[0], settle=3.0)
            time.sleep(4)
            rows = ml.tree_rows(insp)
            opened = any(t and "WW08" in t for _, t in rows) or "bottom-tabs" in ml.keys(insp)
        if not opened:
            # fallback: welcome-open with file dialog answer
            open_keys = [k for k in ml.keys(insp) if k and ("welcome-open" in k or k == "open")]
            if open_keys:
                ml.tap(insp, open_keys[0], settle=2.0)
                t0 = time.time()
                while time.time() - t0 < 15:
                    try:
                        insp.event({"type": "file-dialog", "path": projpath})
                        break
                    except Exception:
                        pass
                    time.sleep(0.6)
                time.sleep(4)
                rows = ml.tree_rows(insp)
                opened = any(t and "WW08" in t for _, t in rows) or "bottom-tabs" in ml.keys(insp)
        step("open-through-welcome", opened, "opened=%s" % opened)

        # the joined group should restore: float-mixer window with devices joined
        t0 = time.time()
        fw2 = None
        restored_join = False
        while time.time() - t0 < 20:
            fw2 = fwin(insp)
            if fw2:
                tree = ftree(insp, fw2)
                if "float-redock-devices" in tree or "float-add-below" in tree:
                    restored_join = "float-redock-devices" in tree
                    break
            time.sleep(1.0)
        step("group-restored", bool(fw2) and restored_join,
             "float-window=%s devices-joined=%s" % (fw2, restored_join))
    except Exception as e:
        step("sessionB-exception", False, repr(e)[:200])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass

    oks = [s["ok"] for s in result["steps"]]
    result["verdict"] = "PASS" if all(oks) else ("PARTIAL" if any(oks) else "FAIL")
    out = os.path.join(here, "evidence", "ww08-grouprestore.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=1)
    print(json.dumps({"verdict": result["verdict"]}))
    print("evidence: " + out)


if __name__ == "__main__":
    main()
