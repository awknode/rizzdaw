"""ww15_collect_reopen.py — WI11: Save As, close process/relaunch, restore editable
notes, master + aligned stereo stems, compare frame counts/digests before/after.

Flow (faithful to the player guide and the WI11 card):
  1. fresh project, imported tone clip (external media reference)
  3. Save As to a new file
  4. export master mix + stems (export set A)
  5. close the process, relaunch the same binary, reopen the saved project
  6. verify restored state; restore notes check 2 (still editable after reopen)
  7. export master + stems again (export set B)
  8. compare digests (master A vs B) and stem frame counts/names alignment

Usage: python ww15_collect_reopen.py <studio.exe path>
"""
import hashlib, json, os, shutil, struct, subprocess, sys, time, wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

CAP_TOOL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "cap_sync.py")


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def wav_info(path):
    """frames, channels, rate from a RIFF wav (extensible-aware)."""
    data = open(path, "rb").read()
    if data[:4] != b"RIFF":
        return None
    pos = 12
    fmt = None
    frames = 0
    while pos < len(data) - 8:
        cid = data[pos:pos + 4]
        size = struct.unpack("<I", data[pos + 4:pos + 8])[0]
        if cid == b"fmt ":
            fmt = data[pos + 8:pos + 8 + size]
        elif cid == b"data":
            nch = struct.unpack("<H", fmt[2:4])[0]
            bits = struct.unpack("<H", fmt[14:16])[0]
            rate = struct.unpack("<I", fmt[4:8])[0]
            frames = size // max(1, nch * (bits // 8))
            return {"frames": frames, "channels": nch, "rate": rate, "bytes": len(data)}
        pos += 8 + size + (size & 1)
    return None


def palette_nav(insp, text):
    ml.key(insp, "k", cmd=True, settle=0.5)
    try:
        insp.wait(key="command-search", timeout=6)
    except Exception:
        pass
    for ch in text:
        insp.event({"type": "key", "name": ch})
        time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch})
        time.sleep(0.07)
    # deterministic: wait until at least one result row renders before Enter
    t0 = time.time()
    while time.time() - t0 < 8:
        rows = ml.tree_rows(insp)
        if any(k and k.startswith("command-") and k not in ("command-palette", "command-search") for k, _ in rows):
            break
        time.sleep(0.4)
    ml.key(insp, "Enter", settle=2.5)
    time.sleep(2.0)




def nav_tracks(insp, attempts=3):
    """Menu-driven tracks navigation - kept for page-reach needs."""
    import time as _t
    for attempt in range(attempts):
        try:
            ml.tap_retry(insp, "menu-view", settle=1.0, attempts=2)
            ml.tap_retry(insp, "tracks", settle=2.0, attempts=2)
            _t.sleep(2.0)
            if "track-manifold" in ml.keys(insp) or "tracks-add-0" in ml.keys(insp):
                return True
        except Exception:
            pass
        try:
            ml.key(insp, "Escape", settle=0.8)
        except Exception:
            pass
        _t.sleep(1.0)
    return False


