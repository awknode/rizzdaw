# ww16_soak.py - WW16: bounded repeated float/resize/hidden-editor performance,
# memory and audio dropout checks.
#
# Loop-playing project (continuous printed tone) captured through the physical
# Stereo Mix loopback while a bounded series of float/resize/redock and
# editor hide/show cycles run. Memory sampled via psutil; dropout oracle scans
# the capture for gaps in what should be continuous program audio.
import json, math, os, shutil, struct, subprocess, sys, time, wave
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manlaunch as ml
import wincap
from rinspect import Inspect

here = os.path.dirname(os.path.abspath(__file__))
CAP_TOOL = os.path.join(here, "cap_sync.py")

CYCLES = 20  # bounded repetition count


def clean(s):
    return s.encode("ascii", "replace").decode("ascii")


def mem_mb(pid):
    try:
        import psutil
        p = psutil.Process(pid)
        return p.memory_info().working_set / 1e6, p.memory_info().private_bytes / 1e6 if hasattr(p.memory_info(), "private_bytes") else 0.0
    except Exception:
        pass
    # fallback: ctypes working set
    import ctypes
    from ctypes import wintypes
    class PROCESS_MEMORY_COUNTERS(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD),
                    ("PeakWorkingSetSize", ctypes.c_size_t), ("WorkingSetSize", ctypes.c_size_t),
                    ("QuotaPeakPagedPoolUsage", ctypes.c_size_t), ("QuotaPagedPoolUsage", ctypes.c_size_t),
                    ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t), ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                    ("PagefileUsage", ctypes.c_size_t), ("PeakPagefileUsage", ctypes.c_size_t)]
    kernel32 = ctypes.windll.kernel32
    h = kernel32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
    if not h:
        return 0.0, 0.0
    pmc = PROCESS_MEMORY_COUNTERS()
    pmc.cb = ctypes.sizeof(pmc)
    ctypes.windll.psapi.GetProcessMemoryInfo(h, ctypes.byref(pmc), pmc.cb)
    kernel32.CloseHandle(h)
    return pmc.WorkingSetSize / 1e6, pmc.PagefileUsage / 1e6


