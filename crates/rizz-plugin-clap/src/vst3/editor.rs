//! VST3 UI-thread callbacks. The controller already owns the new value on
//! performEdit: forward it to the processor and host, never echo it back.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::thread::{self, ThreadId};

use rizz_core::plugin_api::{HostRequests, PluginParamChange};
use vst3::Steinberg::Vst::{
    IComponentHandler, IComponentHandlerTrait, RestartFlags_ as flags, kNoParamId,
};
use vst3::Steinberg::{kInvalidArgument, kResultFalse, kResultOk, tresult};
use vst3::{Class, ComWrapper};

use super::audio::Controls;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::{Editor, available};

#[cfg(not(windows))]
mod fallback {
    use rizz_core::plugin_api::{EditorParent, PluginError};
    use vst3::Steinberg::Vst::IEditController;

    // An X11 window alone isn't sufficient: VST3 also requires IRunLoop.
    pub(in crate::vst3) fn available(_: &IEditController) -> bool {
        false
    }

    pub(in crate::vst3) struct Editor;

    impl Editor {
        pub(in crate::vst3) fn open(
            _: &IEditController,
            _: EditorParent,
        ) -> Result<Self, PluginError> {
            Err(PluginError::Unsupported(
                "native VST3 editor unavailable on this platform; use generic controls".into(),
            ))
        }

        pub(in crate::vst3) fn window_handle(&self) -> Option<isize> {
            None
        }

        pub(in crate::vst3) fn poll(&mut self) -> bool {
            false
        }
    }
}
#[cfg(not(windows))]
pub(super) use fallback::{Editor, available};

// Only initialize Rust thread handles on the UI thread. Even a misdirected
// callback on a foreign audio thread can then be rejected without allocating.
thread_local! {
    static UI_THREAD: Cell<Option<ThreadId>> = const { Cell::new(None) };
}

struct UiThread(ThreadId);

impl UiThread {
    fn capture() -> Self {
        let id = thread::current().id();
        UI_THREAD.set(Some(id));
        Self(id)
    }

    fn is_current(&self) -> bool {
        UI_THREAD.get() == Some(self.0)
    }
}

pub(super) struct Handler {
    ui: UiThread,
    controls: Arc<Controls>,
    requests: Cell<HostRequests>,
    changes: RefCell<Vec<PluginParamChange>>,
}

impl Handler {
    pub(super) fn new(controls: Arc<Controls>) -> ComWrapper<Self> {
        ComWrapper::new(Self {
            ui: UiThread::capture(),
            controls,
            requests: Cell::default(),
            changes: RefCell::default(),
        })
    }

    pub(super) fn requests(&self) -> HostRequests {
        self.requests.take()
    }

    pub(super) fn changes(&self) -> Vec<PluginParamChange> {
        self.changes.take()
    }

    fn edit(&self, id: u32, change: PluginParamChange) -> tresult {
        if !self.ui.is_current() {
            return kResultFalse;
        }
        if id == kNoParamId || !self.controls.parameters_valid() {
            return kInvalidArgument;
        }
        if let PluginParamChange::Value(_, value) = change {
            if !(0.0..=1.0).contains(&value) || self.controls.set(id, value).is_err() {
                return kInvalidArgument;
            }
            self.requests.set(HostRequests {
                process: true,
                state_dirty: true,
                ..self.requests.get()
            });
        }
        self.changes.borrow_mut().push(change);
        kResultOk
    }
}

impl Class for Handler {
    type Interfaces = (IComponentHandler,);
}

impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, id: u32) -> tresult {
        self.edit(id, PluginParamChange::GestureBegin(id))
    }

    unsafe fn performEdit(&self, id: u32, value: f64) -> tresult {
        self.edit(id, PluginParamChange::Value(id, value))
    }

    unsafe fn endEdit(&self, id: u32) -> tresult {
        self.edit(id, PluginParamChange::GestureEnd(id))
    }

    unsafe fn restartComponent(&self, flags: i32) -> tresult {
        if !self.ui.is_current() {
            return kResultFalse;
        }
        let mut requests = self.requests.get();
        if flags & flags::kParamIDMappingChanged != 0 {
            // A rescan alone leaves old IDs live until the next UI poll.
            // Fence off both native processing and subsequent editor edits.
            self.controls.invalidate_parameters();
            requests.restart = true;
        }
        if flags & (flags::kReloadComponent | flags::kIoChanged | flags::kRoutingInfoChanged) != 0 {
            // The audio thread can run several more segments before UI poll.
            // Fence off the current tables now; retirement stays on the UI.
            self.controls.suspend(true);
            requests.restart = true;
        }
        requests.latency_changed |= flags & flags::kLatencyChanged != 0;
        requests.params_rescan |= flags
            & (flags::kParamValuesChanged
                | flags::kParamTitlesChanged
                | flags::kParamIDMappingChanged)
            != 0;
        requests.state_dirty |= flags & flags::kParamValuesChanged != 0;
        self.requests.set(requests);
        kResultOk
    }
}
