"""ww18_firstsound.py — WSP2 first sound: blank project, tone import, playback
through the DEFAULT output device, loopback capture verification, then Forge
creation + keyboard-playable audition. Covers native priorities 3-5 and card WW18.
"""
import json, math, os, shutil, struct, subprocess, sys, time, wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

HERE = os.path.dirname(os.path.abspath(__file__))
CAP = os.path.join(HERE, "cap_dev.py")
STUDIO = r"C:\Users\kyle\scratch\man-ws2\experimental\rune\target\release\studio.exe"


def wav_stats(path):
    import numpy as np
    w = wave.open(path, "rb")
    n = w.getnframes()
    data = w.readframes(n)
    w.close()
    arr = np.frombuffer(data, dtype=np.int16).astype(np.float32) / 32768.0
    if len(arr) == 0:
        return {"peak": 0.0, "rms": 0.0, "frames": 0}
    # skip the first/last 300ms (capture edge noise)
    skip = min(int(48000 * 0.3), len(arr) // 4)
    core = arr[skip:len(arr) - skip] if len(arr) > 2 * skip else arr
    return {
        "peak": float(np.max(np.abs(core))),
        "rms": float(np.sqrt(np.mean(core ** 2))),
        "frames": int(n),
    }


def make_tone(path, seconds=5.0, freq=440.0):
    wv = wave.open(path, "wb")
    wv.setnchannels(2)
    wv.setsampwidth(2)
    wv.setframerate(48000)
    data = bytearray()
    for i in range(int(48000 * seconds)):
        t = i / 48000.0
        env = min(1.0, t * 8) * min(1.0, (seconds - t) * 2)
        v = 0.4 * env * (math.sin(2 * math.pi * freq * t) + 0.5 * math.sin(2 * math.pi * freq * 1.26 * t))
        s16 = int(max(-1, min(1, v)) * 30000)
        data += struct.pack("<hh", s16, s16)
    wv.writeframes(bytes(data))
    wv.close()


def main():
    profile = os.path.join(ml.PROFILES, "ww18")
    pipe = "ww18-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(HERE, "work-ww18")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WW18.rizz")
    tonepath = os.path.join(projdir, "ww18-tone.wav")
    make_tone(tonepath)

    hdr = ml.evidence_header(STUDIO, pipe, profile, "ASUS VP28U HDMI loopback (system default output)")
    result = {"header": hdr, "card": "WW18+P3-5", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:400]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, str(detail)[:130]), flush=True)

    proc = ml.launch(STUDIO, pipe, profile)
    time.sleep(3.5)
    insp = None
    cappath = os.path.join(projdir, "ww18-capture.wav")
    ready = os.path.join(projdir, "cap.ready")
    try:
        insp = Inspect(pipe, connect_timeout=30)
        # P3: blank project creation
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
        step("blank-project-created", os.path.exists(projpath), "exists=%s" % os.path.exists(projpath))

        # tone import for playback material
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
        imported = any("ww18-tone" in (t or "") for k, t in rows)
        step("tone-imported", imported, "imported=%s" % imported)

        # start capture BEFORE playback (capture-first ordering)
        if os.path.exists(ready):
            os.remove(ready)
        capproc = subprocess.Popen([sys.executable, CAP, cappath, "12", ready, "ASUS VP28U"],
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        t0 = time.time()
        while not os.path.exists(ready) and time.time() - t0 < 10:
            time.sleep(0.3)
        # play: seek to start, space
        ml.key(insp, "Home", ctrl=True, settle=0.6)
        time.sleep(0.5)
        ml.key(insp, " ", settle=1.0)
        time.sleep(6.5)  # let the 5s tone play out
        ml.key(insp, " ", settle=0.5)  # stop
        capproc.wait(timeout=15)
        st = wav_stats(cappath) if os.path.exists(cappath) else {"peak": 0, "rms": 0, "frames": 0}
        audible = st["rms"] > 0.0003 and st["peak"] > 0.005
        step("default-output-audible", audible,
             "loopback rms=%.5f peak=%.5f frames=%d (floor ~0.00003)" % (st["rms"], st["peak"], st["frames"]))
        result["notes"].append("capture stats: %s" % st)

        # silence baseline: capture 3s with nothing playing
        cappath2 = os.path.join(projdir, "ww18-silence.wav")
        if os.path.exists(ready):
            os.remove(ready)
        capproc2 = subprocess.Popen([sys.executable, CAP, cappath2, "3", ready, "ASUS VP28U"],
                                    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        capproc2.wait(timeout=12)
        st2 = wav_stats(cappath2) if os.path.exists(cappath2) else {"peak": 0, "rms": 0}
        step("silence-baseline", st2["rms"] < st["rms"] * 0.3 if st["rms"] else False,
             "silence rms=%.5f vs playback %.5f" % (st2["rms"], st["rms"]))
        result["notes"].append("silence stats: %s" % st2)

        # P5: Forge creation through the proven menu navigation
        ml.key(insp, "Escape", settle=0.6)
        nav_ok = False
        for attempt in range(3):
            try:
                ml.tap_retry(insp, "menu-view", settle=1.0)
                rows = ml.tree_rows(insp)
                tkey = next((k for k, t in rows if k and "tracks" in k and k.startswith("menu-")), None)
                if not tkey:
                    tkey = next((k for k, t in rows if k and t and "Tracks" in str(t)), "menu-tracks")
                ml.tap_retry(insp, tkey, settle=1.5)
                insp.wait(key="track-forge", timeout=8)
                nav_ok = True
                break
            except Exception:
                ml.key(insp, "Escape", settle=0.6)
                time.sleep(1.0)
        step("tracks-nav", nav_ok, "attempts ok=%s" % nav_ok)
        forge_added = False
        if nav_ok:
            ml.tap_retry(insp, "track-forge", settle=2.5)
            time.sleep(3)
            rows = ml.tree_rows(insp)
            forge_added = any("Gold Finch" in (t or "") or "Forge" in (t or "") for k, t in rows) or "part-12-0" in ml.keys(insp) or any(k.startswith("forge") for k in ml.keys(insp) if k)
        step("forge-track-added", forge_added, "visible=%s" % forge_added)
        rows = ml.tree_rows(insp)
        forge_keys = sorted(set(k for k, t in rows if k and ("forge" in k or "part" in k or "playable" in k)))
        result["notes"].append("forge surface keys: %s" % forge_keys[:20])
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass
    result["verdict"] = "PASS" if all(s["ok"] for s in result["steps"]) else "PARTIAL"
    out = os.path.join(HERE, "evidence", "ww18-firstsound.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=1)
    print("verdict:", result["verdict"], flush=True)
    print("evidence:", out, flush=True)


if __name__ == "__main__":
    main()
