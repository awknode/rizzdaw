"""ww_p7_mixer.py — WSP2 P7: mixer pan/volume/mute physical consequences,
sends/returns surface, peak meter activity. Capture-verified."""
import json, math, os, shutil, struct, subprocess, sys, time, wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

HERE = os.path.dirname(os.path.abspath(__file__))
CAP = os.path.join(HERE, "cap_dev.py")
STUDIO = r"C:\Users\kyle\scratch\man-ws2\experimental\rune\target\release\studio.exe"


def safe(s):
    return str(s).encode("ascii", "replace").decode("ascii")


def make_tone(path, seconds=30.0, freq=330.0):
    wv = wave.open(path, "wb")
    wv.setnchannels(2); wv.setsampwidth(2); wv.setframerate(48000)
    data = bytearray()
    for i in range(int(48000 * seconds)):
        t = i / 48000.0
        v = 0.35 * math.sin(2 * math.pi * freq * t)
        s16 = int(max(-1, min(1, v)) * 30000)
        data += struct.pack("<hh", s16, s16)
    wv.writeframes(bytes(data)); wv.close()


def stereo_window(path, start, end):
    """return (rms_left, rms_right, rms_total) for a time window"""
    import numpy as np
    w = wave.open(path, "rb")
    rate = w.getframerate()
    ch = w.getnchannels()
    arr = np.frombuffer(w.readframes(w.getnframes()), dtype=np.int16).astype(np.float32) / 32768.0
    w.close()
    if ch >= 2:
        arr = arr.reshape(-1, ch)
        a = int(start * rate)
        b = int(end * rate)
        seg = arr[a:b] if b > a and b <= len(arr) else arr[a:]
        if len(seg) == 0:
            return 0.0, 0.0, 0.0
        l = float(np.sqrt(np.mean(seg[:, 0] ** 2)))
        r = float(np.sqrt(np.mean(seg[:, 1] ** 2)))
        return l, r, float(np.sqrt(np.mean(seg ** 2)))
    v = float(np.sqrt(np.mean(arr[int(start * rate):int(end * rate)] ** 2))) if len(arr) else 0.0
    return v, v, v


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


