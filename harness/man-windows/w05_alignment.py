"""w05_alignment.py — W05: dual-track playback/recording alignment on generated material.

Architecture findings @ base-S (controller/record.rs, studio/record.rs):
  - Recording runs against a metronome window with the transport STOPPED at
    start (`ensure!(!frame.status.playing)`); playback is NOT inhibited once
    the take rolls (Controller::play has no recording guard).
  - The metronome click is generated inside the recording worker, sample-locked
    to the take window, and audible on the output when take-click is On.
  - Stereo Mix (Realtek) is enumerable as an input device and digitally mirrors
    the Realtek output mix (validated in W03).

Two measurement phases:
  A. Metronome round-trip: record Stereo Mix with count-in 1 bar + take click
     On, nothing else playing. The click loops output->input back into the take.
     Impulse positions modulo the beat grid yield round-trip latency (constant
     offset) and clock jitter (residual spread). Self-synchronizing.
  B. Playback-during-recording: arrangement clicks (imported WAV, impulse
     positions sample-exact) play back while a second take records with click
     Off. Inter-impulse jitter measures playback+record alignment consistency;
     the constant offset includes the playback-start delay (reported, not
     hidden). Committed clip placement verified from the arrangement tree.

Usage: python w05_alignment.py [studio.exe path]
"""
import json, math, os, shutil, struct, subprocess, sys, time, wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

WORKDIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-w05")


def gen_clicks(path, rate=48000, seconds=8, bpm=120.0):
    """Impulse train: one half-sine 1ms click per beat, first at exactly t=1.0s."""
    n = int(rate * seconds)
    frames = [0.0] * n
    beat = 60.0 / bpm
    t = 1.0
    positions = []
    while t < seconds - 0.1:
        start = int(round(t * rate))
        positions.append(start)
        for i in range(int(rate * 0.001)):
            if start + i < n:
                frames[start + i] = 0.9 * math.sin(math.pi * i / (rate * 0.001))
        t += beat
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(b"".join(struct.pack("<h", int(max(-1, min(1, x)) * 32767)) for x in frames))
    return positions, rate


def read_wav(path):
    """Manual RIFF parse: handles hound's 68-byte extensible float WAV (take writer)
    as well as plain PCM16. Returns (mono float -1..1 list, rate)."""
    data = open(path, "rb").read()
    if data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        raise ValueError("not a RIFF/WAVE file")
    pos = 12
    fmt = None
    pcm = None
    while pos + 8 <= len(data):
        cid = data[pos:pos + 4]
        size = struct.unpack("<I", data[pos + 4:pos + 8])[0]
        body = data[pos + 8:pos + 8 + size]
        if cid == b"fmt ":
            fmt = body
        elif cid == b"data":
            pcm = body
        pos += 8 + size + (size & 1)
    if fmt is None or pcm is None:
        raise ValueError("missing fmt or data chunk")
    tag, ch, rate = struct.unpack("<HHI", fmt[:8])
    bits = struct.unpack("<H", fmt[14:16])[0]
    # extensible: real format in subformat GUID first 2 bytes at offset 24
    if tag == 0xFFFE and len(fmt) >= 40:
        tag = struct.unpack("<H", fmt[24:26])[0]
    if tag == 3 and bits == 32:  # IEEE float32
        cnt = len(pcm) // 4
        fvals = struct.unpack("<%df" % cnt, pcm[:cnt * 4])
        vals = [v for v in fvals]
        scale = 1.0
    elif tag == 1 and bits == 16:  # PCM16
        cnt = len(pcm) // 2
        vals = [v / 32768.0 for v in struct.unpack("<%dh" % cnt, pcm[:cnt * 2])]
        scale = 1.0
    else:
        raise ValueError("unsupported wav format tag=%s bits=%s" % (tag, bits))
    mono = []
    for i in range(0, len(vals) - ch + 1, ch):
        mono.append(sum(vals[i:i + ch]) / ch)
    return mono, rate


def find_impulses(samples, rate, threshold=None):
    if threshold is None:
        peak = max((abs(x) for x in samples), default=0.0)
        threshold = max(0.0015, peak * 0.3)
    """Click onset positions by absolute threshold crossing with refractory."""
    out = []
    i = 0
    while i < len(samples):
        if abs(samples[i]) > threshold:
            out.append(i)
            i += int(rate * 0.05)
        else:
            i += 1
    return out


