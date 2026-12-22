# ww14_portable.py - WW14: portable path Open, Save as and Find recovery.
#
#  A. Create project, import tone (media copied into sibling "Rune Media" folder)
#  B. Portable move: copy project+media folder to a new directory, open from the
#     new path - verify clean open with the clip intact (no relink)
#  C. Save as: save-as to another path through the genuine dialog flow - verify
#     the file is written and reopens
#  D. Find recovery: hide the media folder, reopen - verify the relink surface
#     lists missing media truthfully, then answer the Find dialog pointing at
#     the real media and verify recovery
import json, os, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manlaunch as ml
from rinspect import Inspect

here = os.path.dirname(os.path.abspath(__file__))


def clean(s):
    return s.encode("ascii", "replace").decode("ascii")


def make_tone(path):
    import math, struct, wave
    sr = 48000
    w = wave.open(path, "wb")
    w.setnchannels(2)
    w.setsampwidth(2)
    w.setframerate(sr)
    data = bytearray()
    for i in range(int(sr * 2.0)):
        t = i / sr
        env = min(1.0, t * 20) * min(1.0, (2.0 - t) * 5)
        v = 0.35 * env * math.sin(2 * math.pi * 440 * t)
        s16 = int(max(-1, min(1, v)) * 32000)
        data += struct.pack("<hh", s16, s16)
    w.writeframes(bytes(data))
    w.close()


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else r"C:\Users\kyle\scratch\man-ws\experimental\rune\target\release\studio.exe"
    profile = os.path.join(ml.PROFILES, "ww14")
    pipe = "manww14-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    work = os.path.join(here, "work-ww14")
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work, exist_ok=True)
    dir_a = os.path.join(work, "stageA")
    dir_b = os.path.join(work, "stageB")
    dir_c = os.path.join(work, "stageC")
    for d in (dir_a, dir_b, dir_c):
        os.makedirs(d, exist_ok=True)
    proj_a = os.path.join(dir_a, "WW14.rizz")
    tone_src = os.path.join(work, "tone-440.wav")
    make_tone(tone_src)

    hdr = ml.evidence_header(studio, pipe, profile, "file-flow, no audio capture")
    result = {"header": hdr, "card": "WW14", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:500]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, clean(str(detail))[:130]), flush=True)

    def launch(pipe_suffix, project=None):
        proc = ml.launch(studio, pipe + pipe_suffix, profile, project=project)
        time.sleep(4.5)
        insp = Inspect(pipe + pipe_suffix, connect_timeout=30)
        return proc, insp

    def answer_dialog(insp, path, timeout=12):
        t0 = time.time()
        while time.time() - t0 < timeout:
            try:
                insp.event({"type": "file-dialog", "path": path})
            except Exception:
                pass
            time.sleep(0.7)

    # ---------- A: create + import ----------
    proc, insp = launch("a")
    try:
        ml.tap(insp, "welcome-template-0", settle=1.0)
        answer_dialog(insp, proj_a)
        t0 = time.time()
        while time.time() - t0 < 25 and not os.path.exists(proj_a):
            time.sleep(0.8)
        step("project-create", os.path.exists(proj_a), "created=%s" % os.path.exists(proj_a))
        time.sleep(2)
        ml.tap_retry(insp, "menu-file", settle=1.0)
        ml.tap_retry(insp, "import", settle=1.5)
        answer_dialog(insp, tone_src, timeout=8)
        time.sleep(3)
        rows = ml.tree_rows(insp)
        imported = any("tone-440" in (t or "") for k, t in rows)
        step("tone-imported", imported, "imported=%s" % imported)
        # save explicitly so media and document are settled on disk
        ml.key(insp, "s", cmd=True, settle=2.5)
        time.sleep(1.5)
    except Exception as e:
        step("setup-exception", False, repr(e)[:200])
    finally:
        ml.shutdown(proc, insp)
    time.sleep(2)

    # inspect what landed on disk
    media_dirs = [d for d in os.listdir(dir_a) if d.startswith("Rune Media")]
    media_ok = False
    if media_dirs:
        contents = os.listdir(os.path.join(dir_a, media_dirs[0]))
        media_ok = any("tone-440" in c for c in contents)
        result["notes"].append("media folder %s contents: %s" % (media_dirs[0], contents[:8]))
    step("media-in-sibling-folder", media_ok, "dirs=%s" % media_dirs)

    # ---------- B: portable move - copy project+media to dir_b, open there ----------
    proj_b = os.path.join(dir_b, "WW14.rizz")
    shutil.copy2(proj_a, proj_b)
    for md in media_dirs:
        shutil.copytree(os.path.join(dir_a, md), os.path.join(dir_b, md))
    step("portable-copy-staged", os.path.exists(proj_b), "proj_b exists")

    proc, insp = launch("b", project=proj_b)
    try:
        time.sleep(3)
        rows = ml.tree_rows(insp)
        keys = ml.keys(insp)
        relinked = "relink" in str(keys).lower() or any("Missing" in (t or "") for k, t in rows)
        clip_present = any("tone-440" in (t or "") for k, t in rows)
        result["notes"].append("portable-open rows: relink=%s clip=%s keys-sample=%s" % (
            relinked, clip_present, sorted([k for k in keys if not k.startswith("notes")])[:12]))
        step("portable-open-clean", clip_present and not relinked,
             "clip=%s relink=%s" % (clip_present, relinked))
    except Exception as e:
        step("portable-open-clean", False, repr(e)[:200])
    finally:
        ml.shutdown(proc, insp)
    time.sleep(2)

    # ---------- C: save-as through the genuine dialog ----------
    proj_c = os.path.join(dir_c, "WW14-saveas.rizz")
    if os.path.exists(proj_c):
        os.remove(proj_c)
    proc, insp = launch("c", project=proj_b)
    try:
        time.sleep(2)
        # save-as lives in menu-file
        ml.tap_retry(insp, "menu-file", settle=1.0)
        keys = ml.keys(insp)
        saveas_key = next((k for k in keys if "save-as" in k or "saveas" in k or k == "menu-save-as"), None)
        result["notes"].append("menu-file keys: %s" % sorted([k for k in keys if "save" in k or "menu" in k])[:12])
        step("save-as-control", bool(saveas_key), "key=%s" % saveas_key)
        if saveas_key:
            ml.tap(insp, saveas_key, settle=1.5)
            answer_dialog(insp, proj_c, timeout=10)
            t0 = time.time()
            while time.time() - t0 < 15 and not os.path.exists(proj_c):
                time.sleep(0.7)
            time.sleep(1.5)
        step("save-as-written", os.path.exists(proj_c), "exists=%s" % os.path.exists(proj_c))
    except Exception as e:
        step("saveas-exception", False, repr(e)[:200])
    finally:
        ml.shutdown(proc, insp)
    time.sleep(2)
    # reopen the save-as target as its own verification
    if os.path.exists(proj_c):
        proc, insp = launch("c2", project=proj_c)
        try:
            time.sleep(3)
            rows = ml.tree_rows(insp)
            clip_present = any("tone-440" in (t or "") for k, t in rows)
            step("saveas-reopens", clip_present, "clip=%s" % clip_present)
        except Exception as e:
            step("saveas-reopens", False, repr(e)[:150])
        finally:
            ml.shutdown(proc, insp)
        time.sleep(2)

    # ---------- D: find recovery - hide media, reopen, use Find ----------
    for md in media_dirs:
        src = os.path.join(dir_b, md)
        dst = os.path.join(dir_b, md + ".hidden")
        if os.path.exists(src):
            shutil.move(src, dst)
    proc, insp = launch("d", project=proj_b)
    try:
        time.sleep(3.5)
        rows = ml.tree_rows(insp)
        keys = ml.keys(insp)
        missing_rows = [(k, t) for k, t in rows if t and ("issing" in t or "tone-440" in t or "relink" in t.lower())][:8]
        relink_surface = any("relink" in str(k).lower() for k in keys) or any("Missing" in (t or "") for k, t in rows)
        result["notes"].append("missing-media rows: %s keys: %s" % (
            [(k, clean(t or "")[:60]) for k, t in missing_rows],
            sorted([k for k in keys if "relink" in k or "find" in k])[:10]))
        step("relink-surface-truthful", relink_surface, "missing rows=%d" % len(missing_rows))
        # find flow: per-file Find control answered with the hidden media file
        hidden_media = None
        for md in media_dirs:
            hd = os.path.join(dir_b, md + ".hidden")
            if os.path.isdir(hd):
                for f in os.listdir(hd):
                    if "tone-440" in f:
                        hidden_media = os.path.join(hd, f)
        find_keys = sorted([k for k in keys if "find" in k.lower() or "relink" in k.lower()])
        result["notes"].append("find keys: %s hidden media: %s" % (find_keys, hidden_media))
        fk = next((k for k in find_keys if "find" in k.lower()), None)
        recovered = False
        if fk and hidden_media:
            ml.tap(insp, fk, settle=1.5)
            answer_dialog(insp, hidden_media, timeout=10)
            time.sleep(3)
            rows = ml.tree_rows(insp)
            recovered = any("tone-440" in (t or "") and "issing" not in (t or "") for k, t in rows) or \
                        any("Found" in (t or "") or "recovered" in (t or "").lower() or "linked" in (t or "").lower() for k, t in rows)
            result["notes"].append("post-find rows: %s" % [clean(t or "")[:70] for k, t in rows if t and ("tone" in t or "ound" in t or "issing" in t)][:6])
        step("find-recovery", recovered, "fk=%s recovered=%s" % (fk, recovered))
    except Exception as e:
        step("find-exception", False, repr(e)[:200])
    finally:
        ml.shutdown(proc, insp)

    result["verdict"] = "PASS" if all(s["ok"] for s in result["steps"]) else ("PARTIAL" if any(s["ok"] for s in result["steps"]) else "FAIL")
    out = os.path.join(here, "evidence", "ww14-portable.json")
    json.dump(result, open(out, "w"), indent=2)
    print("verdict:", result["verdict"], "->", out, flush=True)


if __name__ == "__main__":
    main()
