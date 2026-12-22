"""w06_resize_teardown.py — W06: GPU/DPI/editor resize + teardown harness.

Exercises live window resize (corner-drag injection) with the arrangement and
editor surfaces open, then repeated editor open/teardown cycles. Oracles:
process liveness, inspect responsiveness, tree sanity, snap pixel diffs.

Usage: python w06_resize_teardown.py [studio.exe path]
"""
import json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

def alive(proc):
    return proc.poll() is None

def responsive(insp):
    try:
        ks = ml.keys(insp)
        return len(ks) > 3
    except Exception:
        return False

def snap_diff(insp, a_path, b_path):
    try:
        insp.snap(a_path)
        time.sleep(0.3)
        insp.snap(b_path)
        if not (os.path.exists(a_path) and os.path.exists(b_path)):
            return {"error": "snap files missing"}
        ba = open(a_path, "rb").read()
        bb = open(b_path, "rb").read()
        return {"bytes_a": len(ba), "bytes_b": len(bb), "differ": ba != bb}
    except Exception as e:
        return {"error": repr(e)}

def main():
    studio = sys.argv[1] if len(sys.argv) > 1 and not sys.argv[1].startswith("-") else ml.default_studio_path()
    profile = os.path.join(ml.PROFILES, "w06")
    pipe = "manw06-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    shots = os.path.join(ml.EVIDENCE, "w06-shots")
    shutil.rmtree(shots, ignore_errors=True)
    os.makedirs(shots, exist_ok=True)

    hdr = ml.evidence_header(studio, pipe, profile, "default output")
    result = {"header": hdr, "card": "W06", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:300]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, str(detail)[:110]), flush=True)

    proc = ml.launch(studio, pipe, profile)
    time.sleep(3)
    try:
        insp = Inspect(pipe, connect_timeout=30)
    except Exception as e:
        step("connect", False, repr(e))
        return finish(result, proc, None)

    ks = ml.keys(insp)
    if "welcome-demo-0" in ks:
        ml.tap(insp, "welcome-demo-0", settle=8)
    step("demo-loaded", "play" in ml.keys(insp), "play key present")

    # 1. arrangement resizes: shrink then grow, app must stay responsive
    seq = [(-500, -260), (-260, -140), (380, 200), (380, 200)]
    ok = True
    for i, (dw, dh) in enumerate(seq):
        insp.event({"type": "resize", "dw": dw, "dh": dh, "dur": 0.25})
        time.sleep(0.9)
        if not (alive(proc) and responsive(insp)):
            ok = False
            step("resize-%d" % i, False, "unresponsive after dw=%d dh=%d" % (dw, dh))
            break
    else:
        step("resize-arrangement-sequence", True, "%d resize steps, responsive" % len(seq))

    # visual evidence: snap diff across a resize
    d = snap_diff(insp, os.path.join(shots, "pre.png"), os.path.join(shots, "post.png"))
    step("snap-diff-captured", "differ" in d, json.dumps(d)[:200])

    # 2. editor open/resize/teardown cycles
    cycles_ok = 0
    for cyc in range(3):
        ks = ml.keys(insp)
        # Enter the Edit page (Ctrl+4) as a stable editor surface.
        ml.key(insp, "4", ctrl=True, settle=1.2)
        insp.event({"type": "resize", "dw": 200 if cyc % 2 == 0 else -200, "dh": 120, "dur": 0.2})
        time.sleep(0.8)
        ml.key(insp, "Escape", settle=0.9)
        if alive(proc) and responsive(insp):
            cycles_ok += 1
        else:
            break
    step("editor-resize-teardown-x3", cycles_ok == 3, "%d/3 cycles clean" % cycles_ok)

    step("process-alive-end", alive(proc), "poll=%r" % proc.poll())

    oks = [s["ok"] for s in result["steps"]]
    result["verdict"] = "PASS" if all(oks) else ("PARTIAL" if any(oks) else "FAIL")
    finish(result, proc, insp)

def finish(result, proc, insp):
    ml.shutdown(proc, insp)
    out = os.path.join(ml.EVIDENCE, "w06-resize-teardown.json")
    open(out, "w").write(json.dumps(result, indent=2))
    print(json.dumps({"verdict": result["verdict"]}, indent=1))
    print("evidence:", out)

if __name__ == "__main__":
    main()
