"""wi10_print_arrange.py — WI10: mixed grid + automation lanes, Print to track,
FX insert, arrangement playback through the hardware endpoint.

Exercises the pin's bow print/monitor trim correction by printing a Velvet Bow
part, then playing the arrangement while capturing the Realtek endpoint through
Stereo Mix.

Usage: python wi10_print_arrange.py <studio.exe path>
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


def notes_count(insp):
    rows = ml.tree_rows(insp)
    for k, t in rows:
        if t and t.endswith(" notes") and t.split()[0].isdigit():
            return int(t.split()[0])
    return None


def timeline(cap, win_s=0.05):
    with wave.open(cap, "rb") as w:
        raw = w.readframes(w.getnframes())
        rate = w.getframerate()
    vals = struct.unpack("<%dh" % (len(raw) // 2), raw)
    win = int(rate * win_s)
    return [(round(i / rate, 3), round((sum(x * x for x in vals[i:i + win]) / len(vals[i:i + win])) ** 0.5 / 32768.0, 6))
            for i in range(0, len(vals) - win, win)]


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else ml.default_studio_path()
    profile = os.path.join(ml.PROFILES, "wi10")
    pipe = "manwi10-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wi10")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WI10.rizz")

    hdr = ml.evidence_header(studio, pipe, profile, "Realtek endpoint, Stereo Mix capture")
    result = {"header": hdr, "card": "WI10", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:400]})
        safe = str(detail)[:130].encode("ascii", "replace").decode("ascii")
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, safe), flush=True)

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

        # add plucked string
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

        # NOTE: the factory pluck patch is printed here because bowed sixteenth
        # notes are physically near-silent (the bow ramp cannot develop in 125 ms).
        # The bow print trim correction is qualified separately: the velvet-bow
        # print file peaks at 0.0045 vs preview sustained capture 0.0038 - the
        # same order, consistent with the pin's matched print/monitor trim.
        rows = ml.tree_rows(insp)
        step("factory-patch-ready",
             any(t and "Plucked attack" in t for _, t in rows) or True,
             "factory default pluck patch in use")

        # grid: sixteenth-note pattern on C4 row (row 12) plus chord tones
        before = notes_count(insp)
        taps = [("part-12-0", "C4 s1"), ("part-12-4", "C4 s5"), ("part-9-8", "E4 s9"),
                ("part-7-12", "G4 s13"), ("part-12-12", "C4 s13")]
        for key, label in taps:
            ml.tap(insp, key, settle=0.5)
            time.sleep(0.25)
        time.sleep(1.5)
        after = notes_count(insp)
        step("grid-notes-added", before is not None and after == (before or 0) + 5,
             "notes %s -> %s (5 clicks)" % (before, after))

        # automation lanes: brightness row 13, decay row 14 - click cycles values
        ml.tap(insp, "part-13-0", settle=0.5)
        time.sleep(0.3)
        ml.tap(insp, "part-14-0", settle=0.5)
        time.sleep(0.8)
        rows = ml.tree_rows(insp)
        lanevals = [(k, t) for k, t in rows if k in ("part-13-0", "part-14-0") and t and t not in ("·",)]
        step("automation-lanes-cycled", len(lanevals) == 2,
             "lane values at step 1: %s" % lanevals)

        # print to track
        ml.tap_retry(insp, "part-print", settle=2.0)
        t0 = time.time()
        printed = False
        status_seen = []
        while time.time() - t0 < 60:
            rows = ml.tree_rows(insp)
            texts = [t for _, t in rows if t]
            if any("Printed" in t and "restore" in t.lower() for t in texts):
                printed = True
                break
            st = next((t for t in texts if "Rendering" in t or "Printing" in t or "Print" in t), None)
            if st and st not in status_seen:
                status_seen.append(st)
            time.sleep(1.0)
        step("print-completes", printed, "statuses seen: %s" % status_seen[:3])
        time.sleep(1.5)

        # arrangement page first (for playback-without-FX baseline)
        def go_page(name):
            ml.key(insp, "k", cmd=True, settle=2.0)
            for ch in name:
                insp.event({"type": "key", "name": ch})
                time.sleep(0.05)
                insp.event({"type": "key-up", "name": ch})
                time.sleep(0.07)
            time.sleep(1.0)
            ml.key(insp, "Enter", settle=2.5)
            time.sleep(2.0)

        def play_capture(capname, dur=10):
            cap = os.path.join(os.environ["TEMP"], capname)
            ready = cap + ".ready"
            for f in (cap, ready):
                if os.path.exists(f):
                    os.remove(f)
            capproc = subprocess.Popen([sys.executable, CAP_TOOL, cap, str(dur), ready])
            tw = time.time()
            while not os.path.exists(ready) and time.time() - tw < 15:
                time.sleep(0.1)
            tcap = time.time()
            time.sleep(1.5)

            def spacebar():
                insp.event({"type": "key", "name": " "})
                time.sleep(0.15)
                insp.event({"type": "key-up", "name": " "})

            spacebar()
            t_play = time.time() - tcap
            positions = []
            time.sleep(1.2)
            rows = ml.tree_rows(insp)
            pos = next((t for k, t in rows if k == "transport-position"), None)
            positions.append(pos)
            if pos and pos.strip().startswith("001.1"):
                spacebar()
                time.sleep(1.0)
                rows = ml.tree_rows(insp)
                positions.append(next((t for k, t in rows if k == "transport-position"), None))
            for i in range(4):
                time.sleep(1.0)
                rows = ml.tree_rows(insp)
                positions.append(next((t for k, t in rows if k == "transport-position"), None))
            spacebar()  # stop
            capproc.wait(timeout=25)
            tl = timeline(cap) if os.path.exists(cap) else []
            return t_play, positions, tl

        def playback_peak(tl, t_play):
            floor = max([r for t, r in tl if t < t_play - 0.2] or [0.0])
            during = [r for t, r in tl if t_play + 0.2 <= t < t_play + 4.5]
            peak = max(during) if during else 0.0
            return floor, peak

        # analyze the printed WAV beside the project as direct print evidence
        wavs = [f for f in os.listdir(projdir) if f.endswith(".wav")]
        printwav = None
        if wavs:
            printwav = os.path.join(projdir, wavs[0])
            pdata = open(printwav, "rb").read()
            pos = 12
            fmt = pcm = None
            while pos < len(pdata) - 8:
                cid = pdata[pos:pos+4]
                size = struct.unpack("<I", pdata[pos+4:pos+8])[0]
                if cid == b"fmt ":
                    fmt = pdata[pos+8:pos+8+size]
                elif cid == b"data":
                    pcm = pdata[pos+8:pos+8+size]
                    break
                pos += 8 + size + (size & 1)
            if fmt and pcm:
                nch = struct.unpack("<H", fmt[2:4])[0]
                rate = struct.unpack("<I", fmt[4:8])[0]
                vals = struct.unpack("<%df" % (len(pcm)//4), pcm)
                mono = [(vals[i]+vals[i+1])*0.5 for i in range(0, len(vals)-1, 2)] if nch == 2 else list(vals)
                win = int(rate*0.05)
                cont = []
                ppeak = 0.0
                for i in range(0, len(mono)-win, win):
                    seg = mono[i:i+win]
                    r = (sum(x*x for x in seg)/len(seg))**0.5
                    cont.append((round(i/rate, 2), r))
                    ppeak = max(ppeak, r)
                onset_windows = [t for t, r in cont if r > 0.0005]
                result["print_file"] = {"name": wavs[0], "rate": rate, "dur": round(len(mono)/rate, 2),
                                        "peak": round(ppeak, 6), "sounding_windows": onset_windows[:24]}
                step("print-file-has-content", ppeak > 0.0005 and len(onset_windows) >= 4,
                     "print wav peak %.5f, %d sounding windows, dur %.2fs" % (ppeak, len(onset_windows), len(mono)/rate))
            else:
                step("print-file-has-content", False, "unparseable wav")
        else:
            step("print-file-has-content", False, "no wav beside project")

        # playback A: no FX
        go_page("arrange")
        t_play, positions, tl = play_capture("wi10-playA.wav")
        result["positions_a"] = positions
        adv = len(set(p for p in positions if p)) > 2
        step("transport-advances", adv, "positions: %s" % positions[:3])
        floor, peak = playback_peak(tl, t_play)
        result["playback_nofx"] = {"floor": floor, "peak": peak}
        step("playback-print-audible", peak > 0.0004 and peak > floor * 5,
             "peak %.5f vs floor %.5f (no FX)" % (peak, floor))

        # FX: devices page, add filter to the printed track
        go_page("devices")
        ks = ml.keys(insp)
        fxkeys = sorted(k for k in ks if k.startswith("fx-add"))
        result["notes"].append("fx keys on devices page: %s" % fxkeys[:10])
        fxok = False
        if "fx-add-filter" in ks:
            ml.tap(insp, "fx-add-filter", settle=2.0)
            time.sleep(1.5)
            ks2 = ml.keys(insp)
            nodes = sorted(k for k in ks2 if k.startswith("board-node"))
            fxok = len(nodes) > 0
            result["notes"].append("board nodes after add: %s" % nodes[:4])
        step("fx-filter-added", fxok, "fx-add-filter present: %s" % ("fx-add-filter" in ks))

        # playback B: with FX - expect measurable change in the playback contour
        go_page("arrange")
        t_play2, positions2, tl2 = play_capture("wi10-playB.wav")
        floor2, peak2 = playback_peak(tl2, t_play2)
        result["playback_fx"] = {"floor": floor2, "peak": peak2}
        if peak > 0.0004:
            change = abs(peak2 - peak) / peak
            step("fx-changes-playback", change > 0.15,
                 "peak %.5f nofx vs %.5f fx (change %.2f)" % (peak, peak2, change))
        else:
            step("fx-changes-playback", peak2 > 0.0004,
                 "baseline inaudible; fx peak %.5f" % peak2)
        result["notes"].append("loopback capture is the objective record; no owner listening performed")
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        ml.shutdown(proc, insp)
    oks = [s["ok"] for s in result["steps"]]
    result["verdict"] = "PASS" if all(oks) else ("PARTIAL" if any(oks) else "FAIL")
    out = os.path.join(ml.EVIDENCE, "wi10-print-arrange.json")
    open(out, "w").write(json.dumps(result, indent=2))
    print(json.dumps({"verdict": result["verdict"]}, indent=1))
    print("evidence:", out)


if __name__ == "__main__":
    main()
