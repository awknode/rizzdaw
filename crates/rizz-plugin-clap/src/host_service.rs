//! App-facing CLAP plugin host service (R-PLUG-01..06, R-DOC-02).
//!
//! The service lives on the UI/main thread. It owns the plugin registry, the
//! scan cache, and every live [`PluginInstance`] keyed by
//! [`PluginInstanceId`]. The real-time processors checked out by the engine
//! are wrapped so their retirement (drop off the audio thread) is reported
//! back to the service; a plugin instance is never intentionally dropped
//! while one of its processors is still alive.
//!
//! # Engine lifecycle contract
//!
//! Compilation runs on this same UI thread. The engine provider calls
//! [`PluginHostService::processor_for_instance`], which activates the
//! instance if necessary and checks out exactly one processor. Recompiles
//! must use `rizz_engine::recompile`: unchanged devices are carried over by
//! the engine and therefore do not ask for another processor. A full
//! `compile` of a device whose processor is already checked out reports
//! [`PluginHostError::ProcessorBusy`], which is the signal that the caller
//! used the wrong compile path or must wait for retirement.
//!
//! Plugin-directed restarts (including latency changes that only take effect
//! at activation) use the workflow documented at
//! [`PluginHostService::restart_instance`]: compile and install a transitional
//! plan without the device, wait for `ProcessorReleased`, then compile the
//! full document again.
//!
//! # Main-thread servicing and shutdown
//!
//! Call [`PluginHostService::poll`] once per UI frame. It services every
//! instance's CLAP main-thread callbacks, scan worker events, parameter
//! changes, state-dirty notifications, and processor-retirement messages.
//!
//! At application shutdown, stop the engine and retire every render plan
//! first, drain the engine collector, then call `poll` until
//! [`PluginHostService::checked_out_instances`] is empty. Only then drop the
//! service. If it is dropped too early, instances whose processors are still
//! alive are intentionally leaked rather than destroyed before their
//! processors, which would violate the CLAP lifetime ordering.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, mpsc};

use rizz_core::document::Blob;
use rizz_core::plugin_api::{
    EditorParent, PluginError, PluginFormatId, PluginInstance, PluginParamChange, PluginParamId,
    PluginProcessor, RawEditorParent,
};
use rizz_core::{DeviceId, DeviceKind, DeviceSlot, Document, PluginInstanceId};
use rizz_plugin::scan_service::{ScanService, ScanServiceError, ScanServiceEvent};
use rizz_plugin::{
    ChildScanner, EntryStatus, PluginRegistry, ScanCache, ScanProgress, ScanSummary, SearchPaths,
};

use crate::ClapFormat;
use crate::native::{NativeInstance, NativeProcessor};
use crate::param_ui::{self, GenericParam};

/// Errors reported by the host service.
#[derive(Debug, thiserror::Error)]
pub enum PluginHostError {
    /// Error from the plugin backend.
    #[error(transparent)]
    Plugin(#[from] PluginError),
    /// No instance with this id is hosted.
    #[error("unknown plugin instance {0}")]
    UnknownInstance(PluginInstanceId),
    /// An instance with this id already exists.
    #[error("duplicate plugin instance {0}")]
    DuplicateInstance(PluginInstanceId),
    /// The instance's processor is still checked out by a render plan.
    #[error("processor for plugin instance {0} is still checked out")]
    ProcessorBusy(PluginInstanceId),
    /// The slot refers to a missing-plugin placeholder.
    #[error("plugin instance {instance} is missing: {reason}")]
    MissingPlugin {
        /// Instance id.
        instance: PluginInstanceId,
        /// Why the real plugin could not be created.
        reason: String,
    },
    /// Sample rate or maximum block size cannot be represented by the CLAP API.
    #[error("invalid activation configuration: sample rate {sample_rate}, max block {max_block}")]
    InvalidActivationConfig {
        /// Requested sample rate.
        sample_rate: u32,
        /// Requested maximum block size.
        max_block: usize,
    },
    /// Scanning is not configured on this service.
    #[error("plugin scanning is not configured")]
    ScanNotConfigured,
    /// Starting the scan worker failed.
    #[error(transparent)]
    Scan(#[from] ScanServiceError),
}

/// A processor checked out for the engine, plus the latency observed when it
/// was created.
pub struct HostedPluginDevice {
    /// Instance this processor belongs to.
    pub instance: PluginInstanceId,
    /// RT-side processor. It reports its eventual retirement back to the
    /// service when dropped.
    pub processor: Box<dyn PluginProcessor>,
    /// Plugin-reported latency in samples at activation/checkout time.
    pub latency_samples: u32,
}

/// Result of a UI-thread request for an effect's first auxiliary input.
/// A refusal is recoverable only after ordinary activation succeeds.
#[must_use = "report sidechain refusals when compiling the device"]
pub struct KeyedCheckout {
    /// Exclusive processor. Retire before requesting another layout.
    pub processor: Box<ManagedProcessor>,
    /// Latency of the activated layout, including any fallback.
    pub latency_samples: u32,
    /// `Some` means the effect is running unkeyed. Show the reason to the user.
    pub refusal: Option<PluginError>,
}

impl std::fmt::Debug for HostedPluginDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostedPluginDevice")
            .field("instance", &self.instance)
            .field("latency_samples", &self.latency_samples)
            .finish_non_exhaustive()
    }
}

impl HostedPluginDevice {
    /// Splits into the parts used by `rizz_engine::PluginDevice`.
    #[must_use]
    pub fn into_parts(self) -> (Box<dyn PluginProcessor>, u32) {
        (self.processor, self.latency_samples)
    }
}

