import os, sys, time, shutil
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

studio = r"C:\Users\kyle\scratch\man-int\experimental\rune\target\release\studio.exe"
profile = os.path.join(ml.PROFILES, "wi08probe")
pipe = "manwi08p-%d" % os.getpid()
projpath = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wi08", "WI08probe.rizz")

proc = ml.launch(studio, pipe, profile, project=projpath)
time.sleep(4)
insp = None
try:
    insp = Inspect(pipe, connect_timeout=30)
    # palette -> tracks
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in "tracks":
        insp.event({"type": "key", "name": ch})
        time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch})
        time.sleep(0.07)
    time.sleep(1.0)
    ml.key(insp, "Enter", settle=2.5)
    ks = ml.keys(insp)
    interesting = sorted(k for k in ks if "track" in k or "manifold" in k or "forge" in k)
    print("tracks page keys:", interesting)
    rows = ml.tree_rows(insp)
    print("plucked text:", [t for k, t in rows if t and "Plucked" in t][:2])
    # tap track-manifold
    if "track-manifold" in ks:
        ml.tap(insp, "track-manifold", settle=4.0)
        time.sleep(3)
        ks2 = ml.keys(insp)
        parts = sorted(k for k in ks2 if k.startswith("part-") or "manifold" in k)
        print("post-add part keys sample:", parts[:14])
        rows = ml.tree_rows(insp)
        print("post-add texts:", [t for k, t in rows if t and ("String" in t or "Dry preview" in t or "Pluck" in t)][:4])
finally:
    ml.shutdown(proc, insp)