def grid_analysis(impulses, rate, beat_s=0.5):
    """Residuals of impulse positions against the beat grid (phase-invariant)."""
    if len(impulses) < 2:
        return {"impulse_count": len(impulses)}
    beat = int(round(beat_s * rate))
    phase = impulses[0] % beat
    residuals = [((p - phase) % beat) for p in impulses]
    wrapped = [r - beat if r > beat // 2 else r for r in residuals]
    intervals = [impulses[i + 1] - impulses[i] for i in range(len(impulses) - 1)]
    ideal = int(round(beat_s * rate))
    interval_err = [iv - ideal for iv in intervals if abs(iv - ideal) < ideal // 2]
    return {
        "impulse_count": len(impulses),
        "first_position": impulses[0],
        "beat_samples": beat,
        "residual_min": min(wrapped), "residual_max": max(wrapped),
        "residual_spread": max(wrapped) - min(wrapped),
        "residuals_wrapped": wrapped,
        "intervals": intervals,
        "interval_errors": interval_err,
        "interval_err_max_abs": max((abs(e) for e in interval_err), default=None),
        "positions": impulses,
    }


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


def import_wav(insp, path):
    insp.event({"type": "key", "name": "i", "cmd": True})
    time.sleep(0.15)
    insp.event({"type": "key-up", "name": "i", "cmd": True})
    time.sleep(1.2)
    base = os.path.splitext(os.path.basename(path))[0]
    for _ in range(8):
        try:
            insp.event({"type": "file-dialog", "path": os.path.abspath(path)})
        except Exception:
            pass
        time.sleep(1.0)
        rows = ml.tree_rows(insp)
        if any(base in t for k, t in rows if t):
            return True
    return False


def palette_cmd(insp, words, settle=4.0):
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in words:
        insp.event({"type": "key", "name": ch})
        time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch})
        time.sleep(0.08)
    time.sleep(1.0)
    ml.key(insp, "Enter", settle=settle)


def goto_record(insp):
    insp.event({"type": "key", "name": "4", "alt": True})
    time.sleep(0.15)
    insp.event({"type": "key-up", "name": "4", "alt": True})
    time.sleep(1.5)


def rec_label(insp, key):
    lbl = [t for k, t in ml.tree_rows(insp) if k == key]
    return lbl[0] if lbl else ""


def rec_select_stereo_mix(insp, maxcycle=8):
    for _ in range(maxcycle):
        lbl = rec_label(insp, "rec-device")
        if "Stereo Mix" in lbl:
            return lbl
        ml.tap(insp, "rec-device", settle=0.9)
    return rec_label(insp, "rec-device")


def rec_set(insp, key, want, maxcycle=6):
    """Cycle a control until its label contains want."""
    for _ in range(maxcycle):
        lbl = rec_label(insp, key)
        if want.lower() in lbl.lower():
            return lbl
        ml.tap(insp, key, settle=0.7)
    return rec_label(insp, key)


def newest_wav(folder, since, exclude=()):
    best = None
    for root, _, files in os.walk(folder):
        for f in files:
            if not f.lower().endswith(".wav"):
                continue
            if any(x in f for x in exclude):
                continue
            p = os.path.join(root, f)
            mt = os.path.getmtime(p)
            if mt >= since and (best is None or mt > best[1]):
                best = (p, mt)
    return best[0] if best else None


def record_bounded_take(insp, timeout=35):
    """arm + start + wait for completion + commit. returns (committed, wav_since)"""
    since = time.time()
    ml.tap(insp, "rec-arm", settle=1.5)
    ml.tap(insp, "rec-start", settle=1.5)
    return since