/// Events surfaced by [`PluginHostService::poll`].
#[derive(Debug, Clone, PartialEq)]
pub enum PluginHostEvent {
    /// Scan progress changed.
    ScanProgress(ScanProgress),
    /// A scan finished and the service adopted its updated cache and registry.
    ScanFinished {
        /// Scan totals.
        summary: ScanSummary,
        /// Whether the scan was cancelled early.
        canceled: bool,
        /// Cache write failure, if any.
        cache_save_error: Option<String>,
    },
    /// The scan worker ended abnormally; the old cache remains in use.
    ScanWorkerLost,
    /// A processor was retired and dropped outside the audio thread. If a
    /// compile previously failed with `ProcessorBusy`, it can be retried now.
    ProcessorReleased {
        /// Owning instance.
        instance: PluginInstanceId,
    },
    /// A pending instance removal completed after processor retirement.
    InstanceRemoved {
        /// Removed instance.
        instance: PluginInstanceId,
    },
    /// A requested restart has completed its deactivation; compiling the full
    /// document now activates the instance again.
    RestartReady {
        /// Instance ready to reactivate.
        instance: PluginInstanceId,
    },
    /// The plugin asked to be restarted.
    RestartRequested {
        /// Instance making the request.
        instance: PluginInstanceId,
    },
    /// The plugin asked to be processed while the transport is stopped.
    ProcessRequested {
        /// Instance making the request.
        instance: PluginInstanceId,
    },
    /// Plugin latency changed. This is a recompile signal (R-ENG-05).
    LatencyChanged {
        /// Instance making the request.
        instance: PluginInstanceId,
        /// Latency currently reported by the instance.
        latency_samples: u32,
    },
    /// Parameter metadata, values, or text should be re-read.
    ParamsRescan {
        /// Instance making the request.
        instance: PluginInstanceId,
    },
    /// Plugin state changed in the plugin itself (normally its editor). Start
    /// or restart the app's 500 ms quiet-period undo debounce (R-DOC-02).
    StateDirty {
        /// Instance making the request.
        instance: PluginInstanceId,
    },
    /// Plugin-initiated gesture begin (undo gesture begin).
    ParamGestureBegin {
        /// Instance.
        instance: PluginInstanceId,
        /// Parameter id.
        param: PluginParamId,
    },
    /// Plugin-initiated value change. Re-read the generic parameter list or
    /// use the value directly; it should be visible within one UI frame.
    ParamValueChanged {
        /// Instance.
        instance: PluginInstanceId,
        /// Parameter id.
        param: PluginParamId,
        /// Plain value.
        value: f64,
    },
    /// Plugin-initiated gesture end (undo gesture end).
    ParamGestureEnd {
        /// Instance.
        instance: PluginInstanceId,
        /// Parameter id.
        param: PluginParamId,
    },
    /// The plugin editor was closed, either by the user or by the plugin.
    EditorClosed {
        /// Instance whose editor closed.
        instance: PluginInstanceId,
    },
}

impl PluginHostEvent {
    /// Whether the app should recompile because of this event. Parameter
    /// changes alone use the fast/event path and do not require recompilation.
    #[must_use]
    pub fn triggers_recompile(&self) -> bool {
        matches!(
            self,
            Self::LatencyChanged { .. } | Self::RestartRequested { .. }
        )
    }
}

/// Outcome of restoring one instance from a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreOutcome {
    /// The plugin was instantiated and its state (if present) loaded.
    Restored,
    /// The plugin rejected its state. A preserving placeholder replaces the
    /// potentially partially restored instance until explicit retry/removal.
    StateError(String),
    /// The plugin is missing or could not be instantiated. A pass-through
    /// placeholder was installed and the blob is preserved byte-for-byte.
    Missing(String),
}

/// Per-device restore report returned by
/// [`PluginHostService::restore_instances_from_document`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceRestoreReport {
    /// Device slot in the document.
    pub device: DeviceId,
    /// Instance id stored in that slot.
    pub instance: PluginInstanceId,
    /// What happened.
    pub outcome: RestoreOutcome,
}

/// Result of asking an instance to restart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestartRequestResult {
    /// The instance is already deactivated. Compiling the full document will
    /// activate it again.
    Ready,
    /// Its processor is still in a plan. Compile/install a transitional plan
    /// without this device; [`PluginHostEvent::RestartReady`] is emitted after
    /// retirement and deactivation.
    PendingRetirement,
}

/// Result of removing an instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoveInstanceResult {
    /// The instance was deactivated and dropped immediately.
    Removed,
    /// Its processor is still in a plan; removal finishes when retirement is
    /// reported. The editor is closed immediately.
    PendingRetirement,
    /// No such instance.
    NotFound,
}

/// Failure to capture one state blob for saving.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateCaptureFailure {
    /// Device slot.
    pub device: DeviceId,
    /// Plugin instance.
    pub instance: PluginInstanceId,
    /// Human-readable reason.
    pub error: String,
}

/// Result of [`PluginHostService::capture_states_into_document`].
#[derive(Debug, Clone)]
pub struct StateCapture {
    /// Copy of the input document with CLAP state blobs refreshed wherever
    /// capture succeeded (and preserved byte-for-byte for missing plugins).
    pub document: Document,
    /// Number of real plugin states captured.
    pub captured: usize,
    /// Number of missing-plugin placeholders whose blob was preserved.
    pub missing_preserved: usize,
    /// Instances whose state could not be captured; their document slots are
    /// left unchanged.
    pub failures: Vec<StateCaptureFailure>,
}

#[derive(Debug, Clone, Copy)]
struct ProcessorRelease {
    instance: PluginInstanceId,
    checkout: u64,
}

/// RT wrapper whose `Drop` reports processor retirement to the UI thread.
/// The drop itself is performed by the engine's collector (or by the caller
/// for a plan that was never submitted), never in `process`.
pub struct ManagedProcessor {
    // `Option` lets `Drop` explicitly retire the inner processor *before*
    // notifying the UI thread. Otherwise the notification could win a race
    // against the final field drop on the collector thread.
    inner: Option<Box<dyn NativeProcessor>>,
    keyboard: Option<Arc<crate::processor::Keyboard>>,
    instance: PluginInstanceId,
    checkout: u64,
    releases: mpsc::Sender<ProcessorRelease>,
}

impl ManagedProcessor {
    /// Current keyboard velocity, zero for a released key.
    #[must_use]
    pub fn velocity(&self, key: usize) -> u8 {
        self.keyboard
            .as_ref()
            .and_then(|keys| keys.0.get(key))
            .map_or(0, |k| k.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Process one bounded stereo instrument block, events in sample order.
    pub fn play(&mut self, l: &mut [f32], r: &mut [f32], events: &crate::InstrumentEvents) {
        if let Some(inner) = &mut self.inner {
            inner.play(l, r, events, None);
        }
    }

    /// Render an instrument in sync with the project playhead.
    pub fn play_at(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        events: &crate::InstrumentEvents,
        time: crate::PluginTransport,
    ) {
        if let Some(inner) = &mut self.inner {
            inner.play(l, r, events, Some(time));
        }
    }

    /// Process an effect at the start of a contiguous project segment.
    pub fn process_at(
        &mut self,
        inputs: &[&[f32]],
        outputs: &mut [&mut [f32]],
        frames: usize,
        events: &[rizz_core::plugin_api::ParamEvent],
        time: crate::PluginTransport,
    ) {
        self.process_keyed_at(inputs, outputs, frames, events, time, None);
    }

    /// Process an effect using a segment-aligned, read-only external key.
    /// A missing key supplies silence to an activated auxiliary bus. No bus
    /// negotiation or change to the checked-out layout happens here.
    pub fn process_keyed_at(
        &mut self,
        inputs: &[&[f32]],
        outputs: &mut [&mut [f32]],
        frames: usize,
        events: &[rizz_core::plugin_api::ParamEvent],
        time: crate::PluginTransport,
        key: Option<(&[f32], &[f32])>,
    ) {
        if let Some(inner) = &mut self.inner {
            inner.effect(inputs, outputs, frames, events, time, key);
        }
    }
}

impl PluginProcessor for ManagedProcessor {
    fn process(
        &mut self,
        inputs: &[&[f32]],
        outputs: &mut [&mut [f32]],
        frames: usize,
        events: &[rizz_core::plugin_api::ParamEvent],
    ) {
        if let Some(inner) = &mut self.inner {
            inner.process(inputs, outputs, frames, events);
        }
    }
}

impl Drop for ManagedProcessor {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.take() {
            drop(inner);
        }
        let _ = self.releases.send(ProcessorRelease {
            instance: self.instance,
            checkout: self.checkout,
        });
    }
}

enum HostedState {
    Real(Box<dyn NativeInstance>),
    Missing {
        reason: String,
        state: Option<Vec<u8>>,
    },
}

struct HostedInstance {
    plugin_id: String,
    plugin_name: String,
    state: HostedState,
    checkout: Option<u64>,
    active_config: Option<(u32, usize, bool)>,
    remove_when_free: bool,
    restart_when_free: bool,
    deactivate_when_free: bool,
}

impl HostedInstance {
    fn real_mut(&mut self) -> Option<&mut (dyn NativeInstance + 'static)> {
        match &mut self.state {
            HostedState::Real(instance) => Some(instance.as_mut()),
            HostedState::Missing { .. } => None,
        }
    }

