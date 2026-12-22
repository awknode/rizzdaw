//! Main-thread side of a hosted CLAP plugin (SPEC §3.6, R-PLUG-02..06).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) mod ports;
use clack_extensions::gui::{GuiApiType, GuiConfiguration, GuiSize, PluginGui};
use clack_extensions::latency::PluginLatency;
use clack_extensions::params::{ParamInfoBuffer, ParamInfoFlags, PluginParams};
use clack_extensions::state::PluginState;
use clack_host::events::UnknownEvent;
use clack_host::events::event_types::ParamValueEvent;
use clack_host::events::io::{OutputEventBuffer, TryPushError};
use clack_host::plugin::PluginInstance as ClackInstance;
use clack_host::prelude::*;
use ports::Ports;
use rizz_core::plugin_api::{
    AudioPortLayout, EditorParent, HostRequests, ParamEvent, PluginError, PluginInstance,
    PluginParamChange, PluginParamId, PluginParamInfo, PluginProcessor, RawEditorParent,
};
use rizz_plugin::layout::Kind;

use crate::editor::HostWindow;
use crate::host::{HostFlags, HostMainThread, HostShared, RizzHost, host_info};
use crate::processor::{ClapProcessor, ProcessorStats, event_to_change};

/// Capacity of the host → processor parameter queue.
pub const PARAM_QUEUE_CAPACITY: usize = 1024;
/// Capacity of the processor → host change queue.
pub const CHANGE_QUEUE_CAPACITY: usize = 1024;

/// Loads a CLAP entry (the plugin binary).
///
/// # Errors
/// [`PluginError::LoadFailed`].
pub(crate) fn load_entry(path: &Path) -> Result<PluginEntry, PluginError> {
    // SAFETY: loading a CLAP binary runs arbitrary native code (its entry
    // `init`). There is no way to make this safe in-process; scanning is
    // crash-isolated in a child process (R-PLUG-01) and runtime sandboxing is
    // Phase 2 (R-P2-01). clack keeps the library loaded while any instance
    // or entry handle exists.
    unsafe { PluginEntry::load(path) }
        .map_err(|e| PluginError::LoadFailed(format!("{}: {e}", path.display())))
}

/// Plugin extensions queried once after instantiation.
#[derive(Clone, Copy)]
struct Extensions {
    params: Option<PluginParams>,
    state: Option<PluginState>,
    latency: Option<PluginLatency>,
    gui: Option<PluginGui>,
}

/// Collects output events of a main-thread `params.flush` (non-RT).
struct ChangeCollector<'a>(&'a mut Vec<PluginParamChange>);

impl OutputEventBuffer for ChangeCollector<'_> {
    fn try_push(&mut self, event: &UnknownEvent) -> Result<(), TryPushError> {
        if let Some(c) = event_to_change(event) {
            self.0.push(c);
        }
        Ok(())
    }
}

/// The part of an activation that moves to the audio thread.
struct ProcessorParts {
    audio: StoppedPluginAudioProcessor<RizzHost>,
    from_host: rtrb::Consumer<ParamEvent>,
    to_host: rtrb::Producer<PluginParamChange>,
}

/// Main-thread FIFO of all edits the plugin has not yet acknowledged. The
/// first `sent` entries have copies in the ring (including any in process).
/// Keeping that prefix here also lets retirement recover unprocessed edits.
struct PendingEdits {
    to_proc: rtrb::Producer<ParamEvent>,
    edits: VecDeque<ParamEvent>,
    sent: usize,
}

impl PendingEdits {
    fn acknowledge(&mut self) {
        // Producer::slots acquires the consumer's read position. Only a
        // successful process commits a chunk; there is exactly one producer.
        let outstanding = PARAM_QUEUE_CAPACITY - self.to_proc.slots();
        self.edits.drain(..self.sent - outstanding);
        self.sent = outstanding;
    }

    fn pump(&mut self) {
        self.acknowledge();
        while let Some(&ev) = self.edits.get(self.sent) {
            if self.to_proc.push(ev).is_err() {
                break;
            }
            self.sent += 1;
        }
    }
}

/// State of an active instance.
struct Active {
    pending: RefCell<PendingEdits>,
    from_proc: rtrb::Consumer<PluginParamChange>,
    parts: Option<ProcessorParts>,
    max_block: usize,
}

/// An open editor.
struct Editor {
    gui: PluginGui,
    /// Host-created top-level window, when we created one.
    window: Option<HostWindow>,
    resizable: bool,
}

