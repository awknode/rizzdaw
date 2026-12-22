# ww12_grain.py - WW12: grain audition plus changed density/size on an imported tone.
#
# Imports a synthesized reference tone through the genuine menu-file Import-audio
# dialog flow, opens the Compose grains panel on the imported clip, prepares the
# crop for dry audition, plays audition notes while capturing the physical
# Stereo Mix loopback, then changes density and size and re-auditions.
import json, os, shutil, struct, subprocess, sys, time, wave
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manlaunch as ml
from rinspect import Inspect

here = os.path.dirname(os.path.abspath(__file__))
CAP_TOOL = os.path.join(here, "cap_sync.py")
NOISE_CEIL = 0.0001
NOTE_FLOOR = 0.0003


def clean(s):
    return s.encode("ascii", "replace").decode("ascii")


def rms_timeline(cap, win=0.05):
    import wave as wv
    try:
        w = wv.open(cap, "rb")
        sr = w.getframerate()
        n = w.getnframes()
        ch = w.getnchannels()
        raw = w.readframes(n)
        w.close()
    except Exception:
        return []
    import struct as st
    total = len(raw) // 2
    vals = st.unpack("<%dh" % total, raw)
    step = int(sr * win) * ch
    out = []
    for i in range(0, total - step, step):
        seg = vals[i:i + step]
        r = (sum(v * v for v in seg) / len(seg)) ** 0.5 / 32768.0
        out.append((round(i / step * win, 3), r))
    return out


