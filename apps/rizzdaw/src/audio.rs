//! Device and plan ownership. Only `Renderer::process` runs on the RT thread.

use std::collections::HashMap;
use std::sync::{Arc, mpsc};

use rizz_audio_io::{
    AudioBackend, AudioEvent, AudioIo, AudioIoConfig, AudioRenderer, AudioSettings, CpalBackend,
    IoState, fake::FakeBackend,
};
use rizz_core::edit::{EditCommand, TrackMix};
use rizz_core::engine_api::{EngineCommandSink, EngineStatus, MeterTarget, SinkError};
use rizz_core::time::{ConstantTempoMap, TimeMap};
use rizz_core::{Document, Samples, TrackId};
use rizz_engine::plugin_node::ClapPluginProvider;
use rizz_engine::{
    Collector, DspProcessorFactory, Engine, EngineConfig, EngineHandle, EngineParts, MIX_PAN_SLOT,
    MIX_VOLUME_SLOT, MediaCacheProvider, RenderPlan, VOLUME_FLOOR_DB, compile, recompile,
};
use rizz_media::MediaCache;
use rizz_plugin_clap::host_service::PluginHostService;
use rizz_ui::model::{Banner, EngineStatusSnapshot, MeterReading, TransportCmd};

const MAX_BLOCK: usize = 4096;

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
    // AudioIo calls prepare exclusively, *off* the callback, before stream.play().
    // The engine internally chunks large device buffers. A size-only change
    // therefore needs neither a new engine nor a new plugin activation.
    fn prepare(&mut self, rate: u32, _: usize) {
        if self.engine.config().sample_rate != rate {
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
    collector: Collector,
    replacements: mpsc::Receiver<Result<Replacement, String>>,
    config: EngineConfig,
    backend_status: Arc<EngineStatus>,
    pub null: bool,
    pub meters: HashMap<TrackId, MeterReading>,
    pub master: MeterReading,
    pub scope: Vec<f32>,
    pub cache: Arc<MediaCache>,
    pub rebuild: bool,
    pending_transport: Vec<TransportCmd>,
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

    fn with_backend(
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
            collector,
            replacements,
            config,
            backend_status,
            null,
            meters: HashMap::new(),
            master: MeterReading::default(),
            scope: Vec::new(),
            cache: Arc::new(MediaCache::new()),
            rebuild: true,
            pending_transport: Vec::new(),
            submissions: 0,
        })
    }

    pub fn rate(&self) -> u32 {
        self.config.sample_rate
    }

    pub fn status(&self) -> EngineStatusSnapshot {
        let mut status = self.handle.status().snapshot();
        let backend = self.backend_status.snapshot();
        status.sample_rate = self.rate();
        // Settings shows device frames, not the last engine sub-block (or
        // MAX_BLOCK before the first callback). Null publishes its cadence too.
        status.block_size = backend.block_size;
        status.xrun_count += backend.xrun_count;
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
        // Flush only *after* this frame's plan (seeks use its tempo map).
        self.pending_transport.push(cmd);
    }

    pub fn pending(&self) -> bool {
        self.rebuild || !self.pending_transport.is_empty()
    }

    /// Poll off-RT. A rate change drops the old collector before host.poll(),
    /// so the host can re-activate the released processors at the new rate.
    pub fn poll(&mut self, doc: &Document) -> Result<bool, String> {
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
            let replacement = replacement?;
            self.handle = replacement.handle;
            self.plan = None;
            self.collector = replacement.collector;
            self.config = replacement.config;
            self.rebuild = true;
            changed = true;
        }
        if changed {
            let map =
                ConstantTempoMap::new(doc.tempo(), old.sample_rate).map_err(|e| e.to_string())?;
            self.transport(TransportCmd::Seek(
                map.samples_to_ticks(Samples(old.position_samples)),
            ));
            if old.playing && !lost {
                self.transport(TransportCmd::Play);
            }
        }
        if lost {
            self.transport(TransportCmd::Stop);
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

    /// Keep the last *submitted* plan, never a rejected or transitional draft.
    pub fn flush(&mut self, doc: &Document, host: &PluginHostService) -> Result<(), String> {
        if self.rebuild {
            let provider = MediaCacheProvider::new(self.cache.clone());
            let dsp = DspProcessorFactory::new();
            let plugins = ClapPluginProvider::new(host);
            let plan = match &self.plan {
                Some(prev) => recompile(doc, &provider, &dsp, &plugins, self.config, prev),
                None => compile(doc, &provider, &dsp, &plugins, self.config),
            }
            .map_err(|report| {
                self.rebuild = false;
                format!("Cannot prepare playback: {:?}", report.errors)
            })?;
            for w in &plan.report().warnings {
                tracing::warn!("{}", w.message);
            }
            let plan = Arc::new(plan);
            match self.handle.submit_plan(plan.clone()) {
                Ok(()) => {
                    self.plan = Some(plan);
                    self.rebuild = false;
                    self.submissions += 1;
                }
                Err(SinkError::QueueFull) => return Ok(()), // retry next UI frame
                Err(e) => return Err(format!("Audio plan rejected: {e:?}")),
            }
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
        Ok(())
    }

    /// §2.1: perform only after core validation/apply succeeded. Structural
    /// changes (including mute, solo and bypass) still need a plan.
    pub fn fast_edit(&self, cmd: &EditCommand) -> bool {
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
mod tests {
    use super::*;
    use rizz_audio_io::fake::FakeDevice;
    use rizz_core::Ticks;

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
