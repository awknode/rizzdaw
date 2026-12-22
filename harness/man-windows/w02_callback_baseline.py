"""w02_callback_baseline.py — W02: callback-load / hardware baseline with xrun counters.

Plays the bundled dense demo under sustained load, sampling the diagnostics
dock (xruns, callback load, frames) plus transport position. Emits
machine-generated JSON evidence keyed to the exact executable sha256.

Usage: python w02_callback_baseline.py [studio.exe path] [--duration 90]
"""
import json, os, shutil, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml

def diag_rows(insp):
    out = []
    for k, t in ml.tree_rows(insp):
        if any(w in t.lower() for w in ("xrun", "callback", "load", "missed", "clip", "frames", "hz", "samples")):
            out.append(t.replace("\n", " | ")[:160])
    return out

def cpu_of(pid):
    try:
        out = subprocess.check_output(
            ["powershell", "-NoProfile", "-Command",
             "(Get-Process -Id %d).CPU; [math]::Round((Get-Process -Id %d).WorkingSet64/1MB)" % (pid, pid)],
            timeout=10).decode().split()
        return {"cpu_sec": out[0], "rss_mb": out[1]}
    except Exception:
        return {}

def main():
    studio = sys.argv[1] if len(sys.argv) > 1 and not sys.argv[1].startswith("-") else ml.default_studio_path()
    duration = 90
    for i, a in enumerate(sys.argv):
        if a == "--duration" and i + 1 < len(sys.argv):
            duration = int(sys.argv[i + 1])
    profile = os.path.join(ml.PROFILES, "w02")
    pipe = "manw02-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)

    hdr = ml.evidence_header(studio, pipe, profile, "default output device (Realtek per inventory)")
    result = {"header": hdr, "card": "W02", "samples": [], "verdict": "FAIL", "notes": []}

    proc = ml.launch(studio, pipe, profile)
    time.sleep(3)
    try:
        insp = Inspect(pipe, connect_timeout=30)
    except Exception as e:
        result["notes"].append("inspect connect failed: %r" % e)
        return finish(result, proc, None)
    ks = ml.keys(insp)
    if "welcome-demo-0" in ks:
        ml.tap(insp, "welcome-demo-0", settle=8)
    if "play" not in ml.keys(insp):
        result["notes"].append("no play control after demo load")
        return finish(result, proc, insp)
    result["tracks"] = ml.text_of(insp, "transport-position") != ""

    ml.key(insp, "F12", settle=2)
    result["diag_initial"] = diag_rows(insp)

    cpu0 = cpu_of(proc.pid)
    ml.tap(insp, "play", settle=1)
    t0 = time.time()
    positions = []
    xrun_snapshots = []
    while time.time() - t0 < duration:
        time.sleep(15)
        elapsed = round(time.time() - t0)
        pos = ml.text_of(insp, "transport-position")
        positions.append((elapsed, pos))
        diag = diag_rows(insp)
        xrun_snapshots.append((elapsed, diag[:6]))
        result["samples"].append({"t": elapsed, "position": pos, "diag": diag[:6]})
        print("t=%ds pos='%s' diag=%d rows" % (elapsed, pos, len(diag)), flush=True)
    ml.tap(insp, "stop", settle=1)
    cpu1 = cpu_of(proc.pid)
    result["cpu_start"] = cpu0
    result["cpu_end"] = cpu1
    result["positions"] = positions

    uniq = len(set(p for _, p in positions if p))
    pos_ok = uniq > 3
    xruns_seen = []
    for _, diag in xrun_snapshots:
        for row in diag:
            low = row.lower()
            if "xrun" in low:
                xruns_seen.append(row)
    result["xrun_rows_sample"] = xruns_seen[:4]
    zero_xruns = any("xrun" in r.lower() and (" 0" in r or ": 0" in r or "= 0" in r or "0/" in r) for r in xruns_seen)
    result["verdict"] = "PASS" if pos_ok else "FAIL"
    result["notes"].append("positions unique=%d; xrun rows captured=%d; zero-xrun row seen=%s"
                           % (uniq, len(xruns_seen), zero_xruns))
    finish(result, proc, insp)

def finish(result, proc, insp):
    ml.shutdown(proc, insp)
    out = os.path.join(ml.EVIDENCE, "w02-callback-baseline.json")
    open(out, "w").write(json.dumps(result, indent=2))
    print(json.dumps({k: result[k] for k in ("verdict", "notes")}, indent=1))
    print("evidence:", out)

if __name__ == "__main__":
    main()