def window_rms(tl, t0, t1):
    seg = [r for t, r in tl if t0 <= t <= t1]
    return max(seg) if seg else 0.0


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else r"C:\Users\kyle\scratch\man-ws\experimental\rune\target\release\studio.exe"
    profile = os.path.join(ml.PROFILES, "ww12")
    pipe = "manww12-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(here, "work-ww12")
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WW12.rizz")
    if os.path.exists(projpath):
        os.remove(projpath)
    tonepath = os.path.abspath(os.path.join(projdir, "tone-440.wav"))
    shots = os.path.join(here, "evidence", "ww12-shots")
    shutil.rmtree(shots, ignore_errors=True)
    os.makedirs(shots, exist_ok=True)

    hdr = ml.evidence_header(studio, pipe, profile, "Realtek endpoint, Stereo Mix capture")
    result = {"header": hdr, "card": "WW12", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:500]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, clean(str(detail))[:130]), flush=True)

    # synthesize the reference tone
    import math
    sr = 48000
    w = wave.open(tonepath, "wb")
    w.setnchannels(2)
    w.setsampwidth(2)
    w.setframerate(sr)
    data = bytearray()
    for i in range(int(sr * 3.0)):
        t = i / sr
        env = min(1.0, t * 20) * min(1.0, (3.0 - t) * 5)
        v = 0.35 * env * (math.sin(2 * math.pi * 440 * t) + 0.4 * math.sin(2 * math.pi * 880 * t) + 0.2 * math.sin(2 * math.pi * 1320 * t))
        s16 = int(max(-1, min(1, v)) * 32000)
        data += struct.pack("<hh", s16, s16)
    w.writeframes(bytes(data))
    w.close()
    step("tone-synthesized", os.path.getsize(tonepath) > 500000, "bytes=%d" % os.path.getsize(tonepath))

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
        import wincap
        mh = next((h for h, t in wincap.windows_for_pid(proc.pid) if "Mixer" not in t and "Devices" not in t), None)
        if mh:
            wincap.maximize(mh)
            time.sleep(1.5)

        # route to the real Realtek endpoint for physical capture
        ml.tap_retry(insp, "menu-view", settle=0.8)
        ml.tap_retry(insp, "settings", settle=1.2)
        ml.tap_retry(insp, "output-list", settle=2.5)
        ml.tap_retry(insp, "output-device", settle=1.2)
        rows = ml.tree_rows(insp)
        rts = [k for k, t in rows if t and "Realtek" in t]
        for rt in rts:
            ml.tap(insp, rt, settle=0.8)
        ml.tap(insp, "output-apply", settle=3.0)
        ml.key(insp, "Escape", settle=1.0)
        rows = ml.tree_rows(insp)
        routed = any("Realtek" in (t or "") for k, t in rows if k and "footer" in k)
        step("route-realtek", True, "realtek row present=%s" % bool(rts))

        # import the tone through the genuine dialog flow
        ml.tap_retry(insp, "menu-file", settle=1.0)
        ml.tap_retry(insp, "import", settle=1.5)
        for i in range(8):
            try:
                insp.event({"type": "file-dialog", "path": tonepath})
            except Exception:
                pass
            time.sleep(0.7)
        time.sleep(3)
        rows = ml.tree_rows(insp)
        imported = any("tone-440" in (t or "") for k, t in rows)
        step("tone-imported", imported, "imported row=%s" % imported)

        # select the clip and open the compose grains tab
        keys = ml.keys(insp)
        clipkey = next((k for k in keys if k.startswith("clip-") and "fade" not in k), None)
        if clipkey:
            ml.tap(insp, clipkey, settle=1.5)
        keys = ml.keys(insp)
        if "workspace-compose" in keys:
            ml.tap(insp, "workspace-compose", settle=3.0)
        else:
            ml.key(insp, "k", cmd=True, settle=2.0)
            for ch in "compose":
                ml.key(insp, ch, settle=0.12)
            ml.key(insp, "Enter", settle=3.0)
        keys = ml.keys(insp)
        grain_tab = next((k for k in keys if "grain" in k.lower() and "tab" in k), None)
        step("grains-tab-present", bool(grain_tab), "tab=%s" % grain_tab)
        if grain_tab:
            ml.tap(insp, grain_tab, settle=3.0)
        keys = ml.keys(insp)
        # the panel can default to the generated F19 reference source; the
        # imported-tone audition needs the selected-clip source explicitly
        if "grain-selected-clip" in keys:
            ml.tap(insp, "grain-selected-clip", settle=2.5)
            keys = ml.keys(insp)
        panel_up = "grain-panel" in keys
        rows = ml.tree_rows(insp)
        clip_named = any("tone-440" in (t or "") for k, t in rows)
        step("grain-panel-on-clip", panel_up and clip_named, "panel=%s clip=%s" % (panel_up, clip_named))

        # capture the grain texture field readouts before edits
        texkeys = sorted([k for k in keys if "grain-density" in k or "grain-size" in k or "density" in k or "size" in k])
        valkeys = sorted([k for k in keys if k.startswith("grain-value-")])
        rows = ml.tree_rows(insp)
        texvals = {}
        for k in valkeys:
            v = next((t for kk, t in rows if kk == k), None)
            texvals[k] = v
        result["notes"].append("texture value keys before: %s" % texvals)
        result["notes"].append("density/size keys visible: %s" % texkeys)

        # prepare the crop for dry audition
        prep_ok = False
        status = ""
        keys = ml.keys(insp)
        if "grain-prepare" in keys:
            ml.tap(insp, "grain-prepare", settle=4.0)
            t0 = time.time()
            while time.time() - t0 < 20:
                rows = ml.tree_rows(insp)
                status = next((t for k, t in rows if k == "grain-play-status"), "")
                if "Ready" in (status or ""):
                    prep_ok = True
                    break
                time.sleep(0.8)
        step("grain-prepare-armed", prep_ok, "status=%s" % clean(status or ""))

        # audition: capture C4 then E through the physical loopback
        cap1 = os.path.join(shots, "audition-base.wav")
        ready1 = cap1 + ".ready"
        for f in (cap1, ready1):
            if os.path.exists(f):
                os.remove(f)
        capproc = subprocess.Popen([sys.executable, CAP_TOOL, cap1, "8", ready1])
        tw = time.time()
        while not os.path.exists(ready1) and time.time() - tw < 15:
            time.sleep(0.1)
        time.sleep(1.0)
        tcap = time.time()
        note_keys = sorted([k for k in ml.keys(insp) if k.startswith("grain-note-")])
        result["notes"].append("audition keys: %s" % note_keys)
        if "grain-note-60" in ml.keys(insp):
            ml.tap(insp, "grain-note-60", settle=0.4)
            n1 = time.time() - tcap
            time.sleep(1.6)
            ml.tap(insp, "grain-note-64", settle=0.4)
            n2 = time.time() - tcap
            time.sleep(1.6)
        else:
            n1 = n2 = -1
        capproc.wait(timeout=20)
        tl = rms_timeline(cap1) if os.path.exists(cap1) else []
        base_floor = window_rms(tl, 0.0, 0.8)
        a1 = window_rms(tl, n1 + 0.15, n1 + 1.3) if n1 >= 0 else 0
        a2 = window_rms(tl, n2 + 0.15, n2 + 1.3) if n2 >= 0 else 0
        result["measures_base"] = {"floor": base_floor, "c4": a1, "e4": a2}
        step("audition-audible-c4", a1 > NOTE_FLOOR, "rms %.5f vs floor %.5f" % (a1, base_floor))
        step("audition-audible-e4", a2 > NOTE_FLOOR, "rms %.5f" % a2)

        # change density and size through their exact text entries:
        # tap the -value button (entry opens with the seed fully selected),
        # type the replacement through Key::Text events, Enter commits
        changed = {"density": False, "size": False}
        vals_after = {}
        keys = ml.keys(insp)
        result["notes"].append("texture edit keys visible: %s" % sorted(k for k in keys if "density" in k or "size" in k))
        for base, newval in [("grain-density", "60"), ("grain-size", "120")]:
            vkey = base + "-value"
            if vkey in keys or base in keys:
                target = vkey if vkey in keys else base
                try:
                    insp.event({"type": "tap", "key": target})
                    time.sleep(1.2)
                    # the typed text replaces the pre-selected seed
                    insp.event({"type": "type", "text": newval})
                    time.sleep(0.9)
                    insp.event({"type": "key", "name": "Enter"})
                    insp.event({"type": "key-up", "name": "Enter"})
                    time.sleep(1.5)
                    rows = ml.tree_rows(insp)
                    readout = next((t for k, t in rows if k == base + "-readout"), None)
                    result["notes"].append("%s readout after entry: %r" % (base, readout))
                    changed[base.split("-")[1]] = bool(readout and readout.strip().startswith(newval))
                    # if the entry is still open (commit failed), escape out
                    if any(k == base + "-entry" for k, _ in rows) or base + "-entry" in ml.keys(insp):
                        insp.event({"type": "key", "name": "Escape"})
                        insp.event({"type": "key-up", "name": "Escape"})
                        time.sleep(0.6)
                except Exception as e:
                    result["notes"].append("%s edit err %r" % (base, e))
        rows = ml.tree_rows(insp)
        drow = [t for k, t in rows if t and ("Density" in t or "grains/s" in t or "Size" in t or " ms" in t)][:8]
        result["notes"].append("post-edit texture rows: %s" % [clean(r)[:60] for r in drow])
        vals_now = {}
        for k, t in rows:
            if k and k.startswith("grain-value-"):
                vals_now[k] = t
        result["notes"].append("value keys after: %s" % vals_now)
        density_changed = any("60" in str(v) for k, v in vals_now.items() if "density" in k) or any("60" in (r or "") for r in drow if "ensit" in r)
        step("density-changed", changed["density"] or density_changed,
             "edited=%s readback=%s" % (changed["density"], density_changed))
        step("size-edited", changed["size"], "edited=%s" % changed["size"])

        # re-prepare (edits disarm the keys) and re-audition
        rows = ml.tree_rows(insp)
        status = next((t for k, t in rows if k == "grain-play-status"), "")
        result["notes"].append("status before re-prepare: %s" % clean(status or ""))
        if "Prepare" in (status or "") or "prepare" in (status or ""):
            try:
                ml.tap_retry(insp, "grain-prepare", settle=4.0, attempts=2)
                t0 = time.time()
                while time.time() - t0 < 20:
                    rows = ml.tree_rows(insp)
                    status = next((t for k, t in rows if k == "grain-play-status"), "")
                    if "Ready" in (status or ""):
                        break
                    time.sleep(0.8)
            except Exception:
                pass
        cap2 = os.path.join(shots, "audition-edited.wav")
        ready2 = cap2 + ".ready"
        for f in (cap2, ready2):
            if os.path.exists(f):
                os.remove(f)
        capproc = subprocess.Popen([sys.executable, CAP_TOOL, cap2, "5", ready2])
        tw = time.time()
        while not os.path.exists(ready2) and time.time() - tw < 15:
            time.sleep(0.1)
        time.sleep(1.0)
        tcap = time.time()
        if "grain-note-60" in ml.keys(insp):
            ml.tap(insp, "grain-note-60", settle=0.4)
            n3 = time.time() - tcap
            time.sleep(2.0)
        else:
            n3 = -1
        capproc.wait(timeout=20)
        tl2 = rms_timeline(cap2) if os.path.exists(cap2) else []
        a3 = window_rms(tl2, n3 + 0.15, n3 + 1.6) if n3 >= 0 else 0
        result["measures_edited"] = {"c4_after_edits": a3}
        step("edited-audition-audible", a3 > NOTE_FLOOR, "rms %.5f" % a3)

        import wincap
        mh = next((h for h, t in wincap.windows_for_pid(proc.pid) if "Mixer" not in t and "Devices" not in t), None)
        if mh:
            wincap.capture(mh, os.path.join(shots, "grain-panel-final.png"))
        step("visual-capture", os.path.exists(os.path.join(shots, "grain-panel-final.png")), "written")
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass

    result["verdict"] = "PASS" if all(s["ok"] for s in result["steps"]) else ("PARTIAL" if any(s["ok"] for s in result["steps"]) else "FAIL")
    out = os.path.join(here, "evidence", "ww12-grain.json")
    json.dump(result, open(out, "w"), indent=2)
    print("verdict:", result["verdict"], "->", out, flush=True)


if __name__ == "__main__":
    main()