/// Only advertise modes the host can actually use. Linux prefers a plugin's
/// own event loop; Wayland has no embedded CLAP mode. An X11 child always
/// uses a parent we own through gui.destroy, never an unvalidated raw XID.
fn editor_modes(parent: RawEditorParent) -> Vec<GuiConfiguration<'static>> {
    #[cfg(windows)]
    if matches!(
        parent,
        RawEditorParent::Floating | RawEditorParent::Win32 { .. }
    ) {
        return [false, true]
            .map(|is_floating| GuiConfiguration {
                api_type: GuiApiType::WIN32,
                is_floating,
            })
            .into();
    }
    #[cfg(target_os = "linux")]
    if matches!(parent, RawEditorParent::Floating) {
        let set = |key| std::env::var_os(key).is_some_and(|s| !s.is_empty());
        return linux_modes(
            set("DISPLAY"),
            set("WAYLAND_DISPLAY") || set("WAYLAND_SOCKET"),
        );
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = parent;
    Vec::new()
}

#[cfg(target_os = "linux")]
fn linux_modes(x11: bool, wayland: bool) -> Vec<GuiConfiguration<'static>> {
    let mut modes = Vec::new();
    if wayland {
        modes.push(GuiConfiguration {
            api_type: GuiApiType::WAYLAND,
            is_floating: true,
        });
    }
    if x11 {
        modes.extend([true, false].map(|is_floating| GuiConfiguration {
            api_type: GuiApiType::X11,
            is_floating,
        }));
    }
    modes
}

/// A hosted CLAP plugin instance (implements [`PluginInstance`]).
///
/// Main-thread object (not `Send`, CR-draft-T-16). Lifecycle:
/// `load` → optional `load_state` → `activate` → `audio_processor` (moved to
/// the audio thread) → … → processor dropped (off the audio thread) →
/// `deactivate` → drop. Call [`PluginInstance::poll_main_thread`] every UI
/// frame.
///
/// If the instance is dropped while its processor is still alive, clack
/// leaks the plugin instance rather than destroying it on the wrong thread.
pub struct ClapInstance {
    // Field order matters for drop: the editor goes before the instance.
    editor: Option<Editor>,
    active: Option<Active>,
    instance: RefCell<ClackInstance<RizzHost>>,
    exts: Extensions,
    flags: Arc<HostFlags>,
    plugin_id: String,
    path: PathBuf,
    ports: Ports,
    pub(crate) keyboard: Option<Arc<crate::processor::Keyboard>>,
    latency: Cell<u32>,
    deactivate_pending: bool,
    changes: RefCell<Vec<PluginParamChange>>,
    stats: Arc<ProcessorStats>,
    reported_errors: u64,
}

impl std::fmt::Debug for ClapInstance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClapInstance")
            .field("plugin_id", &self.plugin_id)
            .field("path", &self.path)
            .field("active", &self.active.is_some())
            .finish_non_exhaustive()
    }
}

fn descriptor_kind(descriptor: &clack_host::plugin::PluginDescriptor) -> Result<Kind, PluginError> {
    if descriptor.features().any(|f| f == c"instrument") {
        Ok(Kind::Instrument)
    } else if descriptor.features().any(|f| f == c"audio-effect") {
        Ok(Kind::Effect)
    } else {
        Err(PluginError::Unsupported(
            "Expected CLAP instrument or audio effect".into(),
        ))
    }
}

impl ClapInstance {
    /// Loads `path` and creates an inactive instance of `plugin_id`.
    ///
    /// # Errors
    /// [`PluginError::LoadFailed`], [`PluginError::NotFound`], or
    /// [`PluginError::InstantiateFailed`].
    pub fn load(path: &Path, plugin_id: &str) -> Result<Self, PluginError> {
        let entry = load_entry(path)?;
        Self::from_entry(&entry, path, plugin_id)
    }

    pub(crate) fn load_for_role(
        path: &Path,
        plugin_id: &str,
        instrument: bool,
    ) -> Result<Self, PluginError> {
        let entry = load_entry(path)?;
        let expected = if instrument {
            Kind::Instrument
        } else {
            Kind::Effect
        };
        Self::create(&entry, path, plugin_id, Some(expected))
    }

    /// Creates an inactive instance from an already loaded entry.
    pub(crate) fn from_entry(
        entry: &PluginEntry,
        path: &Path,
        plugin_id: &str,
    ) -> Result<Self, PluginError> {
        Self::create(entry, path, plugin_id, None)
    }

