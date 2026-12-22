import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

studio = r"C:\Users\kyle\scratch\man-int\experimental\rune\target\release\studio.exe"
profile = os.path.join(ml.PROFILES, "wi09probe")
pipe = "manwi09p-%d" % os.getpid()
projpath = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wi09", "WI09probe.rizz")
os.makedirs(os.path.dirname(projpath), exist_ok=True)
if os.path.exists(projpath):
    os.remove(projpath)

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
    # tracks page, add plucked string
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in "tracks":
        insp.event({"type": "key", "name": ch}); time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch}); time.sleep(0.07)
    time.sleep(1.0)
    ml.key(insp, "Enter", settle=2.5)
    ml.tap_retry(insp, "track-manifold", settle=4.0)
    time.sleep(6)
    ks = ml.keys(insp)
    print("post-add tabs:", sorted(k for k in ks if k.startswith("part-") and "-" not in k[5:]))
    # open Instrument tab
    if "part-tone" in ks:
        ml.tap(insp, "part-tone", settle=3.0)
        time.sleep(2)
    elif "track-manifold-open" in ks:
        ml.tap(insp, "track-manifold-open", settle=3.0)
        time.sleep(2)
    ks = ml.keys(insp)
    presets = sorted((k for k in ks if k.startswith("manifold-preset-") and k.rsplit("-",1)[1].isdigit()), key=lambda x: int(x.rsplit("-",1)[1]))
    print("preset keys:", presets)
    rows = ml.tree_rows(insp)
    for k in presets:
        lbl = next((t for kk, t in rows if kk == k), None)
        print("  %s -> %s" % (k, lbl))
    btns = sorted(k for k in ks if k.startswith("manifold-btn"))
    print("buttons:", btns)
    params = sorted(k for k in ks if k.startswith("manifold-param"))
    print("params:", params)
    # check what page we're on / part keys
    print("part-tone present:", "part-tone" in ks, "part-grid present:", "part-grid" in ks)
finally:
    ml.shutdown(proc, insp)
