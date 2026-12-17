//! Device and plan ownership. Only `Renderer::process` runs on the RT thread.

use std::collections::HashMap;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use rizz_audio_io::{
    AudioBackend, AudioEvent, AudioIo, AudioIoConfig, AudioRenderer, AudioSettings, CpalBackend,
    IoState, fake::FakeBackend,
};
use rizz_core::edit::{EditCommand, TrackMix};
use rizz_core::engine_api::{EngineCommandSink, EngineStatus, MeterTarget, SinkError};
use rizz_core::time::{ConstantTempoMap, TimeMap};
use rizz_core::{Document, PluginInstanceId, Samples, TrackId};
use rizz_engine::plugin_node::ClapPluginProvider;
use rizz_engine::{
    Collector, CompileIssueKind, DspProcessorFactory, Engine, EngineConfig, EngineHandle,
    EngineParts, MIX_PAN_SLOT, MIX_VOLUME_SLOT, MediaCacheProvider, RenderPlan, VOLUME_FLOOR_DB,
    compile, recompile,
};
use rizz_media::MediaCache;
use rizz_plugin_clap::host_service::PluginHostService;
use rizz_ui::model::{Banner, EngineStatusSnapshot, MeterReading, TransportCmd};

const MAX_BLOCK: usize = 4096;
mod bass;
mod forge;
mod pages;
mod prepared;
pub mod soak;
const RESET_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
enum Recovery {
    Ready,
    Reset(Instant),
    Drain(Instant),
    Blocked,
}

#[derive(Clone, Copy, Default)]
enum Checkout {
    #[default]
    Ready,
    Waiting(PluginInstanceId, Instant),
    RetryRequired,
}

struct KeyRestart {
    started: Instant,
    restoring: bool,
}

struct Replacement {
    handle: EngineHandle,
    collector: Collector,
    config: EngineConfig,
}

fn engine(rate: u32) -> Result<(Engine, Replacement), String> {
    let config = EngineConfig::new(rate, MAX_BLOCK);
    let EngineParts {
        engine,
        handle,
        retired,
    } = Engine::create(config).map_err(|e| e.to_string())?;
    let collector = Collector::spawn(retired).map_err(|e| e.to_string())?;
    Ok((
        engine,
        Replacement {
            handle,
            collector,
            config,
        },
    ))
}

struct Renderer {
    engine: Engine,
    replacements: mpsc::Sender<Result<Replacement, String>>,
}

impl AudioRenderer for Renderer {
    // The bridge calls this even when the format is unchanged and prepare
    // is skipped. Invalidate work before a replacement's first callback.
    fn driver_changed(&mut self) {
        self.engine.invalidate_playback();
    }

    // AudioIo calls prepare exclusively, *off* the callback, before stream.play().
    // The engine internally chunks large device buffers. A size-only change
    // therefore needs neither a new engine nor a new plugin activation.
    fn prepare(&mut self, rate: u32, _: usize) {
        if self.engine.config().sample_rate != rate || self.engine.status().snapshot().fault_reset {
            let next = engine(rate).map(|(new, parts)| {
                self.engine = new;
                parts
            });
            let _ = self.replacements.send(next);
        }
    }

    fn process(&mut self, out: &mut [&mut [f32]], frames: usize) {
        self.engine.process_block(out, frames);
    }
}

/// Drop in declaration order: close stream / join null driver (drops Engine),
/// release the queued and last-submitted plans, then stop and drain collector.
/// The UI host in `Session` outlives this entire object.
pub(crate) struct Audio {
    pub io: AudioIo,
    handle: EngineHandle,
    pub plan: Option<Arc<RenderPlan>>,
    pub(crate) bass: bass::Readings,
    draft_bass: bass::Readings,
    collector: Collector,
    replacements: mpsc::Receiver<Result<Replacement, String>>,
    pub pages: pages::Pages,
    config: EngineConfig,
    backend_status: Arc<EngineStatus>,
    recovery: Recovery,
    checkout: Checkout,
    key_restart: Option<KeyRestart>,
    awaiting_play: bool,
    pub null: bool,
    pub meters: HashMap<TrackId, MeterReading>,
    pub master: MeterReading,
    pub scope: Vec<f32>,
    pub cache: Arc<MediaCache>,
    pub rebuild: bool,
    pending_transport: Vec<TransportCmd>,
    exact: prepared::Replay,
    forge: forge::Verifier,
    pub submissions: u64,
}

impl Audio {
    pub fn new(null: bool, settings: &AudioSettings) -> Result<Self, String> {
        let backend: Box<dyn AudioBackend> = if null {
            // No host enumeration, even on a machine without a sound card.
            Box::new(FakeBackend::new())
        } else {
            match CpalBackend::new() {
                Ok(b) => Box::new(b),
                Err(e) => {
                    tracing::warn!("No output backend: {e}");
                    Box::new(FakeBackend::new())
                }
            }
        };
        Self::with_backend(backend, null, settings)
    }

    pub(crate) fn with_backend(
        backend: Box<dyn AudioBackend>,
        null: bool,
        settings: &AudioSettings,
    ) -> Result<Self, String> {
        let rate = settings
            .sample_rate
            .filter(|r| matches!(r, 44_100 | 48_000))
            .unwrap_or(48_000);
        let (
            engine,
            Replacement {
                handle,
                collector,
                config,
            },
        ) = engine(rate)?;
        let (tx, replacements) = mpsc::channel();
        // Backend xruns are independent of engine load overruns across rate changes.
        let backend_status = Arc::new(EngineStatus::new());
        let mut io = AudioIo::new(
            backend,
            Box::new(Renderer {
                engine,
                replacements: tx,
            }),
            backend_status.clone(),
            AudioIoConfig {
                null_sample_rate: rate,
                null_block: settings.requested_buffer(),
                ..Default::default()
            },
        );
        if !null && let Err(e) = io.open(settings.clone()) {
            tracing::warn!("Opening output failed: {e}");
        }
        Ok(Self {
            io,
            handle,
            plan: None,
            bass: Default::default(),
            draft_bass: Default::default(),
            collector,
            replacements,
            pages: pages::Pages::new(),
            config,
            backend_status,
            recovery: Recovery::Ready,
            checkout: Checkout::Ready,
            key_restart: None,
            awaiting_play: false,
            null,
            meters: HashMap::new(),
            master: MeterReading::default(),
            scope: Vec::new(),
            cache: Arc::new(MediaCache::new()),
            rebuild: true,
            pending_transport: Vec::new(),
            exact: prepared::Replay::default(),
            forge: forge::Verifier::default(),
            submissions: 0,
        })
    }

    pub fn rate(&self) -> u32 {
        self.config.sample_rate
    }

    /// Only describe the negotiated layout once the callback has installed
    /// this document's plan. A pending edit can change the bus request.
    pub fn plugin_key_refusal(&self, device: rizz_core::DeviceId) -> Option<&str> {
        if self.rebuild
            || self.pages.preparing()
            || self.key_restart.is_some()
            || !matches!(self.checkout, Checkout::Ready)
            || !matches!(self.recovery, Recovery::Ready)
        {
            return None;
        }
        rizz_vm::parameter::telemetry::key_refusal(
            self.plan.as_deref()?,
            self.handle.installed_generation()?,
            device,
        )
    }