    fn create(
        entry: &PluginEntry,
        path: &Path,
        plugin_id: &str,
        expected: Option<Kind>,
    ) -> Result<Self, PluginError> {
        let id = CString::new(plugin_id)
            .map_err(|_| PluginError::NotFound(format!("invalid plugin id {plugin_id:?}")))?;
        // The file key is metadata, not a guarantee that the role is unchanged.
        // Check the live factory before asking it to create an instrument.
        let factory = entry
            .get_plugin_factory()
            .ok_or_else(|| PluginError::LoadFailed("No CLAP factory".into()))?;
        let descriptor = factory
            .plugin_descriptors()
            .find(|d| d.id() == Some(id.as_c_str()))
            .ok_or_else(|| PluginError::NotFound(plugin_id.into()))?;
        let kind = descriptor_kind(descriptor)?;
        if expected.is_some_and(|role| role != kind) {
            return Err(PluginError::Unsupported(
                "CLAP role changed; rescan plugins".into(),
            ));
        }
        let info = host_info().map_err(|e| PluginError::Other(e.to_string()))?;
        let flags = Arc::new(HostFlags::default());
        let (f1, f2) = (flags.clone(), flags.clone());
        let mut instance = ClackInstance::<RizzHost>::new(
            move |_| HostShared { flags: f1 },
            move |_| HostMainThread { flags: f2 },
            entry,
            &id,
            &info,
        )
        .map_err(|e| match e {
            PluginInstanceError::PluginNotFound => PluginError::NotFound(plugin_id.to_string()),
            other => PluginError::InstantiateFailed(format!("{plugin_id}: {other}")),
        })?;
        // The instance supplies its own descriptor. Never hand it project
        // state on the strength of the factory's claim alone.
        let actual = instance
            .plugin_shared_handle()
            .descriptor()
            .ok_or_else(|| PluginError::Unsupported("Missing CLAP instance descriptor".into()))?;
        if actual.id() != Some(id.as_c_str()) || descriptor_kind(actual)? != kind {
            return Err(PluginError::Unsupported(
                "CLAP instance does not match factory".into(),
            ));
        }
        let exts = {
            let h = instance.plugin_handle();
            Extensions {
                params: h.get_extension(),
                state: h.get_extension(),
                latency: h.get_extension(),
                gui: h.get_extension(),
            }
        };
        let ports = Ports::probe(&instance.plugin_handle(), &flags, kind, 1)?;
        Ok(Self {
            editor: None,
            active: None,
            instance: RefCell::new(instance),
            exts,
            flags,
            plugin_id: plugin_id.to_string(),
            path: path.to_path_buf(),
            ports,
            keyboard: None,
            latency: Cell::new(0),
            deactivate_pending: false,
            changes: RefCell::new(Vec::new()),
            stats: Arc::new(ProcessorStats::default()),
            reported_errors: 0,
        })
    }

    /// The CLAP plugin id.
    #[must_use]
    pub fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    /// The binary this instance was loaded from.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Inactive probe result. With `RIZZ_CLAP_KEY=1` and `RIZZ_MAIN_ONLY`
    /// unset, an eligible effect also reports its verified second input.
    #[must_use]
    pub fn audio_port_layout(&self) -> &AudioPortLayout {
        &self.ports.effective
    }

    pub(crate) fn main_only(&self) -> bool {
        self.ports.main_only()
    }

    pub(crate) fn active_key_width(&self) -> Option<usize> {
        if !self.is_active()
            || self
                .flags
                .ports_invalid
                .load(std::sync::atomic::Ordering::Acquire)
        {
            return None;
        }
        self.ports.key_width()
    }

    pub(crate) fn configure_key(&mut self, keyed: bool) -> Result<(), PluginError> {
        if self.is_active() {
            return Err(PluginError::AlreadyActivated);
        }
        self.ports.configure_key(keyed)
    }

    pub(crate) fn automatable(&self) -> Vec<u32> {
        let Some(params) = self.exts.params else {
            return Vec::new();
        };
        let mut inst = self.instance.borrow_mut();
        let handle = inst.plugin_handle();
        let count = params.count(&handle);
        if count > crate::MAX_INSTRUMENT_PARAMETERS {
            return Vec::new();
        }
        let mut buf = ParamInfoBuffer::new();
        let excluded =
            ParamInfoFlags::IS_HIDDEN | ParamInfoFlags::IS_READONLY | ParamInfoFlags::IS_BYPASS;
        (0..count)
            .filter_map(|i| {
                let info = params.get_info(&handle, i, &mut buf)?;
                (info.flags.contains(ParamInfoFlags::IS_AUTOMATABLE)
                    && !info.flags.intersects(excluded))
                .then_some(info.id.get())
            })
            .collect()
    }

