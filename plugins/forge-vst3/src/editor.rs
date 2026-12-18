use super::*;
use crate::{controller::same_c_string, scalar::HeadlessScalarAdapter};
use std::thread::ThreadId;

const DEFAULT_WIDTH: i32 = 640;
const DEFAULT_HEIGHT: i32 = 360;
const MIN_WIDTH: i32 = 320;
const MIN_HEIGHT: i32 = 180;
const MAX_WIDTH: i32 = 4096;
const MAX_HEIGHT: i32 = 4096;

fn default_rect() -> ViewRect {
    ViewRect {
        left: 0,
        top: 0,
        right: DEFAULT_WIDTH,
        bottom: DEFAULT_HEIGHT,
    }
}

struct EditorViewState {
    attached: bool,
    parent: usize,
    frame: Option<ComPtr<IPlugFrame>>,
    size: ViewRect,
}

/// Recording host/editor embedding shim. This is deliberately not exposed
/// through `createView` before native view integration; tests drive it as the
/// consumer side of the shared `rizz-vm` scalar contract.
pub(crate) struct EditorView {
    scalar: Arc<Mutex<HeadlessScalarAdapter>>,
    ui_thread: ThreadId,
    state: Mutex<EditorViewState>,
}

impl EditorView {
    pub(crate) fn new(scalar: Arc<Mutex<HeadlessScalarAdapter>>) -> Self {
        Self {
            scalar,
            ui_thread: std::thread::current().id(),
            state: Mutex::new(EditorViewState {
                attached: false,
                parent: 0,
                frame: None,
                size: default_rect(),
            }),
        }
    }

    fn on_ui_thread(&self) -> bool {
        std::thread::current().id() == self.ui_thread
    }

    fn ui_thread_error(&self) -> bool {
        !self.on_ui_thread()
    }

    pub(crate) fn begin_scalar(&self, key: &str) -> tresult {
        if self.ui_thread_error() {
            return kResultFalse;
        }
        self.scalar.lock().unwrap().begin(key)
    }

    pub(crate) fn begin_osc1_pos(&self) -> tresult {
        self.begin_scalar("osc1.pos")
    }

    pub(crate) fn change_scalar(&self, value: f64) -> tresult {
        if self.ui_thread_error() {
            return kResultFalse;
        }
        self.scalar.lock().unwrap().change_position(value)
    }

    fn finish_gesture(&self, cancel: bool, close: bool) -> tresult {
        if self.ui_thread_error() {
            return kResultFalse;
        }
        let mut scalar = self.scalar.lock().unwrap();
        if close {
            scalar.close_without_writeback()
        } else if cancel {
            scalar.cancel()
        } else {
            scalar.commit()
        }
    }

    pub(crate) fn change_plain_scalar(&self, plain: f64) -> tresult {
        if self.ui_thread_error() {
            return kResultFalse;
        }
        self.scalar.lock().unwrap().change_plain(plain)
    }

    pub(crate) fn type_scalar(&self, text: &str) -> tresult {
        if self.ui_thread_error() {
            return kResultFalse;
        }
        self.scalar.lock().unwrap().type_text(text)
    }

    pub(crate) fn reset_scalar(&self) -> tresult {
        if self.ui_thread_error() {
            return kResultFalse;
        }
        self.scalar.lock().unwrap().reset()
    }

    pub(crate) fn change_osc1_pos(&self, value: f64) -> tresult {
        self.change_scalar(value)
    }

    pub(crate) fn commit_scalar(&self) -> tresult {
        self.finish_gesture(false, false)
    }

    pub(crate) fn cancel_scalar(&self) -> tresult {
        self.finish_gesture(true, false)
    }

    pub(crate) fn commit_osc1_pos(&self) -> tresult {
        self.commit_scalar()
    }

    pub(crate) fn cancel_osc1_pos(&self) -> tresult {
        self.cancel_scalar()
    }

    fn close_gesture_without_writeback(&self) {
        let _ = self.finish_gesture(false, true);
    }

