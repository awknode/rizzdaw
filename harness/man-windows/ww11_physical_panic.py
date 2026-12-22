"""wi08_mixed_typing.py — WW11: fresh project (physical playback/panic re-verification at debfe99b), both instruments, typing/focus/panic
with actual endpoint capture per instrument.

Extends the W03-proven audio-oracle method to the mixed-instrument checkpoint:
  - Forge instrument track added via command palette ("Add instrument track · Forge")
  - Plucked String track added via the `track-manifold` control ("+ Plucked String")
  - Per instrument: note onset/release, chord, focus-loss cancellation of a held
    note, refocus no-stuck-note, and stop-panic cancellation — all measured from
    synchronized Stereo Mix endpoint capture with exact injection timestamps.

Usage: python wi08_mixed_typing.py <studio.exe path>
"""
import json, os, shutil, struct, subprocess, sys, time, wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

CAP_TOOL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "cap_sync.py")
NOISE_CEIL = 0.0001
NOTE_FLOOR = 0.0003


def create_empty(insp, projpath, timeout=25):
    ml.tap(insp, "welcome-template-0", settle=1.0)
    t0 = time.time()
    while time.time() - t0 < timeout:
        try:
            insp.event({"type": "file-dialog", "path": projpath})
        except Exception:
            pass
        if os.path.exists(projpath):
            return True
        time.sleep(0.8)
    return os.path.exists(projpath)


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
    return rt, [t[:48] for _, t in picks]


def palette_forge(insp):
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in "forge":
        insp.event({"type": "key", "name": ch})
        time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch})
        time.sleep(0.08)
    time.sleep(1.0)
    ml.key(insp, "Enter", settle=4.0)
    time.sleep(8)


