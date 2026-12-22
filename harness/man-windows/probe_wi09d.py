"""Probe exact-entry mechanics: readout state at each stage of the edit."""
import os, sys, time, json
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

studio = r"C:\Users\kyle\scratch\man-int\experimental\rune\target\release\studio.exe"
profile = os.path.join(ml.PROFILES, "wi09probeD")
pipe = "manwi09d-%d" % os.getpid()
projpath = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work-wi09", "WI09probeD.rizz")
os.makedirs(os.path.dirname(projpath), exist_ok=True)
if os.path.exists(projpath):
    os.remove(projpath)


def find_subtree(n, key, out):
    if isinstance(n, dict):
        if n.get("key") == key:
            out.append(n)
        for c in n.get("children", []) or []:
            find_subtree(c, key, out)
    elif isinstance(n, list):
        for c in n:
            find_subtree(c, key, out)


def dump_row(insp, key, tag):
    tree = insp.tree()
    found = []
    find_subtree(tree, key, found)
    if not found:
        print("[%s] %s NOT FOUND" % (tag, key))
        return
    print("[%s] %s node: %s" % (tag, key, json.dumps(found[0])[:600]))


def dump_texts(insp, tag):
    rows = ml.tree_rows(insp)
    interesting = [(k, t) for k, t in rows if t and any(x in t for x in ("0.", "1.", "Bow", "pressure", "%"))]
    print("[%s] value-ish texts: %s" % (tag, interesting[:12]))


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
    time.sleep(2.5)
    ml.key(insp, "k", cmd=True, settle=2.0)
    for ch in "tracks":
        insp.event({"type": "key", "name": ch}); time.sleep(0.05)
        insp.event({"type": "key-up", "name": ch}); time.sleep(0.07)
    time.sleep(1.0)
    ml.key(insp, "Enter", settle=2.5)
    ml.tap_retry(insp, "track-manifold", settle=4.0)
    time.sleep(8)
    ml.tap_retry(insp, "part-tone", settle=2.5)
    time.sleep(1.5)

    dump_row(insp, "manifold-param-bowPressure", "initial")
    dump_texts(insp, "initial")

    ml.tap(insp, "manifold-param-bowPressure", settle=1.0)
    dump_row(insp, "manifold-param-bowPressure", "after-tap")
    dump_texts(insp, "after-tap")

    ml.key(insp, "Enter", settle=1.2)
    ks = ml.keys(insp)
    print("entry key present:", "manifold-entry-bowPressure" in ks)
    dump_texts(insp, "after-enter")

    for ch in "0.3":
        insp.event({"type": "key", "name": ch})
        time.sleep(0.08)
        insp.event({"type": "key-up", "name": ch})
        time.sleep(0.1)
    time.sleep(0.5)
    dump_row(insp, "manifold-entry-bowPressure", "after-typing")
    dump_texts(insp, "after-typing")

    ml.key(insp, "Enter", settle=1.2)
    dump_row(insp, "manifold-param-bowPressure", "after-commit")
    dump_texts(insp, "after-commit")

    ml.tap_retry(insp, "manifold-btn-Apply", settle=3.0)
    time.sleep(2.5)
    dump_row(insp, "manifold-param-bowPressure", "after-apply")
    dump_texts(insp, "after-apply")
finally:
    ml.shutdown(proc, insp)
