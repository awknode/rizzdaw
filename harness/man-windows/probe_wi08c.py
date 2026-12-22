import os, sys, time, subprocess, struct, wave
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

CAP_TOOL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "cap_sync.py")
studio = r"C:\Users\kyle\scratch\man-int\experimental\rune\target\release\studio.exe"
profile = os.path.join(ml.PROFILES, "wi08probeC")
pipe = "manwi08c-%d" % os.getpid()
projpath = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wi08", "WI08probeC.rizz")
if os.path.exists(projpath):
    os.remove(projpath)

proc = ml.launch(studio, pipe, profile)
time.sleep(4)
insp = None
try:
    insp = Inspect(pipe, connect_timeout=30)
    # create empty project via template + file-dialog answer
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
    # forge via palette
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in "forge":
        insp.event({"type": "key", "name": ch}); time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch}); time.sleep(0.07)
    time.sleep(1.0)
    ml.key(insp, "Enter", settle=4.0)
    time.sleep(6)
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

    cap = os.path.join(os.environ["TEMP"], "wi08probe.wav")
    ready = cap + ".ready"
    for f in (cap, ready):
        if os.path.exists(f):
            os.remove(f)
    dur = 40
    capproc = subprocess.Popen([sys.executable, CAP_TOOL, cap, str(dur), ready])
    tw = time.time()
    while not os.path.exists(ready) and time.time() - tw < 15:
        time.sleep(0.1)
    tcap = time.time()
    log = []
    def mark(tag):
        log.append((tag, round(time.time() - tcap, 2)))

    time.sleep(1.5)
    # sanity note
    insp.event({"type": "key", "name": "a"}); mark("a-down")
    time.sleep(1.5)
    insp.event({"type": "key-up", "name": "a"}); mark("a-up")
    time.sleep(2.5)
    # focus cycle then rearm with generous waits
    insp.event({"focus": False}); mark("focus-lost")
    time.sleep(1.2)
    insp.event({"focus": True}); mark("focus-regained")
    time.sleep(2.5)
    insp.event({"type": "key", "name": "f"}); mark("rearm1-down")
    time.sleep(0.15)
    insp.event({"type": "key-up", "name": "f"}); mark("rearm1-up")
    time.sleep(7.0)
    insp.event({"type": "key", "name": "f"}); mark("f-down")
    time.sleep(1.8)
    insp.event({"type": "key-up", "name": "f"}); mark("f-up")
    time.sleep(2.5)
    # chord with three keys
    for c in "asd":
        insp.event({"type": "key", "name": c})
        time.sleep(0.09)
    mark("chord-down")
    time.sleep(2.0)
    for c in "asd":
        insp.event({"type": "key-up", "name": c})
        time.sleep(0.06)
    mark("chord-up")
    time.sleep(3.0)
    # single note again for comparison
    insp.event({"type": "key", "name": "a"}); mark("a2-down")
    time.sleep(2.0)
    insp.event({"type": "key-up", "name": "a"}); mark("a2-up")
    time.sleep(2.5)
    capproc.wait(timeout=25)
    print("log:", log)

    with wave.open(cap, "rb") as w:
        raw = w.readframes(w.getnframes())
        rate = w.getframerate()
    vals = struct.unpack("<%dh" % (len(raw) // 2), raw)
    win = int(rate * 0.05)
    contour = []
    for i in range(0, len(vals) - win, win):
        seg = vals[i:i + win]
        contour.append((i / rate, (sum(x * x for x in seg) / len(seg)) ** 0.5 / 32768.0))
    floor = sorted(r for _, r in contour)[len(contour) // 5]
    print("floor est: %.5f  rate %d" % (floor, rate))
    for tag, tt in log:
        seg = [r for t, r in contour if tt - 0.2 <= t < tt + 1.5]
        peak = max(seg) if seg else 0
        prof = " ".join("%.4f" % r for t, r in contour if tt - 0.1 <= t < tt + 1.0)
        print("%-14s t=%5.2f peak=%.5f | %s" % (tag, tt, peak, prof[:90]))
finally:
    ml.shutdown(proc, insp)