    pub fn status(&self) -> EngineStatusSnapshot {
        let mut status = self.handle.status().snapshot();
        let backend = self.backend_status.snapshot();
        status.sample_rate = self.rate();
        // Settings shows device frames, not the last engine sub-block (or
        // MAX_BLOCK before the first callback). Null publishes its cadence too.
        status.block_size = backend.block_size;
        status.xrun_count += backend.xrun_count;
        status.fault_reset |= backend.fault_reset || !matches!(self.recovery, Recovery::Ready);
        status
    }

    pub fn banner(&self) -> Option<Banner> {
        match self.io.state() {
            // The native loss banner has actual Reconnect / Choose actions.
            IoState::Running { .. } | IoState::Lost { .. } => None,
            IoState::Null => Some(Banner::NullAudio),
        }
    }

    pub fn transport(&mut self, cmd: TransportCmd) {
        if self.interrupt_playback(cmd) {
            return;
        }
        // A stalled disk may defer submission across many UI frames. Keep
        // the final scrub point and never accumulate an unbounded backlog.
        if self.pages.enabled || self.key_restart.is_some() {
            if matches!(cmd, TransportCmd::Seek(_))
                && matches!(self.pending_transport.last(), Some(TransportCmd::Seek(_)))
            {
                self.pending_transport.pop();
            }
            if self.pending_transport.len() >= 64 {
                self.pending_transport.clear();
                self.pending_transport.push(TransportCmd::Stop);
                self.pages.transport_overflow = true;
                return;
            }
        }
        if matches!(cmd, TransportCmd::Play) {
            self.rebuild |= self.pages.retry;
            self.awaiting_play = false;
            if matches!(self.checkout, Checkout::RetryRequired) {
                self.checkout = Checkout::Ready;
                if let Some(restart) = &mut self.key_restart {
                    restart.started = Instant::now();
                }
                self.rebuild = true;
            }
            if matches!(self.recovery, Recovery::Blocked) {
                self.recovery = Recovery::Reset(Instant::now());
                self.rebuild = true;
            }
        }
        // Flush only *after* this frame's plan (seeks use its tempo map).
        self.pending_transport.push(cmd);
    }

    pub fn pending(&self) -> bool {
        !matches!(self.recovery, Recovery::Blocked)
            && (self.rebuild
                || self.key_restart.is_some()
                || self.pages.preparing()
                || self.exact.pending()
                || !self.pending_transport.is_empty())
    }

    fn adopt(&mut self, next: Replacement) {
        self.cancel_playback();
        // Renderer::prepare has already destroyed the old consumer. Drop
        // the producer (queued plans), UI pin and finally drain the collector.
        self.handle = next.handle;
        self.pages.cancel();
        self.checkout = Checkout::Ready;
        self.key_restart = None;
        self.plan = None;
        self.collector = next.collector;
        self.config = next.config;
        self.pages.rate_pending |= self.pages.wrong_rate(self.rate());
        self.rebuild = true;
    }

    fn block(&mut self, cause: &str) -> String {
        self.cancel_playback();
        self.pages.cancel();
        self.recovery = Recovery::Blocked;
        self.pending_transport.clear();
        self.rebuild = false;
        format!(
            "Audio reset failed: {cause}. Check the output device and plugins, then press Play to retry."
        )
    }

    fn reset(&mut self, start: Instant) -> Result<(), String> {
        // Backend panics need not have reached the engine's catch boundary.
        // Force the same full replacement in either case, off the callback.
        self.handle.status().set_fault_reset(true);
        if self.io.try_reprepare() {
            let next = self
                .replacements
                .try_recv()
                .map_err(|_| self.block("missing replacement engine"))?
                .map_err(|e| self.block(&e))?;
            self.handle.status().set_fault_reset(false);
            self.adopt(next);
            self.recovery = Recovery::Drain(start);
            // A processor that faults even while stopped must not trigger
            // an unbounded engine/collector creation loop every UI frame.
            if self.awaiting_play {
                return Err(self.block("another fault occurred before playback resumed"));
            }
        }
        Ok(())
    }

    /// Poll off-RT. A rate change drops the old collector before host.poll(),
    /// so the host can re-activate the released processors at the new rate.
    pub fn poll(&mut self, doc: &Document) -> Result<bool, String> {
        self.refresh_playback();
        self.io.poll();
        let mut lost = false;
        while let Some(event) = self.io.try_event() {
            tracing::info!(?event);
            if matches!(
                event,
                AudioEvent::DeviceLost { .. } | AudioEvent::DeviceChanged { .. }
            ) {
                lost = true;
            }
        }
        let old = self.status();
        let mut changed = false;
        while let Ok(replacement) = self.replacements.try_recv() {
            self.adopt(replacement?);
            changed = true;
        }
        let fault = old.fault_reset && matches!(self.recovery, Recovery::Ready);
        if fault {
            self.cancel_playback();
            self.pages.cancel();
            self.plan = None;
            self.pending_transport.clear();
            self.rebuild = true;
            self.recovery = Recovery::Reset(Instant::now());
        }
        // A second device replacement during verification sees an empty
        // engine at zero. Keep the pending musical seek from the first one.
        if (changed || fault)
            && !self
                .pending_transport
                .iter()
                .any(|c| matches!(c, TransportCmd::Seek(_)))
        {
            let map =
                ConstantTempoMap::new(doc.tempo(), old.sample_rate).map_err(|e| e.to_string())?;
            self.transport(TransportCmd::Seek(
                map.samples_to_ticks(Samples(old.position_samples)),
            ));
        }
        if changed
            && old.playing
            && !lost
            && !fault
            && !self.pending_transport.contains(&TransportCmd::Stop)
        {
            self.transport(TransportCmd::Play);
        }
        if lost {
            self.transport(TransportCmd::Stop);
        }
        if let Recovery::Reset(start) = self.recovery {
            self.reset(start)?;
        }
        self.meters.clear();
        self.master = MeterReading::default();
        while let Some(m) = self.handle.pop_meter() {
            let peak = match m.target {
                MeterTarget::Track(id) => self.meters.entry(id).or_default(),
                MeterTarget::Master => &mut self.master,
            };
            peak.peak_l = peak.peak_l.max(m.peak_l);
            peak.peak_r = peak.peak_r.max(m.peak_r);
            peak.rms_l = m.rms_l;
            peak.rms_r = m.rms_r;
        }
        self.scope.clear();
        while let Some(sample) = self.handle.pop_scope() {
            self.scope.push(sample);
        }
        Ok(changed)
    }

    fn page_failure(&mut self, cause: &str) -> String {
        if matches!(self.recovery, Recovery::Drain(_)) {
            return self.block(cause);
        }
        self.pages.cancel();
        self.pages.retry = true;
        self.rebuild = false;
        self.pending_transport.clear();
        self.transport(TransportCmd::Stop);
        format!(
            "Paged playback unavailable: {cause}. Restore the original WAV and rate, then press Play to retry, or reopen without RIZZ_PAGED_PLAYBACK."
        )
    }