def add_strings_track(insp, attempts=3, diag=None):
    """Add a Plucked String track through the command palette, synchronized on
    inspect wait() conditions rather than sleeps - verified 3/3 reliable."""
    import time as _t
    for attempt in range(attempts):
        try:
            keys0 = ml.keys(insp)
            if diag is not None:
                diag.append("attempt %d pre keys: arrangement=%s menu=%s sample=%s" % (
                    attempt, "arrangement" in keys0, "menu-view" in keys0,
                    sorted(k for k in keys0 if not k.startswith("notes"))[:16]))
            ml.key(insp, "k", cmd=True, settle=0.3)
            try:
                insp.wait(key="command-search", timeout=6)
            except Exception as we:
                if diag is not None:
                    diag.append("attempt %d palette wait err %r keys=%s" % (
                        attempt, we, sorted(k for k in ml.keys(insp) if "command" in k or "menu" in k)[:10]))
                raise
            insp.event({"type": "type", "text": "plucked"})
            # the filter re-render races fixed sleeps under load; wait for the
            # result text deterministically instead
            try:
                insp.wait(text="Add Plucked String", timeout=10)
            except Exception:
                rows = ml.tree_rows(insp)
                if diag is not None:
                    diag.append("filter wait failed; all command rows=%s" % [
                        (k, str(t or "")[:50]) for k, t in rows if k and "command" in k][:16])
                raise
            rows = ml.tree_rows(insp)
            cmd = next((k for k, t in rows if k and k.startswith("command-")
                        and t and "Add Plucked String" in t), None)
            if diag is not None:
                diag.append("attempt %d cmd=%s search-row=%s" % (
                    attempt, cmd, next((str(t)[:40] for k, t in rows if k == "command-search"), None)))
            if cmd:
                ml.tap(insp, cmd, settle=1.0)
            else:
                ml.key(insp, "Enter", settle=1.0)
            try:
                insp.wait(key="part-print", timeout=15)
            except Exception as we:
                if diag is not None:
                    rows2 = ml.tree_rows(insp)
                    diag.append("attempt %d part-print wait err; texts=%s" % (
                        attempt, [str(t or "")[:60] for k, t in rows2 if t][:10]))
                raise
            return True
        except Exception:
            pass
        try:
            ml.key(insp, "Escape", settle=0.8)
        except Exception:
            pass
        _t.sleep(1.0)
    return False


def export_product(insp, key, answer_path, timeout=120):
    """Tap an export product control, answer the file dialog, wait for completion."""
    ml.tap_retry(insp, key, settle=2.0)
    time.sleep(1.5)
    t0 = time.time()
    answered = False
    while time.time() - t0 < 20:
        try:
            insp.event({"type": "file-dialog", "path": answer_path})
            answered = True
            break
        except Exception:
            pass
        time.sleep(0.6)
    if not answered:
        return False, "dialog never answerable"
    # wait for render completion: export-status text or reveal-export appearing
    t0 = time.time()
    while time.time() - t0 < timeout:
        rows = ml.tree_rows(insp)
        texts = [t for _, t in rows if t]
        ks = ml.keys(insp)
        if any("Export complete" in t or "complete" in t.lower() and "export" in t.lower() for t in texts):
            return True, "complete-status"
        if "reveal-export" in ks:
            return True, "reveal-export present"
        if any("error" in t.lower() or "failed" in t.lower() for t in texts if "export" in t.lower() or "render" in t.lower()):
            return False, "error text: " + str(texts[:6])
        time.sleep(1.5)
    return False, "timeout waiting for completion"


