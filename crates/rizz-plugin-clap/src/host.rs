//! The clack-host handler types: how a CLAP plugin calls back into RizzDAW.
//!
//! Every callback only sets an atomic flag in [`HostFlags`]; nothing blocks,
//! allocates, or logs, so callbacks are safe from any plugin thread
//! (including the audio thread). The main thread reads and clears the flags
//! in `ClapInstance::poll_main_thread` (R-PLUG-06).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use clack_extensions::audio_ports::{AudioPortRescanFlags, HostAudioPorts, HostAudioPortsImpl};
use clack_extensions::gui::{GuiSize, HostGui, HostGuiImpl};
use clack_extensions::latency::{HostLatency, HostLatencyImpl};
use clack_extensions::note_ports::{NoteDialects, NotePortRescanFlags};
use clack_extensions::params::{
    HostParams, HostParamsImplMainThread, HostParamsImplShared, ParamClearFlags, ParamRescanFlags,
};
use clack_extensions::state::{HostState, HostStateImpl};
use clack_host::extensions::prelude::*;
use clack_host::prelude::*;

/// Pending plugin requests, set from any thread.
#[derive(Debug, Default)]
pub(crate) struct HostFlags {
    pub ports_invalid: AtomicBool,
    pub restart: AtomicBool,
    pub process: AtomicBool,
    pub callback: AtomicBool,
    pub latency_changed: AtomicBool,
    pub params_rescan: AtomicBool,
    pub state_dirty: AtomicBool,
    pub flush: AtomicBool,
    pub gui_closed: AtomicBool,
    pub gui_resize: AtomicBool,
    /// Requested editor size, packed as `width << 32 | height`.
    pub gui_size: AtomicU64,
}

impl HostFlags {
    pub(crate) fn take(flag: &AtomicBool) -> bool {
        flag.swap(false, Ordering::AcqRel)
    }
}

/// The host type given to clack.
pub(crate) struct RizzHost;

impl HostHandlers for RizzHost {
    type Shared<'a> = HostShared;
    type MainThread<'a> = HostMainThread;
    type AudioProcessor<'a> = ();

    fn declare_extensions(builder: &mut HostExtensions<Self>, _shared: &Self::Shared<'_>) {
        builder
            .register::<HostNotePorts>()
            .register::<HostParams>()
            .register::<HostLatency>()
            .register::<HostState>()
            .register::<HostGui>()
            .register::<HostAudioPorts>();
    }
}

/// Thread-safe host data.
pub(crate) struct HostShared {
    pub flags: Arc<HostFlags>,
}

impl SharedHandler<'_> for HostShared {
    fn request_restart(&self) {
        self.flags.restart.store(true, Ordering::Release);
    }

    fn request_process(&self) {
        self.flags.process.store(true, Ordering::Release);
    }

    fn request_callback(&self) {
        self.flags.callback.store(true, Ordering::Release);
    }
}

impl HostParamsImplShared for HostShared {
    fn request_flush(&self) {
        self.flags.flush.store(true, Ordering::Release);
    }
}

impl HostGuiImpl for HostShared {
    fn resize_hints_changed(&self) {}

    fn request_resize(&self, new_size: GuiSize) -> Result<(), HostError> {
        let packed = (u64::from(new_size.width) << 32) | u64::from(new_size.height);
        self.flags.gui_size.store(packed, Ordering::Release);
        self.flags.gui_resize.store(true, Ordering::Release);
        Ok(())
    }

    fn request_show(&self) -> Result<(), HostError> {
        Ok(())
    }

    fn request_hide(&self) -> Result<(), HostError> {
        Ok(())
    }

    fn closed(&self, _was_destroyed: bool) {
        self.flags.gui_closed.store(true, Ordering::Release);
    }
}

/// Main-thread host data.
pub(crate) struct HostMainThread {
    pub flags: Arc<HostFlags>,
}

impl MainThreadHandler<'_> for HostMainThread {}

// clack-extensions 0.2.0 registers &&clap_host_note_ports, exposing a
// pointer to the table in place of the first callback. Use a direct table
// for both hosts until the pinned implementation is fixed.
#[derive(Clone, Copy)]
pub(crate) struct HostNotePorts;

// SAFETY: registration-only marker for the host side of ext/note-ports.h.
unsafe impl Extension for HostNotePorts {
    type ExtensionSide = HostExtensionSide;
    const IDENTIFIERS: &[&std::ffi::CStr] = &[c"clap.note-ports"];

    unsafe fn from_raw(_: RawExtension<Self::ExtensionSide>) -> Self {
        Self
    }
}

#[repr(C)]
struct NotePortCallbacks {
    supported_dialects: unsafe extern "C" fn(*const clap_host) -> u32,
    rescan: unsafe extern "C" fn(*const clap_host, u32),
}

// SAFETY: static clap_host_note_ports layout, in ABI order. The rescan
// callback is specialized to the same host that registers this table.
unsafe impl<H> ExtensionImplementation<H> for HostNotePorts
where
    for<'a> H: HostHandlers<MainThread<'a> = HostMainThread>,
{
    const IMPLEMENTATION: RawExtensionImplementation =
        RawExtensionImplementation::new(&NotePortCallbacks {
            supported_dialects,
            rescan: rescan_notes::<H>,
        });
}

unsafe extern "C" fn supported_dialects(_: *const clap_host) -> u32 {
    NoteDialects::CLAP.bits()
}

unsafe extern "C" fn rescan_notes<H>(host: *const clap_host, flags: u32)
where
    for<'a> H: HostHandlers<MainThread<'a> = HostMainThread>,
{
    if NotePortRescanFlags::from_bits_retain(flags).contains(NotePortRescanFlags::ALL) {
        // SAFETY: CLAP calls rescan on the main thread with the live host
        // that supplied the extension. Clack owns the instance and handler.
        unsafe {
            HostWrapper::<H>::handle_main_thread(host, |main| {
                main.flags.ports_invalid.store(true, Ordering::Release);
                Ok(())
            });
        }
    }
}

impl HostLatencyImpl for HostMainThread {
    fn changed(&self) {
        self.flags.latency_changed.store(true, Ordering::Release);
    }
}

impl HostParamsImplMainThread for HostMainThread {
    fn rescan(&self, _flags: ParamRescanFlags) {
        self.flags.params_rescan.store(true, Ordering::Release);
    }

    fn clear(&self, _param_id: ClapId, _flags: ParamClearFlags) {}
}

impl HostStateImpl for HostMainThread {
    fn mark_dirty(&self) {
        self.flags.state_dirty.store(true, Ordering::Release);
    }
}

impl HostAudioPortsImpl for HostMainThread {
    fn is_rescan_flag_supported(&self, _flag: AudioPortRescanFlags) -> bool {
        // Any port change is handled by a full restart.
        true
    }

    fn rescan(&self, flags: AudioPortRescanFlags) {
        if flags.requires_deactivate() {
            self.flags.ports_invalid.store(true, Ordering::Release);
        }
    }
}

/// Host identity reported to plugins.
pub(crate) fn host_info() -> Result<HostInfo, std::ffi::NulError> {
    HostInfo::new(
        "RizzDAW",
        "RizzDAW contributors",
        "https://example.invalid/rizzdaw",
        env!("CARGO_PKG_VERSION"),
    )
}