    pub(crate) fn enable_instrument(&mut self) -> Result<(), PluginError> {
        // Ports::probe already validated the main output and native notes on
        // input zero. Auxiliary handling is part of that same inventory.
        if self.ports.kind != Kind::Instrument {
            return Err(PluginError::Unsupported(
                "Expected an instrument with a stereo main output and native CLAP notes on port 0"
                    .into(),
            ));
        }
        self.keyboard
            .get_or_insert_with(|| Arc::new(crate::processor::Keyboard::new()));
        Ok(())
    }

    pub(crate) fn take_processor(&mut self) -> Result<ClapProcessor, PluginError> {
        if self
            .flags
            .ports_invalid
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return Err(PluginError::ActivateFailed(
                "CLAP ports require restart".into(),
            ));
        }
        let active = self.active.as_mut().ok_or(PluginError::NotActivated)?;
        let parts = active.parts.take().ok_or(PluginError::ProcessorTaken)?;
        Ok(ClapProcessor::new(
            parts.audio,
            &self.ports,
            self.flags.clone(),
            active.max_block,
            parts.from_host,
            parts.to_host,
            self.stats.clone(),
        ))
    }

    /// Whether the instance is active.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub(crate) fn supports_state(&self) -> bool {
        self.exts.state.is_some()
    }

    /// RT counters of the current/last activation (errors, dropped events).
    #[must_use]
    pub fn processor_stats(&self) -> &ProcessorStats {
        &self.stats
    }

    /// Native handle of the host-created editor window, if one is open
    /// (diagnostics and leak tests, R-PLUG-05).
    #[must_use]
    pub fn editor_window_handle(&self) -> Option<isize> {
        self.editor
            .as_ref()
            .and_then(|e| e.window.as_ref())
            .map(HostWindow::handle)
    }

    /// Whether an editor is open.
    #[must_use]
    pub fn is_editor_open(&self) -> bool {
        self.editor.is_some()
    }

    /// Validate on the main thread before either queueing or flushing. The
    /// service reports errors; the infallible core trait ignores invalid edits.
    pub(crate) fn try_set_param(&self, id: PluginParamId, value: f64) -> Result<(), PluginError> {
        if ClapId::from_raw(id).is_none() || !value.is_finite() {
            return Err(PluginError::Unsupported(
                "invalid CLAP parameter ID or value".into(),
            ));
        }
        let info = self
            .params()
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| PluginError::NotFound(format!("parameter {id}")))?;
        if info.is_read_only {
            return Err(PluginError::Unsupported(format!(
                "parameter {id} is read-only"
            )));
        }
        let ev = ParamEvent {
            sample_offset: 0,
            param_id: id,
            value,
        };
        if let Some(active) = &self.active {
            let mut pending = active.pending.borrow_mut();
            pending.edits.push_back(ev);
            pending.pump();
        } else {
            self.flush_inactive(&[ev]);
        }
        Ok(())
    }

    /// Delivers parameter events to an inactive plugin (`params.flush` on the
    /// main thread) and collects its output events.
    fn flush_inactive(&self, events: &[ParamEvent]) {
        let Some(params) = self.exts.params else {
            return;
        };
        let list: Vec<ParamValueEvent> = events
            .iter()
            .filter_map(|e| {
                Some(ParamValueEvent::new(
                    0,
                    ClapId::from_raw(e.param_id)?,
                    Pckn::match_all(),
                    e.value,
                ))
            })
            .collect();
        let slice: &[ParamValueEvent] = &list;
        let input = InputEvents::from_buffer(&slice);
        let mut changes = self.changes.borrow_mut();
        let mut collector = ChangeCollector(&mut changes);
        let mut output = OutputEvents::from_buffer(&mut collector);
        let mut inst = self.instance.borrow_mut();
        if let Some(mut handle) = inst.inactive_plugin_handle() {
            params.flush(&mut handle, &input, &mut output);
        }
    }

    fn query_latency(&self) -> u32 {
        let Some(ext) = self.exts.latency else {
            return 0;
        };
        let mut inst = self.instance.borrow_mut();
        let value = ext.get(&inst.plugin_handle());
        self.latency.set(value);
        value
    }

    fn finish_deactivate(&mut self) {
        self.deactivate_pending = false;
        if let Some(mut active) = self.active.take() {
            while let Ok(c) = active.from_proc.pop() {
                self.changes.get_mut().push(c);
            }
            // Only now is main-thread params.flush legal. Include events
            // still in the retired ring, not just overflow beyond capacity.
            let pending = active.pending.get_mut();
            pending.acknowledge();
            for batch in pending
                .edits
                .make_contiguous()
                .chunks(crate::MAX_EVENTS_PER_BLOCK)
            {
                self.flush_inactive(batch);
            }
        }
    }

    fn service_editor(&mut self) {
        let Some(editor) = &self.editor else { return };
        let close_window = editor
            .window
            .as_ref()
            .is_some_and(HostWindow::close_requested);
        let plugin_closed = HostFlags::take(&self.flags.gui_closed);
        if close_window || plugin_closed {
            self.close_editor();
            return;
        }
        if HostFlags::take(&self.flags.gui_resize) {
            let packed = self
                .flags
                .gui_size
                .load(std::sync::atomic::Ordering::Acquire);
            let size = GuiSize {
                width: (packed >> 32) as u32,
                height: (packed & 0xFFFF_FFFF) as u32,
            };
            if let Some(w) = &editor.window {
                w.set_client_size(size.width, size.height, editor.resizable);
                let mut inst = self.instance.borrow_mut();
                let _ = editor.gui.set_size(&inst.plugin_handle(), size);
            }
        }
    }

    #[cfg(any(target_os = "linux", windows))]
    fn embed(&self, gui: PluginGui, native: isize) -> Result<(), PluginError> {
        let mut inst = self.instance.borrow_mut();
        let handle = inst.plugin_handle();
        // SAFETY: `native` is a live window owned by the host (either the
        // caller's or our own `HostWindow`) that outlives the plugin GUI: the
        // GUI is destroyed in `close_editor` before the window.
        #[cfg(windows)]
        let window = unsafe {
            clack_extensions::gui::Window::from_win32_hwnd(native as *mut std::ffi::c_void)
        };
        #[cfg(target_os = "linux")]
        let window = clack_extensions::gui::Window::from_x11_handle(native as _);
        // SAFETY: see above.
        unsafe { gui.set_parent(&handle, window) }
            .map_err(|e| PluginError::Editor(format!("set_parent failed: {e}")))?;
        // Preserve compatibility with Win32 children already visible at set_parent.
        #[cfg(windows)]
        let _ = gui.show(&handle);
        #[cfg(target_os = "linux")]
        gui.show(&handle)
            .map_err(|e| PluginError::Editor(format!("show failed: {e}")))?;
        Ok(())
    }

    #[cfg(any(target_os = "linux", windows))]
    fn attach_editor(
        &mut self,
        editor: &mut Editor,
        parent: &EditorParent,
        mode: GuiConfiguration,
    ) -> Result<(), PluginError> {
        let gui = editor.gui;
        if mode.is_floating {
            let h = self.instance.get_mut().plugin_handle();
            let title = CString::new(parent.title().replace('\0', " ")).unwrap_or_default();
            gui.suggest_title(&h, &title);
            gui.show(&h)
                .map_err(|e| PluginError::Editor(format!("show failed: {e}")))?;
            return Ok(());
        }
        #[cfg(windows)]
        if let RawEditorParent::Win32 { hwnd } = parent.raw() {
            self.embed(gui, hwnd.get())?;
            return Ok(());
        }
        let h = self.instance.get_mut().plugin_handle();
        let size = gui.get_size(&h).unwrap_or(GuiSize {
            width: 640,
            height: 480,
        });
        editor.resizable = gui.can_resize(&h);
        let window = HostWindow::create(parent.title(), size.width, size.height, editor.resizable)
            .ok_or_else(|| PluginError::Editor("could not create editor window".into()))?;
        // Keep the parent alive until gui.destroy even if set_parent/show fails.
        let window = editor.window.insert(window);
        self.embed(gui, window.handle())?;
        window.show();
        Ok(())
    }
}

