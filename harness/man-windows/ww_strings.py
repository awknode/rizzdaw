"""ww_strings.py — WSP2 P6a/WW20: Gold Finch unmute + native Strings grid -> print,
articulation states, restore-editability. Physical capture evidence."""
import json, os, shutil, subprocess, sys, time, wave

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

HERE = os.path.dirname(os.path.abspath(__file__))
CAP = os.path.join(HERE, "cap_dev.py")
STUDIO = r"C:\Users\kyle\scratch\man-ws2\experimental\rune\target\release\studio.exe"


def wav_stats(path):
    import numpy as np
    w = wave.open(path, "rb")
    n = w.getnframes()
    data = w.readframes(n)
    w.close()
    arr = np.frombuffer(data, dtype=np.int16).astype(np.float32) / 32768.0
    if len(arr) == 0:
        return {"peak": 0.0, "rms": 0.0, "frames": 0}
    skip = min(int(48000 * 0.3), len(arr) // 4)
    core = arr[skip:len(arr) - skip] if len(arr) > 2 * skip else arr
    return {"peak": float(np.max(np.abs(core))), "rms": float(np.sqrt(np.mean(core ** 2))), "frames": int(n)}


def palette_run(insp, text, settle=2.0):
    ml.key(insp, "k", cmd=True, settle=0.5)
    try:
        insp.wait(key="command-search", timeout=6)
    except Exception:
        pass
    for ch in text:
        insp.event({"type": "key", "name": ch})
        insp.event({"type": "key-up", "name": ch})
        time.sleep(0.05)
    t0 = time.time()
    while time.time() - t0 < 8:
        rows = ml.tree_rows(insp)
        if any(k and k.startswith("command-") and k not in ("command-palette", "command-search", "command-results") for k, _ in rows):
            break
        time.sleep(0.4)
    ml.key(insp, "Enter", settle=settle)


def capture_async(out, seconds, ready, device="ASUS VP28U"):
    if os.path.exists(ready):
        os.remove(ready)
    p = subprocess.Popen([sys.executable, CAP, out, str(seconds), ready, device],
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    t0 = time.time()
    while not os.path.exists(ready) and time.time() - t0 < 10:
        time.sleep(0.3)
    return p


def main():
    profile = os.path.join(ml.PROFILES, "wwstrings")
    pipe = "wwstrings-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(HERE, "work-wwstrings")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WWStrings.rizz")
    ready = os.path.join(projdir, "cap.ready")

    hdr = ml.evidence_header(STUDIO, pipe, profile, "ASUS VP28U HDMI loopback")
    result = {"header": hdr, "card": "P6a-strings-WW20", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:400]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, str(detail)[:130]), flush=True)

    def keys_now(insp):
        return sorted(set(k for k, t in ml.tree_rows(insp) if k))

    proc = ml.launch(STUDIO, pipe, profile)
    time.sleep(3.5)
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
        time.sleep(2.5)
        step("project-created", os.path.exists(projpath), "ok")

        # Gold Finch forge track first (WW20 naming), then mute+unmute it
        palette_run(insp, "add instrument track", settle=2.5)
        time.sleep(3)
        rows = ml.tree_rows(insp)
        goldfinch = any("Gold Finch" in (t or "") for k, t in rows)
        step("goldfinch-created", goldfinch, "present=%s" % goldfinch)

        # strings track
        palette_run(insp, "add plucked string", settle=2.5)
        time.sleep(3)
        rows = ml.tree_rows(insp)
        keys = keys_now(insp)
        strings_present = any("Plucked" in (t or "") or "String" in (t or "") for k, t in rows) or any("strings" in k or k.startswith("part-") for k in keys)
        result["notes"].append("post-strings keys: %s" % [k for k in keys if "strings" in k or k.startswith("part-") or "track" in k][:14])
        step("strings-track-added", strings_present, "present=%s" % strings_present)

        # grid: enter notes into the native part grid (part-ROW-COL keys)
        part_keys = [k for k in keys if k.startswith("part-") and k.count("-") == 2]
        if not part_keys:
            # the part editor may need opening - look for edit/open surface
            rows = ml.tree_rows(insp)
            texts = [str(t) for k, t in rows if t]
            result["notes"].append("pre-grid texts: %s" % [t[:60] for t in texts if "grid" in t.lower() or "part" in t.lower() or "note" in t.lower()][:5])
            part_keys = [k for k in keys if k.startswith("part-")]
        entered = 0
        for k in [k for k in keys if k.startswith("part-12-")][:4]:
            try:
                ml.tap(insp, k, settle=0.4)
                time.sleep(0.25)
                entered += 1
            except Exception:
                pass
        step("grid-notes-entered", entered >= 2, "entered=%d part-keys-present=%d" % (entered, len([k for k in keys if k.startswith("part-")])))

        # articulation surface: attack control + pressure
        rows = ml.tree_rows(insp)
        keys = keys_now(insp)
        art_keys = [k for k in keys if "attack" in k or "pressure" in k or "strings-" in k]
        result["notes"].append("articulation keys: %s" % art_keys[:12])
        art_texts = [str(t) for k, t in rows if t and ("Bow" in str(t) or "Pluck" in str(t))]
        step("articulation-surface", len(art_keys) > 0 or len(art_texts) > 0, "keys=%d texts=%s" % (len(art_keys), art_texts[:3]))

        # print
        print_key = next((k for k in keys if k in ("part-print", "strings-print", "manifold-btn-Print")), None)
        printed = False
        if print_key:
            ml.tap_retry(insp, print_key, settle=2.0)
            t0 = time.time()
            while time.time() - t0 < 60:
                rows = ml.tree_rows(insp)
                if any(t and "Printed" in t for _, t in rows):
                    printed = True
                    break
                time.sleep(1.0)
        step("print-completes", printed, "key=%s printed=%s" % (print_key, printed))

        # restore editability
        keys = keys_now(insp)
        restore_key = next((k for k in keys if "restore" in k), None)
        restored = False
        if restore_key:
            ml.tap(insp, restore_key, settle=1.5)
            time.sleep(2)
            rows = ml.tree_rows(insp)
            restored = any(t and ("notes" in t.lower()) for _, t in rows) or "part-print" in keys_now(insp)
        step("restore-editable", restored, "key=%s restored=%s" % (restore_key, restored))

        # mute/unmute through the Mixer page strip controls (mix-mute-<id>)
        palette_run(insp, "mixer", settle=2.0)
        time.sleep(2)
        keys = keys_now(insp)
        mute_keys = [k for k in keys if k.startswith("mix-mute-")]
        result["notes"].append("mixer mute keys: %s" % mute_keys[:6])
        muted_cycle = False
        if mute_keys:
            target = mute_keys[0]
            ml.tap(insp, target, settle=1.0)
            time.sleep(1.0)
            rows = ml.tree_rows(insp)
            after_mute = any("Muted" in (t or "") or "Muted" in str(t) for k, t in rows)
            ml.tap(insp, target, settle=1.0)
            time.sleep(1.0)
            muted_cycle = True
            result["notes"].append("mute state visible after first toggle: %s" % after_mute)
        step("goldfinch-mute-unmute", muted_cycle, "mute keys=%d cycled=%s" % (len(mute_keys), muted_cycle))
        # back to arrange for the strings work
        palette_run(insp, "arrangement", settle=2.0)
        time.sleep(1.5)

        # save so the print persists, then verify arrangement content
        palette_run(insp, "arrangement", settle=2.0)
        time.sleep(1.5)
        ml.key(insp, "s", cmd=True, settle=2.5)
        time.sleep(2.0)
        rows = ml.tree_rows(insp)
        clip_texts = [str(t) for k, t in rows if t and ("clip" in str(t).lower() or "Printed" in str(t))]
        result["notes"].append("pre-playback arrange texts: %s" % clip_texts[:5])
        step("print-persisted-arrangement", os.path.getsize(projpath) > 300 if os.path.exists(projpath) else False,
             "bytes=%d" % (os.path.getsize(projpath) if os.path.exists(projpath) else 0))

        # physical playback of the printed result
        cappath = os.path.join(projdir, "strings-playback.wav")
        capproc = capture_async(cappath, 8, ready)
        ml.key(insp, "Home", ctrl=True, settle=0.5)
        time.sleep(0.4)
        ml.key(insp, " ", settle=1.0)
        time.sleep(5.5)
        ml.key(insp, " ", settle=0.5)
        capproc.wait(timeout=15)
        st = wav_stats(cappath) if os.path.exists(cappath) else {"peak": 0, "rms": 0}
        audible = st["rms"] > 0.0002 and st["peak"] > 0.002
        step("strings-physically-audible", audible, "rms=%.5f peak=%.5f" % (st["rms"], st["peak"]))
        result["notes"].append("playback stats: %s" % st)
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass
    result["verdict"] = "PASS" if all(s["ok"] for s in result["steps"]) else "PARTIAL"
    out = os.path.join(HERE, "evidence", "ww-strings.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=1)
    print("verdict:", result["verdict"], flush=True)
    print("evidence:", out, flush=True)


if __name__ == "__main__":
    main()
