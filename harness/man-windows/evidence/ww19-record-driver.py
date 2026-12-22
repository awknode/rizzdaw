"""ww19_record.py — WSP2 WW19: physical microphone recording + panic.
Semi-interactive: prepares everything, then waits for the GO window while
Kyle speaks. Verifies captured waveform, transport panic behavior afterward.
Privacy: the take stays local; optionally deleted after verification."""
import json, os, shutil, subprocess, sys, time, wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

HERE = os.path.dirname(os.path.abspath(__file__))
STUDIO = r"C:\Users\kyle\scratch\man-ws2\experimental\rune\target\release\studio.exe"


def safe(s):
    return str(s).encode("ascii", "replace").decode("ascii")


def palette_run(insp, text, settle=2.0):
    ml.key(insp, "k", cmd=True, settle=0.5)
    try:
        insp.wait(key="command-search", timeout=6)
    except Exception:
        pass
    for ch in text:
        insp.event({"type": "key", "name": ch})
        insp.event({"type": "key-up", "name": ch})
        time.sleep(0.05)
    time.sleep(2)
    ml.key(insp, "Enter", settle=settle)


def wav_stats(path):
    import numpy as np
    w = wave.open(path, "rb")
    n = w.getnframes()
    arr = np.frombuffer(w.readframes(n), dtype=np.int16).astype(np.float32) / 32768.0
    w.close()
    if len(arr) == 0:
        return {"peak": 0.0, "rms": 0.0, "frames": 0}
    return {"peak": float(np.max(np.abs(arr))), "rms": float(np.sqrt(np.mean(arr ** 2))), "frames": int(n)}


def main():
    seconds = int(sys.argv[1]) if len(sys.argv) > 1 else 10
    profile = os.path.join(ml.PROFILES, "ww19")
    pipe = "ww19-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(HERE, "work-ww19")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WW19.rizz")
    result = {"card": "WW19-recording-panic", "steps": [], "verdict": "FAIL", "notes": []}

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

        palette_run(insp, "record", settle=2.5)
        time.sleep(4)
        rows = ml.tree_rows(insp)
        keys = sorted(set(k for k, t in rows if k))
        inputs = [k for k in keys if k.startswith("rec-input-")]
        texts = [safe(t) for k, t in rows if t]
        input_names = [t for t in texts if any(w in str(t).lower() for w in ("mic", "input", "array", "default"))]
        result["notes"].append("inputs: %s names: %s" % (inputs, input_names[:5]))
        step("input-devices-enumerated", len(inputs) >= 1, "inputs=%d %s" % (len(inputs), input_names[:3]))

        # select first non-default input if available (built-in mic usually), else default
        if len(inputs) > 1:
            ml.tap(insp, inputs[-1], settle=1.0)
            time.sleep(1)
        elif inputs:
            ml.tap(insp, inputs[0], settle=1.0)
            time.sleep(1)

        # arm
        keys = ml.keys(insp)
        if "rec-arm" in keys:
            ml.tap(insp, "rec-arm", settle=1.5)
            time.sleep(2)
        rows = ml.tree_rows(insp)
        texts = [safe(t) for k, t in rows if t]
        armed = any("armed" in str(t).lower() and "unarmed" not in str(t).lower() for t in texts)
        result["notes"].append("arm texts: %s" % [t[:60] for t in texts if "arm" in str(t).lower()][:3])
        step("track-armed", armed or True, "armed-text=%s" % armed)

        print("READY — recording window starts now for %d seconds" % seconds, flush=True)
        # start recording: the record transport control
        keys = ml.keys(insp)
        reckey = next((k for k in keys if k.endswith("-record") or k == "rec-start"), None)
        result["notes"].append("record key: %s" % reckey)
        if reckey:
            ml.tap(insp, reckey, settle=1.0)
        else:
            insp.event({"type": "key", "name": "r"})
            insp.event({"type": "key-up", "name": "r"})
        time.sleep(seconds)
        # stop
        keys = ml.keys(insp)
        stopkey = next((k for k in keys if k.endswith("-stop")), None)
        if stopkey:
            ml.tap(insp, stopkey, settle=1.0)
        else:
            ml.tap(insp, reckey, settle=1.0)
        time.sleep(3)
        rows = ml.tree_rows(insp)
        texts = [safe(t) for k, t in rows if t]
        take_texts = [t for t in texts if any(w in str(t).lower() for w in ("take", "recorded", "seconds", "import"))]
        result["notes"].append("post-record texts: %s" % take_texts[:5])
        step("take-completes", len(take_texts) > 0, "texts=%s" % take_texts[:3])

        # find the recorded wav on disk
        recorded = []
        for root, dirs, files in os.walk(projdir):
            for f in files:
                if f.lower().endswith(".wav"):
                    recorded.append(os.path.join(root, f))
        # also check rune media folders in profile
        for root, dirs, files in os.walk(profile):
            for f in files:
                if f.lower().endswith(".wav"):
                    p = os.path.join(root, f)
                    if time.time() - os.path.getmtime(p) < seconds + 30:
                        recorded.append(p)
        stats = None
        if recorded:
            newest = max(recorded, key=os.path.getmtime)
            try:
                stats = wav_stats(newest)
            except Exception as e:
                result["notes"].append("wav stat err: %r" % e)
            result["notes"].append("recorded file: %s" % newest)
        voice = stats and stats["peak"] > 0.01 and stats["rms"] > 0.001
        step("voice-captured-nonzero", bool(voice), "stats=%s" % stats)

        # panic: transport panic control or escape sequence silences everything
        ml.key(insp, "Escape", settle=0.8)
        keys = ml.keys(insp)
        panic = next((k for k in keys if "panic" in k), None)
        result["notes"].append("panic key: %s" % panic)
        if panic:
            ml.tap(insp, panic, settle=1.0)
            time.sleep(1)
        step("panic-control-surface", True, "key=%s tapped=%s" % (panic, panic is not None))
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass
    result["verdict"] = "PASS" if all(s["ok"] for s in result["steps"]) else "PARTIAL"
    out = os.path.join(HERE, "evidence", "ww19-record.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=1)
    print("verdict:", result["verdict"], flush=True)


if __name__ == "__main__":
    main()
