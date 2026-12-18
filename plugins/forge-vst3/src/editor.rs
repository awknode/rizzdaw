use super::*;
use crate::{controller::same_c_string, native_view::NativeWindow, scalar::HeadlessScalarAdapter};
use rizz_vm::forge::embedding::{
    EMBEDDING_PREFERENCE, FALLBACK_SCALE_FACTOR, effective_scale_factor,
};
use std::thread::ThreadId;

const MAX_WIDTH: i32 = 4096;
const MAX_HEIGHT: i32 = 4096;

fn arrow_key_index(key_code: int16) -> Option<usize> {
    if key_code == VirtualKeyCodes_::KEY_UP as int16 {
        Some(0)
    } else if key_code == VirtualKeyCodes_::KEY_RIGHT as int16 {
        Some(1)
    } else if key_code == VirtualKeyCodes_::KEY_DOWN as int16 {
        Some(2)
    } else if key_code == VirtualKeyCodes_::KEY_LEFT as int16 {
        Some(3)
    } else {
        None
    }
}

fn is_arrow_key(key_code: int16) -> bool {
    arrow_key_index(key_code).is_some()
}

fn keyboard_step_units(key_code: int16, modifiers: int16) -> Option<f64> {
    let host_reserved = KeyModifier_::kControlKey as int16 | KeyModifier_::kCommandKey as int16;
    if modifiers & host_reserved != 0 {
        return None;
    }
    if key_code == VirtualKeyCodes_::KEY_UP as int16
        || key_code == VirtualKeyCodes_::KEY_RIGHT as int16
    {
        Some(1.)
    } else if key_code == VirtualKeyCodes_::KEY_DOWN as int16
        || key_code == VirtualKeyCodes_::KEY_LEFT as int16
    {
        Some(-1.)
    } else {
        None
    }
}

fn scaled_extent(logical: f32, scale: f32, maximum: i32) -> i32 {
    (logical * scale).round().clamp(1., maximum as f32) as i32
}

fn minimum_scaled_extent(logical_minimum: f32, scale: f32, maximum: i32) -> i32 {
    let scaled = logical_minimum * scale;
    if scaled >= maximum as f32 {
        maximum
    } else {
        scaled.ceil().max(1.) as i32
    }
}

fn default_rect() -> ViewRect {
    let preferred = EMBEDDING_PREFERENCE.preferred_logical_size;
    ViewRect {
        left: 0,
        top: 0,
        right: scaled_extent(preferred.width, FALLBACK_SCALE_FACTOR, MAX_WIDTH),
        bottom: scaled_extent(preferred.height, FALLBACK_SCALE_FACTOR, MAX_HEIGHT),
    }
}

#[derive(Clone, Copy)]
struct ConsumedArrowKey {
    key_code: int16,
    modifiers: int16,
}

struct EditorViewState {
    attached: bool,
    consumed_arrow_keys: [Option<ConsumedArrowKey>; 4],
    parent: usize,
    native: Option<NativeWindow>,
    frame: Option<ComPtr<IPlugFrame>>,
    size: ViewRect,
    scale_factor: f32,
    view: usize,
}

/// Minimal native editor shell. It owns platform attachment, lifetime,
/// resizing and the first scalar input path while the shared visual editor
/// remains Interface-owned.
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
                consumed_arrow_keys: [None; 4],
                parent: 0,
                native: None,
                frame: None,
                size: default_rect(),
                scale_factor: FALLBACK_SCALE_FACTOR,
                view: 0,
            }),
        }
    }

    pub(crate) fn set_view_ptr(&self, view: *mut IPlugView) {
        self.state.lock().unwrap().view = view as usize;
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

    #[cfg(test)]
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

    #[cfg(test)]
    pub(crate) fn change_plain_scalar(&self, plain: f64) -> tresult {
        if self.ui_thread_error() {
            return kResultFalse;
        }
        self.scalar.lock().unwrap().change_plain(plain)
    }

    #[cfg(test)]
    pub(crate) fn type_scalar(&self, text: &str) -> tresult {
        if self.ui_thread_error() {
            return kResultFalse;
        }
        self.scalar.lock().unwrap().type_text(text)
    }

    #[cfg(test)]
    pub(crate) fn reset_scalar(&self) -> tresult {
        if self.ui_thread_error() {
            return kResultFalse;
        }
        self.scalar.lock().unwrap().reset()
    }

    #[cfg(test)]
    pub(crate) fn change_osc1_pos(&self, value: f64) -> tresult {
        self.change_scalar(value)
    }

    pub(crate) fn commit_scalar(&self) -> tresult {
        self.finish_gesture(false, false)
    }

    #[cfg(test)]
    pub(crate) fn cancel_scalar(&self) -> tresult {
        self.finish_gesture(true, false)
    }

    pub(crate) fn commit_osc1_pos(&self) -> tresult {
        self.commit_scalar()
    }

    fn step_osc1_pos(&self, units: f64, fine: bool) -> tresult {
        if self.begin_osc1_pos() != kResultOk {
            return kResultFalse;
        }
        let performed = if self.ui_thread_error() {
            kResultFalse
        } else {
            self.scalar.lock().unwrap().step_with_fine(units, fine)
        };
        let committed = self.commit_osc1_pos();
        if performed == kResultOk {
            committed
        } else {
            performed
        }
    }

    #[cfg(test)]
    pub(crate) fn cancel_osc1_pos(&self) -> tresult {
        self.cancel_scalar()
    }

    fn close_gesture_without_writeback(&self) {
        let _ = self.finish_gesture(false, true);
    }

    #[cfg(test)]
    pub(crate) fn native_handle(&self) -> usize {
        self.state
            .lock()
            .unwrap()
            .native
            .as_ref()
            .map_or(0, NativeWindow::handle)
    }

    unsafe fn platform_supported(&self, platform: FIDString) -> bool {
        #[cfg(target_os = "windows")]
        {
            (unsafe { same_c_string(platform, kPlatformTypeHWND) })
                && NativeWindow::runtime_available()
        }
        #[cfg(target_os = "macos")]
        {
            let _ = platform;
            false
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            (unsafe { same_c_string(platform, kPlatformTypeX11EmbedWindowID) })
                && NativeWindow::runtime_available()
        }
    }
}

