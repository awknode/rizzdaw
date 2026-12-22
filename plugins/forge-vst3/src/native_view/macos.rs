//! Main-thread-only NSImageView, AppKit local pointer monitor and timer.
//! No Objective-C classes or process-global callback registry to outlive us.
use super::{
    NativeInputEvent as Event, PaintCommand,
    cocoa_geometry::{Capture, pixels, pointer},
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

type Handle = *mut c_void;
type Callback = unsafe extern "C" fn(Handle, u32, bool, f64, f64, f64, bool, u32, f32) -> bool;

unsafe extern "C" {
    fn pthread_main_np() -> i32;
    fn forge_attach(
        parent: Handle,
        width: u32,
        height: u32,
        context: Handle,
        callback: Callback,
    ) -> Handle;
    fn forge_detach(handle: Handle);
    fn forge_resize(handle: Handle, width: u32, height: u32);
    fn forge_scale(handle: Handle) -> f64;
    fn forge_paint(handle: Handle, width: u32, height: u32, commands: *const Draw, count: usize);
    #[cfg(test)]
    fn forge_child(handle: Handle) -> Handle;
    #[cfg(test)]
    fn forge_child_size(handle: Handle, child: usize, width: *mut u32, height: *mut u32) -> bool;
}

// Matches Draw in native/editor.m. Text points into the borrowed command list
// and is copied synchronously before forge_paint returns.
#[derive(Default)]
#[repr(C)]
struct Draw {
    kind: u32,
    x: i32,
    y: i32,
    x2: i32,
    y2: i32,
    width: u32,
    height: u32,
    color: u32,
    bytes: *const u8,
    len: usize,
}
const _: () = assert!(std::mem::size_of::<Draw>() == 48);

impl From<&PaintCommand> for Draw {
    fn from(command: &PaintCommand) -> Self {
        use PaintCommand::*;
        match *command {
            FillRect {
                x,
                y,
                width,
                height,
                color,
            } => Self {
                kind: 0,
                x,
                y,
                width,
                height,
                color,
                ..Self::default()
            },
            PushClip {
                x,
                y,
                width,
                height,
            } => Self {
                kind: 1,
                x,
                y,
                width,
                height,
                ..Self::default()
            },
            PopClip => Self {
                kind: 2,
                ..Self::default()
            },
            Line {
                x1,
                y1,
                x2,
                y2,
                width,
                color,
            } => Self {
                kind: 3,
                x: x1,
                y: y1,
                x2,
                y2,
                width,
                color,
                ..Self::default()
            },
            // The shared editor emits full circles only.
            FillArc {
                x,
                y,
                width,
                height,
                color,
                ..
            } => Self {
                kind: 4,
                x,
                y,
                width,
                height,
                color,
                ..Self::default()
            },
            Text {
                x,
                y,
                ref text,
                font_size,
                color,
            } => Self {
                kind: 5,
                x,
                y,
                width: font_size,
                color,
                bytes: text.as_ptr(),
                len: text.len(),
                ..Self::default()
            },
        }
    }
}

struct Events {
    active: AtomicBool,
    capture: RefCell<Capture>,
    handler: Box<dyn Fn(Event)>,
    busy: Cell<bool>,
}

// SAFETY: AppKit invokes only on main, while NativeWindow owns this Rc.
// Retain across calls into the host: they may synchronously remove our view.
unsafe extern "C" fn receive(
    context: Handle,
    kind: u32,
    hit: bool,
    x: f64,
    y: f64,
    height: f64,
    flipped: bool,
    state: u32,
    delta: f32,
) -> bool {
    let ptr = context.cast::<Events>();
    unsafe { Rc::increment_strong_count(ptr) };
    let events = unsafe { Rc::from_raw(ptr) };
    if !events.active.load(Ordering::Acquire) || events.busy.replace(true) {
        return false;
    }
    let result = catch_unwind(AssertUnwindSafe(|| {
        let (x, y) = pointer(x, y, height, flipped);
        let event = match kind {
            0 if events.capture.borrow_mut().press(hit) => Event::ButtonPress {
                x,
                y,
                button: 1,
                state,
            },
            1 if events.capture.borrow().held() => Event::Motion { x, y, state },
            2 if events.capture.borrow_mut().release() => Event::ButtonRelease {
                x,
                y,
                button: 1,
                state,
            },
            3 if hit && delta.is_finite() && delta != 0. => Event::Wheel { x, y, delta, state },
            4 if events.capture.borrow_mut().release() => Event::CaptureLost,
            5 => Event::Timer,
            6 => Event::Expose,
            _ => return false,
        };
        (events.handler)(event);
        true
    }));
    events.busy.set(false);
    result.unwrap_or(false)
}

pub(crate) struct NativeWindow {
    handle: Handle,
    size: Cell<(u32, u32)>,
    events: Rc<Events>,
    #[cfg(test)]
    painted: RefCell<Vec<PaintCommand>>,
}

impl NativeWindow {
    pub(crate) fn runtime_available() -> bool {
        // SAFETY: Darwin's main-thread predicate takes no arguments.
        unsafe { pthread_main_np() != 0 }
    }

    /// SAFETY: parent must be the live, borrowed NSView supplied by IPlugView.
    pub(crate) unsafe fn create_child(
        parent: Handle,
        width: u32,
        height: u32,
        handler: Box<dyn Fn(Event)>,
    ) -> Option<Self> {
        if !Self::runtime_available() {
            return None;
        }
        let events = Rc::new(Events {
            active: AtomicBool::new(false),
            capture: RefCell::default(),
            handler,
            busy: Cell::new(false),
        });
        // SAFETY: Events has a stable address until synchronous detach. No
        // callbacks are possible on failure. The returned +1 belongs to us.
        let handle = unsafe {
            forge_attach(
                parent,
                width,
                height,
                Rc::as_ptr(&events).cast_mut().cast(),
                receive,
            )
        };
        if handle.is_null() {
            return None;
        }
        Some(Self {
            handle,
            size: Cell::new((width, height)),
            events,
            #[cfg(test)]
            painted: RefCell::default(),
        })
    }

    pub(crate) fn enable_events(&self, enabled: bool) {
        self.events.active.store(enabled, Ordering::Release);
    }

    pub(crate) fn paint(&self, commands: &[PaintCommand]) {
        if !Self::runtime_available() {
            return;
        }
        #[cfg(test)]
        {
            *self.painted.borrow_mut() = commands.to_vec();
        }
        let draw: Vec<_> = commands.iter().map(Draw::from).collect();
        let (w, h) = self.size.get();
        // SAFETY: the attachment and both command arrays live through this
        // synchronous draw. AppKit retains only the resulting image.
        unsafe {
            let (pw, ph) = pixels(w, h, forge_scale(self.handle));
            forge_paint(self.handle, pw, ph, draw.as_ptr(), draw.len());
        }
    }

    pub(crate) fn resize(&self, width: u32, height: u32) {
        if Self::runtime_available() {
            self.size.set((width, height));
            // SAFETY: owned attachment, main thread.
            unsafe { forge_resize(self.handle, width, height) };
        }
    }

    // AppKit tracks a left press through mouse-up. Never capture host keys.
    pub(crate) fn grab_pointer(&self) -> bool {
        self.events.capture.borrow().held()
    }
    pub(crate) fn ungrab_pointer(&self) {
        self.events.capture.borrow_mut().release();
    }
    pub(crate) fn event_fd(&self) -> Option<i32> {
        None
    }
    pub(crate) fn poll_events(&self) -> Vec<Event> {
        Vec::new()
    }

    #[cfg(test)]
    pub(crate) fn last_paint_commands(&self) -> Vec<PaintCommand> {
        self.painted.borrow().clone()
    }
    #[cfg(test)]
    pub(crate) fn create_test_parent(width: u32, height: u32) -> Option<Self> {
        // SAFETY: the shim reserves null for an unattached test root.
        unsafe { Self::create_child(std::ptr::null_mut(), width, height, Box::new(|_| {})) }
    }
    #[cfg(test)]
    pub(crate) fn handle(&self) -> usize {
        unsafe { forge_child(self.handle) as usize }
    }
    #[cfg(test)]
    pub(crate) fn child_size(&self, child: usize) -> Option<(u32, u32)> {
        let (mut w, mut h) = (0, 0);
        unsafe { forge_child_size(self.handle, child, &mut w, &mut h) }.then_some((w, h))
    }
    #[cfg(test)]
    pub(crate) fn has_child(&self, child: usize) -> bool {
        self.child_size(child).is_some()
    }
}

impl Drop for NativeWindow {
    fn drop(&mut self) {
        self.enable_events(false);
        // SAFETY: consume exactly once; invalidates callbacks before Rust
        // drops Events. VST requires serialized UI calls including teardown.
        unsafe { forge_detach(self.handle) };
    }
}
