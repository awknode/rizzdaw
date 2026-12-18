//! Minimal native editor shell used to validate VST3 attachment and lifetime.
//! The shared visual editor remains Interface-owned; this shell is only a
//! native child surface with minimal platform-specific placeholder identification.

/// Platform-neutral arrow key identity delivered by a native child surface.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NativeKey {
    Up,
    Right,
    Down,
    Left,
}

/// Keyboard modifiers needed by the minimal scalar shell. Platform backends
/// map native modifier bits into this small contract rather than exposing
/// host-specific key modifiers through the surface layer.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct NativeKeyModifiers {
    pub(crate) shift: bool,
    pub(crate) control: bool,
    pub(crate) command: bool,
}

/// Input delivered directly by a native child surface. Host `IPlugView` input
/// callbacks and platform-native delivery share this semantic contract.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
#[derive(Clone, Copy, Debug)]
pub(crate) enum NativeInputEvent {
    Wheel(f32),
    KeyDown {
        key: NativeKey,
        modifiers: NativeKeyModifiers,
    },
    KeyUp {
        key: NativeKey,
        modifiers: NativeKeyModifiers,
    },
    FocusLost,
}

#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
pub(crate) trait NativeInputHandler: Send + Sync {
    fn handle_native_input(&self, event: NativeInputEvent);
}

#[cfg(target_os = "macos")]
pub(crate) use macos::NativeWindow;
#[cfg(windows)]
pub(crate) use windows::NativeWindow;
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) use x11::NativeWindow;

