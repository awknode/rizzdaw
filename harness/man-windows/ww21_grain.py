"""ww21_grain.py — WSP2 WW21: imported grains -> onset/hold/release/retrigger,
phrase print to track, physical capture evidence."""
import json, math, os, shutil, struct, subprocess, sys, time, wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

HERE = os.path.dirname(os.path.abspath(__file__))
CAP = os.path.join(HERE, "cap_dev.py")
STUDIO = r"C:\Users\kyle\scratch\man-ws2\experimental\rune\target\release\studio.exe"


def safe(s):
    return str(s).encode("ascii", "replace").decode("ascii")


def make_tone(path, seconds=12.0, freq=440.0):
    wv = wave.open(path, "wb")
    wv.setnchannels(2); wv.setsampwidth(2); wv.setframerate(48000)
    data = bytearray()
    for i in range(int(48000 * seconds)):
        t = i / 48000.0
        v = 0.4 * math.sin(2 * math.pi * freq * t)
        s16 = int(max(-1, min(1, v)) * 30000)
        data += struct.pack("<hh", s16, s16)
    wv.writeframes(bytes(data)); wv.close()


def rms_timeline(path, window=0.05):
    import numpy as np
    w = wave.open(path, "rb")
    rate = w.getframerate()
    arr = np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16).astype(np.float32) / 32768.0
    w.close()
    if len(arr) == 0:
        return []
    n = int(rate * window)
    return [float(np.sqrt(np.mean(arr[i:i + n] ** 2))) for i in range(0, len(arr) - n, n)]


def window_rms(tl, start, end, window=0.05):
    a = int(start / window)
    b = int(end / window)
    seg = tl[a:b] if b > a else tl
    return max(seg) if seg else 0.0