    fn real(&self) -> Option<&dyn NativeInstance> {
        match &self.state {
            HostedState::Real(instance) => Some(instance.as_ref()),
            HostedState::Missing { .. } => None,
        }
    }
}

/// The app-facing plugin host. It is deliberately `!Send`: keep it on the UI
/// thread for the lifetime of every plugin instance.
pub struct PluginHostService {
    approvals: HashMap<PluginInstanceId, (String, rizz_plugin::FileKey)>,
    registry: PluginRegistry,
    cache: ScanCache,
    scan_service: Option<ScanService>,
    search_paths: SearchPaths,
    scan_progress: Option<ScanProgress>,
    instances: RefCell<HashMap<PluginInstanceId, HostedInstance>>,
    release_tx: mpsc::Sender<ProcessorRelease>,
    release_rx: mpsc::Receiver<ProcessorRelease>,
    next_checkout: Cell<u64>,
    pending_events: RefCell<Vec<PluginHostEvent>>,
    // Even if a future backend type happens to be `Send`, this service is a
    // UI-thread object by contract: plugin instances and editors must be
    // created, serviced, and dropped there.
    _not_send: PhantomData<Rc<()>>,
}

impl std::fmt::Debug for PluginHostService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginHostService")
            .field("registry", &self.registry)
            .field("instances", &self.instances.borrow().len())
            .field("scan_running", &self.scan_running())
            .finish_non_exhaustive()
    }
}

impl PluginHostService {
    /// Creates a service with an explicit registry and cache. Register
    /// [`ClapFormat`] in the registry before calling this, or use
    /// [`Self::new_with_clap`].
    #[must_use]
    pub fn new(registry: PluginRegistry, cache: ScanCache) -> Self {
        let (release_tx, release_rx) = mpsc::channel();
        Self {
            approvals: HashMap::new(),
            registry,
            cache,
            scan_service: None,
            search_paths: SearchPaths::new(),
            scan_progress: None,
            instances: RefCell::new(HashMap::new()),
            release_tx,
            release_rx,
            next_checkout: Cell::new(1),
            pending_events: RefCell::new(Vec::new()),
            _not_send: PhantomData,
        }
    }

    /// Creates a service with the CLAP backend registered and no known
    /// plugins beyond those already in `cache`.
    #[must_use]
    pub fn new_with_clap(cache: ScanCache) -> Self {
        let mut registry = PluginRegistry::new();
        registry.register_format(Arc::new(ClapFormat::new()));
        registry.load_from_cache(&cache);
        Self::new(registry, cache)
    }

    /// The registry (known plugins and failed scan entries).
    #[must_use]
    pub fn registry(&self) -> &PluginRegistry {
        &self.registry
    }

    /// Mutable registry access for app setup. Call before or outside a scan.
    #[must_use]
    pub fn registry_mut(&mut self) -> &mut PluginRegistry {
        &mut self.registry
    }

    /// The scan cache owned by the service.
    #[must_use]
    pub fn cache(&self) -> &ScanCache {
        &self.cache
    }

    /// Replaces the cache and refreshes the registry from it.
    pub fn adopt_cache(&mut self, cache: ScanCache) {
        self.cache = cache;
        self.registry.load_from_cache(&self.cache);
    }

    /// Configures worker-thread scanning. `cache_path` is normally
    /// `ScanCache::default_path("clap-cache.json")`; the worker writes it when
    /// the scan finishes.
    pub fn configure_scanning(
        &mut self,
        scanner: ChildScanner,
        search_paths: SearchPaths,
        cache_path: impl Into<PathBuf>,
    ) {
        self.scan_service =
            Some(ScanService::for_hosted_plugins(scanner).with_cache_path(cache_path));
        self.search_paths = search_paths;
    }

    /// Scans native defaults, CLAP_PATH and configured Settings folders.
    /// Use [`Self::start_scan_in_roots`] for an isolated scan instead.
    ///
    /// # Errors
    /// [`PluginHostError::ScanNotConfigured`] or [`PluginHostError::Scan`].
    pub fn start_scan(&mut self) -> Result<(), PluginHostError> {
        self.start_scan_in_roots(&self.scan_roots())
    }

    fn scan_roots(&self) -> Vec<PathBuf> {
        SearchPaths::from_env()
            .user_folders(self.search_paths.build())
            .build()
    }

    /// Starts a scan of explicit roots (tests and custom tools). Files,
    /// bundle folders, and folders are all valid roots.
    ///
    /// # Errors
    /// [`PluginHostError::ScanNotConfigured`] or [`PluginHostError::Scan`].
    pub fn start_scan_in_roots(&mut self, roots: &[PathBuf]) -> Result<(), PluginHostError> {
        let service = self
            .scan_service
            .as_mut()
            .ok_or(PluginHostError::ScanNotConfigured)?;
        service.start(roots, self.cache.clone())?;
        self.scan_progress = None;
        Ok(())
    }

    /// Cooperatively cancels the active scan.
    pub fn cancel_scan(&self) {
        if let Some(scan) = &self.scan_service {
            scan.cancel();
        }
    }

    /// Whether a scan is active.
    #[must_use]
    pub fn scan_running(&self) -> bool {
        self.scan_service
            .as_ref()
            .is_some_and(ScanService::is_running)
    }

