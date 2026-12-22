"""Probe: reopen the WI10 project, go to arrange, try transport paths, watch position."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

studio = r"C:\Users\kyle\scratch\man-int\experimental\rune\target\release\studio.exe"
profile = os.path.join(ml.PROFILES, "wi10probe")
pipe = "manwi10p-%d" % os.getpid()
projpath = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wi10", "WI10.rizz")
print("project exists:", os.path.exists(projpath))

proc = ml.launch(studio, pipe, profile, project=projpath)
time.sleep(5)
insp = None
try:
    insp = Inspect(pipe, connect_timeout=30)
    rows = ml.tree_rows(insp)
    pos = next((t for k, t in rows if k == "transport-position"), None)
    print("initial pos:", pos)
    ks = ml.keys(insp)
    print("transport-ish keys:", sorted(k for k in ks if "play" in k or "stop" in k or "transport" in k))

    # navigate arrange via palette
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in "arrange":
        insp.event({"type": "key", "name": ch}); time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch}); time.sleep(0.07)
    time.sleep(1.0)
    ml.key(insp, "Enter", settle=2.5)
    time.sleep(2.0)
    ks = ml.keys(insp)
    print("arrange keys sample:", sorted(k for k in ks if "play" in k or "stop" in k or "arrange" in k or "clip" in k)[:12])

    # try space
    insp.event({"type": "key", "name": " "})
    time.sleep(0.15)
    insp.event({"type": "key-up", "name": " "})
    for i in range(5):
        time.sleep(1.0)
        rows = ml.tree_rows(insp)
        pos = next((t for k, t in rows if k == "transport-position"), None)
        print("after space +%ds:" % (i + 1), pos)
    # stop
    insp.event({"type": "key", "name": " "})
    time.sleep(0.15)
    insp.event({"type": "key-up", "name": " "})
    time.sleep(1.0)
finally:
    ml.shutdown(proc, insp)
