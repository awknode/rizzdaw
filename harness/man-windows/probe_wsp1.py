# probe_wsp1.py - live surface discovery for the workspace-experimental build.
# Creates a fresh project with Forge + Plucked String, enters Compose, and
# dumps the structural surface at each step for driver design.
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manlaunch as ml
from rinspect import Inspect

studio = sys.argv[1] if len(sys.argv) > 1 else r"C:\Users\kyle\scratch\man-ws\experimental\rune\target\release\studio.exe"
profile = os.path.join(ml.PROFILES, "wsp1probe")
pipe = "manwsp1probe-%d" % os.getpid()
projdir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wsp1probe")
os.makedirs(projdir, exist_ok=True)
projpath = os.path.join(projdir, "WSP1probe.rizz")


def clean(s):
    return (s or "").encode("ascii", "replace").decode("ascii")


def dump(label, insp, limit=60):
    rows = ml.tree_rows(insp)
    ks = sorted(set(k for k, _ in rows if k))
    print("=== %s: %d keys ===" % (label, len(ks)))
    interesting = [k for k in ks if any(p in k for p in (
        "compose", "float", "bottom", "workspace", "eq", "route", "mix",
        "wui", "tab", "panel", "string", "pattern", "precision", "grain"))]
    print("interesting keys:", interesting[:limit])
    texts = []
    seen = set()
    for k, t in rows:
        if t and t not in seen and len(t) < 70:
            seen.add(t)
            texts.append(t)
    print("sample texts:", [clean(t)[:60] for t in texts[:20]])
    return rows


def palette_nav(insp, text):
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in text:
        insp.event({"type": "key", "name": ch})
        time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch})
        time.sleep(0.07)
    time.sleep(1.0)
    ml.key(insp, "Enter", settle=2.5)
    time.sleep(2.0)


proc = ml.launch(studio, pipe, profile)
time.sleep(4)
insp = None
try:
    insp = Inspect(pipe, connect_timeout=30)
    dump("welcome", insp)
    # create empty project via template card + dialog answer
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
    print("project created:", os.path.exists(projpath))
    time.sleep(2.5)
    dump("fresh project", insp)

    # add Forge track via palette, Plucked String via tracks control
    palette_nav(insp, "tracks")
    ml.tap_retry(insp, "track-manifold", settle=4.0)
    time.sleep(6)
    dump("after manifold add", insp)

    # forge track: command palette
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in "forge":
        insp.event({"type": "key", "name": ch})
        time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch})
        time.sleep(0.07)
    time.sleep(1.0)
    rows = ml.tree_rows(insp)
    print("palette forge options:", [clean(t)[:70] for k, t in rows if t and "forge" in t.lower()][:6])
    ml.key(insp, "Enter", settle=3.0)
    time.sleep(5)
    dump("after forge add", insp)

    # bottom tabs present?
    rows = ml.tree_rows(insp)
    ks = [k for k, _ in rows if k]
    print("bottom keys:", [k for k in ks if k.startswith("bottom")])
    print("workspace-compose present:", "workspace-compose" in ks)

    # try opening bottom editor tab then compose
    if "bottom-tab-editor" in ks:
        ml.tap(insp, "bottom-tab-editor", settle=2.0)
        time.sleep(1.5)
        rows = ml.tree_rows(insp)
        ks = [k for k, _ in rows if k]
        print("after editor tab: workspace-compose present:", "workspace-compose" in ks)
        if "workspace-compose" in ks:
            ml.tap(insp, "workspace-compose", settle=3.0)
            time.sleep(3)
            dump("compose mode", insp, limit=80)
            rows = ml.tree_rows(insp)
            for k, t in rows:
                if t and any(x in t for x in ("Piano Roll", "Automation", "EQ", "ENV", "Grain", "Pattern", "Strings", "Mix Map", "Compose")):
                    print("  tab/text:", clean(k or ""), clean(t)[:70])
except Exception as e:
    print("probe exception:", repr(e)[:200])
try:
    insp.quit()
except Exception:
    pass
time.sleep(1.5)
ml.shutdown(proc, insp)
print("probe done")