    /// Most recent scan progress.
    #[must_use]
    pub fn scan_progress(&self) -> Option<&ScanProgress> {
        self.scan_progress.as_ref()
    }

    /// Marks one failed file for probing again on the next scan (the Retry
    /// action). Returns `false` when no failed entry exists at `path`.
    pub fn retry_failed(&mut self, path: &Path) -> bool {
        let marked = self.cache.mark_retry(path);
        if marked {
            self.registry.load_from_cache(&self.cache);
        }
        marked
    }

    /// Marks every failed file for probing again; returns how many.
    pub fn retry_all_failed(&mut self) -> usize {
        let n = self.cache.mark_all_failed_for_retry();
        if n > 0 {
            self.registry.load_from_cache(&self.cache);
        }
        n
    }

    /// Instantiates a known CLAP plugin with a fresh instance id.
    ///
    /// # Errors
    /// [`PluginHostError::Plugin`] if the plugin is unknown, unsupported, or
    /// cannot be instantiated.
    pub fn instantiate(&mut self, plugin_id: &str) -> Result<PluginInstanceId, PluginHostError> {
        let id = PluginInstanceId::new();
        self.instantiate_with_id(plugin_id, id)?;
        Ok(id)
    }

    /// Instantiates a known CLAP plugin with an explicit instance id (used by
    /// project load). No state is loaded here; use [`Self::restore_instance`]
    /// for document restores.
    ///
    /// # Errors
    /// [`PluginHostError::DuplicateInstance`] or creation errors.
    pub fn instantiate_with_id(
        &mut self,
        plugin_id: &str,
        instance_id: PluginInstanceId,
    ) -> Result<(), PluginHostError> {
        if self.instances.borrow().contains_key(&instance_id) {
            return Err(PluginHostError::DuplicateInstance(instance_id));
        }
        let (name, instance) = self.create_instance(plugin_id, instance_id)?;
        self.instances.borrow_mut().insert(
            instance_id,
            HostedInstance {
                plugin_id: plugin_id.to_owned(),
                plugin_name: name,
                state: HostedState::Real(instance),
                checkout: None,
                active_config: None,
                remove_when_free: false,
                restart_when_free: false,
                deactivate_when_free: false,
            },
        );
        Ok(())
    }

    /// Bind explicit session consent to one instance, plugin ID and local file.
    ///
    /// # Errors
    /// No unique, current, supported local instrument in the scan cache.
    pub fn authorize_instrument(
        &mut self,
        instance: PluginInstanceId,
        plugin_id: &str,
    ) -> Result<(), String> {
        let key = self.cache.trusted_instrument(plugin_id)?;
        self.approvals
            .insert(instance, (plugin_id.to_owned(), key.clone()));
        Ok(())
    }

    /// Forget all consent when replacing a project (even for reused UUIDs).
    pub fn clear_instrument_authorizations(&mut self) {
        self.approvals.clear();
    }

    /// Check consent again before exporting a snapshot to a worker.
    #[must_use]
    pub fn instrument_authorized(&self, instance: PluginInstanceId, id: &str) -> bool {
        self.approvals.get(&instance).is_some_and(|(name, key)| {
            name == id && self.cache.trusted_instrument(id).is_ok_and(|k| k == key)
        })
    }

    /// Whether this is a live native CLAP instrument (not a placeholder).
    #[must_use]
    pub fn is_instrument(&self, instance: PluginInstanceId) -> bool {
        self.instances
            .borrow()
            .get(&instance)
            .and_then(HostedInstance::real)
            .is_some_and(|p| p.keyboard().is_some())
    }

    /// Visible, writable global controls that the instrument permits to be automated.
    #[must_use]
    pub fn instrument_automation_ids(&self, instance: PluginInstanceId) -> Vec<u32> {
        self.instances
            .borrow()
            .get(&instance)
            .and_then(HostedInstance::real)
            .filter(|p| p.keyboard().is_some())
            .map(NativeInstance::automatable)
            .unwrap_or_default()
    }

    /// Continuous automation candidates exposed by the actual effect, never
    /// inferred solely from whether its generic knob is writable.
    #[must_use]
    pub fn effect_automation_ids(&self, instance: PluginInstanceId) -> Vec<u32> {
        self.instances
            .borrow()
            .get(&instance)
            .and_then(|p| p.real())
            .filter(|p| p.keyboard().is_none())
            .map(NativeInstance::automatable)
            .unwrap_or_default()
    }

