"""wi07_launch.py — WI07: interactive desktop launch evidence for the pinned build.

Captures: PID, executable path, mapped window title/state, inspect-socket
liveness, welcome surface, process survival. Machine-generated JSON.

Usage: python wi07_launch.py <studio.exe path>
"""
import json, os, shutil, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect
import manlaunch as ml


def window_info(pid):
    try:
        out = subprocess.check_output([
            "powershell", "-NoProfile", "-Command",
            "$p=Get-Process -Id %d -ErrorAction SilentlyContinue;"
            "if ($p) {[pscustomobject]@{title=$p.MainWindowTitle;handle=('0x{0:X}' -f $p.MainWindowHandle);"
            "responding=$p.Responding;path=$p.Path}|ConvertTo-Json -Compress} else {'null'}" % pid
        ], text=True).strip()
        return json.loads(out) if out and out != "null" else None
    except Exception as e:
        return {"error": repr(e)}


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else ml.default_studio_path()
    profile = os.path.join(ml.PROFILES, "wi07")
    pipe = "manwi07-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)

    hdr = ml.evidence_header(studio, pipe, profile, "launch-only")
    result = {"header": hdr, "card": "WI07-launch", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:400]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, str(detail)[:130]), flush=True)

    proc = ml.launch(studio, pipe, profile)
    time.sleep(4)
    insp = None
    try:
        result["pid"] = proc.pid
        wi = window_info(proc.pid)
        result["window"] = wi
        step("process-running", proc.poll() is None, "pid=%s poll=%s" % (proc.pid, proc.poll()))
        step("window-mapped", bool(wi) and wi.get("handle") not in (None, "0x0", 0),
             json.dumps(wi)[:200] if wi else "no window info")
        insp = Inspect(pipe, connect_timeout=30)
        ks = ml.keys(insp)
        welcome = sorted(k for k in ks if k.startswith("welcome-"))
        step("inspect-live", True, "keys=%d" % len(ks))
        step("welcome-surface", len(welcome) > 0, str(welcome[:6]))
        rows = ml.tree_rows(insp)
        ver = [t for k, t in rows if t and ("0.9" in t or "Rune" in t)][:3]
        result["version_texts"] = ver
        time.sleep(2)
        step("survival-10s", proc.poll() is None, "poll=%s" % proc.poll())
    except Exception as e:
        step("driver-exception", False, repr(e)[:300])
    finally:
        ml.shutdown(proc, insp)
    oks = [s["ok"] for s in result["steps"]]
    result["verdict"] = "PASS" if all(oks) else ("PARTIAL" if any(oks) else "FAIL")
    out = os.path.join(ml.EVIDENCE, "wi07-launch.json")
    open(out, "w").write(json.dumps(result, indent=2))
    print(json.dumps({"verdict": result["verdict"]}, indent=1))
    print("evidence:", out)


if __name__ == "__main__":
    main()