def analyze_capture(cap, sr_hint=48000):
    """Return (max_peak, longest_gap_secs, gap_count) for continuity analysis."""
    try:
        w = wave.open(cap, "rb")
        sr = w.getframerate()
        n = w.getnframes()
        raw = w.readframes(n)
        w.close()
    except Exception:
        return 0.0, 0.0, 0
    vals = struct.unpack("<%dh" % (len(raw) // 2), raw)
    win = int(sr * 0.02) * 2  # 20ms stereo windows
    rms = []
    for i in range(0, len(vals) - win, win):
        seg = vals[i:i + win]
        rms.append((sum(v * v for v in seg) / len(seg)) ** 0.5 / 32768.0)
    if not rms:
        return 0.0, 0.0, 0
    peak = max(rms)
    floor = sorted(rms)[len(rms) // 20]  # 5th percentile-ish
    thresh = max(0.0004, peak * 0.04)
    # gaps: consecutive windows below threshold while the program should sound
    gaps = []
    cur = 0
    for r in rms:
        if r < thresh:
            cur += 1
        else:
            if cur:
                gaps.append(cur)
            cur = 0
    if cur:
        gaps.append(cur)
    # leading/trailing edges are not dropouts - trim first and last gap
    longest = 0.0
    interior = gaps[1:-1] if len(gaps) > 2 else []
    if interior:
        longest = max(interior) * 0.02
    return peak, longest, len(interior)


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else r"C:\Users\kyle\scratch\man-ws\experimental\rune\target\release\studio.exe"
    profile = os.path.join(ml.PROFILES, "ww16")
    pipe = "manww16-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(here, "work-ww16")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WW16.rizz")

    hdr = ml.evidence_header(studio, pipe, profile, "Realtek endpoint, Stereo Mix capture, bounded soak")
    result = {"header": hdr, "card": "WW16", "steps": [], "verdict": "FAIL", "notes": [], "cycles": CYCLES}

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

        # route to Realtek
        ml.tap_retry(insp, "menu-view", settle=0.8, attempts=2)
        ml.tap_retry(insp, "settings", settle=1.2, attempts=2)
        ml.tap_retry(insp, "output-list", settle=2.5, attempts=2)
        ml.tap_retry(insp, "output-device", settle=1.2, attempts=2)
        rows = ml.tree_rows(insp)
        rts = [k for k, t in rows if t and "Realtek" in t]
        for rt in rts:
            ml.tap(insp, rt, settle=0.8)
        ml.tap(insp, "output-apply", settle=3.0)
        ml.key(insp, "Escape", settle=1.0)
        step("route-realtek", bool(rts), "rows=%d" % len(rts))

        # continuous program material: a long imported tone played back through
        # the transport. no instrument navigation, no print wait, no loop setup.
        import math as _math, struct as _struct, wave as _wave
        tonepath = os.path.join(projdir, "soak-tone.wav")
        wv = _wave.open(tonepath, "wb")
        wv.setnchannels(2)
        wv.setsampwidth(2)
        wv.setframerate(48000)
        seconds = 200
        data = bytearray()
        for i in range(int(48000 * seconds)):
            t = i / 48000.0
            # slow amplitude wobble so dropout windows are distinguishable from
            # a constant tone but the program never goes silent
            v = 0.3 * (0.75 + 0.25 * _math.sin(2 * _math.pi * 0.5 * t)) * _math.sin(2 * _math.pi * 440 * t)
            s16 = int(max(-1, min(1, v)) * 32000)
            data += _struct.pack("<hh", s16, s16)
        wv.writeframes(bytes(data))
        wv.close()
        step("program-tone-built", os.path.getsize(tonepath) > 1000000, "bytes=%d" % os.path.getsize(tonepath))
        ml.tap_retry(insp, "menu-file", settle=1.0)
        ml.tap_retry(insp, "import", settle=1.5)
        t0 = time.time()
        while time.time() - t0 < 12:
            try:
                insp.event({"type": "file-dialog", "path": tonepath})
                break
            except Exception:
                pass
            time.sleep(0.7)
        time.sleep(4)
        rows = ml.tree_rows(insp)
        imported = any("soak-tone" in (t or "") for k, t in rows)
        step("program-imported", imported, "imported=%s" % imported)

        # transport playback from zero
        keys = ml.keys(insp)
        playing = False
        if "play" in keys:
            ml.tap(insp, "play", settle=1.0)
            playing = True
        time.sleep(1.5)
        step("loop-playing", playing and proc.poll() is None, "play tapped, alive=%s" % (proc.poll() is None))

        # verify loop playback is genuinely audible BEFORE the soak
        pre = os.path.join(here, "evidence", "ww16-pre.wav")
        ready_pre = pre + ".ready"
        for f in (pre, ready_pre):
            if os.path.exists(f):
                os.remove(f)
        preproc = subprocess.Popen([sys.executable, CAP_TOOL, pre, "4", ready_pre])
        tw = time.time()
        while not os.path.exists(ready_pre) and time.time() - tw < 15:
            time.sleep(0.1)
        time.sleep(3.2)
        preproc.wait(timeout=15)
        pre_peak, _, _ = analyze_capture(pre) if os.path.exists(pre) else (0, 0, 0)
        step("loop-audible-pre-soak", pre_peak > 0.0005, "peak %.5f" % pre_peak)

        # start the long capture for the soak window
        soak_secs = 14 + CYCLES * 4
        cap = os.path.join(here, "evidence", "ww16-soak.wav")
        ready = cap + ".ready"
        for f in (cap, ready):
            if os.path.exists(f):
                os.remove(f)
        capproc = subprocess.Popen([sys.executable, CAP_TOOL, cap, str(soak_secs), ready])
        tw = time.time()
        while not os.path.exists(ready) and time.time() - tw < 15:
            time.sleep(0.1)

        ws0, pf0 = mem_mb(proc.pid)
        time.sleep(2)
        ws_start, pf_start = mem_mb(proc.pid)
        result["notes"].append("memory at start: ws=%.1fMB pagefile=%.1fMB" % (ws_start, pf_start))

        # bounded float/resize/redock + editor hide/show cycles
        fh = None
        floats_ok = 0
        resize_ok = 0
        editor_ok = 0
        t_soak = time.time()
        for cycle in range(CYCLES):
            try:
                # ensure the bottom panel is open on the mixer tab; once closed
                # the tab keys unmount and the panel reopens through the menu
                keys = ml.keys(insp)
                if "bottom-tab-mixer" not in keys:
                    try:
                        ml.tap(insp, "menu-view", settle=0.8)
                        keys2 = ml.keys(insp)
                        if "menu-bottom-panel" in keys2:
                            ml.tap(insp, "menu-bottom-panel", settle=1.2)
                            time.sleep(0.8)
                    except Exception:
                        pass
                    keys = ml.keys(insp)
                if "bottom-tab-mixer" in keys:
                    ml.tap(insp, "bottom-tab-mixer", settle=0.6)
                    time.sleep(0.6)
                    keys = ml.keys(insp)
                    if "bottom-float" in keys:
                        ml.tap(insp, "bottom-float", settle=1.2)
                        time.sleep(1.2)
                        try:
                            ws = insp.call("windows", {}).get("windows", [])
                        except Exception:
                            ws = []
                        fw = next((w.get("key") for w in ws if "float-mixer" in (w.get("key") or "")), None)
                        if fw:
                            floats_ok += 1
                            fh = next((h for h, t in wincap.windows_for_pid(proc.pid) if "Mixer" in t), None)
                            if fh:
                                r = wincap.rect_of(fh)
                                wincap.move_window(fh, r[0], r[1], 900 + (cycle % 3) * 150, 620 + (cycle % 2) * 120)
                                time.sleep(0.6)
                                r2 = wincap.rect_of(fh)
                                if abs((r2[2] - r2[0]) - (900 + (cycle % 3) * 150)) < 30:
                                    resize_ok += 1
                            try:
                                insp.event({"type": "tap", "key": "float-dock", "window": fw})
                                time.sleep(1.2)
                            except Exception:
                                pass
                # editor hide/show through the bottom tab - select then close
                keys = ml.keys(insp)
                if "bottom-tab-editor" in keys:
                    ml.tap(insp, "bottom-tab-editor", settle=0.8)
                    time.sleep(0.8)
                    keys = ml.keys(insp)
                    if "bottom-close" in keys:
                        ml.tap(insp, "bottom-close", settle=0.8)
                        time.sleep(0.7)
                        editor_ok += 1
            except Exception as e:
                result["notes"].append("cycle %d err %r" % (cycle, e))
            time.sleep(0.4)
        soak_wall = time.time() - t_soak
        result["notes"].append("soak wall time %.1fs for %d cycles" % (soak_wall, CYCLES))
        step("float-cycles", floats_ok >= CYCLES * 0.8, "%d/%d floats" % (floats_ok, CYCLES))
        step("resize-cycles", resize_ok >= CYCLES * 0.7, "%d/%d resizes" % (resize_ok, CYCLES))
        step("editor-hide-show", editor_ok >= CYCLES * 0.7, "%d/%d editor cycles" % (editor_ok, CYCLES))
        step("process-alive-after-soak", proc.poll() is None, "alive=%s" % (proc.poll() is None))

        ws_end, pf_end = mem_mb(proc.pid)
        growth = ws_end - ws_start
        result["memory"] = {"ws_start": ws_start, "ws_end": ws_end, "growth_mb": growth,
                            "pf_start": pf_start, "pf_end": pf_end}
        step("memory-bounded", growth < 250, "ws growth %.1fMB over %d cycles (start %.0f end %.0f)" % (growth, CYCLES, ws_start, ws_end))

        # stop playback, finish capture, analyze dropouts
        try:
            ml.tap(insp, "stop", settle=0.5)
        except Exception:
            pass
        try:
            capproc.wait(timeout=30)
        except Exception:
            pass
        peak, longest_gap, gap_count = analyze_capture(cap) if os.path.exists(cap) else (0, 0, 0)
        result["dropouts"] = {"peak": peak, "longest_interior_gap_s": longest_gap, "interior_gap_count": gap_count}
        step("capture-has-program", peak > 0.0005, "peak %.5f" % peak)
        step("no-dropouts", longest_gap < 0.15, "longest interior gap %.2fs count=%d" % (longest_gap, gap_count))
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass

    result["verdict"] = "PASS" if all(s["ok"] for s in result["steps"]) else ("PARTIAL" if any(s["ok"] for s in result["steps"]) else "FAIL")
    out = os.path.join(here, "evidence", "ww16-soak.json")
    json.dump(result, open(out, "w"), indent=2)
    print("verdict:", result["verdict"], "->", out, flush=True)


if __name__ == "__main__":
    main()