    // Stop targets the audible graph even when disk I/O holds up its
    // replacement. Retain seeks for the new tempo map, and any later Play.
    fn forward_stop(&mut self) -> Result<bool, String> {
        let Some(i) = self
            .pending_transport
            .iter()
            .rposition(|c| *c == TransportCmd::Stop)
        else {
            return Ok(true);
        };
        match self.handle.transport(TransportCmd::Stop) {
            Ok(()) => {
                let mut pos = 0;
                self.pending_transport.retain(|cmd| {
                    let keep = pos > i || !matches!(cmd, TransportCmd::Play | TransportCmd::Stop);
                    pos += 1;
                    keep
                });
                Ok(true)
            }
            Err(SinkError::QueueFull) => Ok(false),
            Err(e) => Err(format!("Transport disconnected: {e:?}")),
        }
    }

    #[cfg(test)]
    pub fn flush(&mut self, doc: &Document, host: &PluginHostService) -> Result<(), String> {
        self.flush_project(doc, host, None)
    }

    /// Negotiate bus changes through the same ownership handoff as a plugin
    /// restart. Re-read the editor document after release: undo may have
    /// replaced the requested layout while the old processor was retiring.
    pub(crate) fn flush_session(
        &mut self,
        doc: &Document,
        plugins: &mut crate::plugins::Plugins,
        project: Option<&std::path::Path>,
    ) -> Result<(), String> {
        self.rebuild |= plugins.take_rebuild();
        if self.rebuild {
            self.cancel_playback();
            plugins.reconcile(doc);
            if matches!(self.recovery, Recovery::Ready)
                && let Some(plan) = self.plan.as_deref()
                && crate::plugins::slots(doc)
                    .any(|s| matches!(s.kind(), rizz_core::DeviceKind::Clap { .. }))
            {
                let changes = rizz_engine::plugin_node::plugin_key_changes(plan, doc)?;
                for instance in changes {
                    plugins.restart(instance)?;
                }
                // This frame already owns the request. A second rebuild
                // would cancel a paged transition that just began warming.
                self.rebuild |= plugins.take_rebuild();
            }
        }
        if !matches!(self.recovery, Recovery::Ready) {
            self.key_restart = None;
        } else if plugins.omits_requested_device(doc) {
            let restart = self.key_restart.get_or_insert_with(|| KeyRestart {
                started: Instant::now(),
                restoring: false,
            });
            restart.restoring = false;
            if matches!(self.checkout, Checkout::RetryRequired) {
                self.forward_stop()?;
                return Ok(());
            }
            if restart.started.elapsed() >= RESET_TIMEOUT {
                self.pages.cancel();
                // Play may already be in the engine FIFO even though the
                // last callback reported stopped. Put Stop behind it and
                // retain that Stop across queue-full retries.
                self.pending_transport.clear();
                self.pending_transport.push(TransportCmd::Stop);
                self.checkout = Checkout::RetryRequired;
                self.rebuild = false;
                self.forward_stop()?;
                return Err(
                    "Plugin sidechain is still busy. Check the plugin, then press Play to retry."
                        .into(),
                );
            }
            if !self.stopped_for_retirement()? {
                return Ok(());
            }
        } else if let Some(restart) = &mut self.key_restart {
            // The previous graph can be dry until the *full* replacement is
            // accepted. This includes paged preparation and checkout retries.
            self.rebuild |= !restart.restoring;
            restart.restoring = true;
            if !self.forward_stop()? {
                return Ok(());
            }
        }
        let transition = plugins.transition(doc);
        self.flush_project(transition.as_ref().unwrap_or(doc), &plugins.host, project)
    }

    /// A queued Play can still be outstanding when the last status said
    /// stopped. Wait for both queues, then fade the old graph before removal.
    fn stopped_for_retirement(&mut self) -> Result<bool, String> {
        if !self.forward_stop()? {
            return Ok(false);
        }
        let Some(plan) = &self.plan else {
            return Ok(true);
        };
        if self.handle.installed_generation() != Some(plan.generation())
            || !self.handle.transport_settled()
        {
            return Ok(false);
        }
        let status = self.status();
        if !status.playing {
            return Ok(true);
        }
        match self.handle.transport(TransportCmd::Stop) {
            Ok(()) => {}
            Err(SinkError::QueueFull) => return Ok(false),
            Err(e) => return Err(format!("Cannot stop for sidechain change: {e:?}")),
        }
        // Resume in musical time. Explicit seeks take priority and a later
        // user Stop cancels the queued Play via forward_stop.
        if !self
            .pending_transport
            .iter()
            .any(|c| matches!(c, TransportCmd::Seek(_)))
        {
            let tick = plan
                .time_map()
                .samples_to_ticks(Samples(status.position_samples));
            self.pending_transport.insert(0, TransportCmd::Seek(tick));
        }
        if !self.pending_transport.contains(&TransportCmd::Play) {
            self.pending_transport.push(TransportCmd::Play);
        }
        Ok(false)
    }

