"""w03_musical_typing.py — W03: musical typing focus / lost-key-up / panic.

Audio-oracle design (validated against base-S, 2026-12-22):
  Output is routed to the Realtek endpoint explicitly (the machine default is
  the ASUS/NVIDIA monitor path, which Stereo Mix does not mirror), then
  Stereo Mix captures the digital output while typing keys are injected as
  key/key-up pairs. Note energy vs noise floor is the objective oracle —
  independent of UI text surfaces (the creation notice masks typing status
  in the footer, and the keybed status element is not in the a11y tree on
  the notes page; both verified experimentally).

  Focus-loss semantics (typing.rs): focus(false) cancels typing — a held
  note must stop sounding. Focus(true) after a lost key-up must not
  resurrect or stick notes.

Usage: python w03_musical_typing.py [studio.exe path]
"""
import json, os, shutil, struct, subprocess, sys, time, wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

CAP_TOOL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "cap_sync.py")


def verdict_of(result):
    oks = [s["ok"] for s in result["steps"]]
    return "PASS" if all(oks) else ("PARTIAL" if any(oks) else "FAIL")

NOISE_CEIL = 0.0001   # noise floor observed ~0.00002
NOTE_FLOOR = 0.0003   # single note observed ~0.0007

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
        time.sleep(1.0)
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

def forge_track(insp):
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in "forge":
        insp.event({"type": "key", "name": ch})
        time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch})
        time.sleep(0.08)
    time.sleep(1.0)
    ml.key(insp, "Enter", settle=4.0)
    time.sleep(8)  # monitor voice preparation

def rms_timeline(path, win_s=0.25):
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

def main():
    studio = sys.argv[1] if len(sys.argv) > 1 and not sys.argv[1].startswith("-") else ml.default_studio_path()
    profile = os.path.join(ml.PROFILES, "w03")
    pipe = "manw03-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-w03")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "W03.rizz")
    cap = os.path.join(os.environ["TEMP"], "w03-capture.wav")

    hdr = ml.evidence_header(studio, pipe, profile, "Realtek endpoint explicit, Stereo Mix digital capture")
    result = {"header": hdr, "card": "W03", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:400]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, str(detail)[:130]), flush=True)

    proc = ml.launch(studio, pipe, profile)
    time.sleep(3)
    try:
        insp = Inspect(pipe, connect_timeout=30)
    except Exception as e:
        step("connect", False, repr(e))
        return finish(result, proc, None)
    try:
        run_body(insp, proc, result, projpath, cap, step)
    except Exception as e:
        step("driver-exception", False, repr(e)[:200])
    result["verdict"] = verdict_of(result)
    finish(result, proc, insp)

