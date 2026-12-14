//! The app's UI loop dispatches HWND messages. HostWindow defers WM_CLOSE
//! until poll, so removed() runs while the parent is still alive.

use std::cell::Cell;
use std::ptr;

use rizz_core::plugin_api::{EditorParent, PluginError, RawEditorParent};
use vst3::Steinberg::Vst::{IEditController, IEditControllerTrait, ViewType};
use vst3::Steinberg::{
    IPlugFrame, IPlugFrameTrait, IPlugView, IPlugViewContentScaleSupport,
    IPlugViewContentScaleSupportTrait, IPlugViewTrait, ViewRect, kInvalidArgument,
    kPlatformTypeHWND, kResultFalse, kResultOk, kResultTrue, tresult,
};
use vst3::{Class, ComPtr, ComRef, ComWrapper};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowRect, GetWindowThreadProcessId, IsIconic, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOZORDER, SetWindowPos, USER_DEFAULT_SCREEN_DPI,
};

use super::UiThread;
use crate::editor::HostWindow;

#[cfg(test)]
mod tests;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDpiForWindow(hwnd: HWND) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}

fn create_view(controller: &IEditController) -> Option<ComPtr<IPlugView>> {
    // SAFETY: the instance owns the live controller on this thread. createView
    // returns either null or one owned reference, including when probing.
    unsafe {
        let controller = ComRef::from_raw(ptr::from_ref(controller).cast_mut())?;
        let view = ComPtr::from_raw(controller.createView(ViewType::kEditor))?;
        (view.isPlatformTypeSupported(kPlatformTypeHWND) == kResultTrue).then_some(view)
    }
}

pub(in crate::vst3) fn available(controller: &IEditController) -> bool {
    create_view(controller).is_some()
}

type Size = (i32, i32);

fn rect((right, bottom): Size) -> ViewRect {
    ViewRect {
        left: 0,
        top: 0,
        right,
        bottom,
    }
}

fn dimensions(r: ViewRect) -> Option<Size> {
    // Reject malformed plugin output before doing any Win32 size arithmetic.
    let w = r.right.checked_sub(r.left)?;
    let h = r.bottom.checked_sub(r.top)?;
    ((1..=32767).contains(&w) && (1..=32767).contains(&h)).then_some((w, h))
}

fn view_size(view: &ComPtr<IPlugView>) -> Option<Size> {
    let mut size = rect((0, 0));
    // SAFETY: writable output and a live view on the UI thread.
    if unsafe { view.getSize(&mut size) } != kResultOk {
        return None;
    }
    dimensions(size)
}

fn client_size(hwnd: HWND) -> Option<Size> {
    let mut client = RECT::default();
    // SAFETY: writable RECT, caller checks for invalid/destroyed handles.
    (unsafe { GetClientRect(hwnd, &mut client) } != 0).then_some((client.right, client.bottom))
}

fn fit_window(hwnd: HWND, size: Size) -> bool {
    let Some(client) = client_size(hwnd) else {
        return false;
    };
    if client == size {
        return true;
    }
    // Use the window's actual non-client margins. AdjustWindowRectEx in
    // HostWindow::set_client_size assumes the system DPI, not this monitor's.
    let mut outer = RECT::default();
    // SAFETY: only our own top-level HWND, with valid output storage.
    unsafe {
        if GetWindowRect(hwnd, &mut outer) == 0 || IsIconic(hwnd) != 0 {
            return false;
        }
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            0,
            0,
            outer.right - outer.left + size.0 - client.0,
            outer.bottom - outer.top + size.1 - client.1,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        ) != 0
    }
}

// Non-owning back pointers: the editor owns both endpoints and invalidates
// the frame before teardown, even if the plugin retains a COM reference.
struct Frame {
    ui: UiThread,
    hwnd: HWND,
    owned: bool,
    view: Cell<*mut IPlugView>,
    size: Cell<Size>,
    resizing: Cell<bool>,
}

impl Class for Frame {
    type Interfaces = (IPlugFrame,);
}

impl IPlugFrameTrait for Frame {
    unsafe fn resizeView(&self, view: *mut IPlugView, requested: *mut ViewRect) -> tresult {
        if !self.ui.is_current() || view.is_null() || view != self.view.get() || requested.is_null()
        {
            return kInvalidArgument;
        }
        // SAFETY: IPlugFrame provides a valid ViewRect for this call; copy it
        // before calling back because it may point into the plugin itself.
        self.resize(unsafe { *requested })
    }
}

impl Frame {
    fn resize(&self, mut requested: ViewRect) -> tresult {
        let Some(size) = dimensions(requested) else {
            return kInvalidArgument;
        };
        // SAFETY: the editor holds the reference until it clears this pointer.
        let Some(view) = (unsafe { ComRef::from_raw(self.view.get()) }) else {
            return kResultFalse;
        };
        if self.resizing.replace(true) {
            return kResultFalse;
        }
        // The VST3 protocol requires synchronous onSize, even inside attached.
        let result = if self.owned && !fit_window(self.hwnd, size) {
            kResultFalse
        } else if size == self.size.get() {
            kResultOk
        } else {
            // SAFETY: live view, local writable rectangle, recursion guarded.
            let result = unsafe { view.onSize(&mut requested) };
            if result == kResultOk {
                self.size.set(size);
            } else if self.owned {
                fit_window(self.hwnd, self.size.get());
            }
            result
        };
        self.resizing.set(false);
        result
    }
}