    /// Keep the last *submitted* plan, never a rejected draft.
    pub(crate) fn flush_project(
        &mut self,
        doc: &Document,
        host: &PluginHostService,
        project: Option<&std::path::Path>,
    ) -> Result<(), String> {
        // Session polls the host between Audio::poll and this call. If an
        // owner remains, do not compile a temporary pass-through in its place.
        if self.rebuild {
            self.cancel_playback();
            self.pages.cancel();
        }
        let recovering = match self.recovery {
            Recovery::Ready => false,
            Recovery::Blocked => return Ok(()),
            Recovery::Reset(start) | Recovery::Drain(start) if start.elapsed() >= RESET_TIMEOUT => {
                return Err(self.block("previous audio owners or playback preparation still busy"));
            }
            Recovery::Drain(_)
                if self.pages.preparing() || host.checked_out_instances().is_empty() =>
            {
                true
            }
            Recovery::Reset(_) | Recovery::Drain(_) => return Ok(()),
        };
        if !self.rebuild && matches!(self.checkout, Checkout::RetryRequired) {
            self.forward_stop()?;
            return Ok(());
        }
        if self.pages.enabled
            && (self.rebuild || self.pages.preparing() || self.pages.rate_pending)
            && !self.forward_stop()?
        {
            return Ok(());
        }
        if self.pages.rate_pending {
            return Ok(());
        }
        let plan = if self.pages.preparing() {
            self.pages.receive().map_err(|e| self.page_failure(&e))?;
            let Some(plan) = self.pages.ready.take() else {
                return Ok(());
            };
            Some(plan)
        } else if self.rebuild {
            // Polling the host is Session's job. Gate only on the instance
            // that failed checkout: unchanged devices may still be in use.
            if let Checkout::Waiting(id, start) = self.checkout
                && crate::plugins::slots(doc).any(|s| matches!(s.kind(), rizz_core::DeviceKind::Clap {instance, ..} if *instance == id))
                && host.checked_out_instances().contains(&id)
            {
                if start.elapsed() < RESET_TIMEOUT {
                    return Ok(());
                }
                self.rebuild = false;
                self.pending_transport.clear();
                self.checkout = Checkout::RetryRequired;
                return Err(format!("Plugin {id} is still busy. The audio graph was not updated. Check the plugin, then press Play to retry."));
            }
            self.checkout = Checkout::Ready;
            let Some(patches) = self.forge.poll(doc, project) else {
                self.forward_stop()?;
                return Ok(());
            };
            let provider = pages::Provider {
                pages: &self.pages,
                resident: MediaCacheProvider::new(self.cache.clone()),
            };
            let dsp = bass::Factory::verified(patches);
            let plugins = ClapPluginProvider::new(host);
            let draft = match &self.plan {
                Some(prev) => recompile(doc, &provider, &dsp, &plugins, self.config, prev),
                None => compile(doc, &provider, &dsp, &plugins, self.config),
            };
            if let Err(report) = &draft
                && let [issue] = report.errors.as_slice()
                && let CompileIssueKind::ProcessorBusy(id) = issue.kind
            {
                // Keep both the submitted Arc and the queued transport. Do
                // not send Play/Seek to the previous (possibly dry) graph.
                self.checkout = Checkout::Waiting(id, Instant::now());
                return Ok(());
            }
            let plan = draft.map_err(|report| {
                if recovering {
                    return self.block(&format!("cannot prepare playback: {:?}", report.errors));
                }
                // A terminal error after a checkout retry must not leak the
                // deferred transport to the previous graph next frame.
                self.pending_transport.clear();
                self.rebuild = false;
                self.checkout = Checkout::RetryRequired;
                format!("Cannot prepare playback: {:?}", report.errors)
            })?;
            for w in &plan.report().warnings {
                tracing::warn!("{}", w.message);
            }
            if recovering && crate::plugins::slots(doc).any(|slot| {
                matches!(slot.kind(), rizz_core::DeviceKind::Clap { instance, .. } if !host.is_missing(*instance))
                    && plan.device_available(slot.id()) != Some(true)
            }) {
                return Err(self.block("a live plugin could not be reactivated"));
            }
            // A verified main-only fallback has a real processor. A failed
            // activation does not: never resume onto that pass-through plan.
            for slot in crate::plugins::slots(doc) {
                if let rizz_core::DeviceKind::Clap {
                    instance,
                    plugin_name,
                    ..
                } = slot.kind()
                    && (self.key_restart.is_some() || plan.plugin_key_requested(slot.id()))
                    && let Some(why) = plan.plugin_checkout_error(slot.id())
                    && !host.is_missing(*instance)
                {
                    self.pending_transport.clear();
                    self.pending_transport.push(TransportCmd::Stop);
                    self.rebuild = false;
                    self.checkout = Checkout::RetryRequired;
                    self.forward_stop()?;
                    return Err(format!(
                        "Cannot activate {plugin_name}: {why}. Check the plugin, then press Play to retry."
                    ));
                }
            }
            self.draft_bass = dsp.bind(doc, &plan, self.plan.as_deref(), &self.bass);
            if plan.has_paged_media() {
                let map =
                    ConstantTempoMap::new(doc.tempo(), self.rate()).map_err(|e| e.to_string())?;
                let start = self
                    .pending_transport
                    .iter()
                    .rev()
                    .find_map(|cmd| match cmd {
                        TransportCmd::Seek(t) => Some(map.ticks_to_samples(*t).get()),
                        _ => None,
                    })
                    .unwrap_or_else(|| self.status().position_samples);
                self.pages
                    .prepare(plan, start)
                    .map_err(|e| self.page_failure(&e))?;
                self.rebuild = false;
                return Ok(());
            }
            Some(Arc::new(plan))
        } else {
            None
        };
        if let Some(plan) = plan {
            match self.handle.submit_plan(plan.clone()) {
                Ok(()) => {
                    self.pages.submitted();
                    self.bass = std::mem::take(&mut self.draft_bass);
                    self.plan = Some(plan);
                    self.rebuild = false;
                    self.submissions += 1;
                    self.recovery = Recovery::Ready;
                    if self.key_restart.as_ref().is_some_and(|r| r.restoring) {
                        self.key_restart = None;
                    }
                }
                Err(SinkError::QueueFull) => {
                    if plan.has_paged_media() {
                        self.pages.ready = Some(plan);
                    }
                    return Ok(());
                }
                Err(e) if plan.has_paged_media() => {
                    return Err(self.page_failure(&format!("Audio plan rejected: {e:?}")));
                }
                Err(e) => return Err(format!("Audio plan rejected: {e:?}")),
            }
        }
        if self.key_restart.is_some() {
            // The temporary graph exists only to release ownership. A Seek
            // or Play belongs to the final graph, including its tempo map.
            return Ok(());
        }
        let notify = recovering && !self.pending_transport.contains(&TransportCmd::Play);
        if !recovering && self.prepare_playback(doc, project)? {
            return Ok(());
        }
        while let Some(&cmd) = self.pending_transport.first() {
            match self.handle.transport(cmd) {
                Ok(()) => {
                    self.pending_transport.remove(0);
                }
                Err(SinkError::QueueFull) => break,
                Err(e) => return Err(format!("Transport disconnected: {e:?}")),
            }
        }
        if notify {
            self.awaiting_play = true;
            return Err("Audio processing failed. Playback stopped and the audio engine was reset. Press Play to resume.".into());
        }
        Ok(())
    }

