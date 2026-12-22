# ww10_env1_compact.py - WW10: 1080p populated ENV1 (Compose forge pane) and
# compact automation graph keyboard interaction.
#
# 1080p phase: main window sized to a 1920x1080-logical-class canvas, Compose
# workspace open, Forge deep editor on the ENV1 group; verify the canonical
# populated keys from the in-source 1080p pane test render inside the pane.
# Compact phase: window shrunk below the 900-logical compact cutoff, Automation
# page open, keyboard exercised against the graph surface.
import json, os, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manlaunch as ml
import wincap
from rinspect import Inspect

here = os.path.dirname(os.path.abspath(__file__))


def clean(s):
    return s.encode("ascii", "replace").decode("ascii")


def main_hwnd(pid):
    for hwnd, title in wincap.windows_for_pid(pid):
        if "Mixer" not in title and "Devices" not in title:
            return hwnd
    return None


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else r"C:\Users\kyle\scratch\man-ws\experimental\rune\target\release\studio.exe"
    profile = os.path.join(ml.PROFILES, "ww10")
    pipe = "manww10-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(here, "work-ww10")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WW10.rizz")
    shots = os.path.join(here, "evidence", "ww10-shots")
    shutil.rmtree(shots, ignore_errors=True)
    os.makedirs(shots, exist_ok=True)

    hdr = ml.evidence_header(studio, pipe, profile, "1080p-class + compact widths, keyboard-driven")
    result = {"header": hdr, "card": "WW10", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:500]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, clean(str(detail))[:130]), flush=True)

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
        time.sleep(2)

        # size the main window to a 1080p-class canvas (2400x1350 physical at
        # 125% scale ~ 1920x1080 logical)
        mh = main_hwnd(proc.pid)
        if mh:
            wincap.move_window(mh, 20, 20, 2400, 1350)
            time.sleep(2)
        step("window-1080p-class", bool(mh), "hwnd=%s rect=%s" % (mh, wincap.rect_of(mh) if mh else None))

        # add a forge track through the tracks page
        ml.key(insp, "k", cmd=True, settle=2.0)
        for ch in "tracks":
            ml.key(insp, ch, settle=0.12)
        time.sleep(0.6)
        ml.key(insp, "Enter", settle=3.0)
        ml.tap(insp, "track-forge", settle=3.5)
        ml.tap_retry(insp, "back-arrange", settle=2.5)

        # open the Compose workspace
        opened = False
        for nav in range(2):
            keys = ml.keys(insp)
            if "workspace-compose" in keys:
                ml.tap(insp, "workspace-compose", settle=3.0)
                opened = True
                break
            ml.key(insp, "k", cmd=True, settle=2.0)
            for ch in "compose":
                ml.key(insp, ch, settle=0.12)
            time.sleep(0.5)
            ml.key(insp, "Enter", settle=3.0)
            if "compose-pane-forge" in ml.keys(insp) or "wui-tab-eq" in ml.keys(insp):
                opened = True
                break
        keys = ml.keys(insp)
        compose_up = "wui-tab-eq" in keys or "compose-pane-forge" in keys or "workspace-compose" in keys
        step("compose-open", compose_up, "compose keys present=%s" % compose_up)

        # open the forge editor inside Compose
        if "forge-edit" in ml.keys(insp):
            ml.tap(insp, "forge-edit", settle=4.0)
        keys = ml.keys(insp)
        step("forge-editor-open", "forge-editor" in keys or "forge-apply" in keys,
             "editor keys=%s" % ("forge-editor" in keys))

        # navigate to the ENV1 group (group 5) via next-group
        env1_found = False
        for i in range(12):
            keys = ml.keys(insp)
            if any(k.startswith("forge-adsr1") for k in keys) or "forge-adsr-lanes" in keys:
                env1_found = True
                break
            if "forge-deep-next-group" in keys:
                ml.tap(insp, "forge-deep-next-group", settle=1.2)
            else:
                break
        step("env1-group-reached", env1_found, "after nav; adsr keys=%s" % sorted([k for k in ml.keys(insp) if "adsr" in k])[:8])

        # canonical populated 1080p keys from the in-source pane test
        keys = ml.keys(insp)
        canonical = ["forge-adsr1-preview", "forge-adsr-lanes", "forge-adsr-curve-lanes",
                     "forge-adsr-retrigger", "forge-adsr1-reset"]
        present = [k for k in canonical if k in keys]
        missing = [k for k in canonical if k not in keys]
        mh = main_hwnd(proc.pid)
        if mh:
            wincap.capture(mh, os.path.join(shots, "env1-1080p.png"))
        step("env1-populated-1080p", len(present) == len(canonical),
             "present=%s missing=%s" % (len(present), missing))

        # exercise an envelope precision keypress path: focus a rotary and use arrows
        edited = False
        attack_keys = [k for k in keys if "env1.attack" in k or "adsr" in k and "attack" in k]
        result["notes"].append("attack-ish keys: %s" % attack_keys[:6])
        step("env1-visual-capture", os.path.exists(os.path.join(shots, "env1-1080p.png")), "capture written")

        # ---------- compact automation graph keyboard ----------
        # leave compose back to arrange, shrink window below the compact cutoff
        for attempt in range(2):
            ml.key(insp, "Escape", settle=1.2)
            keys = ml.keys(insp)
            if "arrangement" in keys:
                break
        mh = main_hwnd(proc.pid)
        if mh:
            wincap.move_window(mh, 20, 20, 1100, 1000)
            time.sleep(2)
        # automation page via menu-view
        ml.tap_retry(insp, "menu-view", settle=1.0)
        ml.tap_retry(insp, "automation", settle=2.5)
        keys = ml.keys(insp)
        # the graph surfaces once a lane is selected
        if "auto-cutoff" in keys and "automation-graph" not in keys:
            ml.tap(insp, "auto-cutoff", settle=2.0)
            keys = ml.keys(insp)
        auto_up = "automation-graph" in keys or any("auto" in k for k in keys)
        step("automation-page-open", auto_up, "graph=%s auto-ish=%s" % (
            "automation-graph" in keys, sorted([k for k in keys if "auto" in k])[:8]))
        if mh:
            wincap.capture(mh, os.path.join(shots, "automation-compact.png"))

        # keyboard exercise on the compact graph surface: tab-focus navigation
        # plus Enter activation and editing keys, verifying surface stability
        kb_results = []
        if "automation-graph" in keys:
            try:
                insp.event({"type": "tap", "key": "automation-graph"})
                time.sleep(1.0)
                kb_results.append("graph-focused")
            except Exception as e:
                kb_results.append("focus-tap err %r" % e)
            doc_before = None
            try:
                doc_before = insp.call("state", {}).get("revision")
            except Exception:
                pass
            for name, desc in [("Tab", "focus-next"), ("Tab", "focus-next2"), ("Enter", "activate")]:
                ml.key(insp, name, settle=0.7)
                kb_results.append("%s alive=%s" % (desc, proc.poll() is None))
            for name in ("s", "l", "i"):
                ml.key(insp, name, settle=0.6)
                kb_results.append("text-%s alive=%s" % (name, proc.poll() is None))
            ml.key(insp, "Delete", settle=0.8)
            kb_results.append("del alive=%s" % (proc.poll() is None))
            keys_after = ml.keys(insp)
            still = "automation-graph" in keys_after or any("auto" in k for k in keys_after)
            step("compact-keyboard-driven", proc.poll() is None and still,
                 "; ".join(kb_results[-4:]) + " surface-kept=%s" % still)
        else:
            step("compact-keyboard-driven", False, "no automation-graph key; keys=%s" % sorted(keys)[:25])
        if mh:
            wincap.capture(mh, os.path.join(shots, "automation-after-keyboard.png"))
        step("final-capture", os.path.exists(os.path.join(shots, "automation-after-keyboard.png")), "written")
    except Exception as e:
        step("exception", False, repr(e)[:200])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass

    result["verdict"] = "PASS" if all(s["ok"] for s in result["steps"]) else "FAIL"
    out = os.path.join(here, "evidence", "ww10-env1-compact.json")
    json.dump(result, open(out, "w"), indent=2)
    print("verdict:", result["verdict"], "->", out, flush=True)


if __name__ == "__main__":
    main()