pub(in crate::vst3) struct Editor {
    // Release the view before the frame and its parent. The frame's raw
    // pointers also keep the editor !Send, despite the generated COM types.
    view: ComPtr<IPlugView>,
    frame: ComWrapper<Frame>,
    window: Option<HostWindow>,
    attached: bool,
    resizable: bool,
    dpi: u32,
}

impl Editor {
    pub(in crate::vst3) fn open(
        controller: &IEditController,
        parent: EditorParent,
    ) -> Result<Self, PluginError> {
        let view = create_view(controller).ok_or_else(|| {
            PluginError::Unsupported("no VST3 HWND editor; use generic controls".into())
        })?;
        Self::attach(view, parent)
    }

    fn attach(view: ComPtr<IPlugView>, parent: EditorParent) -> Result<Self, PluginError> {
        // SAFETY: controller and view live on this UI thread.
        let resizable = unsafe { view.canResize() } == kResultTrue;
        // Many plugins report a valid size only after attached(). Use a
        // fallback and re-query once the view is attached to a real HWND.
        let size = view_size(&view).unwrap_or((1024, 768));
        let (window, hwnd) = match parent.raw() {
            RawEditorParent::Floating => {
                let window =
                    HostWindow::create(parent.title(), size.0 as u32, size.1 as u32, resizable)
                        .ok_or_else(|| {
                            PluginError::Editor("could not create editor window".into())
                        })?;
                let hwnd = window.handle() as HWND;
                (Some(window), hwnd)
            }
            RawEditorParent::Win32 { hwnd } => {
                let hwnd = hwnd.get() as HWND;
                // SAFETY: invalid handles return thread id zero. Caller retains
                // ownership and must keep the parent alive until close_editor.
                if unsafe {
                    GetWindowThreadProcessId(hwnd, ptr::null_mut()) != GetCurrentThreadId()
                } {
                    return Err(PluginError::Editor("expected a live UI-thread HWND".into()));
                }
                (None, hwnd)
            }
            _ => {
                return Err(PluginError::Unsupported(
                    "expected a Win32 editor parent".into(),
                ));
            }
        };
        let frame = ComWrapper::new(Frame {
            ui: UiThread::capture(),
            hwnd,
            owned: window.is_some(),
            view: Cell::new(view.as_ptr()),
            size: Cell::new(size),
            resizing: Cell::new(false),
        });
        let mut editor = Self {
            view,
            frame,
            window,
            attached: false,
            resizable,
            dpi: 0,
        };
        let frame = editor
            .frame
            .as_com_ref::<IPlugFrame>()
            .ok_or_else(|| PluginError::Editor("missing IPlugFrame".into()))?;
        // SAFETY: the frame and HWND outlive attachment. Drop also disconnects
        // the frame on failures, before releasing either object.
        unsafe {
            if editor.view.setFrame(frame.as_ptr()) != kResultOk {
                return Err(PluginError::Editor("VST3 setFrame failed".into()));
            }
            if editor.view.attached(hwnd, kPlatformTypeHWND) != kResultOk {
                return Err(PluginError::Editor("VST3 HWND attachment failed".into()));
            }
        }
        editor.attached = true;
        editor.update_scale();
        // Re-query size now that the view is attached; plugins that returned
        // invalid dimensions before attachment often report correctly now.
        if let Some(actual) = view_size(&editor.view)
            && actual != size
        {
            editor.frame.size.set(actual);
        }
        if let Some(window) = &editor.window {
            if !fit_window(hwnd, editor.frame.size.get()) {
                return Err(PluginError::Editor("could not size VST3 window".into()));
            }
            window.show();
        }
        Ok(editor)
    }

    pub(in crate::vst3) fn window_handle(&self) -> Option<isize> {
        self.window.as_ref().map(HostWindow::handle)
    }

    fn update_scale(&mut self) {
        // SAFETY: the view is attached to this HWND. Windows ViewRects are
        // physical pixels; a scale-aware view requests its own new size.
        let dpi = unsafe { GetDpiForWindow(self.frame.hwnd) };
        if dpi != 0 && dpi != self.dpi {
            self.dpi = dpi;
            if let Some(scale) = self.view.cast::<IPlugViewContentScaleSupport>() {
                // SAFETY: queried from the live view on its UI thread.
                unsafe { scale.setContentScaleFactor(dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32) };
            }
        }
    }

    pub(in crate::vst3) fn poll(&mut self) -> bool {
        let hwnd = self.frame.hwnd;
        if self
            .window
            .as_ref()
            .is_some_and(HostWindow::close_requested)
            || !crate::editor::is_window(hwnd as isize)
        {
            return false;
        }
        self.update_scale();
        let Some(client) = client_size(hwnd) else {
            return false;
        };
        if client == self.frame.size.get() || client.0 <= 0 || client.1 <= 0 {
            return true;
        }
        if self.resizable {
            let mut requested = rect(client);
            // SAFETY: the live view can constrain this local writable rect.
            if unsafe { self.view.checkSizeConstraint(&mut requested) } == kResultOk
                && self.frame.resize(requested) == kResultOk
            {
                return true;
            }
        }
        if self.window.is_some() {
            fit_window(hwnd, self.frame.size.get());
        }
        true
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        self.frame.view.set(ptr::null_mut());
        // SAFETY: still on the UI thread; the view, frame and parent are all
        // alive. Only a successful attachment is paired with removed().
        unsafe {
            if self.attached {
                self.view.removed();
            }
            self.view.setFrame(ptr::null_mut());
        }
    }
}