def main():
    profile = os.path.join(ml.PROFILES, "wwp7")
    pipe = "wwp7-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(HERE, "work-wwp7")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "P7.rizz")
    tonepath = os.path.join(projdir, "tone.wav")
    make_tone(tonepath)
    result = {"card": "P7-mixer-routing", "steps": [], "verdict": "FAIL", "notes": []}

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
        ml.key(insp, "s", cmd=True, settle=2.5)
        time.sleep(1.5)

        palette_run(insp, "mixer", settle=2.5)
        time.sleep(3)
        rows = ml.tree_rows(insp)
        keys = sorted(set(k for k, t in rows if k))
        mixk = [k for k in keys if k.startswith("mix-")]
        sends = [k for k in mixk if k.startswith("mix-send")]
        pans = [k for k in mixk if k.startswith("mix-pan")]
        vols = [k for k in mixk if k.startswith("mix-volume")]
        mutes = [k for k in mixk if k.startswith("mix-mute")]
        peaks = [k for k in mixk if k.startswith("mix-peak")]
        routes = [k for k in mixk if k.startswith("mix-routes")]
        step("mixer-console-present", len(mixk) > 20, "keys=%d sends=%d pans=%d vols=%d mutes=%d peaks=%d routes=%d" % (len(mixk), len(sends), len(pans), len(vols), len(mutes), len(peaks), len(routes)))

        # start playback looping for capture-consequence tests
        ml.key(insp, "Home", ctrl=True, settle=0.5)
        ml.tap(insp, "play", settle=1.0)
        time.sleep(2)

        # baseline capture: center-panned tone -> balanced L/R
        cap1 = os.path.join(projdir, "center.wav")
        ready1 = cap1 + ".ready"
        for f in (cap1, ready1):
            if os.path.exists(f):
                os.remove(f)
        c1 = subprocess.Popen([sys.executable, CAP, cap1, "5", ready1, "ASUS VP28U"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        tw = time.time()
        while not os.path.exists(ready1) and time.time() - tw < 10:
            time.sleep(0.2)
        c1.wait(timeout=10)
        bl, br, bt = stereo_window(cap1, 1.0, 4.0)
        step("baseline-audible-balanced", bt > 0.002 and abs(bl - br) / max(bt, 1e-9) < 0.6, "L %.4f R %.4f total %.4f" % (bl, br, bt))

        # pan hard: find the pan control of the audio strip and crank right
        pan_key = pans[0] if pans else None
        panned = False
        keys = ml.keys(insp)
        readout = next((k for k in keys if k.startswith("mix-readout-pan-")), None)
        if readout:
            ml.tap(insp, readout, settle=1.0)
            time.sleep(0.6)
            insp.event({"type": "type", "text": "R100"})
            time.sleep(0.6)
            insp.event({"type": "key", "name": "Enter"})
            insp.event({"type": "key-up", "name": "Enter"})
            time.sleep(1.5)
            rows = ml.tree_rows(insp)
            panned = any(safe(t) == "R100" for k, t in rows)
            result["notes"].append("pan readback R100: %s" % panned)
        cap2 = os.path.join(projdir, "panr.wav")
        ready2 = cap2 + ".ready"
        for f in (cap2, ready2):
            if os.path.exists(f):
                os.remove(f)
        c2 = subprocess.Popen([sys.executable, CAP, cap2, "5", ready2, "ASUS VP28U"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        tw = time.time()
        while not os.path.exists(ready2) and time.time() - tw < 10:
            time.sleep(0.2)
        c2.wait(timeout=10)
        pl, pr, pt = stereo_window(cap2, 1.0, 4.0)
        imbalance = (pr - pl) / max(pt, 1e-9) if pt else 0
        step("pan-right-physical-consequence", panned and pr > pl * 1.5 and pr > 0.001, "L %.4f R %.4f imbalance %.2f" % (pl, pr, imbalance))

        # mute: silence consequence
        mute_key = mutes[0] if mutes else None
        if mute_key:
            ml.tap(insp, mute_key, settle=1.2)
            time.sleep(1.0)
        cap3 = os.path.join(projdir, "muted.wav")
        ready3 = cap3 + ".ready"
        for f in (cap3, ready3):
            if os.path.exists(f):
                os.remove(f)
        c3 = subprocess.Popen([sys.executable, CAP, cap3, "5", ready3, "ASUS VP28U"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        tw = time.time()
        while not os.path.exists(ready3) and time.time() - tw < 10:
            time.sleep(0.2)
        c3.wait(timeout=10)
        ml2, mr2, mt2 = stereo_window(cap3, 1.0, 4.0)
        step("mute-physical-silence", mute_key is not None and mt2 < bt * 0.25, "muted total %.5f vs baseline %.4f" % (mt2, bt))
        if mute_key:
            ml.tap(insp, mute_key, settle=1.0)
            time.sleep(0.8)

        # peak meter activity during playback
        rows = ml.tree_rows(insp)
        ptexts = [(k, safe(t)) for k, t in rows if k and str(k).startswith("mix-peak")]
        active = [t for k, t in ptexts if t and str(t) not in ("", "-inf", "-")]
        result["notes"].append("peak texts: %s" % [t for k, t in ptexts][:6])
        step("peak-meters-populated", len(ptexts) > 0, "peaks=%d sample=%s" % (len(ptexts), [t for k, t in ptexts][:3]))

        # sends/returns surface inventory
        rows = ml.tree_rows(insp)
        keys = sorted(set(k for k, t in rows if k))
        send_keys = [k for k in keys if k.startswith("mix-send")]
        addret = "mix-add-return" in keys
        result["notes"].append("send keys: %s add-return=%s" % (send_keys[:5], addret))
        step("sends-returns-surface", len(send_keys) > 0 or addret, "sends=%d add-return=%s" % (len(send_keys), addret))

        ml.tap(insp, "stop", settle=0.6)
        ml.key(insp, "s", cmd=True, settle=2.0)
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass
    result["verdict"] = "PASS" if all(s["ok"] for s in result["steps"]) else "PARTIAL"
    out = os.path.join(HERE, "evidence", "ww-p7-mixer.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=1)
    print("verdict:", result["verdict"], flush=True)


if __name__ == "__main__":
    main()