def main():
    profile = os.path.join(ml.PROFILES, "ww21")
    pipe = "ww21-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(HERE, "work-ww21")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WW21.rizz")
    tonepath = os.path.join(projdir, "tone.wav")
    make_tone(tonepath)
    result = {"card": "WW21-grains", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:400]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, str(detail)[:130]), flush=True)

    proc = ml.launch(STUDIO, pipe, profile)
    time.sleep(3.5)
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
        time.sleep(2.5)
        step("project-created", os.path.exists(projpath), "ok")

        ml.tap_retry(insp, "menu-file", settle=1.0)
        ml.tap_retry(insp, "import", settle=1.5)
        for _ in range(15):
            try:
                insp.event({"type": "file-dialog", "path": tonepath})
                break
            except Exception:
                pass
            time.sleep(0.7)
        time.sleep(4)
        rows = ml.tree_rows(insp)
        step("tone-imported", any("tone" in (t or "") for k, t in rows), "ok")

        keys = ml.keys(insp)
        clipkey = next((k for k in keys if k.startswith("clip-") and "fade" not in k), None)
        if clipkey:
            ml.tap(insp, clipkey, settle=1.5)
        keys = ml.keys(insp)
        if "workspace-compose" in keys:
            ml.tap(insp, "workspace-compose", settle=3.0)
        keys = ml.keys(insp)
        gtab = next((k for k in keys if "grain" in k.lower() and "tab" in k), None)
        if gtab:
            ml.tap(insp, gtab, settle=3.0)
        keys = ml.keys(insp)
        if "grain-selected-clip" in keys:
            ml.tap(insp, "grain-selected-clip", settle=2.5)
        keys = ml.keys(insp)
        step("grain-panel-open", "grain-instrument" in keys or "grain-prepare" in keys, "keys ok")

        ml.tap(insp, "grain-prepare", settle=2.0)
        armed = False
        status = ""
        for i in range(20):
            time.sleep(1)
            rows = ml.tree_rows(insp)
            status = next((safe(t) for k, t in rows if k == "grain-play-status"), "")
            if "Ready" in (status or ""):
                armed = True
                break
        step("prepare-armed", armed, "status=%s" % status)

        keys = ml.keys(insp)
        onset_ok = "grain-onset" in keys
        step("onset-control-present", onset_ok, "grain-onset key=%s" % onset_ok)

        cap1 = os.path.join(projdir, "audition.wav")
        ready1 = cap1 + ".ready"
        for f in (cap1, ready1):
            if os.path.exists(f):
                os.remove(f)
        capproc = subprocess.Popen([sys.executable, CAP, cap1, "9", ready1, "ASUS VP28U"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        tw = time.time()
        while not os.path.exists(ready1) and time.time() - tw < 10:
            time.sleep(0.2)
        time.sleep(1.0)
        tcap = time.time()
        ml.tap(insp, "grain-note-60", settle=0.3)
        n1 = time.time() - tcap
        time.sleep(2.0)
        ml.tap(insp, "grain-note-64", settle=0.3)
        n2 = time.time() - tcap
        time.sleep(1.2)
        ml.tap(insp, "grain-note-64", settle=0.3)
        n3 = time.time() - tcap
        time.sleep(1.5)
        capproc.wait(timeout=15)
        tl = rms_timeline(cap1) if os.path.exists(cap1) else []
        floor = window_rms(tl, 0.0, 0.7)
        a_onset = window_rms(tl, n1 + 0.05, n1 + 0.45)
        a_hold = window_rms(tl, n1 + 0.5, n1 + 1.4)
        a_after = window_rms(tl, n1 + 1.6, n1 + 2.0)
        a_retrig = window_rms(tl, n3 + 0.05, n3 + 0.6)
        step("audition-onset-audible", a_onset > 0.0003, "onset rms %.5f floor %.5f" % (a_onset, floor))
        step("audition-hold-sustains", a_hold > 0.0002, "hold rms %.5f" % a_hold)
        result["measures"] = {"floor": floor, "onset": a_onset, "hold": a_hold, "post_release": a_after, "retrigger": a_retrig,
                              "note2": window_rms(tl, n2 + 0.05, n2 + 0.6)}
        step("audition-retrigger", a_retrig > 0.0003, "retrigger rms %.5f" % a_retrig)
        result["notes"].append("auto-release gate 450ms per pad help; post-release rms %.5f" % a_after)

        keys = ml.keys(insp)
        printed = False
        if "grain-phrase" in keys and "grain-print" in keys:
            ml.tap(insp, "grain-phrase", settle=0.6)
            time.sleep(0.4)
            insp.event({"type": "type", "text": "60:48 60:112 - 67"})
            time.sleep(1.0)
            ml.tap(insp, "grain-print", settle=2.0)
            t0 = time.time()
            while time.time() - t0 < 45:
                rows = ml.tree_rows(insp)
                texts = [safe(t) for k, t in rows if t]
                if any("Printed" in t or "printed" in t for t in texts):
                    printed = True
                    break
                time.sleep(1.0)
            result["notes"].append("print wait done printed=%s" % printed)
        step("phrase-print-completes", printed, "printed=%s" % printed)

        keys = ml.keys(insp)
        rows = ml.tree_rows(insp)
        meter_texts = [safe(t) for k, t in rows if t and "dB" in str(t)]
        stereo_keys = [k for k in keys if "output" in k or "meter" in k]
        result["notes"].append("meter/output keys: %s texts: %s" % (stereo_keys[:6], meter_texts[:4]))
        step("output-surface-present", len(stereo_keys) > 0, "keys=%s" % stereo_keys[:4])

        ml.key(insp, "s", cmd=True, settle=2.5)
        time.sleep(2)
        sz = os.path.getsize(projpath) if os.path.exists(projpath) else 0
        step("project-saved", sz > 500, "bytes=%d" % sz)
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass
    result["verdict"] = "PASS" if all(s["ok"] for s in result["steps"]) else "PARTIAL"
    out = os.path.join(HERE, "evidence", "ww21-grain.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=1)
    print("verdict:", result["verdict"], flush=True)


if __name__ == "__main__":
    main()
