"""Native probes for bench.py (64-bit CPython on Windows)."""

import ctypes as c
from ctypes import wintypes as w


class MemoryCounters(c.Structure):
    # PROCESS_MEMORY_COUNTERS: two DWORDs followed by eight SIZE_Ts.
    _fields_ = [
        ("cb", w.DWORD), ("faults", w.DWORD),
        ("peak", c.c_size_t), ("working_set", c.c_size_t),
        ("quota_and_pagefile", c.c_size_t * 6),
    ]


user = c.WinDLL("user32", use_last_error=True)
kernel = c.WinDLL("kernel32", use_last_error=True)
WindowProc = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
user.EnumWindows.argtypes = [WindowProc, w.LPARAM]
user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
user.GetWindow.argtypes = [w.HWND, w.UINT]
user.GetWindow.restype = w.HWND
user.IsWindowVisible.argtypes = [w.HWND]
user.IsIconic.argtypes = [w.HWND]
user.GetClientRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
user.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
kernel.GetProcessTimes.argtypes = [w.HANDLE] + [c.POINTER(c.c_uint64)] * 4
kernel.K32GetProcessMemoryInfo.argtypes = [w.HANDLE, c.POINTER(MemoryCounters), w.DWORD]


def belongs_to(hwnd, pid):
    owner = w.DWORD()
    user.GetWindowThreadProcessId(hwnd, c.byref(owner))
    return owner.value == pid


def visible(hwnd, pid):
    rect = w.RECT()
    return (belongs_to(hwnd, pid) and user.IsWindowVisible(hwnd)
            and not user.IsIconic(hwnd) and not user.GetWindow(hwnd, 4)  # GW_OWNER
            and user.GetClientRect(hwnd, c.byref(rect))
            and rect.right > 0 and rect.bottom > 0)


def find_window(pid):
    found = None

    @WindowProc
    def visit(hwnd, _):
        nonlocal found
        if visible(hwnd, pid):
            found = hwnd
            return False
        return True

    if not user.EnumWindows(visit, 0) and found is None:
        raise c.WinError(c.get_last_error())
    return found


def counters(child):
    # CPython keeps CreateProcess's handle open for the Popen object's lifetime.
    # Never reopen a process by PID or look one up by image name.
    mem = MemoryCounters()
    mem.cb = c.sizeof(mem)
    created, exited, system, user_time = [c.c_uint64() for _ in range(4)]
    if not kernel.GetProcessTimes(child._handle, c.byref(created), c.byref(exited),
                                  c.byref(system), c.byref(user_time)):
        raise c.WinError(c.get_last_error())
    if not kernel.K32GetProcessMemoryInfo(child._handle, c.byref(mem), mem.cb):
        raise c.WinError(c.get_last_error())
    return system.value + user_time.value, mem.working_set


def request_close(child, hwnd):
    if child.poll() is not None or not belongs_to(hwnd, child.pid):
        raise RuntimeError("child or original window disappeared before close")
    if not user.PostMessageW(hwnd, 0x0010, 0, 0):  # WM_CLOSE
        raise c.WinError(c.get_last_error())
