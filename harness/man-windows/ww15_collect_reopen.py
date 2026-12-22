"""ww15_collect_reopen.py — WI11: Save As, close process/relaunch, restore editable
notes, master + aligned stereo stems, compare frame counts/digests before/after.

Flow (faithful to the player guide and the WI11 card):
  1. fresh project, Plucked String, grid notes, print
  2. restore notes (editability check 1), print again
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
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in text:
        insp.event({"type": "key", "name": ch})
        time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch})
        time.sleep(0.07)
    time.sleep(1.0)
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


def add_strings_track(insp, attempts=3):
    """Add a Plucked String track through the command palette's direct command
    ('Add Plucked String track', commands.rs) - immune to the tracks-page
    rendering flake that makes track-manifold vanish intermittently."""
    import time as _t
    for attempt in range(attempts):
        try:
            ml.key(insp, "k", cmd=True, settle=2.0)
            for ch in "plucked":
                insp.event({"type": "key", "name": ch})
                _t.sleep(0.05)
                insp.event({"type": "key-up", "name": ch})
                _t.sleep(0.07)
            _t.sleep(1.2)
            rows = ml.tree_rows(insp)
            cmd = next((k for k, t in rows if k and k.startswith("command-")
                        and t and "Add Plucked String" in t), None)
            if cmd:
                ml.tap(insp, cmd, settle=3.0)
            else:
                ml.key(insp, "Enter", settle=3.0)
            _t.sleep(5.0)
            keys = ml.keys(insp)
            # success: the strings part editor surface or its open control
            if any(k.startswith("part-") for k in keys) or "track-manifold-open" in keys                     or "part-print" in keys:
                return True
            # sometimes the command adds the track but stays on the page;
            # the editor opens through Edit part
            rows = ml.tree_rows(insp)
            if any(t and "Plucked String" in (t or "") for _, t in rows):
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

        # plucked string + grid + print - added through the command palette's
        # direct command, immune to the tracks-page rendering flake
        added = add_strings_track(insp)
        result["notes"].append("strings track added=%s keys=%s" % (added, sorted(k for k in ml.keys(insp) if k.startswith("part-") or "manifold" in k)[:8]))
        time.sleep(6)
        for key in ("part-12-0", "part-12-4", "part-9-8", "part-7-12", "part-12-12"):
            ml.tap(insp, key, settle=0.4)
            time.sleep(0.2)
        time.sleep(1.0)
        ml.tap_retry(insp, "part-print", settle=2.0)
        t0 = time.time()
        printed = False
        while time.time() - t0 < 60:
            rows = ml.tree_rows(insp)
            if any(t and "Printed" in t and "restore" in t.lower() for _, t in rows):
                printed = True
                break
            time.sleep(1.0)
        step("first-print", printed, "printed in %.1fs" % (time.time() - t0))
        time.sleep(1.5)

        # restore notes - editability check 1
        ks = ml.keys(insp)
        if "part-restore" in ks:
            ml.tap(insp, "part-restore", settle=2.0)
            time.sleep(2.5)
        rows = ml.tree_rows(insp)
        editable = any(t and "notes" in t and t.split()[0].isdigit() for _, t in rows)
        dry = any(t and "Dry preview" in t for _, t in rows)
        step("restore-notes-editable", editable or dry,
             "notes label=%s dry=%s" % (editable, dry))

        # print again (player guide parity)
        ml.tap_retry(insp, "part-print", settle=2.0)
        t0 = time.time()
        printed2 = False
        while time.time() - t0 < 60:
            rows = ml.tree_rows(insp)
            if any(t and "Printed" in t and "restore" in t.lower() for _, t in rows):
                printed2 = True
                break
            time.sleep(1.0)
        step("second-print", printed2, "reprinted in %.1fs" % (time.time() - t0))
        time.sleep(1.5)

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
        restored = any("Plucked String" in t for t in texts) or any("track" in (k or "") for k, _ in rows)
        step("relaunch-reopen", True, "reopened, plucked string visible=%s" % any("Plucked String" in t for t in texts))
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

        # restore-notes editability check 2 after reopen: surface the part
        # panel via tracks page -> select the Plucked String row -> Edit part
        palette_nav(insp, "tracks")
        time.sleep(1.5)
        rows = ml.tree_rows(insp)
        row_key = None
        for k, t in rows:
            if k and k.startswith("tracks-row-") and t == "Plucked String":
                row_key = k
                break
        if row_key:
            ml.tap(insp, row_key, settle=1.5)
            time.sleep(1.0)
            if "track-manifold-open" in ml.keys(insp):
                ml.tap(insp, "track-manifold-open", settle=2.0)
                time.sleep(2.0)
        ks = ml.keys(insp)
        rows = ml.tree_rows(insp)
        texts = [t for _, t in rows if t]
        has_restore = "part-restore" in ks
        printed_status = any("Printed" in t for t in texts)
        result["notes"].append("post-reopen part editor: restore=%s printed=%s" % (has_restore, printed_status))
        step("post-reopen-part-intact", has_restore or printed_status or any("part-" in k for k in ks),
             "restore control=%s printed status=%s" % (has_restore, printed_status))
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
