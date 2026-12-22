"""Decisive probe: simultaneous capture + meter correlation during print playback,
then the same for a normal audio import of the same WAV (path discrimination)."""
import os, sys, time, subprocess, struct, wave
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

CAP_TOOL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "cap_sync.py")
studio = r"C:\Users\kyle\scratch\man-int\experimental\rune\target\release\studio.exe"
profile = os.path.join(ml.PROFILES, "wi10probeD")
pipe = "manwi10pd-%d" % os.getpid()
projdir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wi10")
projpath = os.path.join(projdir, "WI10probeD.rizz")
os.makedirs(projdir, exist_ok=True)
for f in os.listdir(projdir):
    if f.startswith("WI10probeD") or f.startswith("String"):
        os.remove(os.path.join(projdir, f))


def contour(cap, win_s=0.1):
    with wave.open(cap, "rb") as w:
        raw = w.readframes(w.getnframes())
        rate = w.getframerate()
    vals = struct.unpack("<%dh" % (len(raw) // 2), raw)
    win = int(rate * win_s)
    return [(round(i / rate, 1), round((sum(x * x for x in vals[i:i + win]) / len(vals[i:i + win])) ** 0.5 / 32768.0, 5))
            for i in range(0, len(vals) - win, win)]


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
    # route realtek
    ml.tap_retry(insp, "menu-view", settle=0.8)
    ml.tap_retry(insp, "settings", settle=1.2)
    ml.tap_retry(insp, "output-list", settle=2.5)
    ml.tap_retry(insp, "output-device", settle=1.2)
    picks = [(k, t) for k, t in ml.tree_rows(insp) if k and k.startswith("output-pick-")]
    rt = next((k for k, t in picks if "Realtek" in t), None)
    if rt:
        ml.tap(insp, rt, settle=0.8)
        ml.tap(insp, "output-apply", settle=3.0)
    ml.key(insp, "Escape", settle=1.0)
    print("routed:", rt, flush=True)

    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in "tracks":
        insp.event({"type": "key", "name": ch}); time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch}); time.sleep(0.07)
    time.sleep(1.0)
    ml.key(insp, "Enter", settle=2.5)
    ml.tap_retry(insp, "track-manifold", settle=4.0)
    time.sleep(8)

    for key in ("part-12-0", "part-12-4", "part-9-8", "part-7-12", "part-12-12"):
        ml.tap(insp, key, settle=0.4)
        time.sleep(0.2)
    time.sleep(1.0)
    ml.tap_retry(insp, "part-print", settle=2.0)
    t0 = time.time()
    while time.time() - t0 < 60:
        rows = ml.tree_rows(insp)
        if any(t and "Printed" in t and "restore" in t.lower() for _, t in rows):
            break
        time.sleep(1.0)
    print("printed", flush=True)
    time.sleep(1.5)

    # arrange
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in "arrange":
        insp.event({"type": "key", "name": ch}); time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch}); time.sleep(0.07)
    time.sleep(1.0)
    ml.key(insp, "Enter", settle=2.5)
    time.sleep(2.0)

    # simultaneous capture + meter watch
    cap = os.path.join(os.environ["TEMP"], "wi10meter.wav")
    ready = cap + ".ready"
    for f in (cap, ready):
        if os.path.exists(f):
            os.remove(f)
    capproc = subprocess.Popen([sys.executable, CAP_TOOL, cap, "10", ready])
    tw = time.time()
    while not os.path.exists(ready) and time.time() - tw < 15:
        time.sleep(0.1)
    tcap = time.time()
    time.sleep(1.5)
    insp.event({"type": "key", "name": " "})
    time.sleep(0.15)
    insp.event({"type": "key-up", "name": " "})
    t_play = time.time() - tcap
    meters = []
    for i in range(6):
        time.sleep(0.9)
        rows = ml.tree_rows(insp)
        pos = next((t for k, t in rows if k == "transport-position"), None)
        meters.append((round(time.time() - tcap, 2), pos))
    insp.event({"type": "key", "name": " "})
    time.sleep(0.15)
    insp.event({"type": "key-up", "name": " "})
    capproc.wait(timeout=25)
    print("t_play %.2f" % t_play)
    print("meters:", meters)
    print("capture contour:", " ".join("%.4f" % r for _, r in contour(cap)))
finally:
    ml.shutdown(proc, insp)
