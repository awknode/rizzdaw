use super::*;
use crate::editor::{is_window, pump_messages, request_close};
use vst3::Steinberg::FIDString;

#[derive(Default)]
struct View {
    this: Cell<*mut IPlugView>,
    frame: Cell<*mut IPlugFrame>,
    parent: Cell<HWND>,
    size: Cell<Option<Size>>,
    removed_while_live: Cell<bool>,
    scale: Cell<f32>,
}

impl Class for View {
    type Interfaces = (IPlugView, IPlugViewContentScaleSupport);
}

impl IPlugViewContentScaleSupportTrait for View {
    unsafe fn setContentScaleFactor(&self, factor: f32) -> tresult {
        self.scale.set(factor);
        kResultOk
    }
}

impl IPlugViewTrait for View {
    unsafe fn isPlatformTypeSupported(&self, _: FIDString) -> tresult {
        kResultTrue
    }

    unsafe fn setFrame(&self, frame: *mut IPlugFrame) -> tresult {
        self.frame.set(frame);
        kResultOk
    }

    unsafe fn attached(&self, parent: HWND, _: FIDString) -> tresult {
        self.parent.set(parent);
        // SAFETY: the host owns this frame for the duration of attachment.
        let Some(frame) = (unsafe { ComRef::from_raw(self.frame.get()) }) else {
            return kResultFalse;
        };
        let mut requested = rect((520, 310));
        // SAFETY: the test retains the view, and requested is writable.
        unsafe { frame.resizeView(self.this.get(), &mut requested) };
        // Fail attachment if onSize was deferred until after this call.
        if self.size.get() == Some((520, 310)) {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn removed(&self) -> tresult {
        self.removed_while_live
            .set(is_window(self.parent.get() as isize));
        kResultOk
    }

    unsafe fn getSize(&self, size: *mut ViewRect) -> tresult {
        // SAFETY: writable output provided by the host.
        unsafe { *size = rect(self.size.get().unwrap_or((400, 280))) };
        kResultOk
    }

    unsafe fn onSize(&self, size: *mut ViewRect) -> tresult {
        // SAFETY: valid input rectangle from the host.
        self.size.set(dimensions(unsafe { *size }));
        kResultOk
    }

    unsafe fn canResize(&self) -> tresult {
        kResultTrue
    }
    unsafe fn checkSizeConstraint(&self, size: *mut ViewRect) -> tresult {
        // SAFETY: writable in/out rectangle from the host.
        unsafe { (*size).right = (*size).right.min(600) };
        kResultOk
    }
    unsafe fn onFocus(&self, _: u8) -> tresult {
        kResultFalse
    }
    unsafe fn onKeyDown(&self, _: u16, _: i16, _: i16) -> tresult {
        kResultFalse
    }
    unsafe fn onKeyUp(&self, _: u16, _: i16, _: i16) -> tresult {
        kResultFalse
    }
    unsafe fn onWheel(&self, _: f32) -> tresult {
        kResultFalse
    }
}

#[test]
fn resize_during_attachment_and_from_host_then_close_in_order() {
    let view = ComWrapper::new(View::default());
    let ptr = view.to_com_ptr::<IPlugView>().unwrap();
    view.this.set(ptr.as_ptr());
    let mut editor = Editor::attach(ptr, EditorParent::floating("Track — Test")).unwrap();
    let hwnd = editor.window_handle().unwrap();
    assert_eq!(client_size(hwnd as HWND), Some((520, 310)));
    assert!(view.scale.get() > 0.0);
    assert!(fit_window(hwnd as HWND, (720, 400)));
    assert!(editor.poll());
    assert_eq!(view.size.get(), Some((600, 400)));
    assert_eq!(client_size(hwnd as HWND), Some((600, 400)));

    request_close(hwnd);
    pump_messages();
    assert!(!editor.poll());
    drop(editor);
    assert!(view.removed_while_live.get());
    assert!(view.frame.get().is_null());
    assert!(!is_window(hwnd));
}
