//! A single colored test window, either top-level or a child of the supplied
//! parent. This connection belongs exclusively to the plugin's main thread.

#![allow(unsafe_code)]

use std::ffi::{CString, c_char, c_int, c_long, c_ulong, c_void};

use clack_plugin::prelude::PluginError;

use super::EDITOR_SIZE;

type Display = *mut c_void;
type Xid = c_ulong;

#[link(name = "X11")]
unsafe extern "C" {
    fn XOpenDisplay(name: *const c_char) -> Display;
    fn XCloseDisplay(d: Display) -> c_int;
    fn XDefaultRootWindow(d: Display) -> Xid;
    fn XCreateSimpleWindow(
        d: Display,
        parent: Xid,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        border_width: u32,
        border: c_ulong,
        background: c_ulong,
    ) -> Xid;
    fn XStoreName(d: Display, w: Xid, name: *const c_char) -> c_int;
    fn XInternAtom(d: Display, name: *const c_char, only_if_exists: c_int) -> Xid;
    fn XSetWMProtocols(d: Display, w: Xid, protocols: *mut Xid, count: c_int) -> c_int;
    fn XMapWindow(d: Display, w: Xid) -> c_int;
    fn XUnmapWindow(d: Display, w: Xid) -> c_int;
    fn XSync(d: Display, discard: c_int) -> c_int;
    fn XCheckTypedWindowEvent(d: Display, w: Xid, event_type: c_int, event: *mut Event) -> c_int;
    fn XSendEvent(d: Display, w: Xid, propagate: c_int, mask: c_long, event: *mut Event) -> c_int;
}

#[repr(C)]
union Event {
    pad: [c_long; 24],
    message: Message,
}

/// The harness stands in for a desktop session, keeping Xvfb from resetting
/// when the last editor closes. Only used by the host integration test.
pub struct TestDisplay(Display);

impl TestDisplay {
    /// Connects to the display specified by DISPLAY.
    pub fn open() -> Option<Self> {
        // SAFETY: null requests the default display. Drop closes it once.
        let display = unsafe { XOpenDisplay(std::ptr::null()) };
        (!display.is_null()).then(|| Self(display))
    }

    /// Simulate the WM close button on a live test window.
    pub fn request_close(&self, id: Xid) {
        // SAFETY: the display is private to this test. Use full XEvent storage
        // and the ICCCM WM_DELETE_WINDOW message for the test's live window.
        unsafe {
            let d = self.0;
            let mut event = Event { pad: [0; 24] };
            event.message = Message {
                kind: 33,
                serial: 0,
                send_event: 1,
                display: d,
                window: id,
                message_type: XInternAtom(d, c"WM_PROTOCOLS".as_ptr(), 0),
                format: 32,
                data: [
                    XInternAtom(d, c"WM_DELETE_WINDOW".as_ptr(), 0) as c_long,
                    0,
                    0,
                    0,
                    0,
                ],
            };
            let sent = XSendEvent(d, id, 0, 0, &mut event);
            XSync(d, 0);
            assert_ne!(sent, 0);
        }
    }
}

impl Drop for TestDisplay {
    fn drop(&mut self) {
        // SAFETY: our private non-null connection.
        unsafe { XCloseDisplay(self.0) };
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
struct Message {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Display,
    window: Xid,
    message_type: Xid,
    format: c_int,
    data: [c_long; 5],
}

pub(super) struct Window {
    display: Display,
    id: Xid,
    protocols: Xid,
    delete: Xid,
}

impl Window {
    pub(super) fn create(parent: Option<Xid>) -> Result<Self, PluginError> {
        // SAFETY: null selects DISPLAY. The host guarantees that the parent
        // stays alive until gui.destroy. Protocol storage is live for the call.
        unsafe {
            let d = XOpenDisplay(std::ptr::null());
            if d.is_null() {
                return Err(PluginError::Message("no X display"));
            }
            let root = parent.unwrap_or_else(|| XDefaultRootWindow(d));
            let id = XCreateSimpleWindow(
                d,
                root,
                0,
                0,
                EDITOR_SIZE.width,
                EDITOR_SIZE.height,
                0,
                0,
                0x336699,
            );
            let mut window = Self {
                display: d,
                id,
                protocols: XInternAtom(d, c"WM_PROTOCOLS".as_ptr(), 0),
                delete: XInternAtom(d, c"WM_DELETE_WINDOW".as_ptr(), 0),
            };
            if parent.is_none() {
                XSetWMProtocols(d, id, &mut window.delete, 1);
            }
            window.title("RizzDAW test child");
            Ok(window)
        }
    }

    pub(super) fn title(&self, title: &str) {
        if let Ok(s) = CString::new(title) {
            // SAFETY: live window and valid NUL-terminated name.
            unsafe { XStoreName(self.display, self.id, s.as_ptr()) };
        }
    }

    pub(super) fn show(&self) {
        // SAFETY: this window remains valid for the GUI lifetime.
        unsafe {
            XMapWindow(self.display, self.id);
            XSync(self.display, 0);
        }
    }

    pub(super) fn hide(&self) {
        // SAFETY: as for show.
        unsafe {
            XUnmapWindow(self.display, self.id);
            XSync(self.display, 0);
        }
    }

    pub(super) fn close_requested(&self) -> bool {
        let mut event = Event { pad: [0; 24] };
        // SAFETY: XEvent-sized storage; read only a returned ClientMessage.
        unsafe {
            XCheckTypedWindowEvent(self.display, self.id, 33, &mut event) != 0
                && event.message.message_type == self.protocols
                && event.message.format == 32
                && event.message.data[0] as Xid == self.delete
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: this is the only owner; closing also destroys the window.
        unsafe { XCloseDisplay(self.display) };
    }
}