fn bytes_to_string(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

impl PluginInstance for ClapInstance {
    fn activate(&mut self, sample_rate: u32, max_block: u32) -> Result<(), PluginError> {
        if self.active.is_some() {
            return Err(PluginError::AlreadyActivated);
        }
        if sample_rate == 0 || max_block == 0 {
            return Err(PluginError::ActivateFailed(
                "sample rate and block size must be non-zero".into(),
            ));
        }
        // Ports may only be read while inactive; refresh them now.
        if (self.ports.kind == Kind::Instrument) != self.keyboard.is_some() {
            return Err(PluginError::Unsupported(
                "CLAP instrument requires authorized checkout".into(),
            ));
        }
        let next = Ports::probe(
            &self.instance.get_mut().plugin_handle(),
            &self.flags,
            self.ports.kind,
            max_block as usize,
        )?;
        self.ports.refresh(next)?;
        let config = PluginAudioConfiguration {
            sample_rate: f64::from(sample_rate),
            min_frames_count: 1,
            max_frames_count: max_block,
        };
        let audio = self
            .ports
            .activate(self.instance.get_mut(), &self.flags, config)?;
        let (to_proc, from_host) = rtrb::RingBuffer::new(PARAM_QUEUE_CAPACITY);
        let (to_host, from_proc) = rtrb::RingBuffer::new(CHANGE_QUEUE_CAPACITY);
        self.stats = Arc::new(ProcessorStats::default());
        self.reported_errors = 0;
        self.active = Some(Active {
            pending: RefCell::new(PendingEdits {
                to_proc,
                edits: VecDeque::new(),
                sent: 0,
            }),
            from_proc,
            parts: Some(ProcessorParts {
                audio,
                from_host,
                to_host,
            }),
            max_block: max_block as usize,
        });
        self.query_latency();
        Ok(())
    }

    fn deactivate(&mut self) {
        let Some(active) = &mut self.active else {
            return;
        };
        if let Some(parts) = active.parts.take() {
            self.instance.get_mut().deactivate(parts.audio);
            self.finish_deactivate();
        } else if self.instance.get_mut().try_deactivate().is_ok() {
            self.finish_deactivate();
        } else {
            // The processor is still alive somewhere (not yet retired by the
            // engine). Retry from `poll_main_thread`.
            self.deactivate_pending = true;
        }
    }

    fn audio_processor(&mut self) -> Result<Box<dyn PluginProcessor>, PluginError> {
        Ok(Box::new(self.take_processor()?))
    }

    fn params(&self) -> Vec<PluginParamInfo> {
        let Some(ext) = self.exts.params else {
            return Vec::new();
        };
        let mut inst = self.instance.borrow_mut();
        let handle = inst.plugin_handle();
        let mut buf = ParamInfoBuffer::new();
        (0..ext.count(&handle))
            .filter_map(|i| {
                let info = ext.get_info(&handle, i, &mut buf)?;
                Some(PluginParamInfo {
                    id: info.id.get(),
                    name: bytes_to_string(info.name),
                    module: bytes_to_string(info.module),
                    min: info.min_value,
                    max: info.max_value,
                    default: info.default_value,
                    is_stepped: info.flags.contains(ParamInfoFlags::IS_STEPPED),
                    is_hidden: info.flags.contains(ParamInfoFlags::IS_HIDDEN),
                    is_read_only: info.flags.contains(ParamInfoFlags::IS_READONLY),
                })
            })
            .collect()
    }

    fn param_value(&self, id: PluginParamId) -> Option<f64> {
        let ext = self.exts.params?;
        let mut inst = self.instance.borrow_mut();
        ext.get_value(&inst.plugin_handle(), ClapId::from_raw(id)?)
    }

    fn param_value_text(&self, id: PluginParamId, value: f64) -> Option<String> {
        let ext = self.exts.params?;
        let mut inst = self.instance.borrow_mut();
        let mut buf = [0u8; 256];
        let text = ext
            .value_to_text(
                &inst.plugin_handle(),
                ClapId::from_raw(id)?,
                value,
                &mut buf,
            )
            .ok()?;
        Some(bytes_to_string(text))
    }

    fn set_param(&self, id: PluginParamId, value: f64) {
        let _ = self.try_set_param(id, value);
    }

    fn latency_samples(&self) -> u32 {
        // CLAP: `latency.get` is only valid while (being) activated; report
        // the value from the last activation otherwise.
        if self.active.is_some() {
            self.query_latency()
        } else {
            self.latency.get()
        }
    }

    fn save_state(&mut self) -> Result<Vec<u8>, PluginError> {
        if let Some(active) = &mut self.active {
            let pending = active.pending.get_mut();
            pending.pump();
            if !pending.edits.is_empty() {
                return Err(PluginError::State(format!(
                    "{}: parameter edits pending; retry after processing (enable or restart a bypassed effect)",
                    self.plugin_id
                )));
            }
        }
        let ext = self
            .exts
            .state
            .ok_or_else(|| PluginError::State("plugin has no state extension".into()))?;
        let mut out = Vec::new();
        ext.save(&self.instance.get_mut().plugin_handle(), &mut out)
            .map_err(|e| PluginError::State(e.to_string()))?;
        Ok(out)
    }

    fn load_state(&mut self, state: &[u8]) -> Result<(), PluginError> {
        if self.active.is_some() {
            return Err(PluginError::AlreadyActivated);
        }
        let ext = self
            .exts
            .state
            .ok_or_else(|| PluginError::State("plugin has no state extension".into()))?;
        let mut reader = std::io::Cursor::new(state);
        ext.load(&self.instance.get_mut().plugin_handle(), &mut reader)
            .map_err(|e| PluginError::State(e.to_string()))?;
        let next = Ports::probe(
            &self.instance.get_mut().plugin_handle(),
            &self.flags,
            self.ports.kind,
            1,
        )?;
        self.ports.refresh(next)
    }

    fn poll_main_thread(&mut self) -> HostRequests {
        let f = self.flags.clone();
        if HostFlags::take(&f.callback) {
            self.instance.get_mut().call_on_main_thread_callback();
        }
        if let Some(active) = &mut self.active {
            active.pending.get_mut().pump();
            let changes = self.changes.get_mut();
            while let Ok(c) = active.from_proc.pop() {
                changes.push(c);
            }
        }
        if HostFlags::take(&f.flush) && self.active.is_none() {
            self.flush_inactive(&[]);
        }
        if self.deactivate_pending {
            self.deactivate();
        }
        self.service_editor();
        // Failed chunks are silenced on the audio thread. Invalidate the
        // offline pass via the same restart path as live recovery, without
        // consuming the diagnostic count or repeating stale errors on poll.
        let errors = self.stats.errors.load(std::sync::atomic::Ordering::Relaxed);
        let process_failed = errors != self.reported_errors;
        self.reported_errors = errors;
        let requests = HostRequests {
            restart: HostFlags::take(&f.restart)
                || process_failed
                || f.ports_invalid.load(std::sync::atomic::Ordering::Acquire),
            process: HostFlags::take(&f.process),
            latency_changed: HostFlags::take(&f.latency_changed),
            params_rescan: HostFlags::take(&f.params_rescan),
            state_dirty: HostFlags::take(&f.state_dirty),
        };
        if requests.latency_changed && self.active.is_some() {
            self.query_latency();
        }
        requests
    }

    fn take_param_changes(&mut self) -> Vec<PluginParamChange> {
        std::mem::take(self.changes.get_mut())
    }

    fn has_editor(&self) -> bool {
        let Some(gui) = self.exts.gui else {
            return false;
        };
        let mut inst = self.instance.borrow_mut();
        let handle = inst.plugin_handle();
        editor_modes(RawEditorParent::Floating)
            .into_iter()
            .any(|mode| gui.is_api_supported(&handle, mode))
    }

    fn open_editor(&mut self, parent: EditorParent) -> Result<(), PluginError> {
        if self.editor.is_some() {
            return Ok(());
        }
        #[cfg(any(windows, target_os = "linux"))]
        let gui = self
            .exts
            .gui
            .ok_or_else(|| PluginError::Unsupported("plugin has no editor".into()))?;
        let mut error =
            PluginError::Unsupported("no compatible native editor; use generic controls".into());
        #[cfg(any(windows, target_os = "linux"))]
        for mode in editor_modes(parent.raw()) {
            let h = self.instance.get_mut().plugin_handle();
            if !gui.is_api_supported(&h, mode) {
                continue;
            }
            HostFlags::take(&self.flags.gui_closed);
            HostFlags::take(&self.flags.gui_resize);
            if let Err(e) = gui.create(&h, mode) {
                error = PluginError::Editor(format!("create failed: {e}"));
                continue;
            }
            let mut editor = Editor {
                gui,
                window: None,
                resizable: false,
            };
            match self.attach_editor(&mut editor, &parent, mode) {
                Ok(()) => {
                    self.editor = Some(editor);
                    return Ok(());
                }
                Err(e) => {
                    gui.destroy(&self.instance.get_mut().plugin_handle());
                    error = e;
                }
            }
        }
        Err(error)
    }

    fn close_editor(&mut self) {
        if let Some(editor) = self.editor.take() {
            // Keep the host window alive until `editor` drops at the end of this scope.
            editor.gui.destroy(&self.instance.get_mut().plugin_handle());
        }
    }
}

impl Drop for ClapInstance {
    fn drop(&mut self) {
        self.close_editor();
        if self.active.is_some() {
            PluginInstance::deactivate(self);
        }
    }
}

#[cfg(test)]
#[test]
fn process_failure_requests_restart_once_and_reactivation_recovers() {
    use crate::instrument::common::{Variant, alloc_guard::assert_no_alloc, plugin_path};
    use crate::{InstrumentEvents, PluginTransport};
    use rizz_core::{ConstantTempoMap, TempoBpm};

    let path = plugin_path(Variant::Instrument);
    let mut instance = ClapInstance::load(&path, "org.rizzdaw.test-pulse").unwrap();
    instance.enable_instrument().unwrap();
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48000).unwrap();
    let time = PluginTransport::new(&map, 0, true, None);
    let mut events = InstrumentEvents::with_capacity(17);
    for key in 60..77 {
        events.note(0, u32::from(key), key, 4);
    }
    let mut left = [1.; 64];
    let mut right = [1.; 64];
    instance.activate(48000, 64).unwrap();
    let mut processor = instance.take_processor().unwrap();
    assert!(!instance.poll_main_thread().restart);
    assert_no_alloc(|| processor.play(&mut left, &mut right, &events, Some(time)));
    assert_eq!(left, [0.; 64]);
    assert_eq!(right, [0.; 64]);
    assert!(instance.poll_main_thread().restart);
    assert!(!instance.poll_main_thread().restart);
    assert_eq!(
        instance
            .processor_stats()
            .errors
            .load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    drop(processor);
    instance.deactivate();
    assert!(!instance.poll_main_thread().restart);

    instance.activate(48000, 64).unwrap();
    let mut processor = instance.take_processor().unwrap();
    events.clear();
    events.note(0, 1, 60, 127);
    assert_no_alloc(|| processor.play(&mut left, &mut right, &events, Some(time)));
    assert!(left.contains(&1.));
    assert!(!instance.poll_main_thread().restart);
}

#[cfg(test)]
#[test]
fn invalidating_rescan_suspends_until_inactive_reprobe() {
    use crate::instrument::common::{Variant, alloc_guard::assert_no_alloc, plugin_path};
    use clack_extensions::audio_ports::{AudioPortRescanFlags, HostAudioPortsImpl};
    let mut instance =
        ClapInstance::load(&plugin_path(Variant::Normal), rizz_test_plugin::PLUGIN_ID).unwrap();
    assert!(instance.activate(48000, u32::MAX).is_err());
    instance.activate(48000, 64).unwrap();
    let callback = HostMainThread {
        flags: instance.flags.clone(),
    };
    let mut processor = instance.audio_processor().unwrap();
    let render = |p: &mut dyn PluginProcessor| {
        let mut l = [1.; 9];
        assert_no_alloc(|| p.process(&[&[0.5; 9]], &mut [&mut l], 9, &[]));
        l
    };
    callback.rescan(AudioPortRescanFlags::NAMES);
    assert_eq!(render(processor.as_mut()), [0.5; 9]);
    callback.rescan(AudioPortRescanFlags::LIST);
    assert!(instance.poll_main_thread().restart);
    assert_eq!(render(processor.as_mut()), [0.; 9]);
    assert_eq!(
        instance
            .processor_stats()
            .errors
            .load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    drop(processor);
    instance.deactivate();
    instance.activate(48000, 64).unwrap();
    assert_eq!(
        render(instance.audio_processor().unwrap().as_mut()),
        [0.5; 9]
    );
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn linux_never_probes_win32_or_embedded_wayland() {
    let modes = |x, w| {
        linux_modes(x, w)
            .into_iter()
            .map(|m| (m.api_type, m.is_floating))
            .collect::<Vec<_>>()
    };
    assert!(modes(false, false).is_empty());
    assert_eq!(modes(false, true), [(GuiApiType::WAYLAND, true)]);
    assert_eq!(
        modes(true, false),
        [(GuiApiType::X11, true), (GuiApiType::X11, false)]
    );
    assert_eq!(
        modes(true, true),
        [
            (GuiApiType::WAYLAND, true),
            (GuiApiType::X11, true),
            (GuiApiType::X11, false)
        ]
    );
}
