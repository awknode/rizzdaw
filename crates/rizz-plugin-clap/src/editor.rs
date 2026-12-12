//! Host-created top-level windows for plugin editors (R-PLUG-05).
//!
//! The window belongs to the UI (main) thread, whose message loop (eframe /
//! winit in the app) dispatches its messages. Closing it with the title-bar
//! button does **not** destroy it directly (that would pull the plugin's child
//! window away under it); instead the close request is recorded and
//! `ClapInstance::poll_main_thread` tears the editor down in the right order
//! (plugin `gui.destroy`, then the window).

#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
pub(crate) use x11::HostWindow;

/// A top-level editor window owned by the host.
#[cfg(not(target_os = "linux"))]
#[derive(Debug)]
pub(crate) struct HostWindow {
    hwnd: isize,
}

#[cfg(not(target_os = "linux"))]
impl HostWindow {
    /// Native handle (`HWND` as an integer).
    pub(crate) fn handle(&self) -> isize {
        self.hwnd
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use super::HostWindow;
    use std::sync::Once;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AdjustWindowRectEx, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
        DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetWindowLongPtrW, IDC_ARROW, IsWindow,
        LoadCursorW, MSG, PM_REMOVE, PeekMessageW, RegisterClassExW, SW_SHOW, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
        WM_CLOSE, WNDCLASSEXW, WS_CAPTION, WS_CLIPCHILDREN, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
        WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME,
    };

    const CLASS_NAME: &str = "RizzDawPluginEditorWindow";
    /// `GWLP_USERDATA` value meaning "the user asked to close the window".
    const CLOSE_REQUESTED: isize = 1;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_CLOSE {
            // SAFETY: `hwnd` is the live window this procedure was called for.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, CLOSE_REQUESTED) };
            return 0;
        }
        // SAFETY: forwarding the unmodified message to the default procedure.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn register_class() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            let name = wide(CLASS_NAME);
            // SAFETY: plain Win32 class registration with a valid, NUL-
            // terminated class name; `RegisterClassExW` copies the strings.
            unsafe {
                let wc = WNDCLASSEXW {
                    cbSize: u32::try_from(std::mem::size_of::<WNDCLASSEXW>()).unwrap_or(0),
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(wnd_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: GetModuleHandleW(std::ptr::null()),
                    hIcon: std::ptr::null_mut(),
                    hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                    // COLOR_WINDOW + 1
                    hbrBackground: 6 as _,
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: name.as_ptr(),
                    hIconSm: std::ptr::null_mut(),
                };
                RegisterClassExW(&wc);
            }
        });
    }

    fn style(resizable: bool) -> u32 {
        let base = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        if resizable {
            base | WS_THICKFRAME | WS_MAXIMIZEBOX
        } else {
            base
        }
    }

    /// Outer window size for a client area of `w` x `h`.
    fn outer_size(w: u32, h: u32, resizable: bool) -> (i32, i32) {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: i32::try_from(w).unwrap_or(640),
            bottom: i32::try_from(h).unwrap_or(480),
        };
        // SAFETY: `rect` is a valid, exclusively borrowed RECT.
        unsafe { AdjustWindowRectEx(&mut rect, style(resizable), 0, 0) };
        (rect.right - rect.left, rect.bottom - rect.top)
    }

    impl HostWindow {
        /// Creates a hidden top-level window with a client area of
        /// `width` x `height`.
        pub(crate) fn create(
            title: &str,
            width: u32,
            height: u32,
            resizable: bool,
        ) -> Option<Self> {
            register_class();
            let class = wide(CLASS_NAME);
            let title = wide(title);
            let (w, h) = outer_size(width, height, resizable);
            // SAFETY: the class was registered above; all strings are valid
            // NUL-terminated UTF-16 buffers alive for the call.
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    title.as_ptr(),
                    style(resizable),
                    CW_USEDEFAULT,
                    CW_USEDEFAULT,
                    w,
                    h,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    GetModuleHandleW(std::ptr::null()),
                    std::ptr::null(),
                )
            };
            (!hwnd.is_null()).then_some(Self {
                hwnd: hwnd as isize,
            })
        }

        /// Shows the window.
        pub(crate) fn show(&self) {
            // SAFETY: `self.hwnd` is a live window created by this module.
            unsafe { ShowWindow(self.hwnd as HWND, SW_SHOW) };
        }

        /// Resizes the client area.
        pub(crate) fn set_client_size(&self, width: u32, height: u32, resizable: bool) {
            let (w, h) = outer_size(width, height, resizable);
            // SAFETY: `self.hwnd` is a live window created by this module.
            unsafe {
                SetWindowPos(
                    self.hwnd as HWND,
                    std::ptr::null_mut(),
                    0,
                    0,
                    w,
                    h,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
        }

        /// Whether the user asked to close the window.
        pub(crate) fn close_requested(&self) -> bool {
            // SAFETY: reading the user data of a window owned by this module;
            // returns 0 for an invalid handle.
            unsafe { GetWindowLongPtrW(self.hwnd as HWND, GWLP_USERDATA) == CLOSE_REQUESTED }
        }
    }

    impl Drop for HostWindow {
        fn drop(&mut self) {
            // SAFETY: destroy our own window (and with it any remaining child
            // windows) on the thread that created it.
            unsafe {
                if IsWindow(self.hwnd as HWND) != 0 {
                    DestroyWindow(self.hwnd as HWND);
                }
            }
        }
    }

    /// Whether `hwnd` is still a window (tests).
    pub fn is_window(hwnd: isize) -> bool {
        // SAFETY: `IsWindow` accepts any value.
        unsafe { IsWindow(hwnd as HWND) != 0 }
    }

    /// Dispatches all pending messages of the calling thread. The app's own
    /// event loop does this; headless hosts and tests call it instead.
    pub fn pump_messages() {
        // SAFETY: standard non-blocking message loop on the calling thread;
        // `msg` is a valid, exclusively borrowed MSG.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    /// Posts a close request as if the user clicked the close button (tests).
    pub fn request_close(hwnd: isize) {
        use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;
        // SAFETY: posting a message to a window handle is always memory-safe.
        unsafe { PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0) };
    }
}

#[cfg(not(windows))]
mod imp {
    #[cfg(not(target_os = "linux"))]
    use super::HostWindow;

    #[cfg(not(target_os = "linux"))]
    impl HostWindow {
        pub(crate) fn create(_: &str, _: u32, _: u32, _: bool) -> Option<Self> {
            None
        }
        pub(crate) fn show(&self) {}
        pub(crate) fn set_client_size(&self, _: u32, _: u32, _: bool) {}
        pub(crate) fn close_requested(&self) -> bool {
            false
        }
    }

    /// Whether `hwnd` is still a window (always `false` off Windows).
    pub fn is_window(_hwnd: isize) -> bool {
        false
    }

    /// No-op off Windows.
    pub fn pump_messages() {}

    /// No-op off Windows.
    pub fn request_close(_hwnd: isize) {}
}

pub use imp::{is_window, pump_messages, request_close};
