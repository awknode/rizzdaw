import os, sys, time, shutil
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

studio = r"C:\Users\kyle\scratch\man-int\experimental\rune\target\release\studio.exe"
profile = os.path.join(ml.PROFILES, "wi08probe")
shutil.rmtree(profile, ignore_errors=True)
os.makedirs(profile, exist_ok=True)
pipe = "manwi08p-%d" % os.getpid()
projdir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wi08")
os.makedirs(projdir, exist_ok=True)
projpath = os.path.join(projdir, "WI08probe.rizz")
if os.path.exists(projpath):
    os.remove(projpath)

proc = ml.launch(studio, pipe, profile)
time.sleep(3)
insp = None
try:
    insp = Inspect(pipe, connect_timeout=30)
    ml.tap(insp, "welcome-template-0", settle=1.0)
    t0 = time.time()
    while time.time() - t0 < 20:
        try:
            insp.event({"type": "file-dialog", "path": projpath})
        except Exception:
            pass
        if os.path.exists(projpath):
            break
        time.sleep(0.8)
    print("created:", os.path.exists(projpath))
    time.sleep(2.5)
    # how to reach Tracks page? check keys now
    ks = ml.keys(insp)
    print("arrange keys sample:", sorted(k for k in ks if "track" in k or "page" in k)[:8])
    # look for track-manifold anywhere in the tree already
    print("track-manifold present here:", "track-manifold" in ks)
    # check page navigation: try menu or control keys for tracks
    rows = ml.tree_rows(insp)
    navish = [(k, t[:40]) for k, t in rows if k and ("nav" in k or "page" in k or "tab" in k)][:8]
    print("nav-ish:", navish)
    # Ctrl+? pages: from commands.rs Arrange Ctrl+1 Mixer Ctrl+2 Devices Ctrl+3 Edit Ctrl+4
    # tracks page? check if there's a tracks page entry
    print("texts with Tracks:", [t for k, t in rows if t and "Tracks" in t][:4])
finally:
    ml.shutdown(proc, insp)
