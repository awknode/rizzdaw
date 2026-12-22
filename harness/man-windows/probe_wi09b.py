"""Probe the Glass->Velvet apply cycle with full state dumps at each step."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

studio = r"C:\Users\kyle\scratch\man-int\experimental\rune\target\release\studio.exe"
profile = os.path.join(ml.PROFILES, "wi09probeB")
pipe = "manwi09b-%d" % os.getpid()
projpath = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wi09", "WI09probeB.rizz")
os.makedirs(os.path.dirname(projpath), exist_ok=True)
if os.path.exists(projpath):
    os.remove(projpath)


def dump(insp, tag):
    rows = ml.tree_rows(insp)
    ks = ml.keys(insp)
    notices = [t for k, t in rows if t and ("notice" in (k or "") or "unavailable" in t or "Selection changed" in t or "reopen" in t)]
    foot = [t for k, t in rows if k and "footer" in k]
    tone = "part-tone" in ks
    grid = "part-grid" in ks
    panel = "manifold-panel" in ks
    applyb = "manifold-btn-Apply" in ks
    pres = sorted(k for k in ks if k.startswith("manifold-preset-") and k.rsplit("-", 1)[1].isdigit())
    print("[%s] tone=%s grid=%s panel=%s apply=%s presets=%d" % (tag, tone, grid, panel, applyb, len(pres)))
    print("   footer:", foot[:1])
    print("   notices:", notices[:2])
    typing = [t for k, t in rows if t and ("play A W S" in t or "Keyboard" in t or "typing" in (k or "").lower())]
    print("   typing-indicators:", typing[:2])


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
    print("created:", os.path.exists(projpath), flush=True)
    time.sleep(2.5)
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in "tracks":
        insp.event({"type": "key", "name": ch}); time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch}); time.sleep(0.07)
    time.sleep(1.0)
    ml.key(insp, "Enter", settle=2.5)
    ml.tap_retry(insp, "track-manifold", settle=4.0)
    time.sleep(8)
    dump(insp, "post-add")

    # glass cycle
    ml.tap_retry(insp, "part-tone", settle=2.5)
    time.sleep(1.5)
    dump(insp, "tone-open")
    ml.tap_retry(insp, "manifold-preset-3", settle=1.5)
    time.sleep(1.0)
    dump(insp, "glass-selected")
    ml.tap_retry(insp, "manifold-btn-Apply", settle=3.0)
    time.sleep(2.5)
    dump(insp, "glass-applied")
    ml.tap_retry(insp, "part-grid", settle=2.0)
    time.sleep(1.0)
    dump(insp, "back-on-grid")

    # simulate capture: press a key briefly then release
    insp.event({"type": "key", "name": "a"})
    time.sleep(1.5)
    insp.event({"type": "key-up", "name": "a"})
    time.sleep(2)
    dump(insp, "post-pluck-press")

    # velvet cycle
    ml.tap_retry(insp, "part-tone", settle=2.5)
    time.sleep(1.5)
    dump(insp, "tone-open-2")
    pres = sorted((k for k in ml.keys(insp) if k.startswith("manifold-preset-") and k.rsplit("-", 1)[1].isdigit()),
                  key=lambda x: int(x.rsplit("-", 1)[1]))
    rows = ml.tree_rows(insp)
    print("   preset labels:", [(k, next((t for kk, t in rows if kk == k), None)) for k in pres])
    ml.tap_retry(insp, "manifold-preset-4", settle=1.5)
    time.sleep(1.0)
    dump(insp, "velvet-selected")
    ml.tap_retry(insp, "manifold-btn-Apply", settle=3.0)
    time.sleep(2.5)
    dump(insp, "velvet-applied")
    ml.tap_retry(insp, "part-grid", settle=2.0)
    time.sleep(1.0)
    dump(insp, "back-on-grid-2")
    # press and hold, watch typing status over time
    insp.event({"type": "key", "name": "a"})
    for i in range(6):
        time.sleep(1.0)
        dump(insp, "hold-%d" % i)
    insp.event({"type": "key-up", "name": "a"})
finally:
    ml.shutdown(proc, insp)