def run_body(insp, proc, result, projpath, cap, step):

        created = create_empty(insp, projpath)
        time.sleep(3)
        step("project-open", created and "arrangement" in ml.keys(insp), "created=%s" % created)

        rt, endpoints = route_realtek(insp)
        step("route-realtek", rt is not None, "endpoints: %s" % endpoints)
        result["endpoints"] = endpoints

        forge_track(insp)
        rows = ml.tree_rows(insp)
        foot = [t for k, t in rows if k and "footer" in k]
        step("forge-track-created", any("Forge" in t for t in foot), foot[:1])

        # Capture timeline:
        #   0.0-1.5  silence baseline
        #   1.5      'a' down          -> note onset
        #   3.5      'a' up            -> note release
        #   4.5      chord a+d+g down  -> louder onset
        #   7.0      chord up          -> release
        #   8.0      's' down          -> note onset
        #   9.5      focus LOST        -> must cancel: silence even though no key-up
        #  11.0      's' up (lost key-up arrives unfocused)
        #  11.5      focus regained   -> must stay silent (no stuck note)
        ready = os.path.join(os.environ["TEMP"], "w03-cap-ready")
        if os.path.exists(ready):
            os.remove(ready)
        capproc = subprocess.Popen([sys.executable, CAP_TOOL, cap, "34", ready])
        twait = time.time()
        while not os.path.exists(ready) and time.time() - twait < 15:
            time.sleep(0.1)
        result["notes"].append("capture startup lag: %.2fs" % (time.time() - twait))

        # injection log: exact wall-clock offsets from capture t0
        tcap = time.time()  # capture t0 approximation: ready flag written at record start
        log = []
        def mark(name):
            log.append((name, round(time.time() - tcap, 2)))
        time.sleep(1.5)
        insp.event({"type": "key", "name": "a"})
        mark("a-down")
        time.sleep(2.0)
        insp.event({"type": "key-up", "name": "a"})
        mark("a-up")
        time.sleep(3.0)
        for c in "adg":
            insp.event({"type": "key", "name": c})
            time.sleep(0.08)
        mark("chord-down")
        time.sleep(2.2)
        for c in "adg":
            insp.event({"type": "key-up", "name": c})
            time.sleep(0.08)
        mark("chord-up")
        time.sleep(3.0)
        insp.event({"type": "key", "name": "s"})
        mark("s-down")
        time.sleep(1.5)
        insp.event({"focus": False})
        mark("focus-lost")
        time.sleep(1.5)
        insp.event({"type": "key-up", "name": "s"})
        mark("s-up-lost")
        time.sleep(0.5)
        insp.event({"focus": True})
        mark("focus-regained")
        time.sleep(1.5)
        # panic phase: re-arm typing (begin() re-prepares after cancel), then
        # a held note must die when stop_transport triggers typing::cancel ->
        # ctl.panic_monitor() -> voice.panic() even though key-up never precedes it
        insp.event({"type": "key", "name": "f"})
        time.sleep(0.15)
        insp.event({"type": "key-up", "name": "f"})
        mark("f-rearm-tap")
        time.sleep(9.5)  # monitor voice re-preparation
        insp.event({"type": "key", "name": "f"})
        mark("f-down")
        time.sleep(2.0)
        ml.tap(insp, "stop", settle=0.3)
        mark("stop-tapped")
        time.sleep(2.5)
        insp.event({"type": "key-up", "name": "f"})
        mark("f-up-late")
        time.sleep(3.5)
        capproc.wait(timeout=25)
        result["injection_log"] = log

        tl = rms_timeline(cap, win_s=0.1)
        result["rms_timeline"] = tl
        times = dict(log)

        def sounding(t0, t1):
            return window_rms(tl, t0, t1)

        def settle_time(t_after, limit):
            """first time after t_after where rms drops below NOISE_CEIL and stays 1s"""
            below = None
            for t, r in tl:
                if t < t_after or t > limit:
                    continue
                if r < NOISE_CEIL:
                    if below is None:
                        below = t
                    elif t - below >= 1.0:
                        return below
                else:
                    below = None
            return None

        base = sounding(0.0, 1.3)
        note_a = sounding(times["a-down"] + 0.3, times["a-up"] - 0.1)
        a_settle = settle_time(times["a-up"], times["chord-down"] - 0.3)
        chord = sounding(times["chord-down"] + 0.4, times["chord-up"] - 0.1)
        c_settle = settle_time(times["chord-up"], times["s-down"] - 0.3)
        note_s = sounding(times["s-down"] + 0.3, times["focus-lost"] - 0.1)
        f_settle = settle_time(times["focus-lost"], times["focus-regained"] + 0.5)
        tail_end = times["focus-regained"] + 2.0
        endfloor = sounding(tail_end, 17.8)
        note_f = sounding(times["f-down"] + 0.3, times["stop-tapped"] - 0.15)
        p_settle = settle_time(times["stop-tapped"], times["f-up-late"] + 1.0)
        post_panic = sounding(times["f-up-late"] + 0.5, 33.5)
        result["measures"] = {
            "baseline": base, "note_a": note_a, "a_settle_time": a_settle,
            "chord_adg": chord, "chord_settle_time": c_settle,
            "note_s": note_s, "focus_cancel_settle_time": f_settle,
            "end_floor": endfloor,
            "note_f_rearmed": note_f, "stop_panic_settle_time": p_settle,
            "post_panic_floor": post_panic}

        step("baseline-quiet", base < NOISE_CEIL, "rms %.5f" % base)
        step("note-a-sounds", note_a > NOTE_FLOOR, "rms %.5f vs floor %.5f" % (note_a, base))
        step("release-a-settles", a_settle is not None, "settled at t=%.2f (up at %.2f)" % (a_settle or -1, times["a-up"]))
        step("chord-adg-sounds", chord > note_a * 1.2, "rms %.5f vs single %.5f" % (chord, note_a))
        step("release-chord-settles", c_settle is not None, "settled at t=%.2f" % (c_settle or -1))
        step("note-s-sounds", note_s > NOTE_FLOOR, "rms %.5f" % note_s)
        step("focus-loss-cancels-note", f_settle is not None,
             "settled at t=%.2f after focus loss at %.2f (key never released)" % (f_settle or -1, times["focus-lost"]))
        step("refocus-no-stuck-note", endfloor < NOISE_CEIL, "rms %.5f after refocus" % endfloor)
        step("rearm-note-f-sounds", note_f > NOTE_FLOOR, "rms %.5f (typing re-armed after cancel)" % note_f)
        step("stop-panic-cancels-held-note", p_settle is not None,
             "settled at t=%.2f after stop at %.2f (key never released)" % (p_settle or -1, times["stop-tapped"]))
        step("post-panic-no-stuck-note", post_panic < NOISE_CEIL, "rms %.5f" % post_panic)

        # panic control surface: record whether midi-panic exists on any reachable page
        ks = ml.keys(insp)
        result["notes"].append("midi-panic in tree on final page: %s" % ("midi-panic" in ks))
        result["notes"].append("typing panic semantics verified via stop_transport -> typing::cancel -> "
                               "ctl.panic_monitor() -> voice.panic() (monitor.rs reset_if_requested). "
                               "The separate midi-panic button (record page) is MIDI-input-scoped per code: "
                               "panic_input -> input.panic -> release_all/clear_monitor_events, which does "
                               "NOT call ctl.panic_monitor; it cannot be reached without leaving the typing "
                               "context (keybed eligible only on Devices page/bottom-tab), so its effect on "
                               "typing-held notes is answered by code inspection: none by design.")

        oks = [s["ok"] for s in result["steps"]]



def finish(result, proc, insp):
    ml.shutdown(proc, insp)
    out = os.path.join(ml.EVIDENCE, "w03-musical-typing.json")
    open(out, "w").write(json.dumps(result, indent=2))
    print(json.dumps({"verdict": result["verdict"]}, indent=1))
    print("evidence:", out)

if __name__ == "__main__":
    main()
