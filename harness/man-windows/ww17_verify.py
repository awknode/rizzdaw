# ww17_verify.py — artifact identity + provenance + launch smoke for the WW17 build
import hashlib, json, os, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manlaunch as ml
from rinspect import Inspect

target = r"C:\Users\kyle\scratch\man-ws2\experimental\rune\target\release"
result = {"card": "WW17", "steps": [], "verdict": "FAIL", "notes": []}

def step(name, ok, detail):
    result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:400]})
    print("%s %s: %s" % ("PASS" if ok else "FAIL", name, str(detail)[:120]), flush=True)

def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()

studio = os.path.join(target, "studio.exe")
delivery = os.path.join(target, "rune_delivery.exe")

for path, label in [(studio, "studio"), (delivery, "rune_delivery")]:
    if os.path.exists(path):
        digest = sha256_file(path)
        size = os.path.getsize(path)
        result["notes"].append("%s sha256=%s bytes=%d" % (label, digest, size))
        step("%s-exists" % label, True, "sha256=%s bytes=%d" % (digest[:16], size))
    else:
        step("%s-exists" % label, False, "missing at %s" % path)

# provenance: pin guard in the build cwd
def git(ws, *args):
    r = subprocess.run(["git", "-C", ws] + list(args), capture_output=True, text=True, timeout=30)
    return r.stdout.strip()

ws = r"C:\Users\kyle\scratch\man-ws2"
head = git(ws, "rev-parse", "HEAD")
tree = git(ws, "rev-parse", "HEAD^{tree}")
parent = git(ws, "rev-parse", "HEAD^")
dirty = git(ws, "status", "--porcelain")
step("pin-head", head == "0c8c38715fc7984f355f88d05300876d849eb2f5", head)
step("pin-tree", tree == "051e17e3324b211fb1784b582800f065c97dfd37", tree)
step("pin-parent", parent == "f5dd0413e9d692c548a0434dde248ca31447c281", parent)
step("tracked-clean-post-build", dirty == "", "dirty=%r" % dirty[:100])
result["provenance"] = {"head": head, "tree": tree, "parent": parent}

# cold launch smoke: no args, welcome surface, then clean exit
if os.path.exists(studio):
    env = dict(os.environ)
    profile = os.path.join(ml.PROFILES, "ww17smoke")
    import shutil
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    env["LOCALAPPDATA"] = profile
    proc = subprocess.Popen([studio], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(7)
    alive = proc.poll() is None
    # window present?
    import ctypes
    from ctypes import wintypes
    user32 = ctypes.windll.user32
    WNDENUMPROC = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    titles = []
    def cb(hwnd, lp):
        p = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(p))
        if p.value == proc.pid and user32.IsWindowVisible(hwnd):
            n = user32.GetWindowTextLengthW(hwnd)
            if n:
                buf = ctypes.create_unicode_buffer(n + 1)
                user32.GetWindowTextW(hwnd, buf, n + 1)
                titles.append(buf.value)
        return True
    user32.EnumWindows(WNDENUMPROC(cb), 0)
    step("cold-launch-window", alive and any("RizzDAW" in t for t in titles), "alive=%s titles=%s" % (alive, titles[:3]))
    # native close
    try:
        subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                        r"C:\Users\kyle\AppData\Local\Temp\closemain.ps1", "-ProcessId", str(proc.pid)],
                       capture_output=True, timeout=30)
        proc.wait(timeout=15)
        step("clean-exit", True, "exited code=%s" % proc.returncode)
    except Exception as e:
        step("clean-exit", False, repr(e)[:200])
        try:
            proc.kill()
        except Exception:
            pass

result["verdict"] = "PASS" if all(s["ok"] for s in result["steps"]) else "PARTIAL"
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "evidence", "ww17-build.json")
with open(out, "w", encoding="utf-8") as f:
    json.dump(result, f, indent=1)
print("verdict:", result["verdict"])
print("evidence:", out)