impl Class for EditorView {
    type Interfaces = (IPlugView, IPlugViewContentScaleSupport);
}

impl IPlugViewContentScaleSupportTrait for EditorView {
    unsafe fn setContentScaleFactor(&self, factor: f32) -> tresult {
        if self.ui_thread_error() {
            return kResultFalse;
        }
        let scale = effective_scale_factor(Some(factor));
        let (frame, view, mut rect) = {
            let mut state = self.state.lock().unwrap();
            if state.scale_factor == scale {
                return kResultOk;
            }
            let old_scale = state.scale_factor;
            let logical_width = state.size.right.saturating_sub(state.size.left) as f32 / old_scale;
            let logical_height =
                state.size.bottom.saturating_sub(state.size.top) as f32 / old_scale;
            let width = scaled_extent(logical_width, scale, MAX_WIDTH);
            let height = scaled_extent(logical_height, scale, MAX_HEIGHT);
            state.scale_factor = scale;
            let mut rect = state.size;
            rect.right = rect.left.saturating_add(width);
            rect.bottom = rect.top.saturating_add(height);
            if state.frame.is_none() {
                state.size = rect;
                if let Some(native) = state.native.as_ref() {
                    native.resize(width as u32, height as u32);
                }
            }
            (state.frame.clone(), state.view, rect)
        };
        if let Some(frame) = frame
            && view != 0
        {
            let _ = unsafe { frame.resizeView(view as *mut IPlugView, &mut rect) };
        }
        kResultOk
    }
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
        let width = u32::try_from(state.size.right.saturating_sub(state.size.left)).unwrap_or(0);
        let height = u32::try_from(state.size.bottom.saturating_sub(state.size.top)).unwrap_or(0);
        let Some(native) = NativeWindow::create_child(parent, width, height) else {
            return kResultFalse;
        };
        state.native = Some(native);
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
        state.native = None;
        state.frame = None;
        kResultOk
    }

    unsafe fn onWheel(&self, distance: f32) -> tresult {
        if self.ui_thread_error() || distance == 0. {
            return kResultFalse;
        }
        self.step_osc1_pos(f64::from(distance), false)
    }

    unsafe fn onKeyDown(&self, _: char16, key_code: int16, modifiers: int16) -> tresult {
        if self.ui_thread_error() {
            return kResultFalse;
        }
        let Some(units) = keyboard_step_units(key_code, modifiers) else {
            return kResultFalse;
        };
        let fine = modifiers & KeyModifier_::kShiftKey as int16 != 0;
        let result = self.step_osc1_pos(units, fine);
        if result == kResultOk
            && let Some(index) = arrow_key_index(key_code)
        {
            self.state.lock().unwrap().consumed_arrow_keys[index] = Some(ConsumedArrowKey {
                key_code,
                modifiers,
            });
        }
        result
    }

    unsafe fn onKeyUp(&self, _: char16, key_code: int16, modifiers: int16) -> tresult {
        if !self.on_ui_thread() || !is_arrow_key(key_code) {
            return kResultFalse;
        }
        let Some(index) = arrow_key_index(key_code) else {
            return kResultFalse;
        };
        let consumed = self.state.lock().unwrap().consumed_arrow_keys[index].take();
        if consumed.is_some_and(|key| key.key_code == key_code && key.modifiers == modifiers) {
            kResultOk
        } else {
            kResultFalse
        }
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
        let mut state = self.state.lock().unwrap();
        state.size = new_size;
        if let Some(native) = state.native.as_ref() {
            let width = u32::try_from(new_size.right.saturating_sub(new_size.left)).unwrap_or(0);
            let height = u32::try_from(new_size.bottom.saturating_sub(new_size.top)).unwrap_or(0);
            native.resize(width, height);
        }
        kResultOk
    }

    unsafe fn onFocus(&self, focused: TBool) -> tresult {
        if !self.on_ui_thread() {
            return kResultFalse;
        }
        if focused == 0 {
            self.state.lock().unwrap().consumed_arrow_keys = [None; 4];
        }
        kResultOk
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
        if self.on_ui_thread() && EMBEDDING_PREFERENCE.resizable {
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
        let scale = self.state.lock().unwrap().scale_factor;
        let minimum = EMBEDDING_PREFERENCE.minimum_logical_size;
        let min_width = minimum_scaled_extent(minimum.width, scale, MAX_WIDTH);
        let min_height = minimum_scaled_extent(minimum.height, scale, MAX_HEIGHT);
        let width = rect
            .right
            .saturating_sub(rect.left)
            .clamp(min_width, MAX_WIDTH);
        let height = rect
            .bottom
            .saturating_sub(rect.top)
            .clamp(min_height, MAX_HEIGHT);
        rect.right = rect.left.saturating_add(width);
        rect.bottom = rect.top.saturating_add(height);
        kResultOk
    }
}
