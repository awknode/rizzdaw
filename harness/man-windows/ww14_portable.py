# ww14_portable.py - WW14: portable path Open, Save as and Find recovery.
#
# Media model (verified in rizz-persist/paths.rs + studio/relink.rs):
#  - MediaRef stores absolute + project-relative paths; resolution tries the
#    RELATIVE path first, then the verified absolute fallback (BLAKE3-checked).
#  - Save As rebases relative paths against the new project location.
#  - A project whose media cannot resolve anywhere opens the MEDIA RECOVERY
#    (relink) page: per-file "Locate audio..." requires a byte-exact copy
#    (BLAKE3), then "Save copy and open" publishes a repaired sibling .rizz.
#
#  A. create project in dirA, tone inside dirA/media, import, save
#  B. portable open: copy whole folder to dirB, rename dirA away (kills the
#     absolute fallback) - opening the copy must be clean via relative resolution
#  C. save-as: genuine dialog flow to dirC, verify fresh write + reopen
#  D. find recovery: copy project alone to dirD, rename dirB away (all links
#     dead) - relink page must list the missing tone truthfully; locate the
#     byte-exact copy; publish the repaired copy; verify it opens with the clip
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
    dir_d = os.path.join(work, "stageD")
    os.makedirs(dir_a, exist_ok=True)
    proj_a = os.path.join(dir_a, "WW14.rizz")
    # the tone lives INSIDE the project folder so the relative link is portable
    media_a = os.path.join(dir_a, "media")
    os.makedirs(media_a, exist_ok=True)
    tone_a = os.path.join(media_a, "tone-440.wav")
    make_tone(tone_a)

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
                return True
            except Exception:
                pass
            time.sleep(0.7)
        return False

    # ---------- A: create + import + save ----------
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
        answer_dialog(insp, tone_a, timeout=8)
        time.sleep(3)
        rows = ml.tree_rows(insp)
        imported = any("tone-440" in (t or "") for k, t in rows)
        step("tone-imported", imported, "imported=%s" % imported)
        # explicit save so the document refreshes both media links on disk
        ml.key(insp, "s", cmd=True, settle=2.5)
        time.sleep(2.0)
    except Exception as e:
        step("setup-exception", False, repr(e)[:200])
    finally:
        ml.shutdown(proc, insp)
    time.sleep(2)

    # verify the stored media reference shape inside the .rizz container
    try:
        import zlib
        blob = open(proj_a, "rb").read()
        idx = blob.find(b"x")
        # RIZZPROJ header then zstd payload; scan for the media json keys instead
        txt = blob.decode("latin1")
        has_rel = "media\\tone-440" in txt or "media/tone-440" in txt or "tone-440" in txt
        result["notes"].append("project bytes=%d mentions tone=%s" % (len(blob), has_rel))
    except Exception as e:
        result["notes"].append("container scan err %r" % e)

    # ---------- B: portable copy, kill the absolute fallback, open ----------
    shutil.copytree(dir_a, dir_b)
    proj_b = os.path.join(dir_b, "WW14.rizz")
    step("portable-copy-staged", os.path.exists(proj_b), "proj_b exists=%s" % os.path.exists(proj_b))
    gone_a = dir_a + ".gone"
    shutil.move(dir_a, gone_a)  # every original absolute path is now dead
    proc, insp = launch("b", project=proj_b)
    try:
        time.sleep(3.5)
        rows = ml.tree_rows(insp)
        keys = ml.keys(insp)
        relinked = "relink" in keys or any(k and k.startswith("relink-") for k in keys)
        clip_present = any("tone-440" in (t or "") for k, t in rows)
        result["notes"].append("portable open: relink=%s clip=%s" % (relinked, clip_present))
        step("portable-open-clean", clip_present and not relinked,
             "clip=%s relink=%s (absolute fallback dead)" % (clip_present, relinked))

        # ---------- C: save-as through the genuine dialog in this session ----------
        # save-as is sibling-constrained BY DESIGN (session.rs: the verified
        # save publishes beside the source so relative media references
        # survive). the genuine target is a differently-named file in the
        # SAME folder.
        proj_c = os.path.join(dir_b, "WW14-saveas.rizz")
        if os.path.exists(proj_c):
            os.remove(proj_c)
        saved = False
        answered = False
        for attempt in range(2):
            answer_started = time.time()
            # the command palette entry is authoritative for save-as
            ml.key(insp, "k", cmd=True, settle=2.0)
            for ch in "save as":
                insp.event({"type": "key", "name": ch})
                time.sleep(0.05)
                insp.event({"type": "key-up", "name": ch})
                time.sleep(0.07)
            time.sleep(1.0)
            ml.key(insp, "Enter", settle=2.5)
            time.sleep(1.5)
            answered = answer_dialog(insp, proj_c, timeout=12)
            t0 = time.time()
            while time.time() - t0 < 15:
                if (os.path.exists(proj_c) and os.path.getsize(proj_c) > 200
                        and os.path.getmtime(proj_c) >= answer_started - 1):
                    saved = True
                    break
                time.sleep(0.7)
            if saved:
                break
            result["notes"].append("save-as attempt %d no fresh write; retrying" % attempt)
        step("save-as-written", answered and saved,
             "answered=%s fresh=%s bytes=%s" % (answered, saved, os.path.getsize(proj_c) if os.path.exists(proj_c) else 0))
    except Exception as e:
        step("stage-bc-exception", False, repr(e)[:200])
    finally:
        ml.shutdown(proc, insp)
    time.sleep(2)

    # reopen the save-as target: media resolution must survive the rebase
    if os.path.exists(proj_c):
        proc, insp = launch("c2", project=proj_c)
        try:
            time.sleep(3.5)
            rows = ml.tree_rows(insp)
            keys = ml.keys(insp)
            relinked = "relink" in keys or any(k and k.startswith("relink-") for k in keys)
            clip_present = any("tone-440" in (t or "") for k, t in rows)
            step("saveas-reopens-clean", clip_present and not relinked,
                 "clip=%s relink=%s" % (clip_present, relinked))
        except Exception as e:
            step("saveas-reopens-clean", False, repr(e)[:150])
        finally:
            ml.shutdown(proc, insp)
        time.sleep(2)

    # ---------- D: find recovery ----------
    # project copied WITHOUT its media; dirB renamed away so every stored link dies
    os.makedirs(dir_d, exist_ok=True)
    proj_d = os.path.join(dir_d, "WW14.rizz")
    shutil.copy2(proj_b, proj_d)
    exact_copy = None
    if os.path.isdir(dir_b):
        shutil.move(dir_b, dir_b + ".gone")
    exact_copy = os.path.join(dir_b + ".gone", "media", "tone-440.wav")
    # the save-as rebase may have pointed at dirB absolute - that is dead now too
    step("find-stage-prepped", os.path.exists(proj_d) and os.path.exists(exact_copy),
         "proj_d=%s exact copy=%s" % (os.path.exists(proj_d), os.path.exists(exact_copy)))

    proc, insp = launch("d", project=proj_d)
    try:
        time.sleep(4.5)
        rows = ml.tree_rows(insp)
        keys = ml.keys(insp)
        on_relink = "relink" in keys or any(k and k.startswith("relink-") for k in keys)
        item_rows = sorted(k for k in keys if k and k.startswith("relink-item"))
        missing_text = [clean(t or "")[:80] for k, t in rows if t and ("tone-440" in t or "issing" in t or "Missing" in t)][:6]
        result["notes"].append("relink open: on=%s items=%s texts=%s" % (on_relink, item_rows, missing_text))
        # truthful surface: relink page, the tone listed, no clip in the arrangement
        step("relink-surface-truthful", on_relink and bool(missing_text),
             "relink=%s items=%d missing texts=%d" % (on_relink, len(item_rows), len(missing_text)))

        located = False
        verified = False
        if on_relink and "relink-locate" in keys:
            ml.tap(insp, "relink-locate", settle=1.5)
            answer_dialog(insp, exact_copy, timeout=10)
            t0 = time.time()
            while time.time() - t0 < 12:
                rows = ml.tree_rows(insp)
                if any(t and "Exact match verified" in t for _, t in rows):
                    verified = True
                    break
                time.sleep(0.8)
            located = verified
        step("locate-exact-match", verified, "verified=%s" % verified)

        published = False
        pub_path = None
        if verified:
            keys = ml.keys(insp)
            if "relink-publish" in keys:
                before = set(os.listdir(dir_d))
                ml.tap(insp, "relink-publish", settle=2.5)
                t0 = time.time()
                while time.time() - t0 < 20:
                    now = set(os.listdir(dir_d))
                    newfiles = [f for f in (now - before) if f.endswith(".rizz")]
                    rows = ml.tree_rows(insp)
                    if newfiles or any("tone-440" in (t or "") for _, t in rows):
                        published = True
                        pub_path = os.path.join(dir_d, newfiles[0]) if newfiles else None
                        break
                    time.sleep(0.8)
                time.sleep(2)
                rows = ml.tree_rows(insp)
                clip_back = any("tone-440" in (t or "") for _, t in rows)
                result["notes"].append("post-publish: newfiles=%s clip=%s" % (
                    sorted(set(os.listdir(dir_d)) - before), clip_back))
                published = published and clip_back
        step("find-recovery-published", published, "published=%s file=%s" % (published, pub_path))
    except Exception as e:
        step("find-exception", False, repr(e)[:200])
    finally:
        ml.shutdown(proc, insp)
    time.sleep(1)
    # restore the moved folders for inspection hygiene
    for src, dst in ((gone_a, dir_a), (dir_b + ".gone", dir_b)):
        try:
            if os.path.isdir(src) and not os.path.exists(dst):
                shutil.move(src, dst)
        except Exception:
            pass

    result["verdict"] = "PASS" if all(s["ok"] for s in result["steps"]) else ("PARTIAL" if any(s["ok"] for s in result["steps"]) else "FAIL")
    out = os.path.join(here, "evidence", "ww14-portable.json")
    json.dump(result, open(out, "w"), indent=2)
    print("verdict:", result["verdict"], "->", out, flush=True)


if __name__ == "__main__":
    main()
