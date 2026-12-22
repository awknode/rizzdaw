"""Probe: full print flow, then playback watching meter readouts, mute state, clips."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

studio = r"C:\Users\kyle\scratch\man-int\experimental\rune\target\release\studio.exe"
profile = os.path.join(ml.PROFILES, "wi10probeC")
pipe = "manwi10pc-%d" % os.getpid()
projdir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wi10")
projpath = os.path.join(projdir, "WI10probe.rizz")
os.makedirs(projdir, exist_ok=True)
for f in os.listdir(projdir):
    if f.startswith("WI10probe") or f.startswith("String"):
        os.remove(os.path.join(projdir, f))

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

    # grid notes
    for key in ("part-12-0", "part-12-4", "part-9-8", "part-7-12", "part-12-12"):
        ml.tap(insp, key, settle=0.4)
        time.sleep(0.2)
    time.sleep(1.0)
    rows = ml.tree_rows(insp)
    print("notes:", [t for k, t in rows if t and t.endswith(" notes")][:1])

    # print
    ml.tap_retry(insp, "part-print", settle=2.0)
    t0 = time.time()
    while time.time() - t0 < 60:
        rows = ml.tree_rows(insp)
        if any(t and "Printed" in t and "restore" in t.lower() for _, t in rows):
            break
        time.sleep(1.0)
    print("printed, wavs:", [f for f in os.listdir(projdir) if f.endswith(".wav")], flush=True)
    time.sleep(1.5)

    # arrange page
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in "arrange":
        insp.event({"type": "key", "name": ch}); time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch}); time.sleep(0.07)
    time.sleep(1.0)
    ml.key(insp, "Enter", settle=2.5)
    time.sleep(2.0)
    rows = ml.tree_rows(insp)
    ks = ml.keys(insp)
    print("arrange: clips keys:", sorted(k for k in ks if "clip" in k)[:6])
    print("track rows:", [(k, t[:40]) for k, t in rows if k and ("track" in k and ("row" in k or "name" in k))][:4])
    print("mute-ish:", [(k, t) for k, t in rows if k and "mute" in k][:3])

    # play and watch meters
    insp.event({"type": "key", "name": " "})
    time.sleep(0.15)
    insp.event({"type": "key-up", "name": " "})
    for i in range(5):
        time.sleep(1.0)
        rows = ml.tree_rows(insp)
        pos = next((t for k, t in rows if k == "transport-position"), None)
        print("pos+%d: %r" % (i + 1, pos), flush=True)
    insp.event({"type": "key", "name": " "})
    time.sleep(0.15)
    insp.event({"type": "key-up", "name": " "})
finally:
    ml.shutdown(proc, insp)
