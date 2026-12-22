# ww09_displays.py - WW09: move float group + main window across displays/scales,
# maximize, redock, restart; verify behavior and cross-display placement recall.
#
# Window manipulation uses OS window management (SetWindowPos/ShowWindow) which
# delivers genuine WM_MOVE/WM_SIZE/WM_DPICHANGED - not input injection.
# Restart verification uses positional-arg no-flag launches (float restore is
# suppressed for any --flag launch by design).
import json, os, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import manlaunch as ml
import wincap
from rinspect import Inspect

here = os.path.dirname(os.path.abspath(__file__))


def clean(s):
    return s.encode("ascii", "replace").decode("ascii")


def native_close_main(pid):
    """Close only the main window by title pattern (closing a float redocks it)."""
    for hwnd, title in wincap.windows_for_pid(pid):
        t = title.replace("\u2014", "-").replace("\u2013", "-")
        if ("RizzDAW" in t) and ("Mixer" not in t) and ("Devices" not in t) and ("Editor" not in t) and ("Browser" not in t):
            import ctypes
            ctypes.windll.user32.PostMessageW(hwnd, 0x0010, 0, 0)  # WM_CLOSE
            return True
    return False


def main():
    studio = sys.argv[1] if len(sys.argv) > 1 else r"C:\Users\kyle\scratch\man-ws\experimental\rune\target\release\studio.exe"
    profile = os.path.join(ml.PROFILES, "ww09")
    pipe = "manww09-%d" % os.getpid()
    shutil.rmtree(profile, ignore_errors=True)
    os.makedirs(profile, exist_ok=True)
    projdir = os.path.join(here, "work-ww09")
    shutil.rmtree(projdir, ignore_errors=True)
    os.makedirs(projdir, exist_ok=True)
    projpath = os.path.join(projdir, "WW09.rizz")
    shots = os.path.join(here, "evidence", "ww09-shots")
    shutil.rmtree(shots, ignore_errors=True)
    os.makedirs(shots, exist_ok=True)

    mons = wincap.monitors()
    primary = next(m for m in mons if m[0] == 0 and m[1] == 0)
    secondary = next((m for m in mons if m != primary), primary)
    sec_cx = (secondary[0] + secondary[2]) // 2 - 500
    sec_cy = (secondary[1] + secondary[3]) // 2 - 400

    hdr = ml.evidence_header(studio, pipe, profile, "os window management, mixed-DPI two-display")
    hdr["monitors"] = mons
    result = {"header": hdr, "card": "WW09", "steps": [], "verdict": "FAIL", "notes": []}

    def step(name, ok, detail):
        result["steps"].append({"step": name, "ok": bool(ok), "detail": str(detail)[:500]})
        print("%s %s: %s" % ("PASS" if ok else "FAIL", name, clean(str(detail))[:130]), flush=True)

    def float_hwnd(pid):
        for hwnd, title in wincap.windows_for_pid(pid):
            if "Mixer" in title:
                return hwnd
        return None

    def main_hwnd(pid):
        for hwnd, title in wincap.windows_for_pid(pid):
            if "Mixer" not in title and "Devices" not in title:
                return hwnd
        return None

    # ---------- session A: float, move across displays, maximize, redock ----------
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
        fw_key = None
        for attempt in range(3):
            ml.tap_retry(insp, "bottom-float", settle=2.5)
            time.sleep(2.5)
            ws = insp.call("windows", {}).get("windows", [])
            fw_key = next((w.get("key") for w in ws if "float-mixer" in (w.get("key") or "")), None)
            if fw_key:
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
        step("mixer-floated", bool(fw_key), "window=%s" % fw_key)
        joined = False
        if fw_key:
            insp.event({"type": "tap", "key": "float-add-devices", "window": fw_key})
            time.sleep(3)
            joined = "float-redock-devices" in str(insp.call("tree", {"window": fw_key}))
        step("devices-joined", joined, "joined=%s" % joined)

        fh = float_hwnd(proc.pid)
        mh = main_hwnd(proc.pid)
        step("os-windows-found", bool(fh and mh), "float=%s main=%s" % (fh, mh))

        if fh:
            base = wincap.rect_of(fh)
            # move the joined float to the secondary display center
            wincap.move_window(fh, sec_cx, sec_cy)
            time.sleep(2.5)
            r2 = wincap.rect_of(fh)
            on_sec = r2[0] >= secondary[0] - 30 and r2[0] < secondary[2] and abs(r2[0] - sec_cx) < 40
            alive = proc.poll() is None
            cap = wincap.capture(fh, os.path.join(shots, "float-on-secondary.png"))
            stats = wincap.capture_pixels(fh)
            step("float-to-secondary", on_sec and alive and cap,
                 "rect=%s alive=%s capture=%s ink=%.3f" % (r2, alive, bool(cap), (stats or {}).get("nonzero_frac", 0)))

            # maximize on secondary
            wincap.maximize(fh)
            time.sleep(2)
            zoomed = wincap.is_zoomed(fh)
            capz = wincap.capture(fh, os.path.join(shots, "float-maximized-secondary.png"))
            step("float-maximized", zoomed and proc.poll() is None, "zoomed=%s capture=%s" % (zoomed, bool(capz)))
            wincap.restore(fh)
            time.sleep(1.5)
            step("float-restored-back", not wincap.is_zoomed(fh) and proc.poll() is None,
                 "zoomed=%s" % wincap.is_zoomed(fh))

            # back to primary
            wincap.move_window(fh, 300, 200)
            time.sleep(2)
            r3 = wincap.rect_of(fh)
            on_prim = r3[0] >= primary[0] - 5 and r3[0] < primary[2] and abs(r3[0] - 300) < 40
            capp = wincap.capture(fh, os.path.join(shots, "float-back-primary.png"))
            step("float-back-primary", on_prim and proc.poll() is None and bool(capp), "rect=%s" % (r3,))

        # main window across displays + maximize
        mh = main_hwnd(proc.pid)
        if mh:
            wincap.move_window(mh, sec_cx, sec_cy)
            time.sleep(2.5)
            mr = wincap.rect_of(mh)
            on_sec = mr[0] >= secondary[0] - 30 and abs(mr[0] - sec_cx) < 40
            capm = wincap.capture(mh, os.path.join(shots, "main-on-secondary.png"))
            step("main-to-secondary", on_sec and proc.poll() is None and bool(capm), "rect=%s" % (mr,))
            wincap.maximize(mh)
            time.sleep(2)
            mz = wincap.is_zoomed(mh)
            wincap.capture(mh, os.path.join(shots, "main-maximized-secondary.png"))
            step("main-maximized", mz and proc.poll() is None, "zoomed=%s" % mz)
            wincap.restore(mh)
            time.sleep(1)
            wincap.move_window(mh, 100, 100)
            time.sleep(1.5)

        # redock both panels through inspect
        redocked = False
        if fw_key:
            try:
                insp.event({"type": "tap", "key": "float-dock-both", "window": fw_key})
                time.sleep(2.5)
            except Exception:
                pass
            ws = insp.call("windows", {}).get("windows", [])
            floats_left = [w for w in ws if (w.get("key") or "").startswith("float-")]
            redocked = not floats_left
            if not redocked:
                for k in ("float-redock-devices", "float-dock"):
                    try:
                        insp.event({"type": "tap", "key": k, "window": fw_key})
                        time.sleep(2)
                    except Exception:
                        pass
                ws = insp.call("windows", {}).get("windows", [])
                redocked = not [w for w in ws if (w.get("key") or "").startswith("float-")]
        step("redock", redocked, "redocked=%s" % redocked)
        time.sleep(1)
        keys_now = ml.keys(insp)
        step("panels-docked-visible", "bottom-tab-mixer" in keys_now or "bottom-tab-devices" in keys_now,
             "bottom-tab keys present=%s" % ("bottom-tab-mixer" in keys_now))

        native_close_main(proc.pid)
        t0 = time.time()
        while time.time() - t0 < 12:
            if proc.poll() is not None:
                break
            time.sleep(0.5)
        step("clean-quit", proc.poll() is not None, "exit=%s" % proc.poll())

        lp = os.path.join(profile, "RizzDAW-Rune", "layout.json")
        if os.path.exists(lp):
            d = json.load(open(lp))
            result["notes"].append("layout keys: %s" % sorted(d.keys()))
            pm = d.get("placement_main")
            pmix = d.get("placement_mixer")
            result["notes"].append("placement_main=%s placement_mixer=%s float_mixer=%s group=%s" % (
                json.dumps(pm)[:200] if pm else None,
                json.dumps(pmix)[:200] if pmix else None,
                d.get("float_mixer"), json.dumps(d.get("float_mixer_devices"))[:120]))
            step("layout-persisted", pm is not None, "placement_main present=%s" % (pm is not None))
            step("redock-persisted", d.get("float_mixer") is False, "float_mixer=%s" % d.get("float_mixer"))
    except Exception as e:
        step("sessionA-exception", False, repr(e)[:200])
    finally:
        try:
            ml.shutdown(proc, insp)
        except Exception:
            pass
    insp = None
    time.sleep(2.5)

    # ---------- session B: cold positional restart - verify clean redocked recall ----------
    env = dict(os.environ)
    env["LOCALAPPDATA"] = profile
    proc2 = subprocess.Popen([studio, projpath], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(9)
    wins = wincap.windows_for_pid(proc2.pid)
    titles = [t for _, t in wins]
    has_main = any("WW09" in t for t in titles)
    has_float = any("Mixer" in t for t in titles)
    mh2 = next((h for h, t in wins if "WW09" in t), None)
    cap2 = wincap.capture(mh2, os.path.join(shots, "restart-main.png")) if mh2 else None
    step("restart-opens-project", has_main and proc2.poll() is None, "titles=%s" % [clean(t)[:30] for t in titles])
    step("restart-no-floats", not has_float, "float titles present=%s" % has_float)
    step("restart-renders", bool(cap2), "capture=%s" % bool(cap2))
    try:
        native_close_main(proc2.pid)
        time.sleep(3)
    except Exception:
        pass
    if proc2.poll() is None:
        ml.shutdown(proc2, None)
    time.sleep(2)

    result["verdict"] = "PASS" if all(s["ok"] for s in result["steps"]) else "FAIL"
    out = os.path.join(here, "evidence", "ww09-displays.json")
    json.dump(result, open(out, "w"), indent=2)
    print("verdict:", result["verdict"], "->", out, flush=True)


if __name__ == "__main__":
    main()
