"""w03_musical_typing.py — W03: musical typing focus / lost-key-up / panic.

Drives the computer-keyboard keybed (awsedftgyhujk → C4-C5) through the
inspect socket: key-down/key-up as separate events, window focus loss/gain
injection, and the MIDI panic control. Oracle: live footer text
("Forge · held X" vs baseline) plus notice text.

Usage: python w03_musical_typing.py [studio.exe path]
"""
import json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

def footer_texts(insp):
    rows = ml.tree_rows(insp)
    direct = [t for k, t in rows if k in ("footer-message", "footer-status") and t.strip()]
    if direct:
        return direct
    return [t for _, t in rows if "Forge ·" in t or "held" in t or "panic" in t.lower() or "keys released" in t]

def notices(insp):
    rows = ml.tree_rows(insp)
    return [t for _, t in rows if "·" in t][:6]

def key_down(insp, ch, settle=0.35):
    insp.event({"type": "key", "name": ch})
    time.sleep(settle)

def key_up(insp, ch, settle=0.35):
    insp.event({"type": "key-up", "name": ch})
    time.sleep(settle)

def focus(insp, focused, settle=0.8):
    insp.event({"focus": focused})
    time.sleep(settle)

def wait_footer(insp, needle, timeout=20):
    t0 = time.time()
    while time.time() - t0 < timeout:
        fts = footer_texts(insp)
        if any(needle in t for t in fts):
            return True, fts
        time.sleep(0.6)
    return False, footer_texts(insp)

def main():
    studio = sys.argv[1] if len(sys.argv) > 1 and not sys.argv[1].startswith("-") else ml.default_studio_path()
    profile = os.path.join(ml.PROFILES, "w03")
    pipe = "manw03"
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    hdr = ml.evidence_header(studio, pipe, profile, "default output")
    result = {"header": hdr, "card": "W03", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:300]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, str(detail)[:120]), flush=True)

    proc = ml.launch(studio, pipe, profile)
    time.sleep(3)
    try:
        insp = Inspect(pipe, connect_timeout=30)
    except Exception as e:
        step("connect", False, repr(e))
        return finish(result, proc, None)

    ks = ml.keys(insp)
    # Empty project: template card 0 is "Empty project" (templates.rs: empty_is_first).
    # Tapping it opens a native save dialog asynchronously; retry the answer
    # until the project file materializes (proven flow vs retained binary).
    projdir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-w03")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "W03.rizz")
    created = False
    if "welcome-template-0" in ks:
        ml.tap(insp, "welcome-template-0", settle=1.0)
        t0 = time.time()
        while time.time() - t0 < 25:
            try:
                insp.event({"type": "file-dialog", "path": projpath})
            except Exception:
                pass
            if os.path.exists(projpath):
                created = True
                break
            time.sleep(1.0)
    elif "welcome-demo-0" in ks:
        ml.tap(insp, "welcome-demo-0", settle=8)
        created = True
    time.sleep(3)
    step("project-open", created and "arrangement" in ml.keys(insp),
         "created=%s keys: %s" % (created, ",".join(ml.keys(insp)[:6])))

    # Add a Forge instrument track via the command palette (Ctrl+K is
    # Key::Command('k') in rune — requires cmd=true, not ctrl=true).
    ml.key(insp, "k", cmd=True, settle=2.0)
    ks = ml.keys(insp)
    result["notes"].append("palette keys: " + ",".join(k for k in ks if "command" in k)[:200])
    for ch in "forge":
        insp.event({"type": "key", "name": ch})
        time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch})
        time.sleep(0.08)
    time.sleep(1.2)
    rows = ml.tree_rows(insp)
    result["notes"].append("palette results: " + " | ".join(t for _, t in rows if "orge" in t)[:200])
    ml.key(insp, "Enter", settle=3.5)
    time.sleep(2)
    ok, fts = wait_footer(insp, "Forge ·", timeout=25)
    if not ok:
        rows = ml.tree_rows(insp)
        foot = [t for k, t in rows if k and "footer" in k]
        result["notes"].append("footer timeout; footer keys: " + " || ".join(x.replace("\n", " ")[:110] for x in foot[:3]))
    step("typing-ready", ok, fts[:2])

    if ok:
        # 1. single note hold/release
        key_down(insp, "a")
        fts = footer_texts(insp)
        held_a = any("held A" in t for t in fts)
        step("hold-a", held_a, fts[:2])
        key_up(insp, "a")
        fts = footer_texts(insp)
        step("release-a", not any("held" in t for t in fts), fts[:2])

        # 2. chord a+d+g
        for c in "adg":
            key_down(insp, c, settle=0.15)
        fts = footer_texts(insp)
        chord = any(("held ADG" in t) or ("held A" in t and "D" in t and "G" in t) for t in fts)
        step("chord-adg", chord, fts[:2])
        for c in "adg":
            key_up(insp, c, settle=0.12)

        # 3. lost-key-up via focus loss: hold 'a', inject focus loss, verify cancel.
        key_down(insp, "a")
        time.sleep(0.3)
        focus(insp, False, settle=1.2)
        fts = footer_texts(insp)
        cleared = not any("held" in t for t in fts)
        step("focus-loss-clears-held", cleared, fts[:2])
        # key-up arrives while unfocused (the lost-key-up case): must not error or stick
        key_up(insp, "a")
        focus(insp, True, settle=1.2)
        fts = footer_texts(insp)
        nostuck = not any("held" in t for t in fts)
        step("refocus-no-stuck", nostuck, fts[:2])

        # 4. panic control: hold chord, tap midi-panic if present
        for c in "ad":
            key_down(insp, c, settle=0.15)
        ks = ml.keys(insp)
        if "midi-panic" in ks:
            ml.tap(insp, "midi-panic", settle=1.0)
            fts = footer_texts(insp)
            nts = notices(insp)
            released = not any("held" in t for t in fts)
            step("panic-releases", released, (fts + nts)[:3])
        else:
            step("panic-releases", False, "midi-panic control not in tree on this page")
        for c in "ad":
            key_up(insp, c, settle=0.1)

    oks = [s["ok"] for s in result["steps"]]
    result["verdict"] = "PASS" if all(oks) and len(oks) >= 5 else ("PARTIAL" if any(oks) else "FAIL")
    finish(result, proc, insp)

def finish(result, proc, insp):
    ml.shutdown(proc, insp)
    out = os.path.join(ml.EVIDENCE, "w03-musical-typing.json")
    open(out, "w").write(json.dumps(result, indent=2))
    print(json.dumps({k: result[k] for k in ("verdict",)}, indent=1))
    print("evidence:", out)

if __name__ == "__main__":
    main()