#[cfg(windows)]
mod windows {
    use super::NativeInputHandler;
    use std::sync::Arc;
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
            input: Option<Arc<dyn NativeInputHandler>>,
        ) -> Option<Self> {
            let _ = input;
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
    use super::{NativeInputEvent, NativeInputHandler, NativeKey, NativeKeyModifiers};
    use libloading::Library;
    use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
    use std::thread::JoinHandle;
    use std::time::Duration;

    type Display = *mut c_void;
    type Xid = c_ulong;
    type XInitThreads = unsafe extern "C" fn() -> c_int;
    type XOpenDisplay = unsafe extern "C" fn(*const c_char) -> Display;
    type XCloseDisplay = unsafe extern "C" fn(Display) -> c_int;
    type XDefaultRootWindow = unsafe extern "C" fn(Display) -> Xid;
    type XCreateSimpleWindow =
        unsafe extern "C" fn(Display, Xid, c_int, c_int, u32, u32, u32, c_ulong, c_ulong) -> Xid;
    type XMapWindow = unsafe extern "C" fn(Display, Xid) -> c_int;
    type XResizeWindow = unsafe extern "C" fn(Display, Xid, u32, u32) -> c_int;
    type XSync = unsafe extern "C" fn(Display, c_int) -> c_int;
    type XInternAtom = unsafe extern "C" fn(Display, *const c_char, c_int) -> Xid;
    type XChangeProperty =
        unsafe extern "C" fn(Display, Xid, Xid, Xid, c_int, c_int, *const u8, c_int) -> c_int;
    type XSelectInput = unsafe extern "C" fn(Display, Xid, c_ulong) -> c_int;
    type XSetInputFocus = unsafe extern "C" fn(Display, Xid, c_int, c_ulong) -> c_int;
    type XPending = unsafe extern "C" fn(Display) -> c_int;
    type XNextEvent = unsafe extern "C" fn(Display, *mut XEventBuffer) -> c_int;
    type XConnectionNumber = unsafe extern "C" fn(Display) -> c_int;
    type XLookupKeysym = unsafe extern "C" fn(*const XKeyEvent, c_int) -> c_ulong;

    #[repr(C, align(8))]
    struct XEventBuffer([i64; 24]);

    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }

    unsafe extern "C" {
        fn poll(fds: *mut PollFd, nfds: c_ulong, timeout: c_int) -> c_int;
    }

    const POLLIN: i16 = 1;
    const POLLERR: i16 = 8;
    const POLLHUP: i16 = 16;
    const POLLNVAL: i16 = 32;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct XKeyEvent {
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
        keycode: c_uint,
        same_screen: c_int,
    }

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
        init_threads: XInitThreads,
        input_threads: bool,
        open_display: XOpenDisplay,
        close_display: XCloseDisplay,
        #[allow(dead_code)]
        // Test-parent creation uses this; production embedding receives a parent.
        default_root_window: XDefaultRootWindow,
        create_simple_window: XCreateSimpleWindow,
        map_window: XMapWindow,
        resize_window: XResizeWindow,
        sync: XSync,
        intern_atom: XInternAtom,
        change_property: XChangeProperty,
        select_input: XSelectInput,
        set_input_focus: XSetInputFocus,
        pending: XPending,
        next_event: XNextEvent,
        connection_number: Option<XConnectionNumber>,
        lookup_keysym: XLookupKeysym,
        #[cfg(test)]
        get_window_property: XGetWindowProperty,
    }

    unsafe fn load_xlib() -> Option<Xlib> {
        let library = unsafe { Library::new("libX11.so.6") }
            .or_else(|_| unsafe { Library::new("libX11.so") })
            .ok()?;
        unsafe {
            let init_threads = *library.get::<XInitThreads>(b"XInitThreads\0").ok()?;
            let mut xlib = Xlib {
                init_threads,
                input_threads: false,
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
                intern_atom: *library.get::<XInternAtom>(b"XInternAtom\0").ok()?,
                change_property: *library.get::<XChangeProperty>(b"XChangeProperty\0").ok()?,
                select_input: *library.get::<XSelectInput>(b"XSelectInput\0").ok()?,
                set_input_focus: *library.get::<XSetInputFocus>(b"XSetInputFocus\0").ok()?,
                pending: *library.get::<XPending>(b"XPending\0").ok()?,
                next_event: *library.get::<XNextEvent>(b"XNextEvent\0").ok()?,
                connection_number: library
                    .get::<XConnectionNumber>(b"XConnectionNumber\0")
                    .ok()
                    .map(|symbol| *symbol),
                lookup_keysym: *library.get::<XLookupKeysym>(b"XLookupKeysym\0").ok()?,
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
            };
            xlib.input_threads = (xlib.init_threads)() != 0;
            Some(xlib)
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

    const EVENT_KEY_PRESS: c_int = 2;
    const EVENT_KEY_RELEASE: c_int = 3;
    const EVENT_BUTTON_PRESS: c_int = 4;
    const EVENT_FOCUS_OUT: c_int = 10;
    const KEY_PRESS_MASK: c_ulong = 1;
    const KEY_RELEASE_MASK: c_ulong = 1 << 1;
    const BUTTON_PRESS_MASK: c_ulong = 1 << 2;
    const BUTTON_RELEASE_MASK: c_ulong = 1 << 3;
    const FOCUS_CHANGE_MASK: c_ulong = 1 << 21;
    const SHIFT_MASK: c_uint = 1;
    const CONTROL_MASK: c_uint = 1 << 2;
    const MOD4_MASK: c_uint = 1 << 6;
    const REVERT_TO_PARENT: c_int = 2;
    const CURRENT_TIME: c_ulong = 0;
    const XK_LEFT: c_ulong = 0xff51;
    const XK_UP: c_ulong = 0xff52;
    const XK_RIGHT: c_ulong = 0xff53;
    const XK_DOWN: c_ulong = 0xff54;

    fn event_type(event: &XEventBuffer) -> c_int {
        unsafe { event.0.as_ptr().cast::<c_int>().read_unaligned() }
    }

    fn key_event(event: &XEventBuffer) -> XKeyEvent {
        unsafe { event.0.as_ptr().cast::<XKeyEvent>().read_unaligned() }
    }

    fn native_key(keysym: c_ulong) -> Option<NativeKey> {
        match keysym {
            XK_UP => Some(NativeKey::Up),
            XK_RIGHT => Some(NativeKey::Right),
            XK_DOWN => Some(NativeKey::Down),
            XK_LEFT => Some(NativeKey::Left),
            _ => None,
        }
    }

    fn native_modifiers(state: c_uint) -> NativeKeyModifiers {
        NativeKeyModifiers {
            shift: state & SHIFT_MASK != 0,
            control: state & CONTROL_MASK != 0,
            command: state & MOD4_MASK != 0,
        }
    }

    fn input_thread_main(
        display_address: usize,
        shutdown: Arc<AtomicBool>,
        handler: Arc<dyn NativeInputHandler>,
    ) {
        let Some(x) = xlib() else { return };
        let display = display_address as Display;
        let mut event = XEventBuffer([0; 24]);
        let input_fd = x.connection_number.map_or(-1, |connection_number| {
            let _serial = x11_serial();
            unsafe { connection_number(display) }
        });
        while !shutdown.load(Ordering::SeqCst) {
            let pending = {
                let _serial = x11_serial();
                unsafe { (x.pending)(display) }
            };
            if pending <= 0 {
                if input_fd >= 0 {
                    let mut descriptor = PollFd {
                        fd: input_fd,
                        events: POLLIN,
                        revents: 0,
                    };
                    let status = unsafe { poll(&mut descriptor, 1, 20) };
                    if status > 0 && descriptor.revents & (POLLERR | POLLHUP | POLLNVAL) != 0 {
                        break;
                    }
                    if status < 0 {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(2));
                }
                continue;
            }
            for _ in 0..pending {
                {
                    let _serial = x11_serial();
                    unsafe {
                        (x.next_event)(display, &mut event);
                    }
                }
                match event_type(&event) {
                    EVENT_BUTTON_PRESS => {
                        let button = key_event(&event);
                        {
                            let _serial = x11_serial();
                            unsafe {
                                (x.set_input_focus)(
                                    display,
                                    button.window,
                                    REVERT_TO_PARENT,
                                    CURRENT_TIME,
                                );
                            }
                        }
                        match button.keycode {
                            4 => handler.handle_native_input(NativeInputEvent::Wheel(1.)),
                            5 => handler.handle_native_input(NativeInputEvent::Wheel(-1.)),
                            _ => {}
                        }
                    }
                    EVENT_KEY_PRESS | EVENT_KEY_RELEASE => {
                        let raw_key = key_event(&event);
                        let keysym = {
                            let _serial = x11_serial();
                            unsafe { (x.lookup_keysym)(&raw_key, 0) }
                        };
                        if let Some(key) = native_key(keysym) {
                            let modifiers = native_modifiers(raw_key.state);
                            let event = if event_type(&event) == EVENT_KEY_PRESS {
                                NativeInputEvent::KeyDown { key, modifiers }
                            } else {
                                NativeInputEvent::KeyUp { key, modifiers }
                            };
                            handler.handle_native_input(event);
                        }
                    }
                    EVENT_FOCUS_OUT => handler.handle_native_input(NativeInputEvent::FocusLost),
                    _ => {}
                }
            }
        }
    }

    pub(crate) struct NativeWindow {
        display: Display,
        window: Xid,
        input_shutdown: Option<Arc<AtomicBool>>,
        input_thread: Option<JoinHandle<()>>,
    }

    impl NativeWindow {
        fn create(
            parent: Xid,
            width: u32,
            height: u32,
            input: Option<Arc<dyn NativeInputHandler>>,
        ) -> Option<Self> {
            if parent == 0 || !valid_size(width, height) {
                return None;
            }
            let x = xlib()?;
            let input = if x.input_threads { input } else { None };
            let wants_input = input.is_some();
            let (display, window) = {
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
                    let xembed_info = (x.intern_atom)(display, c"_XEMBED_INFO".as_ptr(), 0);
                    if xembed_info == 0 {
                        (x.close_display)(display);
                        return None;
                    }
                    if wants_input {
                        let mask = KEY_PRESS_MASK
                            | KEY_RELEASE_MASK
                            | BUTTON_PRESS_MASK
                            | BUTTON_RELEASE_MASK
                            | FOCUS_CHANGE_MASK;
                        if (x.select_input)(display, window, mask) == 0 {
                            (x.close_display)(display);
                            return None;
                        }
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
                    (display, window)
                }
            };
            let mut input_shutdown = None;
            let mut input_thread = None;
            if let Some(handler) = input {
                let shutdown = Arc::new(AtomicBool::new(false));
                let thread_shutdown = shutdown.clone();
                let display_address = display as usize;
                let thread = std::thread::Builder::new()
                    .name("forge-x11-input".into())
                    .spawn(move || {
                        input_thread_main(display_address, thread_shutdown, handler);
                    });
                match thread {
                    Ok(thread) => {
                        input_thread = Some(thread);
                        input_shutdown = Some(shutdown);
                    }
                    Err(_) => {
                        let _serial = x11_serial();
                        unsafe {
                            (x.close_display)(display);
                        }
                        return None;
                    }
                }
            }
            Some(Self {
                display,
                window,
                input_shutdown,
                input_thread,
            })
        }

        pub(crate) fn runtime_available() -> bool {
            xlib().is_some()
        }

        pub(crate) fn create_child(
            parent: *mut c_void,
            width: u32,
            height: u32,
            input: Option<Arc<dyn NativeInputHandler>>,
        ) -> Option<Self> {
            Self::create(parent as Xid, width, height, input)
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
                    input_shutdown: None,
                    input_thread: None,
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
            if let Some(shutdown) = self.input_shutdown.take() {
                shutdown.store(true, Ordering::SeqCst);
            }
            if let Some(thread) = self.input_thread.take() {
                let _ = thread.join();
            }
            let _serial = x11_serial();
            unsafe {
                // Closing the display makes the server destroy windows owned by
                // this connection. Do not issue XDestroyWindow explicitly: if a
                // host incorrectly destroys the parent first, the child may
                // already be gone and Xlib's default BadWindow handler exits the
                // whole host process.
                (x.close_display)(self.display);
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::NativeInputHandler;
    use std::sync::Arc;

    pub(crate) struct NativeWindow;

    impl NativeWindow {
        pub(crate) fn runtime_available() -> bool {
            false
        }

        pub(crate) fn create_child(
            _: *mut std::ffi::c_void,
            _: u32,
            _: u32,
            _: Option<Arc<dyn NativeInputHandler>>,
        ) -> Option<Self> {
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
