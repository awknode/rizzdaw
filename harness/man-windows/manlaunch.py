"""manlaunch.py — isolated-profile launch harness for nested-Rune studio (MAN-WINDOWS-01).

Launches a studio.exe with:
  - isolated LOCALAPPDATA profile (never touches user state)
  - inspect-socket pipe for structural/live-text/visual oracles
  - optional project preloading via RIZZ_PROJECT
  - declared audio backend recording in the evidence header

The harness is target-agnostic: pass any studio.exe path. Harness mechanics
were validated against retained 0.9.2 binaries; evidence against S or
integrated pins always names its exact executable + sha256.
"""
import hashlib, json, os, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rinspect import Inspect, InspectError, PIPE_PREFIX

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
EVIDENCE = os.path.join(ROOT, "harness", "man-windows", "evidence")
PROFILES = os.path.join(ROOT, "harness", "man-windows", "profiles")

def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for c in iter(lambda: f.read(1 << 20), b""):
            h.update(c)
    return h.hexdigest()

def default_studio_path():
    return os.path.join(ROOT, "experimental", "rune", "target", "release", "studio.exe")

def launch(studio, pipe, profile, project=None, extra_env=None, args=()):
    os.makedirs(profile, exist_ok=True)
    env = dict(os.environ)
    env["LOCALAPPDATA"] = profile
    if project:
        env["RIZZ_PROJECT"] = project
    if extra_env:
        env.update(extra_env)
    cmd = [studio, "--inspect-socket", PIPE_PREFIX + pipe, *args]
    proc = subprocess.Popen(cmd, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return proc

def evidence_header(studio, pipe, profile, backend_note):
    os.makedirs(EVIDENCE, exist_ok=True)
    hdr = {
        "studio_path": studio,
        "studio_sha256": sha256_file(studio) if os.path.exists(studio) else "MISSING",
        "studio_bytes": os.path.getsize(studio) if os.path.exists(studio) else 0,
        "pipe": pipe,
        "profile": profile,
        "declared_backend": backend_note,
        "timestamp": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
    }
    return hdr

def tree_rows(insp):
    t = insp.tree()
    rows = []
    def walk(n):
        if isinstance(n, dict):
            k = n.get("key")
            txt = n.get("text") or n.get("label")
            if isinstance(txt, str) and txt.strip():
                rows.append((k, txt))
            for v in n.values():
                walk(v)
        elif isinstance(n, list):
            for v in n:
                walk(v)
    walk(t)
    return rows

def keys(insp):
    t = insp.tree()
    out = []
    def walk(n):
        if isinstance(n, dict):
            if isinstance(n.get("key"), str):
                out.append(n["key"])
            for v in n.values():
                walk(v)
        elif isinstance(n, list):
            for v in n:
                walk(v)
    walk(t)
    return sorted(set(out))

def text_of(insp, key):
    r = insp.find(key)
    c = (r or {}).get("candidates") or [{}]
    return c[0].get("text") or c[0].get("label") or ""

def tap(insp, key, settle=0.5):
    insp.event({"type": "tap", "key": key})
    time.sleep(settle)

def tap_retry(insp, key, settle=0.5, attempts=4, gap=0.8):
    """Menu/dock elements mount asynchronously; tolerate missing-key races."""
    last = None
    for _ in range(attempts):
        try:
            insp.event({"type": "tap", "key": key})
            time.sleep(settle)
            return True
        except Exception as e:
            last = e
            time.sleep(gap)
    if last:
        raise last
    return False

def key(insp, name, settle=0.4, **mods):
    ev = {"type": "key", "name": name}
    ev.update(mods)
    insp.event(ev)
    time.sleep(settle)

def shutdown(proc, insp, timeout=8):
    try:
        insp.close()
    except Exception:
        pass
    # GUI apps rarely honor terminate(); go straight to a forced kill after a
    # brief grace period so crashed drivers never leave zombies holding pipes.
    try:
        proc.terminate()
        proc.wait(timeout=3)
    except Exception:
        pass
    if proc.poll() is None:
        try:
            proc.kill()
            proc.wait(timeout=3)
        except Exception:
            pass
    if proc.poll() is None:
        subprocess.run(["taskkill", "/F", "/PID", str(proc.pid)],
                       capture_output=True, timeout=10)