    /// §2.1: perform only after core validation/apply succeeded. Structural
    /// changes (including mute, solo and bypass) still need a plan.
    pub fn fast_edit(&mut self, cmd: &EditCommand) -> bool {
        self.cancel_playback();
        // The in-flight plan has a different parameter block. Recompile so
        // a newer edit cannot be overwritten on completion.
        if self.pages.preparing() {
            return false;
        }
        let Some(plan) = &self.plan else { return false };
        match cmd {
            EditCommand::SetTrackMix { track, mix } => {
                let Some(params) = plan.track_mix_params(*track) else {
                    return false;
                };
                match mix {
                    TrackMix::Volume(db) => {
                        params.set(MIX_VOLUME_SLOT, db.get().max(VOLUME_FLOOR_DB))
                    }
                    TrackMix::Pan(pan) => params.set(MIX_PAN_SLOT, *pan),
                    _ => return false,
                }
            }
            EditCommand::SetMasterVolume { volume_db } => plan
                .master_mix_params()
                .set(MIX_VOLUME_SLOT, volume_db.get().max(VOLUME_FLOOR_DB)),
            EditCommand::SetParam { device, key, value } => {
                let (Some(params), Some(descs)) = (
                    plan.device_params(*device),
                    plan.device_param_descs(*device),
                ) else {
                    return false;
                };
                let Some((i, d)) = descs.iter().enumerate().find(|(_, d)| d.key == key) else {
                    return false;
                };
                params.set(i, d.clamp(*value));
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
pub(crate) mod tests {
    mod key_transition;

    use super::*;
    use rizz_audio_io::fake::FakeDevice;
    use rizz_core::params::ParamDesc;
    use rizz_core::processor::{ParamBlock, Processor};
    use rizz_core::{
        BuiltinKind, Clip, ClipId, DeviceId, DeviceKind, DeviceSlot, MediaId, MediaRef,
        PluginInstanceId, Rgb, Ticks,
    };
    use rizz_engine::ProcessorFactory;

    // Inject faults on the synchronous fake callback only. Unwinding is not
    // RT-safe, and is intentionally outside normal allocation guard tests.
    struct Fault;

    impl ProcessorFactory for Fault {
        fn create(&self, _: BuiltinKind, _: &DeviceSlot) -> Result<Box<dyn Processor>, String> {
            Ok(Box::new(Fault))
        }
    }

    impl Processor for Fault {
        fn params(&self) -> &'static [ParamDesc] {
            &[]
        }
        fn set_sample_rate(&mut self, _: u32, _: usize) {}
        fn reset(&mut self) {}
        fn process(&mut self, _: &mut [f32], _: &mut [f32], _: usize, _: &ParamBlock) {
            panic!("injected engine fault");
        }
    }

    #[derive(Clone, Copy)]
    struct FaultSample(bool);

    impl rizz_audio_io::OutputSample for FaultSample {
        const FORMAT: rizz_audio_io::SampleFormatKind = rizz_audio_io::SampleFormatKind::F32;
        fn silence() -> Self {
            Self(false)
        }
        fn from_f32(_: f32) -> Self {
            panic!("injected backend conversion fault")
        }
        fn to_f32(self) -> f32 {
            f32::from(self.0)
        }
    }

    pub(super) fn fake_audio() -> (FakeBackend, Audio) {
        let fake = FakeBackend::new();
        fake.add_device(FakeDevice::new("test", "Test"));
        fake.set_default(Some("test"));
        let audio =
            Audio::with_backend(Box::new(fake.clone()), false, &AudioSettings::default()).unwrap();
        (fake, audio)
    }

    pub(crate) fn host_with_fixture(dir: &std::path::Path) -> PluginHostService {
        use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};
        use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
        let exe = std::env::current_exe().unwrap();
        let library = exe
            .ancestors()
            .map(|p| p.join(format!("{DLL_PREFIX}rizz_test_plugin{DLL_SUFFIX}")))
            .find(|p| p.is_file())
            .expect("build rizz-test-plugin first");
        // Exercise normal scan provenance. The Cargo artifact's platform
        // suffix is not a discoverable CLAP module name.
        let path = dir.join("recovery.clap");
        std::fs::copy(library, &path).unwrap();
        let plugins = rizz_plugin_clap::scan_one(&path).unwrap();
        let mut cache = ScanCache::new();
        cache.upsert(CacheEntry {
            key: FileKey::from_file(&path).unwrap(),
            status: EntryStatus::Ok { plugins },
        });
        PluginHostService::new_with_clap(cache)
    }

    fn wet_doc(audio: &Audio, instance: PluginInstanceId) -> Arc<Document> {
        use rizz_core::document::Blake3Hex;
        use rizz_core::edit::{DeviceTarget, apply};
        let mut doc = crate::project::untitled();
        let track = TrackId::new();
        let id = MediaId::new();
        let media = MediaRef::new(
            id,
            "fixture.wav",
            Blake3Hex::new("ab".repeat(32)).unwrap(),
            1,
            48_000,
            48000,
        )
        .unwrap();
        audio.cache.insert(
            id,
            Arc::new(rizz_media::DecodedBuffer::new(vec![vec![1.; 48000]], 48000).unwrap()),
        );
        let mut edit = |cmd| doc = apply(&doc, &cmd).unwrap();
        edit(EditCommand::AddMedia { media });
        edit(EditCommand::AddTrack {
            id: track,
            index: None,
            name: "DC".into(),
            color: Rgb::new(1, 2, 3),
        });
        edit(EditCommand::AddClip {
            track,
            clip: Clip::new(ClipId::new(), id, Ticks(0), Ticks(1920)).unwrap(),
        });
        edit(EditCommand::AddDevice {
            id: DeviceId::new(),
            target: DeviceTarget::Master,
            index: 0,
            kind: DeviceKind::Clap {
                instance,
                plugin_id: "org.rizzdaw.test-plugin".into(),
                plugin_name: "Test".into(),
                state: None,
            },
        });
        doc
    }

    fn inject_engine_fault(
        audio: &mut Audio,
        fake: &FakeBackend,
        host: &PluginHostService,
        doc: &Arc<Document>,
        pressure: bool,
    ) {
        // Stop the real collector while filling the queue so the pressure
        // branch does not depend on thread scheduling or collector latency.
        let held = pressure.then(|| {
            let spare = engine(48000).unwrap().1.collector;
            let queue = std::mem::replace(&mut audio.collector, spare)
                .stop()
                .unwrap();
            let empty = crate::project::untitled();
            for _ in 0..=audio.config.retire_queue_capacity {
                audio.rebuild = true;
                audio.flush(&empty, host).unwrap();
                fake.render(1).unwrap();
            }
            assert_eq!(queue.len(), audio.config.retire_queue_capacity);
            queue
        });
        let broken = rizz_core::edit::apply(
            doc,
            &EditCommand::AddDevice {
                id: DeviceId::new(),
                target: rizz_core::edit::DeviceTarget::Master,
                index: 1,
                kind: DeviceKind::Builtin(BuiltinKind::GainPan),
            },
        )
        .unwrap();
        let failed = Arc::new(
            compile(
                &broken,
                &MediaCacheProvider::new(audio.cache.clone()),
                &Fault,
                &ClapPluginProvider::new(host),
                audio.config,
            )
            .unwrap(),
        );
        audio.handle.submit_plan(failed.clone()).unwrap();
        audio.plan = Some(failed);
        audio.rebuild = false;
        assert_eq!(fake.render(1).unwrap(), [0., 0.]);
        assert!(audio.handle.status().snapshot().fault_reset);
        assert_eq!(audio.status().missed_plan_count, u64::from(pressure));
        if let Some(queue) = held {
            audio.collector = Collector::spawn(queue).unwrap();
        }
    }

    #[test]
    #[ignore = "build rizz-test-plugin first"]
    fn engine_and_backend_faults_release_owners_and_restore_wet_output() {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let mut host = host_with_fixture(dir.path());
        let id = host.instantiate("org.rizzdaw.test-plugin").unwrap();
        for pressure in [Some(false), Some(true), None] {
            let (fake, mut audio) = fake_audio();
            let doc = wet_doc(&audio, id);
            if let Some(full) = pressure {
                inject_engine_fault(&mut audio, &fake, &host, &doc, full);
            } else {
                audio.flush(&doc, &host).unwrap();
                let mut buf = [FaultSample(true); 16];
                fake.callbacks().unwrap().render(&mut buf, 2);
                assert!(buf.iter().all(|s| !s.0));
                assert!(audio.backend_status.snapshot().fault_reset);
                assert!(!audio.handle.status().snapshot().fault_reset);
            }
            assert!(audio.status().fault_reset);
            let stale = Arc::downgrade(audio.plan.as_ref().unwrap());
            let gain = match pressure {
                Some(false) => 0.5,
                Some(true) => 0.25,
                None => 0.75,
            };
            host.set_param(id, 1, gain).unwrap();
            assert_eq!(host.checked_out_instances(), [id]);
            audio.poll(&doc).unwrap();
            assert!(audio.plan.is_none() && stale.upgrade().is_none());
            audio.flush(&doc, &host).unwrap();
            assert!(audio.plan.is_none()); // host has not yet polled
            host.poll();
            assert!(host.checked_out_instances().is_empty());
            assert!(audio.flush(&doc, &host).unwrap_err().contains("Press Play"));
            assert!(!audio.status().fault_reset);
            assert_eq!(host.checked_out_instances(), [id]);
            assert_eq!(fake.render(1).unwrap(), [0., 0.]);
            audio.transport(TransportCmd::Play);
            audio.flush(&doc, &host).unwrap();
            let wet = fake.render(512).unwrap();
            assert!((wet[1023] - gain as f32 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
            drop(audio);
            host.poll();
            assert!(host.checked_out_instances().is_empty());
        }
    }

    #[test]
    #[ignore = "build rizz-test-plugin first"]
    fn pinned_owner_times_out_silent_and_play_retries_after_release() {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let mut host = host_with_fixture(dir.path());
        let id = host.instantiate("org.rizzdaw.test-plugin").unwrap();
        let (fake, mut audio) = fake_audio();
        let doc = wet_doc(&audio, id);
        audio.flush(&doc, &host).unwrap();
        let pin = audio.plan.clone();
        fake.callbacks()
            .unwrap()
            .render(&mut [FaultSample(true); 8], 2);
        audio.poll(&doc).unwrap();
        host.poll();
        assert_eq!(host.checked_out_instances(), [id]);
        audio.recovery = Recovery::Drain(Instant::now() - Duration::from_secs(3));
        assert!(audio.flush(&doc, &host).unwrap_err().contains("still busy"));
        assert!(!audio.pending());
        assert!(audio.status().fault_reset);
        drop(pin);
        host.poll();
        audio.flush(&doc, &host).unwrap();
        assert_eq!(audio.submissions, 1);
        assert_eq!(fake.render(1).unwrap(), [0., 0.]);
        audio.transport(TransportCmd::Play);
        audio.poll(&doc).unwrap();
        host.poll();
        audio.flush(&doc, &host).unwrap();
        assert_eq!(audio.submissions, 2);
        assert!(!audio.status().fault_reset);
        assert!(fake.render(512).unwrap()[1023] > 0.7);
        drop(audio);
        host.poll();
        assert!(host.checked_out_instances().is_empty());
    }

    #[test]
    #[ignore = "build rizz-test-plugin first"]
    fn busy_checkout_defers_rebuild_and_transport_until_release_or_explicit_retry() {
        for timeout in [false, true] {
            let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
            let mut host = host_with_fixture(dir.path());
            let id = host.instantiate("org.rizzdaw.test-plugin").unwrap();
            let (fake, mut audio) = fake_audio();
            let doc = wet_doc(&audio, id);
            let dry = rizz_engine::plugin_node::without_plugin_instances(&doc, [id]);
            audio.flush(&dry, &host).unwrap();
            let submitted = audio.plan.clone().unwrap();
            let held = host.processor_for_instance(id, 48000, MAX_BLOCK).unwrap();
            host.set_param(id, 1, 0.5).unwrap();
            audio.rebuild = true;
            audio.transport(TransportCmd::Seek(Ticks(960)));
            audio.transport(TransportCmd::Play);
            audio.flush(&doc, &host).unwrap();
            audio.poll(&doc).unwrap();
            host.poll();
            audio.flush(&doc, &host).unwrap();
            assert!(audio.pending());
            assert!(Arc::ptr_eq(&submitted, audio.plan.as_ref().unwrap()));
            assert_eq!(audio.submissions, 1);
            assert_eq!(fake.render(512).unwrap(), vec![0.; 1024]);
            assert!(!audio.status().playing);
            assert_eq!(audio.status().position_samples, 0);
            if timeout {
                audio.checkout = Checkout::Waiting(id, Instant::now() - Duration::from_secs(3));
                assert!(audio.flush(&doc, &host).unwrap_err().contains("press Play"));
                assert!(!audio.pending());
            }
            drop(held);
            audio.poll(&doc).unwrap();
            host.poll();
            if timeout {
                audio.flush(&doc, &host).unwrap();
                assert_eq!(audio.submissions, 1);
                audio.transport(TransportCmd::Play);
            }
            audio.flush(&doc, &host).unwrap();
            assert_eq!(audio.submissions, 2);
            assert!(!audio.pending());
            let wet = fake.render(512).unwrap();
            assert_eq!(
                audio.status().position_samples,
                if timeout { 512 } else { 24512 }
            );
            assert!((wet[1023] - 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
            drop(audio);
            host.poll();
            assert!(host.checked_out_instances().is_empty());
        }
    }

    #[test]
    fn prepared_playback_verified_forge_matches_linear_and_rejects_stale_media() {
        use rizz_core::{NativeInstrumentSlot, Passthrough, Track, document::Blake3Hex};
        use rizz_engine::alloc_guard;
        use rizz_ui::views::devices::{BassReading, DeviceCardData};
        use serde_json::json;
        let temp = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let path = temp.path().join("Seek.rizz");
        let owner = TrackId::new();
        let id = DeviceId::new();
        let filter = DeviceId::new();
        let media = MediaId::new();
        let file = MediaRef::new(
            media,
            "source.wav",
            Blake3Hex::new("ab".repeat(32)).unwrap(),
            1,
            48000,
            96000,
        )
        .unwrap();
        let pattern = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{"version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":[{"start":0,"duration":960,"key":48,"velocity":100}]}}});
        let clip = Clip::new(ClipId::new(), media, Ticks(0), Ticks(3840))
            .unwrap()
            .with_passthrough(Passthrough::from_json(pattern.to_string()));
        let graph = json!({(rizz_engine::modulators::KEY):{"version":1,"modulators":[{"slot":1,"source":{"type":"lfo","shape":"sine","sync":"1/8T","retrigger":"transport"},"targets":[{"param":"forge.osc1.level","depth":-0.25,"polarity":"unipolar"}]}]}});
        let kind = BuiltinKind::AutoFilter;
        let track = Track::new(owner, "Native", Rgb::new(10, 20, 30))
            .with_clip(clip.into())
            .with_devices(vec![
                DeviceSlot::new(filter, DeviceKind::Builtin(kind)).into(),
            ])
            .with_passthrough(Passthrough::from_json(graph.to_string()));
        let source = (*crate::project::untitled())
            .clone()
            .with_media(file.into())
            .with_tracks(vec![track.into()]);
        let slot = NativeInstrumentSlot {
            id,
            enabled: true,
            patch_json: json!({"version":1,"set":{"osc1.table":"Basic"}}).to_string(),
        };
        let dsp = DspProcessorFactory::new();
        let worker = rizzdaw_cli::forge::ProjectForge::new(&path, &rizz_persist::NoCodec, &dsp);
        let doc = worker.convert(&source, owner, slot, 48000).unwrap();
        rizz_persist::save_atomic(
            &path,
            &doc,
            &Default::default(),
            &worker,
            &Default::default(),
        )
        .unwrap();
        let (fake, mut audio) = fake_audio();
        let host = PluginHostService::new_with_clap(rizz_plugin::ScanCache::new());
        let flush = |a: &mut Audio| a.flush_project(&doc, &host, Some(&path));
        let deadline = Instant::now() + Duration::from_secs(30);
        audio.poll(&doc).unwrap();
        audio.playback_inputs(Some(1), false);
        audio.transport(TransportCmd::Play);
        while audio.plan.is_none() {
            assert!(Instant::now() < deadline);
            flush(&mut audio).unwrap();
            std::thread::yield_now();
        }
        let cb = fake.callbacks().unwrap();
        let render = || {
            let mut pcm = [0f32; 512];
            alloc_guard::assert_no_alloc(|| cb.render(&mut pcm, 2));
            pcm
        };
        // At 120 BPM and 48 kHz, 256 ticks is exactly 6400 frames.
        for _ in 0..25 {
            render();
        }
        let expected = render();
        assert!(expected.iter().any(|x| x.abs() > 0.001));
        let original = audio.plan.clone().unwrap();
        assert!(original.has_modulation());
        assert_eq!(original.device_available(id), Some(true));
        let seek = |audio: &mut Audio| {
            audio.transport(TransportCmd::Seek(Ticks(256)));
            while audio.handle.prepared_capacity() {
                assert!(Instant::now() < deadline);
                flush(audio).unwrap();
                std::thread::yield_now();
            }
        };
        seek(&mut audio);
        // A path-only Save As must invalidate even a queued receipt.
        audio
            .flush_project(&doc, &host, Some(&path.with_file_name("Other.rizz")))
            .unwrap();
        render();
        audio.poll(&doc).unwrap();
        assert!(Arc::ptr_eq(&original, audio.plan.as_ref().unwrap()));
        seek(&mut audio);
        let actual = render();
        audio.poll(&doc).unwrap();
        assert_eq!(audio.status().position_samples, 6656);
        assert_eq!(
            actual
                .iter()
                .zip(expected)
                .position(|(x, y)| x.to_bits() != y.to_bits()),
            None
        );
        let live = audio.plan.clone().unwrap();
        assert!(!Arc::ptr_eq(&original, &live));
        assert_eq!(live.device_available(id), Some(true));
        let cards = [DeviceCardData::builtin(filter, kind, &[])];
        assert!(
            matches!(audio.bass.poll(&cards,true).as_slice(),[(device,BassReading::AutoFilter(trace))] if *device==filter && trace.len()==1)
        );
        let backing = &doc.media()[&doc.tracks()[0].clips()[0].media()];
        std::fs::write(backing.path_absolute(), b"replaced").unwrap();
        audio.transport(TransportCmd::Seek(Ticks(120)));
        while flush(&mut audio).is_ok() {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(audio.rebuild && audio.handle.prepared_capacity());
        render();
        assert_eq!(audio.status().position_samples, 6912);
        assert!(Arc::ptr_eq(&live, audio.plan.as_ref().unwrap()));
    }

    #[test]
    fn prepared_playback_replaces_observers_only_on_commit_and_keeps_latest_seek() {
        use rizz_core::{ParamValues, Passthrough, Track};
        use rizz_ui::views::devices::{BassReading, DeviceCardData};
        use serde_json::json;
        let (fake, mut audio) = fake_audio();
        let host = PluginHostService::new_with_clap(rizz_plugin::ScanCache::new());
        let id = DeviceId::new();
        let kind = BuiltinKind::AutoFilter;
        let slot = DeviceSlot::new(id, DeviceKind::Builtin(kind)).with_params(
            ParamValues::new()
                .with("cutoff_hz", 3200.)
                .with("lfo_depth", 0.),
        );
        let fields = json!({(rizz_engine::modulators::KEY):{"version":1,"modulators":[{"slot":1,"source":{"type":"lfo","shape":"sine","sync":"1/4","retrigger":"transport"},"targets":[{"device":id,"param":"resonance","depth":0.1,"polarity":"bipolar"}]}]}});
        let strip = Track::new(TrackId::new(), "Observed", Rgb::new(4, 5, 6))
            .with_devices(vec![slot.into()])
            .with_passthrough(Passthrough::from_json(fields.to_string()));
        let doc = (*crate::project::untitled())
            .clone()
            .with_tracks(vec![strip.into()]);
        audio.poll(&doc).unwrap();
        audio.playback_inputs(Some(1), false);
        audio.flush(&doc, &host).unwrap();
        let cb = fake.callbacks().unwrap();
        let draw = || rizz_engine::alloc_guard::assert_no_alloc(|| cb.render(&mut [0f32; 512], 2));
        let cards = [DeviceCardData::builtin(id, kind, &[])];
        let check = |audio: &mut Audio| {
            let readings = audio.bass.poll(&cards, true);
            let [(device, BassReading::AutoFilter(trace))] = readings.as_slice() else {
                panic!("no live filter trace")
            };
            assert_eq!(*device, id);
            assert_eq!(trace.len(), 1);
            assert!((trace[0].1 - 3200.).abs() < 0.1);
            let _ = audio.bass.poll(&cards, false);
        };
        let wait = |audio: &mut Audio| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while audio.handle.prepared_capacity() {
                assert!(Instant::now() < deadline, "prepared submission timed out");
                audio.flush(&doc, &host).unwrap();
                std::thread::yield_now();
            }
        };
        draw();
        let _ = audio.bass.poll(&cards, false);
        let initial = audio.plan.clone().unwrap();
        audio.transport(TransportCmd::Seek(Ticks(480)));
        audio.transport(TransportCmd::Play);
        audio.flush(&doc, &host).unwrap();
        // Interrupt while the private replay is outstanding, then repeat
        // Play while its replacement is already queued at the callback.
        audio.transport(TransportCmd::Seek(Ticks(960)));
        wait(&mut audio);
        assert!(audio.bass.poll(&cards, true).is_empty());
        audio.transport(TransportCmd::Seek(Ticks(720)));
        audio.transport(TransportCmd::Seek(Ticks(960)));
        audio.transport(TransportCmd::Play);
        assert_eq!(
            audio.pending_transport,
            [TransportCmd::Seek(Ticks(960)), TransportCmd::Play]
        );
        draw();
        assert!(!audio.status().playing);
        assert!(Arc::ptr_eq(&initial, audio.plan.as_ref().unwrap()));
        let _ = audio.bass.poll(&cards, false);
        wait(&mut audio);
        assert!(audio.bass.poll(&cards, true).is_empty());
        draw();
        audio.poll(&doc).unwrap();
        assert_eq!(audio.status().position_samples, 24256);
        let live = audio.plan.clone().unwrap();
        assert!(!Arc::ptr_eq(&initial, &live));
        check(&mut audio);
        audio.transport(TransportCmd::Seek(Ticks(120)));
        wait(&mut audio);
        audio.cancel_playback();
        draw();
        audio.poll(&doc).unwrap();
        assert!(Arc::ptr_eq(&live, audio.plan.as_ref().unwrap()));
        assert_eq!(audio.status().position_samples, 24512);
        check(&mut audio);
    }

    #[test]
    fn prepared_playback_cancels_stale_work_and_control_writes_follow_install() {
        use rizz_core::{Passthrough, Track};
        use rizz_engine::alloc_guard;
        use serde_json::json;
        assert!(alloc_guard::is_installed());
        let (fake, mut audio) = fake_audio();
        let host = PluginHostService::new_with_clap(rizz_plugin::ScanCache::new());
        let original = wet_doc(&audio, PluginInstanceId::new());
        let device = DeviceId::new();
        let data = json!({(rizz_engine::modulators::KEY):{"version":1,"modulators":[{"slot":1,"source":{"type":"lfo","shape":"sine","sync":"1/4","retrigger":"transport"},"targets":[{"device":device,"param":"pan","depth":0.1,"polarity":"bipolar"}]}]}});
        let track: Track = (*original.tracks()[0])
            .clone()
            .with_devices(vec![Arc::new(DeviceSlot::new(
                device,
                DeviceKind::Builtin(BuiltinKind::GainPan),
            ))])
            .with_passthrough(Passthrough::from_json(data.to_string()));
        let id = track.id();
        let doc = (*original)
            .clone()
            .with_tracks(vec![Arc::new(track)])
            .with_master(Arc::new((**original.master()).clone().with_devices(vec![])));
        audio.poll(&doc).unwrap();
        audio.playback_inputs(Some(1), false);
        audio.flush(&doc, &host).unwrap();
        let cb = fake.callbacks().unwrap();
        let render = || {
            let mut pcm = [0f32; 512];
            alloc_guard::assert_no_alloc(|| cb.render(&mut pcm, 2));
            pcm
        };
        render();
        let initial = audio.plan.clone().unwrap();
        assert!(initial.has_modulation());
        let queue = |audio: &mut Audio| {
            audio.transport(TransportCmd::Seek(Ticks(240)));
            audio.transport(TransportCmd::Play);
            let deadline = Instant::now() + Duration::from_secs(5);
            while audio.handle.prepared_capacity() {
                assert!(Instant::now() < deadline, "prepared submission timed out");
                audio.flush(&doc, &host).unwrap();
                std::thread::yield_now();
            }
        };
        queue(&mut audio);
        audio.playback_inputs(Some(2), true);
        render();
        assert!(!audio.status().playing);
        audio.playback_inputs(Some(2), false);
        queue(&mut audio);
        audio.transport(TransportCmd::Stop);
        audio.flush(&doc, &host).unwrap();
        render();
        assert!(!audio.status().playing);
        queue(&mut audio);
        assert!(Arc::ptr_eq(&initial, audio.plan.as_ref().unwrap()));
        let pcm = render();
        assert!(pcm.iter().any(|v| v.abs() > 0.1));
        assert_eq!(audio.status().position_samples, 6256);
        // Commit just before the UI polls. The fast write must settle the
        // receipt first or it will change only the retired graph.
        assert!(audio.fast_edit(&EditCommand::SetTrackMix {
            track: id,
            mix: TrackMix::Pan(-1.)
        }));
        assert!(!Arc::ptr_eq(&initial, audio.plan.as_ref().unwrap()));
        assert_eq!(initial.track_mix_params(id).unwrap().get(MIX_PAN_SLOT), 0.);
        for _ in 0..8 {
            render();
        }
        let out = render();
        assert!(
            out.as_chunks::<2>()
                .0
                .iter()
                .all(|s| s[0].abs() > 0.1 && s[1].abs() < 1e-5)
        );
        assert!(!audio.pending());
        // A runtime override is independent of the saved document. The
        // seek starts at 6000, wraps at 6100, then advances 156 from 5000.
        audio.transport(TransportCmd::SetLoop(Some((Ticks(200), Ticks(244))), true));
        audio.flush(&doc, &host).unwrap();
        render();
        queue(&mut audio);
        render();
        audio.poll(&doc).unwrap();
        assert_eq!(audio.status().position_samples, 5156);
        let pin = audio.plan.clone().unwrap();
        queue(&mut audio);
        assert!(audio.fast_edit(&EditCommand::SetTrackMix {
            track: id,
            mix: TrackMix::Pan(1.)
        }));
        render();
        audio.poll(&doc).unwrap();
        assert!(Arc::ptr_eq(&pin, audio.plan.as_ref().unwrap()));
        assert_eq!(pin.track_mix_params(id).unwrap().get(MIX_PAN_SLOT), 1.);
        assert_eq!(audio.status().position_samples, 5412);
        queue(&mut audio);
        // Reopening at the same rate reuses the engine. Its queued entry
        // must be invalid before even the first callback, ahead of UI poll.
        audio.io.open(AudioSettings::default()).unwrap();
        let replacement = fake.callbacks().unwrap();
        alloc_guard::assert_no_alloc(|| replacement.render(&mut [0f32; 512], 2));
        audio.poll(&doc).unwrap();
        assert!(Arc::ptr_eq(&pin, audio.plan.as_ref().unwrap()));
        // The temporary null driver can advance the same loop during open.
        assert!((5000..6100).contains(&audio.status().position_samples));
        // A backend fault takes the internal restart path without calling
        // open or reconnect. Exercise the replacement before any UI poll.
        queue(&mut audio);
        let opens = fake.open_count();
        assert!(fake.inject_fault(rizz_audio_io::StreamFault::Invalidated));
        audio.io.poll();
        assert_eq!(fake.open_count(), opens + 1);
        let restarted = fake.callbacks().unwrap();
        alloc_guard::assert_no_alloc(|| restarted.render(&mut [0f32; 512], 2));
        audio.poll(&doc).unwrap();
        assert!(Arc::ptr_eq(&pin, audio.plan.as_ref().unwrap()));
        assert_eq!(pin.track_mix_params(id).unwrap().get(MIX_PAN_SLOT), 1.);
    }

    #[test]
    fn device_rate_changes_keep_ticks_and_loss_stops_transport() {
        let backend = FakeBackend::new();
        backend.add_device(FakeDevice::new("test", "Test"));
        backend.set_default(Some("test"));
        let mut audio =
            Audio::with_backend(Box::new(backend.clone()), false, &AudioSettings::default())
                .unwrap();
        let plugins = PluginHostService::new_with_clap(rizz_plugin::ScanCache::new());
        let doc = crate::project::untitled();
        audio.poll(&doc).unwrap();
        audio.transport(TransportCmd::Seek(Ticks(960)));
        audio.flush(&doc, &plugins).unwrap();
        backend.render(256).unwrap();
        assert_eq!(audio.status().position_samples, 24_000);
        audio
            .io
            .open(AudioSettings {
                sample_rate: Some(44_100),
                ..Default::default()
            })
            .unwrap();
        assert!(audio.poll(&doc).unwrap());
        audio.flush(&doc, &plugins).unwrap();
        backend.render(256).unwrap();
        assert_eq!(audio.status().position_samples, 22_050);
        audio.transport(TransportCmd::Play);
        audio.flush(&doc, &plugins).unwrap();
        backend.render(256).unwrap();
        assert!(audio.status().playing);
        backend.remove_device("test");
        audio.poll(&doc).unwrap();
        audio.flush(&doc, &plugins).unwrap();
        assert!(matches!(audio.io.state(), IoState::Lost { .. }));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while audio.status().playing {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        backend.add_device(FakeDevice::new("test", "Test"));
        backend.set_default(Some("test"));
        audio.io.reconnect().unwrap();
        assert!(matches!(audio.io.state(), IoState::Running { .. }));
    }
}