    unsafe fn platform_supported(&self, platform: FIDString) -> bool {
        #[cfg(target_os = "windows")]
        {
            unsafe { same_c_string(platform, kPlatformTypeHWND) }
        }
        #[cfg(target_os = "macos")]
        {
            unsafe { same_c_string(platform, kPlatformTypeNSView) }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            (unsafe { same_c_string(platform, kPlatformTypeX11EmbedWindowID) })
                || (unsafe { same_c_string(platform, kPlatformTypeWaylandSurfaceID) })
        }
    }
}

impl Class for EditorView {
    type Interfaces = (IPlugView,);
}

impl IPlugViewTrait for EditorView {
    unsafe fn isPlatformTypeSupported(&self, platform: FIDString) -> tresult {
        if self.on_ui_thread() && unsafe { self.platform_supported(platform) } {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn attached(&self, parent: *mut c_void, platform: FIDString) -> tresult {
        if self.ui_thread_error()
            || parent.is_null()
            || !unsafe { self.platform_supported(platform) }
        {
            return kResultFalse;
        }
        let mut state = self.state.lock().unwrap();
        if state.attached {
            return kResultFalse;
        }
        state.attached = true;
        state.parent = parent as usize;
        kResultOk
    }

    unsafe fn removed(&self) -> tresult {
        if self.ui_thread_error() {
            return kResultFalse;
        }
        self.close_gesture_without_writeback();
        let mut state = self.state.lock().unwrap();
        if !state.attached {
            return kResultFalse;
        }
        state.attached = false;
        state.parent = 0;
        state.frame = None;
        kResultOk
    }

    unsafe fn onWheel(&self, distance: f32) -> tresult {
        if self.ui_thread_error() || distance == 0. {
            return kResultFalse;
        }
        if self.begin_osc1_pos() != kResultOk {
            return kResultFalse;
        }
        let performed = if self.ui_thread_error() {
            kResultFalse
        } else {
            self.scalar
                .lock()
                .unwrap()
                .step(f64::from(distance.signum()))
        };
        let committed = self.commit_osc1_pos();
        if performed == kResultOk {
            committed
        } else {
            performed
        }
    }

    unsafe fn onKeyDown(&self, _: char16, _: int16, _: int16) -> tresult {
        kResultFalse
    }

    unsafe fn onKeyUp(&self, _: char16, _: int16, _: int16) -> tresult {
        kResultFalse
    }

    unsafe fn getSize(&self, size: *mut ViewRect) -> tresult {
        if self.ui_thread_error() || size.is_null() {
            return kResultFalse;
        }
        unsafe { size.write(self.state.lock().unwrap().size) };
        kResultOk
    }

    unsafe fn onSize(&self, new_size: *mut ViewRect) -> tresult {
        if self.ui_thread_error() || new_size.is_null() {
            return kResultFalse;
        }
        let new_size = unsafe { *new_size };
        if new_size.right <= new_size.left || new_size.bottom <= new_size.top {
            return kInvalidArgument;
        }
        self.state.lock().unwrap().size = new_size;
        kResultOk
    }

    unsafe fn onFocus(&self, _: TBool) -> tresult {
        if self.on_ui_thread() {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn setFrame(&self, frame: *mut IPlugFrame) -> tresult {
        if self.ui_thread_error() {
            return kResultFalse;
        }
        let frame = if frame.is_null() {
            None
        } else {
            unsafe { ComRef::from_raw(frame) }.map(|frame| frame.to_com_ptr())
        };
        self.state.lock().unwrap().frame = frame;
        kResultOk
    }

    unsafe fn canResize(&self) -> tresult {
        if self.on_ui_thread() {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn checkSizeConstraint(&self, rect: *mut ViewRect) -> tresult {
        if self.ui_thread_error() || rect.is_null() {
            return kResultFalse;
        }
        let rect = unsafe { &mut *rect };
        let width = (rect.right - rect.left).clamp(MIN_WIDTH, MAX_WIDTH);
        let height = (rect.bottom - rect.top).clamp(MIN_HEIGHT, MAX_HEIGHT);
        rect.right = rect.left + width;
        rect.bottom = rect.top + height;
        kResultOk
    }
}