    /// Update the live keyboard. Velocity zero releases a note.
    ///
    /// # Errors
    /// Missing instrument or invalid MIDI bytes.
    pub fn instrument_note(
        &self,
        instance: PluginInstanceId,
        key: u8,
        velocity: u8,
    ) -> Result<(), String> {
        let instances = self.instances.borrow();
        let keyboard = instances
            .get(&instance)
            .and_then(HostedInstance::real)
            .and_then(NativeInstance::keyboard)
            .ok_or("Instrument unavailable")?;
        if key >= 128 || velocity >= 128 {
            return Err("Invalid MIDI key or velocity".into());
        }
        keyboard.0[key as usize].store(velocity, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    /// Release all live keys, without interrupting the score.
    pub fn instrument_panic(&self, instance: PluginInstanceId) {
        if let Some(keyboard) = self
            .instances
            .borrow()
            .get(&instance)
            .and_then(HostedInstance::real)
            .and_then(NativeInstance::keyboard)
        {
            for k in &keyboard.0 {
                k.store(0, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }

    fn create_instance(
        &self,
        plugin_id: &str,
        instance_id: PluginInstanceId,
    ) -> Result<(String, Box<dyn NativeInstance>), PluginError> {
        let desc = self
            .registry
            .find(PluginFormatId::Clap, plugin_id)
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_owned()))?;
        if desc.is_instrument {
            if !self.instrument_authorized(instance_id, plugin_id)
                || !self
                    .approvals
                    .get(&instance_id)
                    .is_some_and(|(_, key)| key.path == desc.path)
            {
                return Err(PluginError::Unsupported("Enable this trusted instrument for this session first (--trust-instruments in CLI render)".into()));
            }
        } else if !desc.is_effect || !desc.is_supported() {
            let reason = match &desc.audio_ports {
                Some(layout) => format!(
                    "unsupported audio layout (inputs {:?}, outputs {:?}): need a stereo main input and output; auxiliary buses are fine",
                    layout.inputs, layout.outputs
                ),
                None => "audio layout unknown or unusable: rescan plugins".into(),
            };
            return Err(PluginError::Unsupported(reason));
        }
        let vst3 = plugin_id.starts_with("vst3:");
        if vst3 != rizz_plugin::is_vst3_binary(&desc.path) {
            return Err(PluginError::Unsupported(
                "Plugin format mismatch. Rescan plugins.".into(),
            ));
        }
        // The registry is mutable and the project supplies only an ID. Bind
        // the exact descriptor to its own current scan before either loader
        // runs native code, even for effects that need no session consent.
        if self.cache.plugins().filter(|d| d.id == plugin_id).count() != 1
            || !self.cache.entry_for_path(&desc.path).is_some_and(|entry| {
                matches!(&entry.status, EntryStatus::Ok { plugins } if plugins.contains(desc))
                    && entry.is_current()
            })
        {
            return Err(PluginError::LoadFailed(
                "Ambiguous or stale plugin module. Rescan plugins.".into(),
            ));
        }
        let mut instance: Box<dyn NativeInstance> = if vst3 {
            Box::new(crate::vst3::VstInstance::load_for_role(
                &desc.path,
                plugin_id,
                Some(desc.is_instrument),
            )?)
        } else {
            Box::new(crate::ClapInstance::load_for_role(
                &desc.path,
                plugin_id,
                desc.is_instrument,
            )?)
        };
        if desc.is_instrument {
            instance.enable_instrument()?;
        }
        // The project format stores opaque plugin state, not a parameter
        // snapshot. Never insert a live effect whose edits we cannot save.
        if !instance.supports_state() {
            return Err(PluginError::Unsupported(format!(
                "{plugin_id} does not support state capture"
            )));
        }
        Ok((desc.name.clone(), instance))
    }

    /// Restores one instance from a document slot. Instantiation failure does
    /// not fail project load: it creates a missing-plugin placeholder that
    /// passes audio through and preserves `state` byte-for-byte (R-PLUG-04).
    ///
    /// State loading happens before activation. A rejected blob is preserved
    /// just like a missing plugin; the failed instance is never published.
    pub fn restore_instance(
        &mut self,
        plugin_id: &str,
        plugin_name: &str,
        instance_id: PluginInstanceId,
        state: Option<&[u8]>,
    ) -> RestoreOutcome {
        if self.instances.borrow().contains_key(&instance_id) {
            return RestoreOutcome::Missing(format!("duplicate plugin instance id {instance_id}"));
        }
        let preserve = |error: &PluginError| HostedState::Missing {
            reason: error.to_string(),
            state: state.map(<[u8]>::to_vec),
        };
        let (name, hosted, outcome) = match self.create_instance(plugin_id, instance_id) {
            Ok((name, mut instance)) => {
                if let Some(bytes) = state
                    && let Err(error) = instance.load_state(bytes)
                {
                    (
                        name,
                        preserve(&error),
                        RestoreOutcome::StateError(error.to_string()),
                    )
                } else {
                    (name, HostedState::Real(instance), RestoreOutcome::Restored)
                }
            }
            Err(error) => (
                plugin_id.to_owned(),
                preserve(&error),
                RestoreOutcome::Missing(error.to_string()),
            ),
        };
        self.instances.borrow_mut().insert(
            instance_id,
            HostedInstance {
                plugin_id: plugin_id.to_owned(),
                plugin_name: if plugin_name.is_empty() {
                    name
                } else {
                    plugin_name.to_owned()
                },
                state: hosted,
                checkout: None,
                active_config: None,
                remove_when_free: false,
                restart_when_free: false,
                deactivate_when_free: false,
            },
        );
        outcome
    }

    /// Restores every CLAP instance referenced by `doc` (track and master
    /// chains). Intended for a freshly opened project on a service with no
    /// existing instances.
    pub fn restore_instances_from_document(
        &mut self,
        doc: &Document,
    ) -> Vec<InstanceRestoreReport> {
        let mut reports = Vec::new();
        let mut restore_chain = |devices: &[Arc<DeviceSlot>]| {
            for slot in devices {
                if let DeviceKind::Clap {
                    plugin_id,
                    plugin_name,
                    instance,
                    state,
                } = slot.kind()
                {
                    let outcome = self.restore_instance(
                        plugin_id,
                        plugin_name,
                        *instance,
                        state.as_ref().map(Blob::as_bytes),
                    );
                    reports.push(InstanceRestoreReport {
                        device: slot.id(),
                        instance: *instance,
                        outcome,
                    });
                }
            }
        };
        for track in doc.tracks() {
            restore_chain(track.devices());
        }
        restore_chain(doc.master().devices());
        reports
    }

    /// Display name of a hosted instance.
    #[must_use]
    pub fn instance_name(&self, instance: PluginInstanceId) -> Option<String> {
        self.instances
            .borrow()
            .get(&instance)
            .map(|h| h.plugin_name.clone())
    }

    /// Stable plugin id backing a hosted instance.
    #[must_use]
    pub fn instance_plugin_id(&self, instance: PluginInstanceId) -> Option<String> {
        self.instances
            .borrow()
            .get(&instance)
            .map(|h| h.plugin_id.clone())
    }

    /// Whether `instance` is a missing-plugin placeholder.
    #[must_use]
    pub fn is_missing(&self, instance: PluginInstanceId) -> bool {
        self.instances
            .borrow()
            .get(&instance)
            .is_some_and(|h| matches!(h.state, HostedState::Missing { .. }))
    }

    /// Whether the real plugin instance is currently activated.
    #[must_use]
    pub fn is_active(&self, instance: PluginInstanceId) -> bool {
        self.instances
            .borrow()
            .get(&instance)
            .and_then(HostedInstance::real)
            .is_some_and(NativeInstance::is_active)
    }

    /// Instances whose processors are currently checked out by plans. The app
    /// can use this during shutdown diagnostics; normally retirement is
    /// handled automatically.
    #[must_use]
    pub fn checked_out_instances(&self) -> Vec<PluginInstanceId> {
        self.instances
            .borrow()
            .iter()
            .filter_map(|(id, h)| h.checkout.map(|_| *id))
            .collect()
    }

    /// Checks out the RT processor for an already-hosted instance, activating
    /// it on the calling UI thread when needed. This method is synchronous
    /// and must only be called by plan compilation on that thread.
    ///
    /// # Errors
    /// [`PluginHostError::UnknownInstance`], [`PluginHostError::MissingPlugin`],
    /// activation errors, or [`PluginHostError::ProcessorBusy`] when the
    /// processor is still in a live/retiring plan.
    pub fn processor_for_instance(
        &self,
        instance_id: PluginInstanceId,
        sample_rate: u32,
        max_block: usize,
    ) -> Result<HostedPluginDevice, PluginHostError> {
        let (processor, latency_samples) =
            self.checkout_processor(instance_id, sample_rate, max_block)?;
        Ok(HostedPluginDevice {
            instance: instance_id,
            processor,
            latency_samples,
        })
    }

    /// Typed checkout retains the native event interface for instrument nodes.
    ///
    /// # Errors
    /// Same as [`Self::processor_for_instance`].
    pub fn checkout_processor(
        &self,
        instance_id: PluginInstanceId,
        sample_rate: u32,
        max_block: usize,
    ) -> Result<(Box<ManagedProcessor>, u32), PluginHostError> {
        let device = self.checkout_layout(instance_id, sample_rate, max_block, false)?;
        Ok((device.processor, device.latency_samples))
    }

    /// Request the first auxiliary input on the owning UI thread. The caller
    /// must surface `refusal` if the host could only activate the main buses.
    ///
    /// # Errors
    /// Same as [`Self::processor_for_instance`]. Instruments cannot be keyed.
    pub fn checkout_keyed_effect(
        &self,
        instance_id: PluginInstanceId,
        sample_rate: u32,
        max_block: usize,
    ) -> Result<KeyedCheckout, PluginHostError> {
        self.checkout_layout(instance_id, sample_rate, max_block, true)
    }

    fn checkout_layout(
        &self,
        instance_id: PluginInstanceId,
        sample_rate: u32,
        max_block: usize,
        keyed: bool,
    ) -> Result<KeyedCheckout, PluginHostError> {
        if sample_rate == 0 || max_block == 0 || max_block > u32::MAX as usize {
            return Err(PluginHostError::InvalidActivationConfig {
                sample_rate,
                max_block,
            });
        }
        self.drain_releases();
        let mut instances = self.instances.borrow_mut();
        let hosted = instances
            .get_mut(&instance_id)
            .ok_or(PluginHostError::UnknownInstance(instance_id))?;
        if let HostedState::Missing { reason, .. } = &hosted.state {
            return Err(PluginHostError::MissingPlugin {
                instance: instance_id,
                reason: reason.clone(),
            });
        }
        if hosted.checkout.is_some() {
            return Err(PluginHostError::ProcessorBusy(instance_id));
        }
        let HostedInstance {
            state,
            checkout: checkout_slot,
            active_config,
            ..
        } = hosted;
        let HostedState::Real(instance) = state else {
            unreachable!("missing state handled above");
        };
        if keyed && instance.keyboard().is_some() {
            return Err(PluginError::Unsupported("Instrument sidechain requested".into()).into());
        }
        let wanted = (sample_rate, max_block, keyed);
        let mut refusal = None;
        if *active_config != Some(wanted) {
            if instance.is_active() {
                instance.deactivate();
            }
            if instance.is_active() {
                return Err(PluginHostError::ProcessorBusy(instance_id));
            }
            *active_config = None;
            if keyed {
                refusal = instance.activate_keyed(sample_rate, max_block as u32)?;
            } else {
                instance.activate(sample_rate, max_block as u32)?;
            }
            *active_config = Some((sample_rate, max_block, keyed && refusal.is_none()));
        }
        let processor = instance.checkout()?;
        let latency = instance.latency_samples();
        let checkout = self.next_checkout.get();
        self.next_checkout.set(checkout.wrapping_add(1).max(1));
        *checkout_slot = Some(checkout);
        Ok(KeyedCheckout {
            processor: Box::new(ManagedProcessor {
                inner: Some(processor),
                keyboard: instance.keyboard().cloned(),
                instance: instance_id,
                checkout,
                releases: self.release_tx.clone(),
            }),
            latency_samples: latency,
            refusal,
        })
    }

    /// Asks the instance to deactivate/reactivate, normally in response to
    /// `RestartRequested` or `LatencyChanged`.
    ///
    /// If a processor is checked out, removal of the device from a transitional
    /// compile is the only way to make the engine release it: compile and
    /// install a document without this device, wait for
    /// [`PluginHostEvent::ProcessorReleased`] / [`PluginHostEvent::RestartReady`],
    /// then compile the full document again. `rizz_engine::plugin_node`
    /// provides a helper for constructing that transitional document.
    pub fn restart_instance(
        &self,
        instance_id: PluginInstanceId,
    ) -> Result<RestartRequestResult, PluginHostError> {
        self.drain_releases();
        let mut instances = self.instances.borrow_mut();
        let hosted = instances
            .get_mut(&instance_id)
            .ok_or(PluginHostError::UnknownInstance(instance_id))?;
        if hosted.real_mut().is_none() {
            return Err(PluginHostError::MissingPlugin {
                instance: instance_id,
                reason: "missing plugin".into(),
            });
        }
        if hosted.checkout.is_some() {
            hosted.restart_when_free = true;
            return Ok(RestartRequestResult::PendingRetirement);
        }
        if let Some(instance) = hosted.real_mut() {
            instance.deactivate();
        }
        hosted.active_config = None;
        hosted.restart_when_free = false;
        Ok(RestartRequestResult::Ready)
    }

    /// Deactivates an instance when its processor is free, or defers the
    /// deactivation until retirement. The instance remains hosted and can be
    /// activated again by a later compile.
    pub fn deactivate_instance(
        &self,
        instance_id: PluginInstanceId,
    ) -> Result<(), PluginHostError> {
        self.drain_releases();
        let mut instances = self.instances.borrow_mut();
        let hosted = instances
            .get_mut(&instance_id)
            .ok_or(PluginHostError::UnknownInstance(instance_id))?;
        if hosted.checkout.is_some() {
            hosted.deactivate_when_free = true;
            return Ok(());
        }
        if let Some(instance) = hosted.real_mut() {
            instance.deactivate();
        }
        hosted.active_config = None;
        Ok(())
    }

    /// Removes an instance. If its processor is still checked out, removal is
    /// deferred until the engine retires it; close any editor immediately as
    /// required when the device is removed (R-PLUG-05).
    pub fn remove_instance(&mut self, instance_id: PluginInstanceId) -> RemoveInstanceResult {
        self.drain_releases();
        let mut instances = self.instances.borrow_mut();
        let Some(hosted) = instances.get_mut(&instance_id) else {
            return RemoveInstanceResult::NotFound;
        };
        if hosted.checkout.is_some() {
            hosted.remove_when_free = true;
            if let Some(instance) = hosted.real_mut() {
                instance.close_editor();
            }
            return RemoveInstanceResult::PendingRetirement;
        }
        drop(instances.remove(&instance_id));
        drop(instances);
        self.push_event(PluginHostEvent::InstanceRemoved {
            instance: instance_id,
        });
        RemoveInstanceResult::Removed
    }

    /// Captures the current state blob for one instance on the plugin's main
    /// thread. Missing placeholders return their original blob unchanged.
    /// If edits are pending, keep the document dirty and retry after further
    /// processing. For a bypassed effect, retire the processor and poll so
    /// deactivation can flush edits. Do not wait for a callback on this thread.
    ///
    /// # Errors
    /// Plugin state errors or unknown instance.
    pub fn capture_state(
        &self,
        instance_id: PluginInstanceId,
    ) -> Result<Option<Vec<u8>>, PluginHostError> {
        let mut instances = self.instances.borrow_mut();
        let hosted = instances
            .get_mut(&instance_id)
            .ok_or(PluginHostError::UnknownInstance(instance_id))?;
        match &mut hosted.state {
            HostedState::Real(instance) => instance.save_state().map(Some).map_err(Into::into),
            HostedState::Missing { state, .. } => Ok(state.clone()),
        }
    }

    /// Returns a copy of `doc` with every hosted CLAP state blob refreshed for
    /// saving (R-PLUG-04). Missing plugins keep their original blob untouched,
    /// so the blob survives a re-save even when the plugin is not installed.
    /// Do not commit this snapshot if `failures` is nonempty: it includes
    /// pending edits (see [`Self::capture_state`]) as well as plugin errors.
    #[must_use]
    pub fn capture_states_into_document(&self, doc: &Document) -> StateCapture {
        let mut captured = 0;
        let mut missing_preserved = 0;
        let mut failures = Vec::new();
        let capture_chain = |devices: &[Arc<DeviceSlot>],
                             captured: &mut usize,
                             missing: &mut usize,
                             failures: &mut Vec<StateCaptureFailure>|
         -> (Vec<Arc<DeviceSlot>>, bool) {
            let mut changed = false;
            let out = devices
                .iter()
                .map(|slot| {
                    let DeviceKind::Clap { instance, .. } = slot.kind() else {
                        return Arc::clone(slot);
                    };
                    let was_missing = self.is_missing(*instance);
                    match self.capture_state(*instance) {
                        Ok(state) => {
                            if was_missing {
                                *missing += 1;
                            } else {
                                *captured += 1;
                            }
                            let mut kind = slot.kind().clone();
                            if let DeviceKind::Clap {
                                state: slot_state, ..
                            } = &mut kind
                            {
                                *slot_state = state.map(Blob::new);
                            }
                            changed = true;
                            Arc::new(slot.as_ref().clone().with_kind(kind))
                        }
                        Err(e) => {
                            failures.push(StateCaptureFailure {
                                device: slot.id(),
                                instance: *instance,
                                error: e.to_string(),
                            });
                            Arc::clone(slot)
                        }
                    }
                })
                .collect();
            (out, changed)
        };

        let mut tracks = Vec::with_capacity(doc.tracks().len());
        for track in doc.tracks() {
            let (devices, changed) = capture_chain(
                track.devices(),
                &mut captured,
                &mut missing_preserved,
                &mut failures,
            );
            if changed {
                tracks.push(Arc::new(track.as_ref().clone().with_devices(devices)));
            } else {
                tracks.push(Arc::clone(track));
            }
        }
        let (master_devices, master_changed) = capture_chain(
            doc.master().devices(),
            &mut captured,
            &mut missing_preserved,
            &mut failures,
        );
        let mut document = doc.clone().with_tracks(tracks);
        if master_changed {
            document = document.with_master(Arc::new(
                doc.master().as_ref().clone().with_devices(master_devices),
            ));
        }
        StateCapture {
            document,
            captured,
            missing_preserved,
            failures,
        }
    }

    /// Generic, UI-consumable parameter snapshot (R-PLUG-03).
    ///
    /// # Errors
    /// Unknown or missing instance.
    pub fn generic_params(
        &self,
        instance_id: PluginInstanceId,
    ) -> Result<Vec<GenericParam>, PluginHostError> {
        let instances = self.instances.borrow();
        let hosted = instances
            .get(&instance_id)
            .ok_or(PluginHostError::UnknownInstance(instance_id))?;
        let Some(instance) = hosted.real() else {
            return Err(PluginHostError::MissingPlugin {
                instance: instance_id,
                reason: "missing plugin".into(),
            });
        };
        Ok(param_ui::generic_params(instance))
    }

    /// Sets a plain parameter value from the host. The value reaches the
    /// processor at sample offset 0 of its next block (R-PLUG-03).
    pub fn set_param(
        &self,
        instance_id: PluginInstanceId,
        param: PluginParamId,
        value: f64,
    ) -> Result<(), PluginHostError> {
        let instances = self.instances.borrow();
        let hosted = instances
            .get(&instance_id)
            .ok_or(PluginHostError::UnknownInstance(instance_id))?;
        let Some(instance) = hosted.real() else {
            return Err(PluginHostError::MissingPlugin {
                instance: instance_id,
                reason: "missing plugin".into(),
            });
        };
        instance.try_set_param(param, value)?;
        Ok(())
    }

    /// Sets a parameter from its normalized generic-UI control position.
    pub fn set_param_normalized(
        &self,
        instance_id: PluginInstanceId,
        param: PluginParamId,
        normalized: f64,
    ) -> Result<(), PluginHostError> {
        let info = self
            .generic_params(instance_id)?
            .into_iter()
            .find(|p| p.info.id == param)
            .ok_or_else(|| {
                PluginError::NotFound(format!("parameter {param} on instance {instance_id}"))
            })?;
        self.set_param(
            instance_id,
            param,
            param_ui::denormalize_param(&info.info, normalized),
        )
    }

    /// Whether the plugin has an editor.
    #[must_use]
    pub fn has_editor(&self, instance_id: PluginInstanceId) -> bool {
        self.instances
            .borrow()
            .get(&instance_id)
            .and_then(HostedInstance::real)
            .is_some_and(PluginInstance::has_editor)
    }

    /// Whether an editor is currently open.
    #[must_use]
    pub fn is_editor_open(&self, instance_id: PluginInstanceId) -> bool {
        self.instances
            .borrow()
            .get(&instance_id)
            .and_then(HostedInstance::real)
            .is_some_and(NativeInstance::is_editor_open)
    }

    /// Opens the plugin editor with the required title
    /// `"<Track> — <Plugin>"` (R-PLUG-05). Pass `None` for a service/plugin
    /// owned top level. Only Win32 supports a caller-provided parent.
    pub fn open_editor(
        &self,
        instance_id: PluginInstanceId,
        track_name: &str,
        parent: Option<RawEditorParent>,
    ) -> Result<(), PluginHostError> {
        let mut instances = self.instances.borrow_mut();
        let hosted = instances
            .get_mut(&instance_id)
            .ok_or(PluginHostError::UnknownInstance(instance_id))?;
        let title = format!("{} — {}", track_name, hosted.plugin_name);
        let Some(instance) = hosted.real_mut() else {
            return Err(PluginHostError::MissingPlugin {
                instance: instance_id,
                reason: "missing plugin".into(),
            });
        };
        instance.open_editor(EditorParent::from_raw(
            parent.unwrap_or(RawEditorParent::Floating),
            title,
        ))?;
        Ok(())
    }

    /// Closes the plugin editor if open.
    pub fn close_editor(&self, instance_id: PluginInstanceId) {
        if let Some(hosted) = self.instances.borrow_mut().get_mut(&instance_id)
            && let Some(instance) = hosted.real_mut()
        {
            instance.close_editor();
        }
    }

    /// Services scan events, processor-retirement messages, plugin callbacks,
    /// and plugin-initiated parameter changes. Call at least once per UI frame
    /// (R-PLUG-06).
    pub fn poll(&mut self) -> Vec<PluginHostEvent> {
        self.drain_releases();
        self.poll_scan();
        self.poll_instances();
        std::mem::take(self.pending_events.get_mut())
    }

    fn push_event(&self, event: PluginHostEvent) {
        self.pending_events.borrow_mut().push(event);
    }

    fn drain_releases(&self) {
        while let Ok(release) = self.release_rx.try_recv() {
            let mut removed = false;
            let mut restart_ready = false;
            let mut matched = false;
            {
                let mut instances = self.instances.borrow_mut();
                if let Some(hosted) = instances.get_mut(&release.instance)
                    && hosted.checkout == Some(release.checkout)
                {
                    matched = true;
                    hosted.checkout = None;
                    if hosted.remove_when_free {
                        instances.remove(&release.instance);
                        removed = true;
                    } else {
                        // CLAP activation owns exactly one audio processor.
                        // Once that processor has been retired there is no
                        // processor object left to check out, so the instance
                        // must be deactivated before any future compile can
                        // activate it again. This is also what makes a plain
                        // remove/reinsert or a restart retry safe.
                        if let Some(instance) = hosted.real_mut() {
                            instance.deactivate();
                        }
                        hosted.active_config = None;
                        restart_ready = hosted.restart_when_free;
                        hosted.restart_when_free = false;
                        hosted.deactivate_when_free = false;
                    }
                }
            }
            if matched {
                self.push_event(PluginHostEvent::ProcessorReleased {
                    instance: release.instance,
                });
            }
            if removed {
                self.push_event(PluginHostEvent::InstanceRemoved {
                    instance: release.instance,
                });
            } else if restart_ready {
                self.push_event(PluginHostEvent::RestartReady {
                    instance: release.instance,
                });
            }
        }
    }

    fn poll_scan(&mut self) {
        let Some(scan) = &mut self.scan_service else {
            return;
        };
        for event in scan.poll() {
            match event {
                ScanServiceEvent::Progress(progress) => {
                    self.scan_progress = Some(progress.clone());
                    self.push_event(PluginHostEvent::ScanProgress(progress));
                }
                ScanServiceEvent::Finished {
                    cache,
                    summary,
                    canceled,
                    cache_save_error,
                } => {
                    self.adopt_cache(cache);
                    self.push_event(PluginHostEvent::ScanFinished {
                        summary,
                        canceled,
                        cache_save_error,
                    });
                }
                ScanServiceEvent::WorkerLost => {
                    self.push_event(PluginHostEvent::ScanWorkerLost);
                }
            }
        }
    }

    fn poll_instances(&self) {
        let mut instances = self.instances.borrow_mut();
        for (id, hosted) in instances.iter_mut() {
            let Some(instance) = hosted.real_mut() else {
                continue;
            };
            let editor_was_open = instance.is_editor_open();
            let requests = instance.poll_main_thread();
            let changes = instance.take_param_changes();
            let editor_open = instance.is_editor_open();
            if editor_was_open && !editor_open {
                self.push_event(PluginHostEvent::EditorClosed { instance: *id });
            }
            if requests.restart {
                self.push_event(PluginHostEvent::RestartRequested { instance: *id });
            }
            if requests.process {
                self.push_event(PluginHostEvent::ProcessRequested { instance: *id });
            }
            if requests.latency_changed {
                self.push_event(PluginHostEvent::LatencyChanged {
                    instance: *id,
                    latency_samples: instance.latency_samples(),
                });
            }
            if requests.params_rescan {
                self.push_event(PluginHostEvent::ParamsRescan { instance: *id });
            }
            if requests.state_dirty {
                self.push_event(PluginHostEvent::StateDirty { instance: *id });
            }
            for change in changes {
                let event = match change {
                    PluginParamChange::GestureBegin(param) => PluginHostEvent::ParamGestureBegin {
                        instance: *id,
                        param,
                    },
                    PluginParamChange::Value(param, value) => PluginHostEvent::ParamValueChanged {
                        instance: *id,
                        param,
                        value,
                    },
                    PluginParamChange::GestureEnd(param) => PluginHostEvent::ParamGestureEnd {
                        instance: *id,
                        param,
                    },
                };
                self.push_event(event);
            }
        }
    }
}

impl Drop for PluginHostService {
    fn drop(&mut self) {
        self.cancel_scan();
        self.drain_releases();
        let mut instances = self.instances.borrow_mut();
        let free: Vec<PluginInstanceId> = instances
            .iter()
            .filter_map(|(id, h)| (h.checkout.is_none()).then_some(*id))
            .collect();
        for id in free {
            if let Some(mut hosted) = instances.remove(&id)
                && let Some(instance) = hosted.real_mut()
            {
                instance.deactivate();
            }
        }
        if !instances.is_empty() {
            // A processor is still alive in a plan. Dropping the main-thread
            // instance first would violate the CLAP lifetime ordering. Leak
            // the remaining instances instead; correct shutdown retires all
            // plans and polls once before dropping the service (see the
            // module documentation).
            std::mem::forget(std::mem::take(&mut *instances));
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn settings_augment_native_and_environment_paths() {
    // Exercise the same setup as the GUI, without loading any installed plugins
    // or mutating the environment of concurrent tests.
    if std::env::var_os("RIZZ_TEST_PATHS").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "host_service::settings_augment_native_and_environment_paths",
            ])
            .env("RIZZ_TEST_PATHS", "1")
            .env("HOME", "/home/music")
            .env("XDG_DATA_HOME", "/local/data")
            .env_remove("LOCALAPPDATA")
            .env("COMMONPROGRAMFILES", "/ignored")
            .env("CLAP_PATH", "/opt/Effects::/home/music/.clap/:/opt/Synths")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let mut service = PluginHostService::new_with_clap(ScanCache::new());
    let cache = ScanCache::default_path("clap-cache.json").unwrap();
    assert_eq!(
        cache,
        Path::new("/local/data/RizzDAW/plugins/clap-cache.json")
    );
    service.configure_scanning(
        ChildScanner::new("unused"),
        SearchPaths::new().user_folders(["/opt/Effects", "/opt/effects"]),
        cache,
    );
    assert_eq!(
        service.scan_roots(),
        [
            "/home/music/.clap",
            "/usr/lib/clap",
            "/usr/local/lib/clap",
            "/opt/Effects",
            "/opt/Synths",
            "/opt/effects"
        ]
        .map(PathBuf::from)
    );
}