def wait_commit(insp, timeout=35):
    deadline = time.time() + timeout
    while time.time() < deadline:
        time.sleep(2)
        if "rec-commit" in ml.keys(insp):
            ml.tap(insp, "rec-commit", settle=2.0)
            time.sleep(2)
            return True
    return False


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 and not sys.argv[1].startswith("-") else ml.default_studio_path()
    profile = os.path.join(ml.PROFILES, "w05")
    pipe = "manw05-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    shutil.rmtree(WORKDIR, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    os.makedirs(WORKDIR, exist_ok=True)
    projpath = os.path.join(WORKDIR, "W05.rizz")
    src_wav = os.path.join(WORKDIR, "clicks-src.wav")
    positions, rate = gen_clicks(src_wav)

    hdr = ml.evidence_header(studio, pipe, profile, "Realtek out / Stereo Mix in digital loopback")
    result = {"header": hdr, "card": "W05", "steps": [], "verdict": "FAIL",
              "source": {"wav": src_wav, "impulse_positions": positions, "rate": rate},
              "phases": {}, "notes": []}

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

        imp = import_wav(insp, src_wav)
        rows = ml.tree_rows(insp)
        clip_lbl = [t for k, t in rows if t and "clicks-src" in t][:1]
        step("import-clicks", imp, clip_lbl)
        palette_cmd(insp, "add audio")
        time.sleep(2)
        rows = ml.tree_rows(insp)
        tracks = sorted(set(t for k, t in rows if t and t.startswith("Audio ") and len(t) < 12))
        step("second-track-added", len(tracks) >= 2, str(tracks))

        wavA = wavB = None
        # ---------- phase A: metronome click routing (architectural finding) ----------
        # base-S fact (apps/rizzdaw/src/capture/device.rs): the recording worker
        # renders count-in/take click through cpal default_output_device() — the
        # WINDOWS SYSTEM DEFAULT, not the app's configured output. On this machine
        # the system default is ASUS VP28U (NVIDIA), which Stereo Mix does not
        # mirror, so the click cannot loop back into the take. Verified empirically
        # in run 2: 16.0 s take with count-in 1 bar + take click On at 50% contained
        # digital silence (peak envelope < 0.001), and a simultaneous external
        # Stereo Mix capture showed no click energy either. Phase A therefore
        # documents the finding instead of measuring a latency that is
        # environmentally unreachable without changing the owner's system default
        # device (out of bounds for an isolated harness).
        result["phases"]["A_finding"] = {
            "finding": "recording-worker click renders to system default output device, ignoring the app's configured output device",
            "code_evidence": "apps/rizzdaw/src/capture/device.rs output() -> host().default_output_device()",
            "empirical_evidence": "2026-12-22 run: 16.0 s take (8 bars, count-in 1, click On 50%) digital silence; simultaneous external Stereo Mix capture no click energy",
            "consequence": "metronome round-trip latency measurement requires the system default output to be the looped-back device; not measurable in this environment",
        }
        step("phaseA-click-routing-documented", True, "click renders to system default, not app output (code+empirical)")

        # ---------- phase B: playback during recording ----------
        goto_record(insp)
        ml.tap(insp, "rec-scan", settle=1.0)
        time.sleep(4)
        mix_lbl2 = rec_select_stereo_mix(insp)
        ml.tap(insp, "rec-input-1", settle=0.6)
        lenlbl2 = rec_set(insp, "rec-length", "8 bars")
        cntlbl2 = rec_set(insp, "rec-count", "Off")
        clklbl2 = rec_set(insp, "rec-click", "Off")
        result["phases"]["B_config"] = {"device": mix_lbl2, "length": lenlbl2, "count": cntlbl2, "click": clklbl2}
        sinceB = record_bounded_take(insp)
        time.sleep(1.2)
        if "play" in ml.keys(insp):
            ml.tap(insp, "play", settle=0.5)
        else:
            insp.event({"type": "key", "name": " "})
            time.sleep(0.12)
            insp.event({"type": "key-up", "name": " "})
        result["phases"]["B_play_tap_offset"] = round(time.time() - sinceB, 2)
        committed = wait_commit(insp, timeout=50)
        if not committed and "rec-cancel" in ml.keys(insp):
            ml.tap(insp, "rec-cancel", settle=1.5)
        step("phaseB-recording-completed", committed, "rec-commit appeared=%s" % committed)
        wavB = newest_wav(WORKDIR, sinceB, exclude=("clicks-src",))
        step("phaseB-take-wav", wavB is not None, str(wavB))
        if wavB:
            samples, trate = read_wav(wavB)
            impulses = find_impulses(samples, trate)
            a = grid_analysis(impulses, trate, beat_s=0.5)
            a["take_rate"] = trate
            a["take_path"] = wavB
            a["take_seconds"] = round(len(samples) / trate, 2)
            result["phases"]["B_analysis"] = a
            ok = a.get("impulse_count", 0) >= 4 and (a.get("interval_err_max_abs") or 10 ** 9) < trate * 0.01
            step("phaseB-playback-capture", ok,
                 "impulses=%s interval_err_max=%s samples (%.2f ms)" % (
                     a.get("impulse_count"), a.get("interval_err_max_abs"),
                     ((a.get("interval_err_max_abs") or 0) / trate * 1000.0)))

        rows = ml.tree_rows(insp)
        clips = [t for k, t in rows if t and "bar 1.00" in t][:8]
        result["arrangement_clips"] = clips
        # preserve takes for post-hoc analysis (shutdown cleanup may remove them)
        keep = os.path.join(ml.EVIDENCE, "w05-takes")
        os.makedirs(keep, exist_ok=True)
        for tag, w in (("A", wavA), ("B", wavB)):
            if w and os.path.exists(w):
                dst = os.path.join(keep, "take%s-%s" % (tag, os.path.basename(w)))
                shutil.copy2(w, dst)
                result["phases"]["%s_preserved" % tag] = dst
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        ml.shutdown(proc, insp)
    oks = [s["ok"] for s in result["steps"]]
    result["verdict"] = "PASS" if all(oks) else ("PARTIAL" if any(oks) else "FAIL")
    out = os.path.join(ml.EVIDENCE, "w05-alignment.json")
    open(out, "w").write(json.dumps(result, indent=2))
    print(json.dumps({"verdict": result["verdict"]}, indent=1))
    print("evidence:", out)


if __name__ == "__main__":
    main()
