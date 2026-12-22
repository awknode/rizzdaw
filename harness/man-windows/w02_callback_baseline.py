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
from w03_musical_typing import route_realtek
import subprocess


def telemetry_pairs(insp):
    """Flat-adjacency pairing: telemetry name labels are immediately followed
    by their value row in document order (verified against live tree)."""
    rows = ml.tree_rows(insp)
    txts = [t.strip() for _, t in rows]
    pairs = {}
    for i, t in enumerate(txts):
        if t in ("Xruns", "Driver", "Block size", "Sample rate", "Missed plans", "Clipped samples"):
            if i + 1 < len(txts):
                pairs[t] = txts[i + 1]
        if t.startswith("Callback load") and "average" in t:
            if i + 1 < len(txts):
                pairs["callback-avg"] = txts[i + 1]
        if t.startswith("Callback load") and "peak" in t:
            if i + 1 < len(txts):
                pairs["callback-peak"] = txts[i + 1]
    return pairs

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

def hardware_baseline():
    try:
        out = subprocess.check_output([
            "powershell", "-NoProfile", "-Command",
            "$c=Get-CimInstance Win32_Processor|Select-Object -First 1;"
            "$os=Get-CimInstance Win32_OperatingSystem;"
            "[pscustomobject]@{cpu=$c.Name.Trim();cores=$c.NumberOfCores;threads=$c.NumberOfLogicalProcessors;"
            "ram_gb=[math]::Round($os.TotalVisibleMemorySize/1MB,1);os=$os.Caption.Trim();build=$os.BuildNumber}|ConvertTo-Json -Compress"
        ], text=True).strip()
        return json.loads(out)
    except Exception as e:
        return {"error": repr(e)}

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
    result = {"header": hdr, "card": "W02", "hardware": hardware_baseline(), "samples": [], "verdict": "FAIL", "notes": []}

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

    rt, endpoints = route_realtek(insp)
    result["notes"].append("route-realtek: %s; endpoints: %s" % (rt, endpoints))

    cpu0 = cpu_of(proc.pid)
    ml.tap(insp, "play", settle=1)
    time.sleep(2)
    ml.key(insp, "F12", settle=1.5)
    result["diag_initial"] = diag_rows(insp)
    t0 = time.time()
    positions = []
    xrun_snapshots = []
    while time.time() - t0 < duration:
        time.sleep(15)
        elapsed = round(time.time() - t0)
        pos = ml.text_of(insp, "transport-position")
        positions.append((elapsed, pos))
        pairs = telemetry_pairs(insp)
        xrun_snapshots.append((elapsed, pairs))
        result["samples"].append({"t": elapsed, "position": pos, "telemetry": pairs})
        print("t=%ds pos='%s' telem=%s" % (elapsed, pos, list(pairs.items())[:2]), flush=True)
    ml.tap(insp, "stop", settle=1)
    cpu1 = cpu_of(proc.pid)
    result["cpu_start"] = cpu0
    result["cpu_end"] = cpu1
    result["positions"] = positions

    uniq = len(set(p for _, p in positions if p))
    pos_ok = uniq >= 2
    xrun_vals = [p.get("Xruns") for _, p in xrun_snapshots if p.get("Xruns") is not None]
    load_rows = [p.get("callback-load-row") for _, p in xrun_snapshots if p.get("callback-load-row")]
    result["xrun_values"] = xrun_vals[:6]
    result["callback_load_rows"] = load_rows[:3]
    telemetry_ok = len(xrun_vals) > 0 or len(load_rows) > 0
    zero_xruns = all(v == "0" for v in xrun_vals) if xrun_vals else (" 0 xruns" in (load_rows[-1] if load_rows else ""))
    result["zero_xruns"] = zero_xruns
    result["verdict"] = "PASS" if pos_ok and telemetry_ok else "FAIL"
    result["notes"].append("positions unique=%d; telemetry rows=%d; xrun values=%s; zero-xruns=%s"
                           % (uniq, len(xrun_vals), xrun_vals[:4], zero_xruns))
    finish(result, proc, insp)

def finish(result, proc, insp):
    ml.shutdown(proc, insp)
    out = os.path.join(ml.EVIDENCE, "w02-callback-baseline.json")
    open(out, "w").write(json.dumps(result, indent=2))
    print(json.dumps({k: result[k] for k in ("verdict", "notes")}, indent=1))
    print("evidence:", out)

if __name__ == "__main__":
    main()
