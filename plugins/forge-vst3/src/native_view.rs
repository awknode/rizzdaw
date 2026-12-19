//! Minimal native editor shell used to validate VST3 attachment and lifetime.
//! The shared visual editor remains Interface-owned; this shell is only a
//! native child surface with minimal platform-specific placeholder identification.

/// Platform-native paint primitives in physical pixels. Logical-to-physical
/// conversion and visual semantics remain above this backend; these commands
/// only map shared geometry onto native windowing primitives.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PaintCommand {
    FillRect {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        color: u32,
    },
    Line {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        width: u32,
        color: u32,
    },
    FillArc {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        start: i32,
        extent: i32,
        color: u32,
    },
    Text {
        x: i32,
        y: i32,
        text: String,
        color: u32,
    },
}

/// Native pointer/exposure events polled through the host-provided VST3 run
/// loop. Keyboard input remains host-mediated through `IPlugView`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum NativeInputEvent {
    Expose,
    ButtonPress {
        x: i32,
        y: i32,
        button: u32,
        state: u32,
    },
    ButtonRelease {
        x: i32,
        y: i32,
        button: u32,
        state: u32,
    },
    Motion {
        x: i32,
        y: i32,
        state: u32,
    },
}

#[cfg(target_os = "macos")]
pub(crate) use macos::NativeWindow;
#[cfg(windows)]
pub(crate) use windows::NativeWindow;
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) use x11::NativeWindow;

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::Foundation::HWND;
    #[cfg(test)]
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, IsWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER,
        SetWindowPos, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_VISIBLE,
    };
    #[cfg(test)]
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetParent, GetWindowRect, WS_OVERLAPPEDWINDOW,
    };

    const SS_CENTER: u32 = 1;
    const SS_CENTERIMAGE: u32 = 512;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub(crate) struct NativeWindow {
        hwnd: HWND,
    }

    impl NativeWindow {
        fn create(parent: HWND, width: u32, height: u32, style: u32) -> Option<Self> {
            // Use the system STATIC class rather than registering a custom class
            // whose window procedure would become invalid if the plugin module
            // were unloaded while the class remained registered.
            let static_class = wide("STATIC");
            let text = wide("Forge");
            let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    static_class.as_ptr(),
                    text.as_ptr(),
                    style,
                    0,
                    0,
                    i32::try_from(width).ok()?,
                    i32::try_from(height).ok()?,
                    parent,
                    std::ptr::null_mut(),
                    instance,
                    std::ptr::null(),
                )
            };
            (!hwnd.is_null()).then_some(Self { hwnd })
        }

        pub(crate) fn runtime_available() -> bool {
            true
        }

        pub(crate) fn create_child(
            parent: *mut std::ffi::c_void,
            width: u32,
            height: u32,
        ) -> Option<Self> {
            if parent.is_null() || width == 0 || height == 0 {
                return None;
            }
            Self::create(
                parent as HWND,
                width,
                height,
                WS_CHILD
                    | WS_VISIBLE
                    | WS_CLIPSIBLINGS
                    | WS_CLIPCHILDREN
                    | SS_CENTER
                    | SS_CENTERIMAGE,
            )
        }

        #[cfg(test)]
        pub(crate) fn create_test_parent(width: u32, height: u32) -> Option<Self> {
            Self::create(
                std::ptr::null_mut(),
                width,
                height,
                WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN,
            )
        }

        #[cfg(test)]
        pub(crate) fn handle(&self) -> usize {
            self.hwnd as usize
        }

        #[cfg(test)]
        pub(crate) fn child_size(&self, child: usize) -> Option<(u32, u32)> {
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            unsafe {
                (GetWindowRect(child as HWND, &mut rect) != 0).then_some((
                    u32::try_from(rect.right - rect.left).ok()?,
                    u32::try_from(rect.bottom - rect.top).ok()?,
                ))
            }
        }

        #[cfg(test)]
        pub(crate) fn has_child(&self, child: usize) -> bool {
            unsafe { IsWindow(child as HWND) != 0 && GetParent(child as HWND) == self.hwnd }
        }

        pub(crate) fn paint(&self, _: &[super::PaintCommand]) {
            // The first visible-control checkpoint is validated in the available
            // Linux host. Windows still receives a native child surface and
            // placeholder identification; native Windows painting is a later
            // platform backend task rather than a Linux evidence blocker.
        }

        pub(crate) fn grab_pointer(&self) -> bool {
            false
        }

        pub(crate) fn ungrab_pointer(&self) {}

        pub(crate) fn poll_events(&self) -> Vec<super::NativeInputEvent> {
            Vec::new()
        }

        pub(crate) fn event_fd(&self) -> Option<i32> {
            None
        }

        pub(crate) fn resize(&self, width: u32, height: u32) {
            let Ok(width) = i32::try_from(width) else {
                return;
            };
            let Ok(height) = i32::try_from(height) else {
                return;
            };
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    width,
                    height,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    impl Drop for NativeWindow {
        fn drop(&mut self) {
            unsafe {
                if IsWindow(self.hwnd) != 0 {
                    DestroyWindow(self.hwnd);
                }
            }
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
#[allow(unsafe_code)]
mod x11 {
    use libloading::Library;
    #[cfg(test)]
    use std::cell::RefCell;
    use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void};
    use std::sync::{Mutex, MutexGuard, OnceLock};

    type Display = *mut c_void;
    type Xid = c_ulong;
    type XOpenDisplay = unsafe extern "C" fn(*const c_char) -> Display;
    type XCloseDisplay = unsafe extern "C" fn(Display) -> c_int;
    type XDefaultRootWindow = unsafe extern "C" fn(Display) -> Xid;
    type XCreateSimpleWindow =
        unsafe extern "C" fn(Display, Xid, c_int, c_int, u32, u32, u32, c_ulong, c_ulong) -> Xid;
    type XMapWindow = unsafe extern "C" fn(Display, Xid) -> c_int;
    type XResizeWindow = unsafe extern "C" fn(Display, Xid, u32, u32) -> c_int;
    type XSync = unsafe extern "C" fn(Display, c_int) -> c_int;
    type XFlush = unsafe extern "C" fn(Display) -> c_int;
    type XInternAtom = unsafe extern "C" fn(Display, *const c_char, c_int) -> Xid;
    type XConnectionNumber = unsafe extern "C" fn(Display) -> c_int;
    type XSelectInput = unsafe extern "C" fn(Display, Xid, isize) -> c_int;
    type XPending = unsafe extern "C" fn(Display) -> c_int;
    type XNextEvent = unsafe extern "C" fn(Display, *mut XEvent) -> c_int;
    type XGrabPointer =
        unsafe extern "C" fn(Display, Xid, c_int, c_uint, c_int, c_int, Xid, Xid, c_ulong) -> c_int;
    type XUngrabPointer = unsafe extern "C" fn(Display, c_ulong) -> c_int;
    type GC = *mut c_void;
    type XCreateGC = unsafe extern "C" fn(Display, Xid, c_ulong, *mut c_void) -> GC;
    type XFreeGC = unsafe extern "C" fn(Display, GC) -> c_int;
    type XSetForeground = unsafe extern "C" fn(Display, GC, c_ulong) -> c_int;
    type XSetLineAttributes =
        unsafe extern "C" fn(Display, GC, c_uint, c_int, c_int, c_int) -> c_int;
    type XFillRectangle =
        unsafe extern "C" fn(Display, Xid, GC, c_int, c_int, c_uint, c_uint) -> c_int;
    type XDrawLine = unsafe extern "C" fn(Display, Xid, GC, c_int, c_int, c_int, c_int) -> c_int;
    type XFillArc =
        unsafe extern "C" fn(Display, Xid, GC, c_int, c_int, c_uint, c_uint, c_int, c_int) -> c_int;
    type XDrawString =
        unsafe extern "C" fn(Display, Xid, GC, c_int, c_int, *const c_char, c_int) -> c_int;
    type XChangeProperty =
        unsafe extern "C" fn(Display, Xid, Xid, Xid, c_int, c_int, *const u8, c_int) -> c_int;
    #[cfg(test)]
    type XGetWindowProperty = unsafe extern "C" fn(
        Display,
        Xid,
        Xid,
        isize,
        isize,
        c_int,
        Xid,
        *mut Xid,
        *mut c_int,
        *mut c_ulong,
        *mut c_ulong,
        *mut *mut u8,
    ) -> c_int;
    #[cfg(test)]
    type XQueryTree =
        unsafe extern "C" fn(Display, Xid, *mut Xid, *mut Xid, *mut *mut Xid, *mut u32) -> c_int;
    #[cfg(test)]
    type XErrorHandler = unsafe extern "C" fn(Display, *mut c_void) -> c_int;
    #[cfg(test)]
    type XSetErrorHandler = unsafe extern "C" fn(Option<XErrorHandler>) -> Option<XErrorHandler>;
    #[cfg(test)]
    type XFree = unsafe extern "C" fn(*mut c_void) -> c_int;
    #[cfg(test)]
    type XGetGeometry = unsafe extern "C" fn(
        Display,
        Xid,
        *mut Xid,
        *mut c_int,
        *mut c_int,
        *mut u32,
        *mut u32,
        *mut u32,
        *mut u32,
    ) -> c_int;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct XButtonEvent {
        type_: c_int,
        serial: c_ulong,
        send_event: c_int,
        display: Display,
        window: Xid,
        root: Xid,
        subwindow: Xid,
        time: c_ulong,
        x: c_int,
        y: c_int,
        x_root: c_int,
        y_root: c_int,
        state: c_uint,
        button: c_uint,
        same_screen: c_int,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct XMotionEvent {
        type_: c_int,
        serial: c_ulong,
        send_event: c_int,
        display: Display,
        window: Xid,
        root: Xid,
        subwindow: Xid,
        time: c_ulong,
        x: c_int,
        y: c_int,
        x_root: c_int,
        y_root: c_int,
        state: c_uint,
        is_hint: c_char,
        same_screen: c_int,
    }

    #[repr(C)]
    union XEvent {
        type_: c_int,
        button: XButtonEvent,
        motion: XMotionEvent,
        pad: [c_ulong; 24],
    }

    const BUTTON_PRESS: c_int = 4;
    const BUTTON_RELEASE: c_int = 5;
    const MOTION_NOTIFY: c_int = 6;
    const EXPOSE: c_int = 12;
    const EXPOSURE_MASK: isize = 1 << 15;
    const BUTTON_PRESS_MASK: isize = 1 << 2;
    const BUTTON_RELEASE_MASK: isize = 1 << 3;
    const POINTER_MOTION_MASK: isize = 1 << 6;
    const BUTTON_MOTION_MASK: isize = 1 << 8;
    const LINE_SOLID: c_int = 0;
    const CAP_ROUND: c_int = 2;
    const JOIN_ROUND: c_int = 0;
    const GRAB_MODE_ASYNC: c_int = 1;
    const GRAB_SUCCESS: c_int = 0;
    const CURRENT_TIME: c_ulong = 0;

    struct Xlib {
        // Keep the library loaded for the process lifetime; the copied symbols
        // remain owned by this handle.
        _library: Library,
        #[cfg(test)]
        query_tree: XQueryTree,
        #[cfg(test)]
        set_error_handler: XSetErrorHandler,
        #[cfg(test)]
        free: XFree,
        #[cfg(test)]
        get_geometry: XGetGeometry,
        open_display: XOpenDisplay,
        close_display: XCloseDisplay,
        #[allow(dead_code)]
        // Test-parent creation uses this; production embedding receives a parent.
        default_root_window: XDefaultRootWindow,
        create_simple_window: XCreateSimpleWindow,
        map_window: XMapWindow,
        resize_window: XResizeWindow,
        sync: XSync,
        flush: XFlush,
        intern_atom: XInternAtom,
        connection_number: XConnectionNumber,
        select_input: XSelectInput,
        pending: XPending,
        next_event: XNextEvent,
        grab_pointer: XGrabPointer,
        ungrab_pointer: XUngrabPointer,
        create_gc: XCreateGC,
        free_gc: XFreeGC,
        set_foreground: XSetForeground,
        set_line_attributes: XSetLineAttributes,
        fill_rectangle: XFillRectangle,
        draw_line: XDrawLine,
        fill_arc: XFillArc,
        draw_string: XDrawString,
        change_property: XChangeProperty,
        #[cfg(test)]
        get_window_property: XGetWindowProperty,
    }

    unsafe fn load_xlib() -> Option<Xlib> {
        let library = unsafe { Library::new("libX11.so.6") }
            .or_else(|_| unsafe { Library::new("libX11.so") })
            .ok()?;
        unsafe {
            Some(Xlib {
                open_display: *library.get::<XOpenDisplay>(b"XOpenDisplay\0").ok()?,
                close_display: *library.get::<XCloseDisplay>(b"XCloseDisplay\0").ok()?,
                default_root_window: *library
                    .get::<XDefaultRootWindow>(b"XDefaultRootWindow\0")
                    .ok()?,
                create_simple_window: *library
                    .get::<XCreateSimpleWindow>(b"XCreateSimpleWindow\0")
                    .ok()?,
                map_window: *library.get::<XMapWindow>(b"XMapWindow\0").ok()?,
                resize_window: *library.get::<XResizeWindow>(b"XResizeWindow\0").ok()?,
                sync: *library.get::<XSync>(b"XSync\0").ok()?,
                flush: *library.get::<XFlush>(b"XFlush\0").ok()?,
                intern_atom: *library.get::<XInternAtom>(b"XInternAtom\0").ok()?,
                connection_number: *library
                    .get::<XConnectionNumber>(b"XConnectionNumber\0")
                    .ok()?,
                select_input: *library.get::<XSelectInput>(b"XSelectInput\0").ok()?,
                pending: *library.get::<XPending>(b"XPending\0").ok()?,
                next_event: *library.get::<XNextEvent>(b"XNextEvent\0").ok()?,
                grab_pointer: *library.get::<XGrabPointer>(b"XGrabPointer\0").ok()?,
                ungrab_pointer: *library.get::<XUngrabPointer>(b"XUngrabPointer\0").ok()?,
                create_gc: *library.get::<XCreateGC>(b"XCreateGC\0").ok()?,
                free_gc: *library.get::<XFreeGC>(b"XFreeGC\0").ok()?,
                set_foreground: *library.get::<XSetForeground>(b"XSetForeground\0").ok()?,
                set_line_attributes: *library
                    .get::<XSetLineAttributes>(b"XSetLineAttributes\0")
                    .ok()?,
                fill_rectangle: *library.get::<XFillRectangle>(b"XFillRectangle\0").ok()?,
                draw_line: *library.get::<XDrawLine>(b"XDrawLine\0").ok()?,
                fill_arc: *library.get::<XFillArc>(b"XFillArc\0").ok()?,
                draw_string: *library.get::<XDrawString>(b"XDrawString\0").ok()?,
                change_property: *library.get::<XChangeProperty>(b"XChangeProperty\0").ok()?,
                #[cfg(test)]
                get_window_property: *library
                    .get::<XGetWindowProperty>(b"XGetWindowProperty\0")
                    .ok()?,
                #[cfg(test)]
                query_tree: *library.get::<XQueryTree>(b"XQueryTree\0").ok()?,
                #[cfg(test)]
                set_error_handler: *library
                    .get::<XSetErrorHandler>(b"XSetErrorHandler\0")
                    .ok()?,
                #[cfg(test)]
                free: *library.get::<XFree>(b"XFree\0").ok()?,
                #[cfg(test)]
                get_geometry: *library.get::<XGetGeometry>(b"XGetGeometry\0").ok()?,
                _library: library,
            })
        }
    }

    fn xlib() -> Option<&'static Xlib> {
        static XLIB: OnceLock<Option<Xlib>> = OnceLock::new();
        XLIB.get_or_init(|| unsafe { load_xlib() }).as_ref()
    }

    fn x11_serial() -> MutexGuard<'static, ()> {
        static X11_SERIAL: Mutex<()> = Mutex::new(());
        X11_SERIAL.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn valid_size(width: u32, height: u32) -> bool {
        [width, height]
            .into_iter()
            .all(|value| (1..=65535).contains(&value))
    }

    #[cfg(test)]
    unsafe extern "C" fn ignore_x_error(_: Display, _: *mut c_void) -> c_int {
        0
    }

    pub(crate) struct NativeWindow {
        display: Display,
        window: Xid,
        gc: GC,
        #[cfg(test)]
        last_paint: RefCell<Vec<super::PaintCommand>>,
    }

    impl NativeWindow {
        fn create(parent: Xid, width: u32, height: u32) -> Option<Self> {
            if parent == 0 || !valid_size(width, height) {
                return None;
            }
            let x = xlib()?;
            let _serial = x11_serial();
            unsafe {
                let display = (x.open_display)(std::ptr::null());
                if display.is_null() {
                    return None;
                }
                let window = (x.create_simple_window)(
                    display,
                    parent,
                    0,
                    0,
                    width,
                    height,
                    0,
                    0,
                    0x0018_2028,
                );
                if window == 0 {
                    (x.close_display)(display);
                    return None;
                }
                let gc = (x.create_gc)(display, window, 0, std::ptr::null_mut());
                if gc.is_null() {
                    (x.close_display)(display);
                    return None;
                }
                // Pointer motion/buttons are native editor input. They are
                // consumed only through the host-provided VST3 run loop;
                // keyboard input and focus remain host-mediated.
                let _ = (x.select_input)(
                    display,
                    window,
                    EXPOSURE_MASK
                        | BUTTON_PRESS_MASK
                        | BUTTON_RELEASE_MASK
                        | POINTER_MOTION_MASK
                        | BUTTON_MOTION_MASK,
                );
                let xembed_info = (x.intern_atom)(display, c"_XEMBED_INFO".as_ptr(), 0);
                if xembed_info == 0 {
                    (x.close_display)(display);
                    return None;
                }
                let set_xembed_info = |flags: c_ulong| {
                    let xembed_data = [0 as c_ulong, flags];
                    (x.change_property)(
                        display,
                        window,
                        xembed_info,
                        xembed_info,
                        32,
                        0,
                        xembed_data.as_ptr().cast(),
                        2,
                    ) != 0
                };
                // XEmbed protocol version 0 starts unmapped; publish the
                // mapped flag only after the child is actually mapped.
                if !set_xembed_info(0)
                    || (x.map_window)(display, window) == 0
                    || !set_xembed_info(1)
                {
                    (x.close_display)(display);
                    return None;
                }
                (x.sync)(display, 0);
                Some(Self {
                    display,
                    window,
                    gc,
                    #[cfg(test)]
                    last_paint: RefCell::new(Vec::new()),
                })
            }
        }

        pub(crate) fn runtime_available() -> bool {
            xlib().is_some()
        }

        pub(crate) fn create_child(parent: *mut c_void, width: u32, height: u32) -> Option<Self> {
            Self::create(parent as Xid, width, height)
        }

        #[cfg(test)]
        pub(crate) fn create_test_parent(width: u32, height: u32) -> Option<Self> {
            if std::env::var_os("DISPLAY").is_none() || !valid_size(width, height) {
                return None;
            }
            let x = xlib()?;
            let _serial = x11_serial();
            unsafe {
                let display = (x.open_display)(std::ptr::null());
                if display.is_null() {
                    return None;
                }
                let parent = (x.create_simple_window)(
                    display,
                    (x.default_root_window)(display),
                    16,
                    16,
                    width,
                    height,
                    0,
                    0,
                    0x0000_0000,
                );
                if parent == 0 {
                    (x.close_display)(display);
                    return None;
                }
                if (x.map_window)(display, parent) == 0 {
                    (x.close_display)(display);
                    return None;
                }
                (x.sync)(display, 0);
                Some(Self {
                    display,
                    window: parent,
                    gc: std::ptr::null_mut(),
                    #[cfg(test)]
                    last_paint: RefCell::new(Vec::new()),
                })
            }
        }

        #[cfg(test)]
        pub(crate) fn handle(&self) -> usize {
            self.window as usize
        }

        #[cfg(test)]
        pub(crate) fn child_size(&self, child: usize) -> Option<(u32, u32)> {
            let x = xlib()?;
            let _serial = x11_serial();
            unsafe {
                let mut root = 0;
                let mut x_position = 0;
                let mut y_position = 0;
                let mut width = 0;
                let mut height = 0;
                let mut border = 0;
                let mut depth = 0;
                ((x.get_geometry)(
                    self.display,
                    child as Xid,
                    &mut root,
                    &mut x_position,
                    &mut y_position,
                    &mut width,
                    &mut height,
                    &mut border,
                    &mut depth,
                ) != 0)
                    .then_some((width, height))
            }
        }

        #[cfg(test)]
        pub(crate) fn has_child(&self, child: usize) -> bool {
            let Some(x) = xlib() else { return false };
            let _serial = x11_serial();
            unsafe {
                let mut root = 0;
                let mut parent = 0;
                let mut children = std::ptr::null_mut();
                let mut count = 0;
                // Xlib reports protocol errors through a process-global hook
                // whose default action exits the host process. Keep this
                // test-only lifetime probe non-fatal; production embedding
                // never issues XQueryTree.
                let previous_handler = (x.set_error_handler)(Some(ignore_x_error));
                let status = (x.query_tree)(
                    self.display,
                    self.window,
                    &mut root,
                    &mut parent,
                    &mut children,
                    &mut count,
                );
                let _ = (x.set_error_handler)(previous_handler);
                if status == 0 {
                    return false;
                }
                let found = !children.is_null()
                    && std::slice::from_raw_parts(children, count as usize)
                        .contains(&(child as Xid));
                if !children.is_null() {
                    (x.free)(children.cast());
                }
                found
            }
        }

        #[cfg(test)]
        pub(crate) fn child_xembed_info(&self, child: usize) -> Option<(u32, u32)> {
            let x = xlib()?;
            let _serial = x11_serial();
            unsafe {
                let atom = (x.intern_atom)(self.display, c"_XEMBED_INFO".as_ptr(), 1);
                if atom == 0 {
                    return None;
                }
                let mut actual_type = 0;
                let mut actual_format = 0;
                let mut item_count = 0;
                let mut bytes_after = 0;
                let mut property = std::ptr::null_mut();
                if (x.get_window_property)(
                    self.display,
                    child as Xid,
                    atom,
                    0,
                    2,
                    0,
                    atom,
                    &mut actual_type,
                    &mut actual_format,
                    &mut item_count,
                    &mut bytes_after,
                    &mut property,
                ) != 0
                {
                    return None;
                }
                if property.is_null() {
                    return None;
                }
                let values = std::slice::from_raw_parts(property.cast::<c_ulong>(), 2);
                let result = (actual_type == atom
                    && actual_format == 32
                    && item_count == 2
                    && bytes_after == 0
                    && values[0] <= c_ulong::from(u32::MAX)
                    && values[1] <= c_ulong::from(u32::MAX))
                .then(|| (values[0] as u32, values[1] as u32));
                (x.free)(property.cast());
                result
            }
        }

        pub(crate) fn grab_pointer(&self) -> bool {
            let Some(x) = xlib() else { return false };
            let _serial = x11_serial();
            let mask = (BUTTON_RELEASE_MASK | POINTER_MOTION_MASK | BUTTON_MOTION_MASK) as c_uint;
            unsafe {
                (x.grab_pointer)(
                    self.display,
                    self.window,
                    0,
                    mask,
                    GRAB_MODE_ASYNC,
                    GRAB_MODE_ASYNC,
                    0,
                    0,
                    CURRENT_TIME,
                ) == GRAB_SUCCESS
            }
        }

        pub(crate) fn ungrab_pointer(&self) {
            let Some(x) = xlib() else { return };
            let _serial = x11_serial();
            unsafe {
                let _ = (x.ungrab_pointer)(self.display, CURRENT_TIME);
                let _ = (x.flush)(self.display);
            }
        }

        pub(crate) fn paint(&self, commands: &[super::PaintCommand]) {
            if self.gc.is_null() {
                return;
            }
            let Some(x) = xlib() else { return };
            #[cfg(test)]
            self.last_paint.replace(commands.to_vec());
            let _serial = x11_serial();
            unsafe {
                for command in commands {
                    match command {
                        super::PaintCommand::FillRect {
                            x: x_position,
                            y,
                            width,
                            height,
                            color,
                        } => {
                            (x.set_foreground)(self.display, self.gc, c_ulong::from(*color));
                            (x.fill_rectangle)(
                                self.display,
                                self.window,
                                self.gc,
                                *x_position,
                                *y,
                                (*width).min(u32::from(u16::MAX)),
                                (*height).min(u32::from(u16::MAX)),
                            );
                        }
                        super::PaintCommand::Line {
                            x1,
                            y1,
                            x2,
                            y2,
                            width,
                            color,
                        } => {
                            (x.set_foreground)(self.display, self.gc, c_ulong::from(*color));
                            (x.set_line_attributes)(
                                self.display,
                                self.gc,
                                (*width).max(1),
                                LINE_SOLID,
                                CAP_ROUND,
                                JOIN_ROUND,
                            );
                            (x.draw_line)(self.display, self.window, self.gc, *x1, *y1, *x2, *y2);
                        }
                        super::PaintCommand::FillArc {
                            x: x_position,
                            y,
                            width,
                            height,
                            start,
                            extent,
                            color,
                        } => {
                            (x.set_foreground)(self.display, self.gc, c_ulong::from(*color));
                            (x.fill_arc)(
                                self.display,
                                self.window,
                                self.gc,
                                *x_position,
                                *y,
                                (*width).min(u32::from(u16::MAX)),
                                (*height).min(u32::from(u16::MAX)),
                                *start,
                                *extent,
                            );
                        }
                        super::PaintCommand::Text {
                            x: x_position,
                            y,
                            text,
                            color,
                        } => {
                            (x.set_foreground)(self.display, self.gc, c_ulong::from(*color));
                            let bytes = text.as_bytes();
                            let len = bytes.len().min(i32::MAX as usize) as c_int;
                            (x.draw_string)(
                                self.display,
                                self.window,
                                self.gc,
                                *x_position,
                                *y,
                                bytes.as_ptr().cast(),
                                len,
                            );
                        }
                    }
                }
                // Painting is asynchronous in X11. Complete it before returning
                // so a host that incorrectly destroys the parent immediately
                // after a UI-thread callback cannot reorder child destruction
                // ahead of already-emitted draw requests on this connection.
                (x.sync)(self.display, 0);
            }
        }

        #[cfg(test)]
        pub(crate) fn last_paint_commands(&self) -> Vec<super::PaintCommand> {
            self.last_paint.borrow().clone()
        }

        pub(crate) fn poll_events(&self) -> Vec<super::NativeInputEvent> {
            let Some(x) = xlib() else { return Vec::new() };
            let _serial = x11_serial();
            let mut events = Vec::new();
            unsafe {
                while (x.pending)(self.display) > 0 {
                    let mut event = XEvent { pad: [0; 24] };
                    let _ = (x.next_event)(self.display, &mut event);
                    match event.type_ {
                        EXPOSE => events.push(super::NativeInputEvent::Expose),
                        BUTTON_PRESS => {
                            let button = event.button;
                            events.push(super::NativeInputEvent::ButtonPress {
                                x: button.x,
                                y: button.y,
                                button: button.button,
                                state: button.state,
                            });
                        }
                        BUTTON_RELEASE => {
                            let button = event.button;
                            events.push(super::NativeInputEvent::ButtonRelease {
                                x: button.x,
                                y: button.y,
                                button: button.button,
                                state: button.state,
                            });
                        }
                        MOTION_NOTIFY => {
                            let motion = event.motion;
                            events.push(super::NativeInputEvent::Motion {
                                x: motion.x,
                                y: motion.y,
                                state: motion.state,
                            });
                        }
                        _ => {}
                    }
                }
            }
            events
        }

        pub(crate) fn event_fd(&self) -> Option<i32> {
            xlib().map(|x| unsafe { (x.connection_number)(self.display) })
        }

        pub(crate) fn resize(&self, width: u32, height: u32) {
            let Some(x) = xlib() else { return };
            let _serial = x11_serial();
            if valid_size(width, height) {
                unsafe {
                    (x.resize_window)(self.display, self.window, width, height);
                    (x.sync)(self.display, 0);
                }
            }
        }
    }

    impl Drop for NativeWindow {
        fn drop(&mut self) {
            let Some(x) = xlib() else { return };
            let _serial = x11_serial();
            unsafe {
                // Closing the display makes the server destroy windows owned by
                // this connection. Do not issue XDestroyWindow explicitly: if a
                // host incorrectly destroys the parent first, the child may
                // already be gone and Xlib's default BadWindow handler exits the
                // whole host process.
                if !self.gc.is_null() {
                    (x.free_gc)(self.display, self.gc);
                }
                (x.close_display)(self.display);
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    pub(crate) struct NativeWindow;

    impl NativeWindow {
        pub(crate) fn runtime_available() -> bool {
            false
        }

        pub(crate) fn create_child(_: *mut std::ffi::c_void, _: u32, _: u32) -> Option<Self> {
            None
        }

        #[cfg(test)]
        pub(crate) fn create_test_parent(_: u32, _: u32) -> Option<Self> {
            None
        }

        #[cfg(test)]
        pub(crate) fn handle(&self) -> usize {
            0
        }

        #[cfg(test)]
        pub(crate) fn child_size(&self, _: usize) -> Option<(u32, u32)> {
            None
        }

        #[cfg(test)]
        pub(crate) fn has_child(&self, _: usize) -> bool {
            false
        }

        pub(crate) fn resize(&self, _: u32, _: u32) {}
    }
}