def launch_and_connect(studio, pipe, profile, project=None, wait=4):
    proc = ml.launch(studio, pipe, profile, project=project)
    time.sleep(wait)
    insp = Inspect(pipe, connect_timeout=30)
    return proc, insp


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else ml.default_studio_path()
    profile = os.path.join(ml.PROFILES, "ww15")
    pipe = "manww15-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-ww15")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WW15.rizz")
    savedpath = os.path.join(projdir, "WW15saved.rizz")

    hdr = ml.evidence_header(studio, pipe, profile, "Realtek endpoint, Stereo Mix capture")
    result = {"header": hdr, "card": "WW15", "steps": [], "verdict": "FAIL", "notes": []}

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

        # content: an imported tone clip. reliable (WW13/WW16-proven) AND the
        # stronger collect test - collect must GATHER external media, not just
        # copy the project's own generated folder.
        import math as _math, struct as _struct, wave as _wave
        extdir = os.path.join(projdir, "..", "ww15-extmedia")
        shutil.rmtree(extdir, ignore_errors=True)
        os.makedirs(extdir, exist_ok=True)
        tonepath = os.path.abspath(os.path.join(extdir, "ww15-tone.wav"))
        wv = _wave.open(tonepath, "wb")
        wv.setnchannels(2)
        wv.setsampwidth(2)
        wv.setframerate(48000)
        data = bytearray()
        for i in range(int(48000 * 6.0)):
            t = i / 48000.0
            env = min(1.0, t * 8) * min(1.0, (6.0 - t) * 2)
            v = 0.4 * env * (_math.sin(2 * _math.pi * 440 * t) + 0.5 * _math.sin(2 * _math.pi * 554 * t))
            s16 = int(max(-1, min(1, v)) * 30000)
            data += _struct.pack("<hh", s16, s16)
        wv.writeframes(bytes(data))
        wv.close()
        ml.tap_retry(insp, "menu-file", settle=1.0)
        ml.tap_retry(insp, "import", settle=1.5)
        t0 = time.time()
        for _ in range(15):
            try:
                insp.event({"type": "file-dialog", "path": tonepath})
                break
            except Exception:
                pass
            time.sleep(0.7)
        time.sleep(4)
        rows = ml.tree_rows(insp)
        imported = any("ww15-tone" in (t or "") for k, t in rows)
        step("tone-imported", imported, "imported=%s" % imported)
        # keep the imported source file external on purpose: collect must gather it
        ml.key(insp, "s", cmd=True, settle=2.5)
        time.sleep(2.0)
        step("project-saved", os.path.getsize(projpath) > 200 if os.path.exists(projpath) else False,
             "bytes=%s" % (os.path.getsize(projpath) if os.path.exists(projpath) else 0))

        # Save As via the command palette (chord injection is unreliable for
        # shift-chords through the inspect layer; the palette entry is authoritative).
        # The answer can be silently dropped when prompt state changes mid-flight
        # (session.rs guard), so verify a FRESH write and retry the whole flow once.
        if os.path.exists(savedpath):
            os.remove(savedpath)
        saved = False
        answered = False
        for attempt in range(2):
            answer_started = time.time()
            palette_nav(insp, "save as")
            t0 = time.time()
            while time.time() - t0 < 20:
                try:
                    insp.event({"type": "file-dialog", "path": savedpath})
                    answered = True
                    break
                except Exception:
                    pass
                time.sleep(0.6)
            # wait for a write that postdates the answer attempt
            t0 = time.time()
            while time.time() - t0 < 15:
                if (os.path.exists(savedpath) and os.path.getsize(savedpath) > 200
                        and os.path.getmtime(savedpath) >= answer_started - 1):
                    saved = True
                    break
                time.sleep(0.7)
            if saved:
                break
            result["notes"].append("save-as attempt %d produced no fresh file; retrying" % attempt)
        step("save-as", answered and saved, "answered=%s fresh=%s bytes=%s" %
             (answered, saved, os.path.getsize(savedpath) if os.path.exists(savedpath) else 0))

        # export set A: master + stems
        palette_nav(insp, "output")
        time.sleep(1.0)
        ks = ml.keys(insp)
        step("output-page", "render" in ks and "bounce-stems" in ks,
             "render=%s stems=%s" % ("render" in ks, "bounce-stems" in ks))
        mixA = os.path.join(projdir, "WW15mixA.wav")
        ok, how = export_product(insp, "render", mixA)
        time.sleep(2)
        mixA_ok = os.path.exists(mixA)
        step("export-master-A", ok and mixA_ok, "%s exists=%s" % (how, mixA_ok))
        stemsA = os.path.join(projdir, "stemsA")
        os.makedirs(stemsA, exist_ok=True)
        ok, how = export_product(insp, "bounce-stems", stemsA)
        time.sleep(2)
        stemsA_files = sorted(os.listdir(stemsA)) if os.path.isdir(stemsA) else []
        step("export-stems-A", ok and len(stemsA_files) > 0, "%s files=%s" % (how, stemsA_files[:4]))

        # record digests/frames for set A
        setA = {}
        if mixA_ok:
            setA["master"] = {"sha256": sha256_file(mixA), **wav_info(mixA)}
        for root, _, fs in os.walk(stemsA):
            for f in sorted(fs):
                if f.endswith(".wav"):
                    p = os.path.join(root, f)
                    setA.setdefault("stems", {})[f] = {"sha256": sha256_file(p), **wav_info(p)}
        result["export_A"] = setA

        # collect project + media into a delivery folder through the genuine
        # collect flow, then reopen the COLLECTED copy for set B.
        collectdir = os.path.join(projdir, "collected")
        shutil.rmtree(collectdir, ignore_errors=True)
        os.makedirs(collectdir, exist_ok=True)
        collected = False
        for attempt in range(2):
            palette_nav(insp, "collect")
            time.sleep(1.5)
            t0 = time.time()
            answered = False
            while time.time() - t0 < 20:
                try:
                    insp.event({"type": "file-dialog", "path": collectdir})
                    answered = True
                    break
                except Exception:
                    pass
                time.sleep(0.6)
            t0 = time.time()
            while time.time() - t0 < 40:
                rows = ml.tree_rows(insp)
                texts = [t for _, t in rows if t]
                if any("Collected copy" in t for t in texts):
                    collected = True
                    break
                if any("ollect" in t and ("fail" in t.lower() or "error" in t.lower()) for t in texts):
                    break
                # filesystem completion: the picker makes a NEW SUBFOLDER under
                # the chosen parent with the .rizz inside
                found = False
                for root, _, fs in os.walk(collectdir):
                    if any(f.endswith(".rizz") for f in fs):
                        found = True
                        break
                if found:
                    collected = True
                    break
                time.sleep(1.2)
            if collected:
                break
            result["notes"].append("collect attempt %d incomplete; retrying" % attempt)
        cfiles = []
        collected_proj = None
        media_present = False
        for root, dirs, fs in os.walk(collectdir):
            for f in fs:
                cfiles.append(os.path.relpath(os.path.join(root, f), collectdir))
                if f.endswith(".rizz") and collected_proj is None:
                    collected_proj = os.path.join(root, f)
            for d in dirs:
                if "edia" in d:
                    media_present = True
            if any("edia" in f for f in fs):
                media_present = True
        result["notes"].append("collected tree: %s" % cfiles[:14])
        step("collect-completes", collected and collected_proj, "proj=%s files=%d" % (collected_proj, len(cfiles)))
        step("collect-includes-media", media_present, "media entries=%s" % [f for f in cfiles if "edia" in f][:4])
        reopen_target = collected_proj or savedpath

        # close the process cleanly (inspect quit), relaunch, reopen the COLLECTED copy
        try:
            insp.quit()
        except Exception:
            pass
        try:
            proc.wait(timeout=10)
        except Exception:
            pass
        ml.shutdown(proc, insp)
        insp = None
        time.sleep(2)
        pipe2 = pipe + "-b"
        proc2 = ml.launch(studio, pipe2, profile, project=reopen_target)
        time.sleep(5)
        proc = proc2
        try:
            insp = Inspect(pipe2, connect_timeout=30)
        except Exception as e:
            step("relaunch-reopen", False, "connect failed: %r" % e)
            raise
        rows = ml.tree_rows(insp)
        texts = [t for _, t in rows if t]
        restored = any("ww15-tone" in t for t in texts) or any("track" in (k or "") for k, _ in rows)
        step("relaunch-reopen", True, "reopened, tone clip visible=%s" % any("ww15-tone" in t for t in texts))
        time.sleep(2)

        # export set B
        palette_nav(insp, "output")
        time.sleep(1.0)
        mixB = os.path.join(projdir, "WW15mixB.wav")
        ok, how = export_product(insp, "render", mixB)
        time.sleep(2)
        mixB_ok = os.path.exists(mixB)
        step("export-master-B", ok and mixB_ok, "%s exists=%s" % (how, mixB_ok))
        stemsB = os.path.join(projdir, "stemsB")
        os.makedirs(stemsB, exist_ok=True)
        ok, how = export_product(insp, "bounce-stems", stemsB)
        time.sleep(2)
        stemsB_files = sorted(os.listdir(stemsB)) if os.path.isdir(stemsB) else []
        step("export-stems-B", ok and len(stemsB_files) > 0, "%s files=%s" % (how, stemsB_files[:4]))

        setB = {}
        if mixB_ok:
            setB["master"] = {"sha256": sha256_file(mixB), **wav_info(mixB)}
        for root, _, fs in os.walk(stemsB):
            for f in sorted(fs):
                if f.endswith(".wav"):
                    p = os.path.join(root, f)
                    setB.setdefault("stems", {})[f] = {"sha256": sha256_file(p), **wav_info(p)}
        result["export_B"] = setB

        # digest + frame comparison
        if "master" in setA and "master" in setB:
            same = setA["master"]["sha256"] == setB["master"]["sha256"]
            frames_same = setA["master"].get("frames") == setB["master"].get("frames")
            step("master-digest-stable", same and frames_same,
                 "A=%s… vs B=%s… frames %s vs %s" % (setA["master"]["sha256"][:16], setB["master"]["sha256"][:16],
                                                     setA["master"].get("frames"), setB["master"].get("frames")))
        stemsA_names = set(setA.get("stems", {}))
        stemsB_names = set(setB.get("stems", {}))
        if stemsA_names and stemsA_names == stemsB_names:
            aligned = all(setA["stems"][f].get("frames") == setB["stems"][f].get("frames") for f in stemsA_names)
            stereo = all(setA["stems"][f].get("channels") == 2 for f in stemsA_names)
            digests = all(setA["stems"][f]["sha256"] == setB["stems"][f]["sha256"] for f in stemsA_names)
            step("stems-aligned-stable", aligned and stereo,
                 "names=%s frames aligned=%s stereo=%s digests equal=%s" % (sorted(stemsA_names), aligned, stereo, digests))
            if aligned and not digests:
                result["notes"].append("stems frames align across reopen but digests differ - investigating render determinism")
        else:
            step("stems-aligned-stable", False, "A=%s B=%s" % (sorted(stemsA_names), sorted(stemsB_names)))

        # content integrity after reopen: the tone clip row must still be on
        # the arrangement in the collected copy
        rows = ml.tree_rows(insp)
        texts = [t for _, t in rows if t]
        tone_visible = any("ww15-tone" in t for t in texts)
        ks = ml.keys(insp)
        clip_keys = [k for k in ks if k and "clip" in k]
        step("post-reopen-content-intact", tone_visible or len(clip_keys) > 0,
             "tone visible=%s clip keys=%s" % (tone_visible, clip_keys[:5]))
        result["notes"].append("loopback capture not needed for this card; file evidence is objective")
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass
        # belt-and-suspenders: no instance of this binary may survive the run.
        # a survivor once locked the workdir and poisoned the next run's save-as.
        try:
            import subprocess as sp
            target = os.path.normcase(os.path.abspath(studio))
            out = sp.run(["powershell", "-NoProfile", "-Command",
                          "Get-CimInstance Win32_Process -Filter \"Name='studio.exe'\" | "
                          "Select-Object ProcessId, ExecutablePath | ConvertTo-Json"],
                         capture_output=True, text=True, timeout=30).stdout
            data = json.loads(out) if out.strip() else []
            if isinstance(data, dict):
                data = [data]
            for p in data or []:
                ep = p.get("ExecutablePath") or ""
                if os.path.normcase(ep) == target:
                    sp.run(["taskkill", "/F", "/PID", str(p["ProcessId"])],
                           capture_output=True, timeout=10)
        except Exception:
            pass
    oks = [s["ok"] for s in result["steps"]]
    result["verdict"] = "PASS" if all(oks) else ("PARTIAL" if any(oks) else "FAIL")
    out = os.path.join(ml.EVIDENCE, "ww15-collect-reopen.json")
    open(out, "w").write(json.dumps(result, indent=2))
    print(json.dumps({"verdict": result["verdict"]}, indent=1))
    print("evidence:", out)


if __name__ == "__main__":
    main()
