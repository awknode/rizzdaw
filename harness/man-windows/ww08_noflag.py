# ww08_noflag.py - WW08 faithful execution: cold NO-FLAG launch and joined
# group restore through Welcome, driven at OS level (no --inspect-socket,
# because float restoration is deliberately suppressed for any --flag launch).
#
# Session A (inspect-driven): create project, float mixer, join devices,
#   native-close the main window -> layout.json flushes the joined group.
# Session B (OS-driven, zero arguments): cold launch into Welcome, click the
#   recent project with real OS input, verify the float group restores via
#   OS-level window enumeration and screenshots.
import ctypes
import json
import os
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manlaunch as ml
from rinspect import Inspect

PIN = "debfe99ba9591aed14dbd84bd218b80e4f99baa6"

user32 = ctypes.windll.user32


def clean(s):
    return (s or "").encode("ascii", "replace").decode("ascii")


def native_close(pid):
    subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                    r"C:\Users\kyle\AppData\Local\Temp\closemain.ps1", "-ProcessId", str(pid)],
                   capture_output=True, text=True, timeout=30)


def os_windows(pid):
    r = subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                        r"C:\Users\kyle\AppData\Local\Temp\procwindows.ps1", "-ProcessId", str(pid)],
                       capture_output=True, text=True, timeout=30)
    out = []
    for line in r.stdout.strip().splitlines():
        if line.strip():
            out.append(line)
    return out


def window_titles(pid):
    return [l.split("title=")[-1] for l in os_windows(pid) if "visible=True" in l]


def click(x, y):
    user32.SetCursorPos(int(x), int(y))
    time.sleep(0.15)
    user32.mouse_event(0x0002, 0, 0, 0, 0)  # left down
    time.sleep(0.06)
    user32.mouse_event(0x0004, 0, 0, 0, 0)  # left up


def screenshot(path):
    from PIL import ImageGrab
    img = ImageGrab.grab()
    img.save(path)
    return img.size


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else r"C:\Users\kyle\scratch\man-ws\experimental\rune\target\release\studio.exe"
    here = os.path.dirname(os.path.abspath(__file__))
    profile = os.path.join(ml.PROFILES, "ww08os")
    pipe = "manww08os-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(here, "work-ww08os")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WW08.rizz")
    shots = os.path.join(here, "evidence", "ww08-shots")
    shutil.rmtree(shots, ignore_errors=True)
    os.makedirs(shots, exist_ok=True)

    hdr = ml.evidence_header(studio, pipe, profile, "os-driven no-flag launch")
    result = {"header": hdr, "card": "WW08", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:400]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, clean(str(detail))[:130]), flush=True)

    # ---------- session A: inspect-driven preparation ----------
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
        step("project-create", os.path.exists(projpath), "created=%s" % os.path.exists(projpath))
        time.sleep(2.5)
        t0 = time.time()
        while time.time() - t0 < 15 and "bottom-tab-mixer" not in ml.keys(insp):
            time.sleep(0.6)
        ml.tap_retry(insp, "bottom-tab-mixer", settle=1.5)
        time.sleep(1.2)
        fw = None
        for attempt in range(3):
            ml.tap_retry(insp, "bottom-float", settle=2.5)
            time.sleep(2.5)
            ws = insp.call("windows", {}).get("windows", [])
            fw = next((w.get("key") for w in ws if "float-mixer" in (w.get("key") or "")), None)
            if fw:
                break
            stray = next((w.get("key") for w in ws if (w.get("key") or "").startswith("float-")), None)
            if stray:
                try:
                    insp.event({"type": "tap", "key": "float-dock", "window": stray})
                except Exception:
                    pass
                time.sleep(1.5)
                ml.tap_retry(insp, "bottom-tab-mixer", settle=1.5)
                time.sleep(1.2)
        step("mixer-floated", bool(fw), "window=%s" % fw)
        joined = False
        if fw:
            insp.event({"type": "tap", "key": "float-add-devices", "window": fw})
            time.sleep(3)
            joined = "float-redock-devices" in str(insp.call("tree", {"window": fw}))
        step("devices-joined", joined, "joined=%s" % joined)
        native_close(proc.pid)
        t0 = time.time()
        while time.time() - t0 < 12:
            if proc.poll() is not None:
                break
            time.sleep(0.5)
        step("clean-quit", proc.poll() is not None, "exit=%s" % proc.poll())
        # verify what was persisted
        lp = os.path.join(profile, "RizzDAW-Rune", "layout.json")
        if os.path.exists(lp):
            d = json.load(open(lp))
            persisted = {k: v for k, v in d.items() if "float" in k}
            result["notes"].append("persisted: %s" % persisted)
            step("group-persisted", d.get("float_mixer") is True and isinstance(d.get("float_mixer_devices"), dict),
                 "float_mixer=%s joined=%s" % (d.get("float_mixer"), isinstance(d.get("float_mixer_devices"), dict)))
    except Exception as e:
        step("sessionA-exception", False, repr(e)[:200])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass
    insp = None
    time.sleep(2.5)

    # ---------- session B: cold NO-FLAG launch, OS-driven ----------
    env = dict(os.environ)
    env["LOCALAPPDATA"] = profile
    proc2 = subprocess.Popen([studio], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    proc = proc2
    time.sleep(6)
    try:
        titles = window_titles(proc.pid)
        welcome_up = any("RizzDAW" in t for t in titles)
        step("cold-welcome-noflag", welcome_up, "windows=%s" % [clean(t)[:30] for t in titles])

        shot1 = os.path.join(shots, "welcome.png")
        size = screenshot(shot1)
        result["notes"].append("welcome screenshot %s at %sx%s" % (shot1, size[0], size[1]))

        # find the main window rect for coordinate math
        r = subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                            r"C:\Users\kyle\AppData\Local\Temp\procwindows.ps1", "-ProcessId", str(proc.pid)],
                           capture_output=True, text=True, timeout=30)
        result["notes"].append("window geometry: %s" % r.stdout.strip()[:300])
    except Exception as e:
        step("sessionB-launch-exception", False, repr(e)[:200])

    # leave the process running for interactive coordinate picking in the
    # driver continuation; the run loop below handles the click-through
    result["_proc_pid"] = proc.pid
    out = os.path.join(here, "evidence", "ww08-noflag-partial.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(result, f, indent=1)
    print("session B live at pid %d - screenshot in %s" % (proc.pid, shot1))
    print("evidence partial: " + out)


if __name__ == "__main__":
    main()
