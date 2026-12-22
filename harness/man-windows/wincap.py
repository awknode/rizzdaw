"""wincap.py - OS-level window management + occlusion-proof capture helpers.

PrintWindow(PW_RENDERFULLCONTENT) captures a window's content even when
covered by unrelated foreground windows; SetWindowPos/ShowWindow are window
management, not input injection, and deliver genuine WM_MOVE/WM_SIZE/
WM_DPICHANGED to the target application.
"""
import ctypes, ctypes.wintypes as wt
from PIL import Image

user32 = ctypes.windll.user32
gdi32 = ctypes.windll.gdi32
try:
    user32.SetProcessDpiAwarenessContext(ctypes.c_size_t(-4))
except Exception:
    pass


class RECT(ctypes.Structure):
    _fields_ = [("left", ctypes.c_long), ("top", ctypes.c_long),
                ("right", ctypes.c_long), ("bottom", ctypes.c_long)]


def windows_for_pid(pid):
    """[(hwnd, title)] visible top-level windows owned by pid."""
    WNDENUMPROC = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
    out = []
    def cb(hwnd, lp):
        p = wt.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(p))
        if p.value == pid and user32.IsWindowVisible(hwnd):
            buf = ctypes.create_unicode_buffer(256)
            user32.GetWindowTextW(hwnd, buf, 256)
            if buf.value:
                out.append((hwnd, buf.value))
        return True
    user32.EnumWindows(WNDENUMPROC(cb), 0)
    return out


def rect_of(hwnd):
    r = RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(r))
    return (r.left, r.top, r.right, r.bottom)


def move_window(hwnd, x, y, w=None, h=None):
    flags = 0x0040  # SWP_SHOWWINDOW
    if w is None or h is None:
        flags |= 0x0001  # SWP_NOSIZE
        w = h = 0
    return bool(user32.SetWindowPos(hwnd, 0, x, y, w, h, flags))


def maximize(hwnd):
    user32.ShowWindow(hwnd, 3)  # SW_MAXIMIZE


def restore(hwnd):
    user32.ShowWindow(hwnd, 9)  # SW_RESTORE


def is_zoomed(hwnd):
    return bool(user32.IsZoomed(hwnd))


def capture(hwnd, path):
    """Occlusion-proof capture of hwnd content to path. Returns (w,h) or None."""
    r = RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(r))
    w, h = r.right - r.left, r.bottom - r.top
    if w <= 0 or h <= 0:
        return None
    hdc_screen = user32.GetDC(0)
    hdc_mem = gdi32.CreateCompatibleDC(hdc_screen)
    hbmp = gdi32.CreateCompatibleBitmap(hdc_screen, w, h)
    gdi32.SelectObject(hdc_mem, hbmp)
    ok = user32.PrintWindow(hwnd, hdc_mem, 2)
    if not ok:
        gdi32.DeleteObject(hbmp)
        gdi32.DeleteDC(hdc_mem)
        user32.ReleaseDC(0, hdc_screen)
        return None
    class BMI(ctypes.Structure):
        _fields_ = [("biSize", ctypes.c_ulong), ("biWidth", ctypes.c_long), ("biHeight", ctypes.c_long),
                    ("biPlanes", ctypes.c_ushort), ("biBitCount", ctypes.c_ushort), ("biCompression", ctypes.c_ulong),
                    ("biSizeImage", ctypes.c_ulong), ("biXPelsPerMeter", ctypes.c_long), ("biYPelsPerMeter", ctypes.c_long),
                    ("biClrUsed", ctypes.c_ulong), ("biClrImportant", ctypes.c_ulong)]
    bmi = BMI()
    bmi.biSize = ctypes.sizeof(BMI)
    bmi.biWidth = w
    bmi.biHeight = -h
    bmi.biPlanes = 1
    bmi.biBitCount = 32
    buf = ctypes.create_string_buffer(w * h * 4)
    got = gdi32.GetDIBits(hdc_mem, hbmp, 0, h, buf, ctypes.byref(bmi), 0)
    gdi32.DeleteObject(hbmp)
    gdi32.DeleteDC(hdc_mem)
    user32.ReleaseDC(0, hdc_screen)
    if not got:
        return None
    img = Image.frombuffer("RGBA", (w, h), buf, "raw", "BGRA", 0, 1)
    img.convert("RGB").save(path)
    return (w, h)


def capture_pixels(hwnd):
    """In-memory pixel statistics for liveness/change oracles."""
    import tempfile, os
    fd, tmp = tempfile.mkstemp(suffix=".png")
    os.close(fd)
    try:
        res = capture(hwnd, tmp)
        if not res:
            return None
        img = Image.open(tmp).convert("L")
        h = img.histogram()
        total = sum(h)
        nonzero = total - h[0]
        mean = sum(i * c for i, c in enumerate(h)) / max(total, 1)
        return {"size": res, "nonzero_frac": nonzero / max(total, 1), "mean": mean}
    finally:
        try:
            os.unlink(tmp)
        except Exception:
            pass


def monitors():
    """[(left,top,right,bottom)] of all display monitors."""
    MONENUMPROC = ctypes.WINFUNCTYPE(wt.BOOL, wt.HMONITOR, wt.HDC, ctypes.POINTER(RECT), wt.LPARAM)
    out = []
    def cb(mon, dc, rect, lp):
        r = rect.contents
        out.append((r.left, r.top, r.right, r.bottom))
        return True
    user32.EnumDisplayMonitors(0, 0, MONENUMPROC(cb), 0)
    return out
