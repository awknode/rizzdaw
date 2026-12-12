//! A private Xlib connection per host-owned top level. Never consume winit's
//! or the plugin's events. Only the UI thread owns the connection and window.

#![allow(unsafe_code)]

use std::ffi::{CString, c_char, c_int, c_long, c_ulong, c_void};

type Display = *mut c_void;
type Xid = c_ulong;

// Xlib's XEvent union has 24 longs of storage. Only read the ClientMessage
// member after checking the event tag and 32-bit data format (ICCCM §4.2.8).
#[repr(C)]
union Event {
    pad: [c_long; 24],
    kind: c_int,
    client: ClientMessage,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ClientMessage {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Display,
    window: Xid,
    message_type: Xid,
    format: c_int,
    data: [c_long; 5],
}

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
    fn XChangeProperty(
        d: Display,
        w: Xid,
        property: Xid,
        ty: Xid,
        format: c_int,
        mode: c_int,
        bytes: *const u8,
        len: c_int,
    ) -> c_int;
    fn XMapWindow(d: Display, w: Xid) -> c_int;
    fn XResizeWindow(d: Display, w: Xid, width: u32, height: u32) -> c_int;
    fn XSync(d: Display, discard: c_int) -> c_int;
    fn XFlush(d: Display) -> c_int;
    fn XPending(d: Display) -> c_int;
    fn XNextEvent(d: Display, e: *mut Event) -> c_int;
}

pub(crate) struct HostWindow {
    display: Display,
    window: Xid,
    protocols: Xid,
    delete: Xid,
}

fn valid_size(width: u32, height: u32) -> bool {
    // X dimensions are nonzero CARD16s. Never issue invalid requests for
    // arbitrary plugin-supplied sizes (the default X error handler exits).
    [width, height]
        .into_iter()
        .all(|v| (1..=65535).contains(&v))
}

impl HostWindow {
    pub(crate) fn create(title: &str, width: u32, height: u32, _resizable: bool) -> Option<Self> {
        if !valid_size(width, height) || title.len() > 65535 {
            return None;
        }
        let title = CString::new(title.replace('\0', " ")).ok()?;
        // SAFETY: null selects DISPLAY. The resulting private connection is
        // valid until Drop; strings and the single protocol atom live through
        // their calls. Create under this display's root, never a foreign XID.
        unsafe {
            let d = XOpenDisplay(std::ptr::null());
            if d.is_null() {
                return None;
            }
            let window =
                XCreateSimpleWindow(d, XDefaultRootWindow(d), 0, 0, width, height, 0, 0, 0);
            let mut owner = Self {
                display: d,
                window,
                protocols: XInternAtom(d, c"WM_PROTOCOLS".as_ptr(), 0),
                delete: XInternAtom(d, c"WM_DELETE_WINDOW".as_ptr(), 0),
            };
            if window == 0 || XSetWMProtocols(d, window, &mut owner.delete, 1) == 0 {
                return None;
            }
            XStoreName(d, window, title.as_ptr());
            XChangeProperty(
                d,
                window,
                XInternAtom(d, c"_NET_WM_NAME".as_ptr(), 0),
                XInternAtom(d, c"UTF8_STRING".as_ptr(), 0),
                8,
                0,
                title.as_bytes().as_ptr(),
                title.as_bytes().len() as c_int,
            );
            // The plugin will use a different connection in set_parent.
            XSync(d, 0);
            Some(owner)
        }
    }

    pub(crate) fn handle(&self) -> isize {
        self.window as isize
    }

    pub(crate) fn show(&self) {
        // SAFETY: our live window and connection.
        unsafe {
            XMapWindow(self.display, self.window);
            XFlush(self.display);
        }
    }

    pub(crate) fn set_client_size(&self, width: u32, height: u32, _resizable: bool) {
        if valid_size(width, height) {
            // SAFETY: our live window, with dimensions checked above.
            unsafe {
                XResizeWindow(self.display, self.window, width, height);
                XFlush(self.display);
            }
        }
    }

    pub(crate) fn close_requested(&self) -> bool {
        // SAFETY: only this thread reads this queue. Consume only already
        // pending events into full-sized storage; check tag before contents.
        unsafe {
            for _ in 0..XPending(self.display) {
                let mut e = Event { pad: [0; 24] };
                XNextEvent(self.display, &mut e);
                if e.kind == 33
                    && e.client.window == self.window
                    && e.client.message_type == self.protocols
                    && e.client.format == 32
                    && e.client.data[0] as Xid == self.delete
                {
                    return true;
                }
            }
        }
        false
    }
}

impl Drop for HostWindow {
    fn drop(&mut self) {
        // SAFETY: sole owner; closing this connection releases the window
        // after the plugin has destroyed its GUI, including on open failure.
        unsafe { XCloseDisplay(self.display) };
    }
}
