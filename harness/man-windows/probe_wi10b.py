"""Probe: replicate the driver's devices->arrange palette sequence, diagnose focus/palette state."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

studio = r"C:\Users\kyle\scratch\man-int\experimental\rune\target\release\studio.exe"
profile = os.path.join(ml.PROFILES, "wi10probeB")
pipe = "manwi10pb-%d" % os.getpid()
projpath = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wi10", "WI10.rizz")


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


def diag(insp, tag):
    ks = ml.keys(insp)
    rows = ml.tree_rows(insp)
    pos = next((t for k, t in rows if k == "transport-position"), None)
    paletteish = sorted(k for k in ks if "command" in k or "palette" in k or "search" in k)
    print("[%s] pos=%s palette-keys=%s arrangement=%s play=%s" %
          (tag, pos, paletteish[:4], "arrangement" in ks, "play" in ks), flush=True)


proc = ml.launch(studio, pipe, profile, project=projpath)
time.sleep(5)
insp = None
try:
    insp = Inspect(pipe, connect_timeout=30)
    diag(insp, "initial")
    palette_nav(insp, "devices")
    diag(insp, "post-devices")
    ks = ml.keys(insp)
    print("fx keys:", sorted(k for k in ks if k.startswith("fx-"))[:8])
    palette_nav(insp, "arrange")
    diag(insp, "post-arrange")
    # try space
    insp.event({"type": "key", "name": " "})
    time.sleep(0.15)
    insp.event({"type": "key-up", "name": " "})
    for i in range(3):
        time.sleep(1.0)
        diag(insp, "space+%d" % (i + 1))
    insp.event({"type": "key", "name": " "})
    time.sleep(0.15)
    insp.event({"type": "key-up", "name": " "})
finally:
    ml.shutdown(proc, insp)