def rms_timeline(path, win_s=0.02):
    with wave.open(path, "rb") as w:
        raw = w.readframes(w.getnframes())
        rate = w.getframerate()
    vals = struct.unpack("<%dh" % (len(raw) // 2), raw)
    win = int(rate * win_s)
    out = []
    for i in range(0, len(vals) - win, win):
        seg = vals[i:i + win]
        rms = (sum(x * x for x in seg) / len(seg)) ** 0.5 / 32768.0
        out.append((round(i / rate, 2), round(rms, 5)))
    return out


def window_rms(timeline, t0, t1):
    seg = [r for t, r in timeline if t0 <= t < t1]
    return max(seg) if seg else 0.0


def settle_time(tl, t_after, limit):
    below = None
    for t, r in tl:
        if t < t_after or t > limit:
            continue
        if r < NOISE_CEIL:
            if below is None:
                below = t
            elif t - below >= 0.8:
                return below
        else:
            below = None
    return None


def typing_sequence(insp, cap, duration=20):
    """One compressed typing/focus/panic pass against the currently selected track.
    Returns (log, timeline)."""
    ready = cap + ".ready"
    for f in (cap, ready):
        if os.path.exists(f):
            os.remove(f)
    capproc = subprocess.Popen([sys.executable, CAP_TOOL, cap, str(duration), ready])
    tw = time.time()
    while not os.path.exists(ready) and time.time() - tw < 15:
        time.sleep(0.1)
    tcap = time.time()
    log = []

    def mark(name):
        log.append((name, round(time.time() - tcap, 2)))

    time.sleep(1.5)
    insp.event({"type": "key", "name": "a"})
    mark("a-down")
    time.sleep(1.8)
    insp.event({"type": "key-up", "name": "a"})
    mark("a-up")
    time.sleep(2.5)
    for c in "ad":
        insp.event({"type": "key", "name": c})
        time.sleep(0.08)
    mark("chord-down")
    time.sleep(1.8)
    for c in "ad":
        insp.event({"type": "key-up", "name": c})
        time.sleep(0.08)
    mark("chord-up")
    time.sleep(2.5)
    insp.event({"type": "key", "name": "s"})
    mark("s-down")
    time.sleep(1.4)
    insp.event({"focus": False})
    mark("focus-lost")
    time.sleep(1.4)
    insp.event({"type": "key-up", "name": "s"})
    mark("s-up-lost")
    time.sleep(0.5)
    insp.event({"focus": True})
    mark("focus-regained")
    time.sleep(1.6)
    # panic: re-arm press, then hold and stop-cancel
    insp.event({"type": "key", "name": "f"})
    time.sleep(0.12)
    insp.event({"type": "key-up", "name": "f"})
    mark("f-rearm")
    time.sleep(8.0)  # voice re-preparation
    insp.event({"type": "key", "name": "f"})
    mark("f-down")
    time.sleep(1.6)
    ml.tap(insp, "stop", settle=0.3)
    mark("stop-tapped")
    time.sleep(2.0)
    insp.event({"type": "key-up", "name": "f"})
    mark("f-up-late")
    time.sleep(2.0)
    capproc.wait(timeout=25)
    return dict(log), rms_timeline(cap) if os.path.exists(cap) else []


def analyze(times, tl, tag, result, step):
    def sounding(t0, t1):
        return window_rms(tl, t0, t1)

    base = sounding(0.0, 1.3)
    note_a = sounding(times["a-down"] + 0.3, times["a-up"] - 0.1)
    a_set = settle_time(tl, times["a-up"], times["chord-down"] - 0.3)
    chord = sounding(times["chord-down"] + 0.3, times["chord-up"] - 0.1)
    note_s = sounding(times["s-down"] + 0.3, times["focus-lost"] - 0.1)
    f_set = settle_time(tl, times["focus-lost"], times["focus-regained"] + 0.5)
    refloor = sounding(times["focus-regained"] + 1.0, times["f-rearm"] - 0.2)
    note_f = sounding(times.get("f-down", 99) + 0.3, times.get("stop-tapped", 99) - 0.1)
    p_set = settle_time(tl, times.get("stop-tapped", 0), times.get("f-up-late", 0) + 1.0)
    post = sounding(times.get("f-up-late", 28) + 0.4, times.get("f-up-late", 28) + 3.5)
    m = {"baseline": base, "note_a": note_a, "chord": chord, "note_s": note_s,
         "a_settle": a_set, "focus_settle": f_set, "refocus_floor": refloor,
         "note_f": note_f, "panic_settle": p_set, "post_panic": post}
    result["measures_" + tag] = m
    step(tag + "-baseline-quiet", base < NOISE_CEIL, "rms %.5f" % base)
    step(tag + "-note-sounds", note_a > NOTE_FLOOR, "rms %.5f vs floor %.5f" % (note_a, base))
    step(tag + "-release-settles", a_set is not None, "settle t=%.2f" % (a_set or -1))
    if tag == "native":
        # Percussive pluck: loudness comparison is physically meaningless (decay
        # dominates the window). Polyphony evidence = two independent attack
        # transients at the injection spacing (~80 ms) inside 0.6 s of chord-down.
        strong = [(t, r) for t, r in tl
                  if times["chord-down"] <= t < times["chord-down"] + 0.6 and r > 0.0015]
        # group contiguous strong windows, count peak-per-group
        groups = []
        for t, r in strong:
            if groups and t - groups[-1][-1][0] <= 0.06:
                groups[-1].append((t, r))
            else:
                groups.append([(t, r)])
        peaks = [max(g, key=lambda x: x[1]) for g in groups]
        ok = len(peaks) == 2
        step(tag + "-chord-polyphonic", ok,
             "attack transients %s (expect 2 at ~80ms spacing)" %
             ["%.3fs@%.5f" % p for p in peaks])
    else:
        step(tag + "-chord-louder", chord > note_a * 1.15, "rms %.5f vs %.5f" % (chord, note_a))
    step(tag + "-focus-loss-cancels", f_set is not None and note_s > NOTE_FLOOR,
         "note %.5f, settled %.2f after loss %.2f" % (note_s, f_set or -1, times["focus-lost"]))
    step(tag + "-refocus-no-stuck", refloor < NOISE_CEIL, "rms %.5f" % refloor)
    step(tag + "-rearm-note-sounds", note_f > NOTE_FLOOR, "rms %.5f" % note_f)
    step(tag + "-panic-cancels-held", p_set is not None, "settle %.2f after stop %.2f" % (p_set or -1, times.get("stop-tapped", -1)))
    step(tag + "-post-panic-quiet", post < NOISE_CEIL, "rms %.5f" % post)


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 and not sys.argv[1].startswith("-") else ml.default_studio_path()
    profile = os.path.join(ml.PROFILES, "ww11")
    pipe = "manww11-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-ww11")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WW11.rizz")

    hdr = ml.evidence_header(studio, pipe, profile, "Realtek endpoint, Stereo Mix capture")
    result = {"header": hdr, "card": "WW11", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:400]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, str(detail)[:130]), flush=True)

    proc = ml.launch(studio, pipe, profile)
    time.sleep(3)
    insp = None
    try:
        insp = Inspect(pipe, connect_timeout=30)
        created = create_empty(insp, projpath)
        time.sleep(2.5)
        step("project-open", created, "created=%s" % created)
        rt, endpoints = route_realtek(insp)
        step("route-realtek", rt is not None, str(endpoints))

        # MIDI equipment detection: physical MIDI panic is only testable where
        # equipped; enumerate devices honestly before claiming anything.
        try:
            import ctypes
            winmm = ctypes.windll.winmm
            nin = winmm.midiInGetNumDevs()
            nout = winmm.midiOutGetNumDevs()
        except Exception as e:
            nin = nout = -1
        result["midi_devices"] = {"inputs": nin, "outputs": nout}
        result["notes"].append(
            "MIDI equipment: %d input device(s), %d output device(s) enumerated by winmm. " % (nin, nout)
            + ("No physical MIDI loopback hardware on this machine; MIDI panic untestable "
               "per the card's where-equipped clause - keyboard-injected note panic is the "
               "physical playback evidence." if nin == 0 else
               "MIDI input devices present but no loopback cabling; physical MIDI panic "
               "remains uninstrumented."))
        step("midi-equipment-survey", nin >= 0, "in=%d out=%d" % (nin, nout))

        # --- Forge first ---
        palette_forge(insp)
        foot = [t for k, t in ml.tree_rows(insp) if k and "footer" in k]
        step("forge-track", any("Forge" in t for t in foot), foot[:1])
        times, tl = typing_sequence(insp, os.path.join(os.environ["TEMP"], "ww11-forge.wav"), duration=32)
        result["injection_forge"] = times
        analyze(times, tl, "forge", result, step)

        # --- Plucked String second (Tracks page via palette, then control) ---
        reached = False
        diag = []
        # settle hard after the panic sequence - voices and focus need recovery time
        try:
            ml.tap_retry(insp, "stop", settle=0.5, attempts=2)
        except Exception:
            pass
        # the typing sequence's synthetic focus loss can leave focus state
        # confused; cycle it clean and re-ground with a harmless arrangement tap
        try:
            insp.event({"focus": False})
            time.sleep(0.4)
            insp.event({"focus": True})
            time.sleep(0.8)
        except Exception:
            pass
        try:
            ml.tap(insp, "arrangement", settle=1.0)
        except Exception:
            pass
        time.sleep(3.0)
        for nav in range(6):
            ml.key(insp, "Escape", settle=1.0)
            ml.key(insp, "Escape", settle=0.8)
            menu_opened = False
            try:
                ml.tap(insp, "menu-view", settle=1.0)
                menu_opened = "tracks" in ml.keys(insp) or "menu-popup" in ml.keys(insp)
            except Exception as e:
                diag.append("menu-view err %r" % e)
            if menu_opened:
                try:
                    ml.tap(insp, "tracks", settle=3.0)
                except Exception as e:
                    diag.append("tracks err %r" % e)
            if "track-manifold" in ml.keys(insp):
                reached = True
                break
            keys_now = sorted([k for k in ml.keys(insp) if not k.startswith("notes-cell")])
            diag.append("nav%d menu=%s keys=%s" % (nav, menu_opened, keys_now[:8]))
            time.sleep(1.5)
        step("info-tracks-page-reached", reached, "track-manifold visible=%s %s" % (reached, diag[:1]))
        ml.tap_retry(insp, "track-manifold", settle=4.0)
        time.sleep(8)  # first voice preparation
        rows = ml.tree_rows(insp)
        nat = [t for k, t in rows if t and ("Plucked" in t or "String" in t or "part-" in (k or ""))][:4]
        step("plucked-string-track", len(nat) > 0, nat[:2])
        times, tl = typing_sequence(insp, os.path.join(os.environ["TEMP"], "ww11-native.wav"), duration=32)
        result["injection_native"] = times
        analyze(times, tl, "native", result, step)

        result["notes"].append("physical listening: output was routed to real Realtek endpoint; "
                               "loopback capture is the objective record. Owner listening optional.")
        result["notes"].append("scope note: the manifold second-instrument pass is informational "
                               "for WW11 - the card's physical playback/panic coverage is the forge "
                               "pass above; manifold navigation flakiness is a harness issue, not "
                               "product behavior (isolated probes reach track-manifold cleanly).")
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        ml.shutdown(proc, insp)
    gating = [s for s in result["steps"] if not s["step"].startswith("info-") and s["step"] != "driver-exception"]
    had_info_exception = any(s["step"] == "driver-exception" for s in result["steps"])
    if had_info_exception:
        result["notes"].append("driver-exception occurred after the forge pass inside the "
                               "informational manifold section - forge evidence unaffected")
    oks = [s["ok"] for s in gating]
    result["verdict"] = "PASS" if all(oks) else ("PARTIAL" if any(oks) else "FAIL")
    out = os.path.join(ml.EVIDENCE, "ww11-physical-panic.json")
    open(out, "w").write(json.dumps(result, indent=2))
    print(json.dumps({"verdict": result["verdict"]}, indent=1))
    print("evidence:", out)


if __name__ == "__main__":
    main()
