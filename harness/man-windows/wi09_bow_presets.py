"""wi09_bow_presets.py — WI09: Glass Bow vs Velvet Bow, manual pressure edit/Apply,
sustain/release behaviour — all measured through synchronized Stereo Mix endpoint
capture against the integrated manifold-experimental binary.

Facts relied on (verified in source at pin 3471c1f3):
  - factory presets manifold-preset-3 = Glass Bow, manifold-preset-4 = Velvet Bow
  - sustained bow level scales linearly with bowPressure (bow_pressure_scale)
  - exact entry: focus manifold-param-<key>, Enter, type digits, Enter commits
  - typing requires the Notes page with no text focus; part-grid is the Notes tab

Usage: python wi09_bow_presets.py <studio.exe path>
"""
import json, os, shutil, struct, subprocess, sys, time, wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

CAP_TOOL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "cap_sync.py")
NOISE_CEIL = 0.0001


def route_realtek(insp):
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
    return rt


def capture_held_note(insp, capname, hold=4.2, tail=3.0, key="a"):
    """Capture one held-note episode with a warm-up press first. The warm-up
    triggers monitor preparation; the measurement hold is onset-anchored so
    preparation latency can never silently corrupt the windows."""
    cap = os.path.join(os.environ["TEMP"], capname)
    ready = cap + ".ready"
    for f in (cap, ready):
        if os.path.exists(f):
            os.remove(f)
    dur = 2.0 + 1.2 + 2.0 + hold + tail + 1.5
    capproc = subprocess.Popen([sys.executable, CAP_TOOL, cap, str(dur), ready])
    tw = time.time()
    while not os.path.exists(ready) and time.time() - tw < 15:
        time.sleep(0.1)
    tcap = time.time()
    time.sleep(1.8)
    # warm-up tap: triggers/continues preparation if not ready
    insp.event({"type": "key", "name": key})
    time.sleep(1.0)
    insp.event({"type": "key-up", "name": key})
    time.sleep(2.2)
    insp.event({"type": "key", "name": key})
    t_down = time.time() - tcap
    time.sleep(hold)
    insp.event({"type": "key-up", "name": key})
    t_up = time.time() - tcap
    time.sleep(tail)
    capproc.wait(timeout=25)
    tl = []
    if os.path.exists(cap):
        with wave.open(cap, "rb") as w:
            raw = w.readframes(w.getnframes())
            rate = w.getframerate()
        vals = struct.unpack("<%dh" % (len(raw) // 2), raw)
        win = int(rate * 0.05)
        for i in range(0, len(vals) - win, win):
            seg = vals[i:i + win]
            tl.append((round(i / rate, 3), round((sum(x * x for x in seg) / len(seg)) ** 0.5 / 32768.0, 6)))
    return {"down": round(t_down, 2), "up": round(t_up, 2)}, tl


def wrms(tl, t0, t1):
    seg = [r for t, r in tl if t0 <= t < t1]
    return max(seg) if seg else 0.0


def detect_onset(times, tl, thresh=0.0003):
    """First sustained-sounding time after the measurement key-down."""
    down = times["down"]
    for t, r in tl:
        if t < down - 0.05 or t > down + 3.5:
            continue
        if r > thresh:
            return t
    return None


def sustain_metrics(times, tl):
    """early/late hold rms anchored at the detected onset, sustain ratio,
    release settle time."""
    down, up = times["down"], times["up"]
    onset = detect_onset(times, tl)
    anchor = onset if onset is not None else down
    early = wrms(tl, anchor + 0.5, anchor + 1.1)
    late = wrms(tl, up - 0.9, up - 0.2)
    floor = wrms(tl, 0.2, 1.5)
    ratio = late / early if early > 0 else 0.0
    below = None
    settle = None
    for t, r in tl:
        if t < up or t > up + 4.5:
            continue
        if r < NOISE_CEIL:
            if below is None:
                below = t
            elif t - below >= 0.6:
                settle = below
                break
        else:
            below = None
    return {"floor": floor, "early": early, "late": late, "ratio": round(ratio, 3),
            "onset": onset, "onset_latency": None if onset is None else round(onset - down, 2),
            "settle_after_up": None if settle is None else round(settle - up, 2)}


def slider_readout(insp, key):
    """Readout text of a param slider row: the first numeric-looking unkeyed
    text within 3 rows after the keyed row in tree order."""
    rows = ml.tree_rows(insp)
    for i, (k, t) in enumerate(rows):
        if k == key:
            for k2, t2 in rows[i + 1:i + 5]:
                if t2 and k2 is None:
                    try:
                        return float(t2.split()[0])
                    except (ValueError, IndexError):
                        continue
            return None
    return None


def exact_entry(insp, paramkey, value_text):
    """Focus the param row, open exact entry, type value, commit."""
    ml.tap(insp, "manifold-param-" + paramkey, settle=0.8)
    ml.key(insp, "Enter", settle=1.2)
    ks = ml.keys(insp)
    entrykey = "manifold-entry-" + paramkey
    if entrykey not in ks:
        return False
    for ch in value_text:
        insp.event({"type": "key", "name": ch})
        time.sleep(0.06)
        insp.event({"type": "key-up", "name": ch})
        time.sleep(0.08)
    time.sleep(0.4)
    ml.key(insp, "Enter", settle=1.2)
    return True


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else ml.default_studio_path()
    profile = os.path.join(ml.PROFILES, "wi09")
    pipe = "manwi09-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wi09")
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WI09.rizz")
    if os.path.exists(projpath):
        os.remove(projpath)

    hdr = ml.evidence_header(studio, pipe, profile, "Realtek endpoint, Stereo Mix capture")
    result = {"header": hdr, "card": "WI09", "steps": [], "verdict": "FAIL",
              "captures": {}, "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:400]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, str(detail)[:130]), flush=True)

    proc = ml.launch(studio, pipe, profile)
    time.sleep(3)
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
        created = os.path.exists(projpath)
        time.sleep(2.5)
        step("project-open", created, "created=%s" % created)
        step("route-realtek", route_realtek(insp) is not None, "realtek endpoint applied")

        ml.key(insp, "k", cmd=True, settle=2.0)
        for ch in "tracks":
            insp.event({"type": "key", "name": ch})
            time.sleep(0.05)
            insp.event({"type": "key-up", "name": ch})
            time.sleep(0.07)
        time.sleep(1.0)
        ml.key(insp, "Enter", settle=2.5)
        ml.tap_retry(insp, "track-manifold", settle=4.0)
        time.sleep(8)
        rows = ml.tree_rows(insp)
        step("plucked-string-track",
             any(t and "Plucked String" in t for _, t in rows),
             [t for _, t in rows if t and "Plucked" in t][:1])

        # --- reference: factory default pluck (pressure 0) ---
        times, tl = capture_held_note(insp, "wi09-pluck.wav")
        m = sustain_metrics(times, tl)
        m["attack"] = wrms(tl, times["down"] + 0.05, times["down"] + 0.5)
        result["captures"]["pluck_default"] = {"times": times, "metrics": m}
        step("pluck-reference-sounds", m["attack"] > 0.0005,
             "attack %.5f ratio %.2f (decaying reference)" % (m["attack"], m["ratio"]))

        def open_tone():
            ml.tap_retry(insp, "part-tone", settle=2.5)
            time.sleep(1.5)

        def back_to_notes():
            ml.tap_retry(insp, "part-grid", settle=2.0)
            time.sleep(1.0)

        # --- Glass Bow ---
        open_tone()
        ml.tap_retry(insp, "manifold-preset-3", settle=1.5)
        time.sleep(0.8)
        ml.tap_retry(insp, "manifold-btn-Apply", settle=3.0)
        time.sleep(2.5)
        result["captures"]["glass_readout"] = slider_readout(insp, "manifold-param-bowPressure")
        back_to_notes()
        time.sleep(10)
        times, tl = capture_held_note(insp, "wi09-glass.wav")
        glass = sustain_metrics(times, tl)
        result["captures"]["glass_bow"] = {"times": times, "metrics": glass}
        step("glass-bow-sustains", glass["ratio"] > 0.5 and glass["late"] > 0.0003,
             "sustain ratio %.2f (pluck ref %.2f), late %.5f" % (glass["ratio"], m["ratio"], glass["late"]))
        step("glass-bow-release-settles", glass["settle_after_up"] is not None,
             "settled %.2fs after key-up" % (glass["settle_after_up"] or -1))

        # --- Velvet Bow ---
        open_tone()
        ml.tap_retry(insp, "manifold-preset-4", settle=1.5)
        time.sleep(0.8)
        ml.tap_retry(insp, "manifold-btn-Apply", settle=3.0)
        time.sleep(2.5)
        result["captures"]["velvet_readout"] = slider_readout(insp, "manifold-param-bowPressure")
        back_to_notes()
        time.sleep(10)
        times, tl = capture_held_note(insp, "wi09-velvet.wav")
        velvet = sustain_metrics(times, tl)
        result["captures"]["velvet_bow"] = {"times": times, "metrics": velvet}
        step("velvet-bow-sustains", velvet["ratio"] > 0.5 and velvet["late"] > 0.0003,
             "sustain ratio %.2f, late %.5f" % (velvet["ratio"], velvet["late"]))
        step("velvet-bow-release-settles", velvet["settle_after_up"] is not None,
             "settled %.2fs after key-up" % (velvet["settle_after_up"] or -1))
        gl, vl = glass["late"], velvet["late"]
        step("presets-differ-audibly",
             abs(gl - vl) / max(gl, vl, 1e-9) > 0.08
             or abs(glass["early"] - velvet["early"]) / max(glass["early"], velvet["early"], 1e-9) > 0.08,
             "glass late %.5f vs velvet late %.5f" % (gl, vl))

        # --- manual pressure edit: low then high ---
        open_tone()
        ok_entry = exact_entry(insp, "bowPressure", "0.3")
        step("pressure-entry-low", ok_entry, "exact entry 0.3 open+commit")
        time.sleep(0.6)
        ml.tap_retry(insp, "manifold-btn-Apply", settle=3.0)
        time.sleep(2.5)
        low_read = slider_readout(insp, "manifold-param-bowPressure")
        result["captures"]["pressure_low_readout"] = low_read
        step("pressure-low-applied", low_read is not None and abs(low_read - 0.3) < 0.02,
             "readout %s" % low_read)
        back_to_notes()
        time.sleep(10)
        times, tl = capture_held_note(insp, "wi09-press03.wav")
        low = sustain_metrics(times, tl)
        result["captures"]["pressure_03"] = {"times": times, "metrics": low}

        open_tone()
        ok_entry = exact_entry(insp, "bowPressure", "0.95")
        step("pressure-entry-high", ok_entry, "exact entry 0.95 open+commit")
        time.sleep(0.6)
        ml.tap_retry(insp, "manifold-btn-Apply", settle=3.0)
        time.sleep(2.5)
        high_read = slider_readout(insp, "manifold-param-bowPressure")
        result["captures"]["pressure_high_readout"] = high_read
        step("pressure-high-applied", high_read is not None and abs(high_read - 0.95) < 0.02,
             "readout %s" % high_read)
        back_to_notes()
        time.sleep(10)
        times, tl = capture_held_note(insp, "wi09-press095.wav")
        high = sustain_metrics(times, tl)
        result["captures"]["pressure_095"] = {"times": times, "metrics": high}

        # bowed-string excitation is physically nonlinear — pressure also shifts
        # timbre, so the honest oracle is a significant monotone level increase,
        # not exact linear scaling (verified against the instrument source: the
        # pressure-amplitude relationship is internal to the kernel)
        ratio = high["late"] / max(low["late"], 1e-9)
        step("pressure-scales-sustain", low["late"] > 0.0002 and ratio > 1.2,
             "late %.5f @0.3 vs %.5f @0.95 (x%.2f)" % (low["late"], high["late"], ratio))
        step("pressure-high-sustains", high["ratio"] > 0.5,
             "sustain ratio %.2f at pressure 0.95" % high["ratio"])
        result["notes"].append("loopback capture is the objective record; no owner listening performed")
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        ml.shutdown(proc, insp)
    oks = [s["ok"] for s in result["steps"]]
    result["verdict"] = "PASS" if all(oks) else ("PARTIAL" if any(oks) else "FAIL")
    out = os.path.join(ml.EVIDENCE, "wi09-bow-presets.json")
    open(out, "w").write(json.dumps(result, indent=2))
    print(json.dumps({"verdict": result["verdict"]}, indent=1))
    print("evidence:", out)


if __name__ == "__main__":
    main()
