# passive detector: watches a no-flag studio instance for the click-through
# restore. ctypes-native enum (no powershell Add-Type collisions).
import ctypes, sys, time
from ctypes import wintypes

pid = int(sys.argv[1])
user32 = ctypes.windll.user32
WNDENUMPROC = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)

def titles_for(pid):
    out = []
    def cb(hwnd, lp):
        p = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(p))
        if p.value == pid and user32.IsWindowVisible(hwnd):
            n = user32.GetWindowTextLengthW(hwnd)
            if n > 0:
                buf = ctypes.create_unicode_buffer(n + 1)
                user32.GetWindowTextW(hwnd, buf, n + 1)
                out.append(buf.value)
        return True
    user32.EnumWindows(WNDENUMPROC(cb), 0)
    return out

def alive(pid):
    r = ctypes.windll.kernel32.OpenProcess(0x1000, False, pid)  # QUERY_LIMITED_INFORMATION
    if not r:
        return False
    ctypes.windll.kernel32.CloseHandle(r)
    return True

deadline = time.time() + 6 * 3600  # 6h window - Kyle clicks when he clicks
last = None
opened = False
while time.time() < deadline:
    if not alive(pid):
        print(time.strftime("%H:%M:%S"), "process exited before click-through", flush=True)
        break
    try:
        vis = titles_for(pid)
    except Exception as e:
        vis = []
    if vis != last:
        print(time.strftime("%H:%M:%S"), "state:", [t.encode("ascii", "replace").decode("ascii")[:60] for t in vis], flush=True)
        last = vis
    if any("WW08" in t for t in vis):
        opened = True
    if opened and any("Mixer" in t for t in vis):
        print("RESTORED-THROUGH-WELCOME", flush=True)
        open(r"C:\Users\kyle\scratch\man-wt\harness\man-windows\evidence\ww08-welcome-restore.txt", "w").write(
            "real-input click-through: project opened through Welcome recents, joined mixer float restored. state=%r\n" % vis)
        break
    time.sleep(2)
print("detector exit", flush=True)
