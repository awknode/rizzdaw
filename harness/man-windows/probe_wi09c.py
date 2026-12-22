"""Decisive experiment: capture audio during velvet hold with generous preparation time."""
import os, sys, time, subprocess, struct, wave
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

CAP_TOOL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "cap_sync.py")
studio = r"C:\Users\kyle\scratch\man-int\experimental\rune\target\release\studio.exe"
profile = os.path.join(ml.PROFILES, "wi09probeC")
pipe = "manwi09c-%d" % os.getpid()
projpath = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wi09", "WI09probeC.rizz")
os.makedirs(os.path.dirname(projpath), exist_ok=True)
if os.path.exists(projpath):
    os.remove(projpath)


def contour(cap, win_s=0.25):
    with wave.open(cap, "rb") as w:
        raw = w.readframes(w.getnframes())
        rate = w.getframerate()
    vals = struct.unpack("<%dh" % (len(raw) // 2), raw)
    win = int(rate * win_s)
    return [(round(i / rate, 2), round((sum(x * x for x in vals[i:i+win]) / len(vals[i:i+win])) ** 0.5 / 32768.0, 5))
            for i in range(0, len(vals) - win, win)]


def capture_hold(insp, capname, hold=4.0):
    cap = os.path.join(os.environ["TEMP"], capname)
    ready = cap + ".ready"
    for f in (cap, ready):
        if os.path.exists(f):
            os.remove(f)
    dur = 2.0 + hold + 3.0
    capproc = subprocess.Popen([sys.executable, CAP_TOOL, cap, str(dur), ready])
    tw = time.time()
    while not os.path.exists(ready) and time.time() - tw < 15:
        time.sleep(0.1)
    tcap = time.time()
    time.sleep(1.8)
    insp.event({"type": "key", "name": "a"})
    tdown = time.time() - tcap
    time.sleep(hold)
    insp.event({"type": "key-up", "name": "a"})
    tup = time.time() - tcap
    time.sleep(2.5)
    capproc.wait(timeout=25)
    tl = contour(cap)
    print("%s: down=%.2f up=%.2f" % (capname, tdown, tup))
    print("  contour:", " ".join("%.4f" % r for _, r in tl))
    return tl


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

    # go straight to velvet: apply velvet FIRST this time
    ml.tap_retry(insp, "part-tone", settle=2.5)
    time.sleep(1.5)
    ml.tap_retry(insp, "manifold-preset-4", settle=1.5)
    time.sleep(1.0)
    ml.tap_retry(insp, "manifold-btn-Apply", settle=3.0)
    time.sleep(2.5)
    ml.tap_retry(insp, "part-grid", settle=2.0)
    time.sleep(10)  # generous preparation wait
    print("--- velvet-first capture:")
    capture_hold(insp, "wi09vfirst.wav")

    # then glass second
    ml.tap_retry(insp, "part-tone", settle=2.5)
    time.sleep(1.5)
    ml.tap_retry(insp, "manifold-preset-3", settle=1.5)
    time.sleep(1.0)
    ml.tap_retry(insp, "manifold-btn-Apply", settle=3.0)
    time.sleep(2.5)
    ml.tap_retry(insp, "part-grid", settle=2.0)
    time.sleep(10)
    print("--- glass-second capture:")
    capture_hold(insp, "wi09gsecond.wav")
finally:
    ml.shutdown(proc, insp)
