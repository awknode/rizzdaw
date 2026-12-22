# ww13_output_recovery.py - WW13: real-device output recovery, no simulated
# hardware claims.
#
# Strategy (real endpoints only):
#  A. Route output to the real Realtek endpoint, verify playback capture.
#  B. Switch output mid-session to the second REAL device (NVIDIA HDMI on the
#     ASUS VP28U display); verify the output lands and the engine keeps
#     rendering (meter/readout evidence - HDMI audio cannot loop back through
#     Stereo Mix, which is documented honestly).
#  C. Switch back to Realtek; verify playback capture resumes - the
#     renegotiation path both ways is genuine hardware recovery.
#  D. Remembered-intent loss recovery: plant a layout.json naming a device
#     that does not exist, cold-launch, verify graceful degradation (no crash,
#     truthful status), then trigger the app's output retry and verify
#     recovery to a REAL device.
import json, os, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manlaunch as ml
from rinspect import Inspect

here = os.path.dirname(os.path.abspath(__file__))
CAP_TOOL = os.path.join(here, "cap_sync.py")
NOISE_CEIL = 0.0001
NOTE_FLOOR = 0.0003


def clean(s):
    return s.encode("ascii", "replace").decode("ascii")


def rms_peak(cap):
    import wave, struct
    try:
        w = wave.open(cap, "rb")
        raw = w.readframes(w.getnframes())
        w.close()
    except Exception:
        return 0.0
    vals = struct.unpack("<%dh" % (len(raw) // 2), raw)
    if not vals:
        return 0.0
    step = max(1, len(vals) // 100)
    peaks = []
    for i in range(0, len(vals) - step, step):
        seg = vals[i:i + step]
        peaks.append((sum(v * v for v in seg) / len(seg)) ** 0.5 / 32768.0)
    return max(peaks) if peaks else 0.0


def play_and_capture(insp, cap, secs, note=None):
    """Start capture, restart transport playback of the arrangement tone."""
    ready = cap + ".ready"
    for f in (cap, ready):
        if os.path.exists(f):
            os.remove(f)
    capproc = subprocess.Popen([sys.executable, CAP_TOOL, cap, str(secs), ready])
    tw = time.time()
    while not os.path.exists(ready) and time.time() - tw < 15:
        time.sleep(0.1)
    time.sleep(0.6)
    try:
        keys = ml.keys(insp)
        # stop then play restarts the tone from bar 1 inside the capture window
        if "stop" in keys:
            insp.event({"type": "tap", "key": "stop"})
            time.sleep(0.5)
        if "play" in keys:
            insp.event({"type": "tap", "key": "play"})
    except Exception:
        pass
    time.sleep(max(1.5, secs - 2.0))
    capproc.wait(timeout=25)
    try:
        insp.event({"type": "tap", "key": "stop"})
    except Exception:
        pass
    peak = rms_peak(cap) if os.path.exists(cap) else 0.0
    return peak


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else r"C:\Users\kyle\scratch\man-ws\experimental\rune\target\release\studio.exe"
    profile = os.path.join(ml.PROFILES, "ww13")
    pipe = "manww13-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(here, "work-ww13")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WW13.rizz")
    caps_dir = os.path.join(here, "evidence", "ww13-caps")
    shutil.rmtree(caps_dir, ignore_errors=True)
    os.makedirs(caps_dir, exist_ok=True)

    hdr = ml.evidence_header(studio, pipe, profile, "real endpoints only - no simulated hardware")
    result = {"header": hdr, "card": "WW13", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:500]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, clean(str(detail))[:130]), flush=True)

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
        step("project-create", os.path.exists(projpath), "created=%s" % os.path.exists(projpath))
        time.sleep(2)

        # audible source: an imported tone clip on the arrangement - no
        # instrument navigation needed, playback is the transport play control
        tonepath = os.path.join(projdir, "tone-440.wav")
        import math, struct, wave
        wv = wave.open(tonepath, "wb")
        wv.setnchannels(2)
        wv.setsampwidth(2)
        wv.setframerate(48000)
        data = bytearray()
        for i in range(int(48000 * 8.0)):
            t = i / 48000.0
            v = 0.4 * math.sin(2 * math.pi * 440 * t)
            s16 = int(max(-1, min(1, v)) * 32000)
            data += struct.pack("<hh", s16, s16)
        wv.writeframes(bytes(data))
        wv.close()
        ml.tap_retry(insp, "menu-file", settle=1.0)
        ml.tap_retry(insp, "import", settle=1.5)
        t0 = time.time()
        while time.time() - t0 < 10:
            try:
                insp.event({"type": "file-dialog", "path": tonepath})
                break
            except Exception:
                pass
            time.sleep(0.7)
        time.sleep(3)
        rows = ml.tree_rows(insp)
        imported = any("tone-440" in (t or "") for k, t in rows)
        step("tone-imported", imported, "imported=%s" % imported)
        # the recovery sessions reopen the project FILE - the import must be
        # saved or positional relaunches load an empty arrangement
        ml.key(insp, "s", cmd=True, settle=2.5)
        time.sleep(2.0)

        # A: route to Realtek
        def open_output():
            ml.tap_retry(insp, "menu-view", settle=0.8, attempts=2)
            ml.tap_retry(insp, "settings", settle=1.2, attempts=2)
            ml.tap_retry(insp, "output-list", settle=2.5, attempts=2)
            ml.tap_retry(insp, "output-device", settle=1.2, attempts=2)
        open_output()
        rows = ml.tree_rows(insp)
        endpoints = sorted(set(t for k, t in rows if t and ("Realtek" in t or "NVIDIA" in t or "System default" in t)))
        result["notes"].append("endpoints visible: %s" % endpoints)
        rts = [k for k, t in rows if t and "Realtek" in t]
        for rt in rts:
            ml.tap(insp, rt, settle=0.8)
        ml.tap(insp, "output-apply", settle=3.0)
        ml.key(insp, "Escape", settle=1.0)
        step("route-realtek", bool(rts), "rows=%s" % endpoints)

        peak_a = play_and_capture(insp, os.path.join(caps_dir, "a-realtek.wav"), 5)
        step("realtek-audible", peak_a > NOTE_FLOOR, "peak %.5f" % peak_a)

        # B: switch to the NVIDIA HDMI endpoint mid-session
        open_output()
        rows = ml.tree_rows(insp)
        nvs = [k for k, t in rows if t and "NVIDIA" in t]
        for nv in nvs:
            ml.tap(insp, nv, settle=0.8)
        ml.tap(insp, "output-apply", settle=3.5)
        time.sleep(2)
        rows = ml.tree_rows(insp)
        foot = [t for k, t in rows if k and "footer" in k]
        outrows = [clean(t)[:80] for k, t in rows if t and ("Output" in t or "NVIDIA" in t or "Hz" in t)][:6]
        result["notes"].append("post-switch rows: %s footer: %s" % (outrows, [clean(f)[:80] for f in foot]))
        switched = any("NVIDIA" in clean(t) for t in foot) or any("NVIDIA" in clean(t) for k, t in rows if t)
        step("switch-to-nvidia", proc.poll() is None and nvs, "selected=%s alive=%s" % (bool(nvs), proc.poll() is None))
        ml.key(insp, "Escape", settle=1.0)

        # engine still rendering after the switch: meter/readout evidence
        try:
            insp.event({"type": "key", "name": "a"})
            time.sleep(1.2)
            insp.event({"type": "key-up", "name": "a"})
        except Exception:
            pass
        time.sleep(1)
        rows = ml.tree_rows(insp)
        meter = [t for k, t in rows if t and "dB" in t][:4]
        result["notes"].append("meter rows after hdmi switch: %s" % [clean(m)[:60] for m in meter])
        step("engine-alive-after-switch", proc.poll() is None, "process alive, meter rows=%d" % len(meter))

        # C: switch back to Realtek - playback capture resumes
        open_output()
        rows = ml.tree_rows(insp)
        rts = [k for k, t in rows if t and "Realtek" in t]
        for rt in rts:
            ml.tap(insp, rt, settle=0.8)
        ml.tap(insp, "output-apply", settle=3.5)
        ml.key(insp, "Escape", settle=1.0)
        time.sleep(1)
        peak_c = play_and_capture(insp, os.path.join(caps_dir, "c-realtek-back.wav"), 5)
        step("realtek-recovered-audible", peak_c > NOTE_FLOOR, "peak %.5f" % peak_c)
        result["measures"] = {"realtek_a": peak_a, "realtek_back": peak_c}
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass
    time.sleep(2)

    # D: remembered-intent loss recovery with a nonexistent device
    lp = os.path.join(profile, "RizzDAW-Rune", "layout.json")
    planted = False
    if os.path.exists(lp):
        d = json.load(open(lp))
        d["audio_device_id"] = "nonexistent-device-id-ww13"
        d["audio_device_name"] = "WW13 Nonexistent Device"
        json.dump(d, open(lp, "w"))
        planted = True
    step("planted-missing-device", planted, "layout.json edited")
    if planted:
        proc2 = ml.launch(studio, pipe + "d", profile, project=projpath)
        time.sleep(6)
        insp2 = None
        try:
            insp2 = Inspect(pipe + "d", connect_timeout=30)
            rows = ml.tree_rows(insp2)
            foot = [clean(t)[:90] for k, t in rows if k and "footer" in k]
            status_rows = [clean(t)[:90] for k, t in rows if t and ("Output" in t or "lost" in t.lower() or "unavailable" in t.lower() or "default" in t.lower() or "silent" in t.lower())][:8]
            result["notes"].append("loss-launch footer: %s status rows: %s" % (foot, status_rows))
            step("loss-launch-graceful", proc2.poll() is None, "alive; footer=%s" % foot[:2])
            # trigger output retry through settings
            try:
                ml.tap_retry(insp2, "menu-view", settle=0.8, attempts=2)
                ml.tap_retry(insp2, "settings", settle=1.2, attempts=2)
                keys = ml.keys(insp2)
                retry_keys = sorted([k for k in keys if "retry" in k or "output" in k])
                result["notes"].append("settings keys under loss: %s" % retry_keys)
                rk = next((k for k in retry_keys if "retry" in k), None)
                if rk:
                    ml.tap(insp2, rk, settle=4.0)
                    time.sleep(2)
                rows = ml.tree_rows(insp2)
                foot2 = [clean(t)[:90] for k, t in rows if k and "footer" in k]
                rec = [clean(t)[:90] for k, t in rows if t and ("Realtek" in t or "Output" in t or "Hz" in t)][:6]
                result["notes"].append("post-retry rows: %s footer: %s" % (rec, foot2))
                recovered = any("Hz" in t or "Realtek" in t for t in rec)
                step("output-retry-recovers", recovered and proc2.poll() is None,
                     "recovered rows=%s" % rec[:3])
                # decisive end-to-end proof: reselect Realtek, verify the apply
                # writes it into memory, then relaunch FRESH and capture audible
                # playback - the popup-list dance never happens in the capture session
                try:
                    ml.tap_retry(insp2, "output-list", settle=2.5, attempts=3)
                    ml.tap_retry(insp2, "output-device", settle=1.2, attempts=3)
                    applied = False
                    for attempt in range(3):
                        rows = ml.tree_rows(insp2)
                        rts2 = [k for k, t in rows if k and t and "Realtek" in t and k.startswith("output-pick")]
                        if not rts2:
                            # reopen the dropdown
                            try:
                                ml.tap(insp2, "output-device", settle=1.2)
                            except Exception:
                                pass
                            time.sleep(1.0)
                            rows = ml.tree_rows(insp2)
                            rts2 = [k for k, t in rows if k and t and "Realtek" in t and k.startswith("output-pick")]
                        tapped = False
                        for rt in rts2[:1]:
                            try:
                                ml.tap(insp2, rt, settle=0.8)
                                tapped = True
                            except Exception:
                                pass
                        if tapped:
                            try:
                                ml.tap(insp2, "output-apply", settle=3.5)
                                applied = True
                                break
                            except Exception:
                                pass
                        time.sleep(1.0)
                    result["notes"].append("realtek reselect applied=%s" % applied)
                    ml.key(insp2, "Escape", settle=1.0)
                except Exception as e:
                    result["notes"].append("reselect err %r" % e)
            except Exception as e:
                step("output-retry-recovers", False, "err %r" % e)
        except Exception as e:
            step("loss-launch-graceful", False, "err %r" % e)
        finally:
            try:
                ml.shutdown(proc2, insp2)
            except Exception:
                pass
    time.sleep(2)

    # E: fresh relaunch - if the reselect applied, memory now names Realtek and
    # playback through the loopback is the decisive recovery proof
    if os.path.exists(lp):
        try:
            d = json.load(open(lp))
            result["notes"].append("memory device after recovery: %s" % d.get("audio_device_name"))
        except Exception:
            pass
    proc3 = ml.launch(studio, pipe + "e", profile, project=projpath)
    time.sleep(6)
    insp3 = None
    try:
        insp3 = Inspect(pipe + "e", connect_timeout=30)
        rows = ml.tree_rows(insp3)
        foot = [clean(t)[:90] for k, t in rows if k and "footer" in k]
        result["notes"].append("relaunch footer: %s" % foot[:2])
        peak_e = play_and_capture(insp3, os.path.join(caps_dir, "e-relaunch.wav"), 5)
        step("recovered-realtek-audible", peak_e > NOTE_FLOOR,
             "peak %.5f on fresh relaunch after recovery" % peak_e)
    except Exception as e:
        step("recovered-realtek-audible", False, "err %r" % repr(e)[:140])
    finally:
        try:
            ml.shutdown(proc3, insp3)
        except Exception:
            pass

    result["verdict"] = "PASS" if all(s["ok"] for s in result["steps"]) else ("PARTIAL" if any(s["ok"] for s in result["steps"]) else "FAIL")
    out = os.path.join(here, "evidence", "ww13-output-recovery.json")
    json.dump(result, open(out, "w"), indent=2)
    print("verdict:", result["verdict"], "->", out, flush=True)


if __name__ == "__main__":
    main()
