use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, mpsc};

use anyhow::{Context, Result, anyhow, bail};
use rizz_audio_io::{
    AudioBackend, AudioIo, AudioIoConfig, AudioRenderer, AudioSettings, CpalBackend, IoState,
    fake::FakeBackend,
};
use rizz_core::edit::{EditCommand, TrackMix};
use rizz_core::engine_api::{
    EngineCommandSink, EngineStatus, EngineStatusSnapshot, MeterFrame, MeterTarget, TransportCmd,
};
use rizz_core::{ConstantTempoMap, Document, Samples, TimeMap, TrackId};
use rizz_engine::{
    Collector, DspProcessorFactory, Engine, EngineConfig, EngineHandle, EngineParts, MIX_PAN_SLOT,
    MIX_VOLUME_SLOT, MediaCacheProvider, NoPlugins, RenderPlan, RetireQueue, VOLUME_FLOOR_DB,
    compile, recompile,
};
use rizz_media::MediaCache;

#[derive(Clone, Debug, Default)]
pub struct Telemetry {
    pub status: EngineStatusSnapshot,
    pub position_ticks: i64,
    pub master: Option<MeterFrame>,
    pub tracks: HashMap<TrackId, MeterFrame>,
    pub scope: Vec<f32>,
    pub null_audio: bool,
    pub device_lost: bool,
}

type Prepared = (EngineConfig, EngineHandle, RetireQueue);

struct Renderer {
    engine: Option<Engine>,
    prepared: mpsc::Sender<Result<Prepared>>,
    position_ticks: Arc<AtomicI64>,
}

impl AudioRenderer for Renderer {
    // Called synchronously off RT for initial null and negotiated device formats.
    fn prepare(&mut self, rate: u32, _: usize) {
        if self
            .engine
            .as_ref()
            .is_some_and(|e| e.config().sample_rate == rate)
        {
            return;
        }
        let config = EngineConfig::new(rate, 4096);
        let result = Engine::create(config)
            .map(
                |EngineParts {
                     engine,
                     handle,
                     retired,
                 }| {
                    self.engine = Some(engine);
                    (config, handle, retired)
                },
            )
            .map_err(|e| anyhow!("creating engine: {e}"));
        let _ = self.prepared.send(result);
    }

    fn process(&mut self, out: &mut [&mut [f32]], frames: usize) {
        if let Some(engine) = &mut self.engine {
            engine.process_block(out, frames);
            // A submitted tempo may still be queued or skipped. Publish the
            // head using the installed map, borrowing the plan only in place.
            if let Some(plan) = engine.active_plan() {
                let ticks = plan
                    .time_map()
                    .samples_to_ticks(Samples(engine.position_samples()));
                self.position_ticks.store(ticks.get(), Ordering::Release);
            }
        }
    }
}

pub(super) struct Audio {
    // Drop the stream/engine before the producer, plan pin and retire collector.
    io: Option<AudioIo>,
    prepared: mpsc::Receiver<Result<Prepared>>,
    lost: bool,
    pub(super) handle: EngineHandle,
    pub(super) plan: Arc<RenderPlan>,
    _collector: Collector,
    backend: Arc<EngineStatus>,
    config: EngineConfig,
    position_ticks: Arc<AtomicI64>,
    // Validate queued seeks against the most recently submitted plan.
    pub map: ConstantTempoMap,
    pub cache: Arc<MediaCache>,
    project: PathBuf,
    master: Option<MeterFrame>,
    tracks: HashMap<TrackId, MeterFrame>,
    // Drop only after the engine, pinned plan and retire collector.
    pub(super) plugins: super::plugins::Rack,
}

impl Audio {
    pub fn start(
        doc: &Document,
        path: &Path,
        null: bool,
        warnings: &mut Vec<String>,
    ) -> Result<Self> {
        if null {
            return Self::with_backend(doc, path, true, warnings, Box::new(FakeBackend::new()));
        }
        Self::start_recovering(
            doc,
            path,
            warnings,
            CpalBackend::new()
                .map_err(anyhow::Error::from)
                .map(|b| Box::new(b) as Box<dyn AudioBackend>),
        )
    }

    /// Real output is the default, but a missing or unopenable device must
    /// never keep the project itself from opening: fall back to the null
    /// driver with a warning, so the session loads silent and the output can
    /// be retried from Settings.
    fn start_recovering(
        doc: &Document,
        path: &Path,
        warnings: &mut Vec<String>,
        real: anyhow::Result<Box<dyn AudioBackend>>,
    ) -> Result<Self> {
        let real = match real {
            Ok(backend) => backend,
            Err(error) => {
                warnings.push(format!(
                    "No audio output device available ({error}). Playback is silent;                      retry output from Settings when a device is connected."
                ));
                return Self::with_backend(doc, path, true, warnings, Box::new(FakeBackend::new()));
            }
        };
        match Self::with_backend(doc, path, false, warnings, real) {
            Ok(audio) => Ok(audio),
            Err(error) => {
                warnings.push(format!(
                    "Audio output failed to start ({error}). Playback is silent;                      retry output from Settings when a device is connected."
                ));
                Self::with_backend(doc, path, true, warnings, Box::new(FakeBackend::new()))
            }
        }
    }

    pub(super) fn with_backend(
        doc: &Document,
        path: &Path,
        null: bool,
        warnings: &mut Vec<String>,
        driver: Box<dyn AudioBackend>,
    ) -> Result<Self> {
        Self::configured(
            doc,
            path,
            null,
            warnings,
            driver,
            AudioSettings::default(),
            None,
        )
    }

    fn configured(
        doc: &Document,
        path: &Path,
        null: bool,
        warnings: &mut Vec<String>,
        driver: Box<dyn AudioBackend>,
        request: AudioSettings,
        previous: Option<(&Self, bool)>,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let position_ticks = Arc::new(AtomicI64::new(0));
        let renderer = Box::new(Renderer {
            engine: None,
            prepared: tx,
            position_ticks: position_ticks.clone(),
        });
        let backend = Arc::new(EngineStatus::new());
        let settings = AudioIoConfig {
            auto_reconnect: false,
            null_sample_rate: previous.map_or(48_000, |(old, _)| old.config.sample_rate),
            ..Default::default()
        };
        let mut io = AudioIo::new(driver, renderer, backend.clone(), settings);
        if !null {
            io.open(request).context("opening audio output")?;
        }
        let (config, mut handle, retired) =
            rx.try_iter().last().context("audio not prepared")??;
        let collector = Collector::spawn(retired)?;
        let cache = match previous {
            Some((old, _)) if old.config.sample_rate == config.sample_rate => old.cache.clone(),
            Some((_, true)) => bail!(
                "Rate change would invalidate undo media. Reopen the saved project before changing rate."
            ),
            _ => super::project::decode(doc, path, config.sample_rate, warnings)?,
        };
        let codec = super::project::Builtins;
        let processors = DspProcessorFactory::new();
        let forge = rizzdaw_cli::forge::ProjectForge::new(path, &codec, &processors);
        let plan = compile(
            doc,
            &MediaCacheProvider::new(cache.clone()),
            &forge,
            &NoPlugins,
            config,
        )
        .map_err(|r| anyhow!("compiling audio: {:?}", r.errors))?;
        warnings.extend(plan.report().warnings.iter().map(|w| w.message.clone()));
        let map = *plan.time_map();
        let plan = Arc::new(plan);
        handle.submit_plan(plan.clone())?;
        Ok(Self {
            io: Some(io),
            prepared: rx,
            lost: false,
            handle,
            plan,
            _collector: collector,
            backend,
            config,
            position_ticks,
            map,
            cache,
            project: path.to_path_buf(),
            master: None,
            tracks: HashMap::new(),
            plugins: Default::default(),
        })
    }

    // poll() can synchronously reopen the device and prepare a different engine.
    // The plan, media rate and handle all belong to the original engine. Tear
    // down the stream instead of accepting edits against those stale objects.
    pub(super) fn ensure_ready(&mut self) -> Result<()> {
        if let Some(io) = &mut self.io {
            io.poll();
            self.lost = matches!(io.state(), IoState::Lost { .. });
            if !self.lost
                && matches!(self.prepared.try_recv(), Err(mpsc::TryRecvError::Empty))
                && !self.handle.status().snapshot().fault_reset
                && !self.backend.snapshot().fault_reset
            {
                return Ok(());
            }
            self.io = None;
        }
        if self.lost {
            bail!("audio device lost; reopen project");
        }
        bail!("audio fault or engine replacement; reopen project")
    }

    #[cfg(test)]
    pub(super) fn inject_fault(&self, backend: bool) {
        if backend {
            self.backend.set_fault_reset(true);
        } else {
            self.handle.status().set_fault_reset(true);
        }
    }

    pub fn send(&mut self, command: TransportCmd) -> Result<()> {
        self.ensure_ready()?;
        self.handle.transport(command)?;
        Ok(())
    }

    // Same scalar parameter path as the desktop. Retain the pinned plan's
    // atomic parameter block, never borrow a processor on the UI thread.
    pub fn write_param(&self, device: rizz_core::DeviceId, key: &str, value: f32) -> bool {
        let (Some(block), Some(descs)) = (
            self.plan.device_params(device),
            self.plan.device_param_descs(device),
        ) else {
            return false;
        };
        let Some((index, desc)) = descs.iter().enumerate().find(|(_, d)| d.key == key) else {
            return false;
        };
        block.set(index, desc.clamp(value));
        true
    }

    pub fn fast_mix(&mut self, command: &EditCommand) -> Result<bool> {
        if let EditCommand::SetParam { device, key, value } = command {
            self.ensure_ready()?;
            return Ok(self.write_param(*device, key, *value));
        }
        if let EditCommand::SetMasterVolume { volume_db } = command {
            self.ensure_ready()?;
            self.plan
                .master_mix_params()
                .set(MIX_VOLUME_SLOT, volume_db.get().max(VOLUME_FLOOR_DB));
            return Ok(true);
        }
        let EditCommand::SetTrackMix { track, mix } = command else {
            return Ok(false);
        };
        self.ensure_ready()?;
        let Some(params) = self.plan.track_mix_params(*track) else {
            return Ok(false);
        };
        match mix {
            TrackMix::Volume(db) => params.set(MIX_VOLUME_SLOT, db.get().max(VOLUME_FLOOR_DB)),
            TrackMix::Pan(pan) => params.set(MIX_PAN_SLOT, *pan),
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub fn rebuild(&mut self, doc: &Document) -> Result<()> {
        self.ensure_ready()?;
        let transition = self.plugins.transition(doc);
        let doc = transition.as_ref().unwrap_or(doc);
        let live = self.plugins.checkpoint();
        let result = self.submit(doc);
        if result.is_err() {
            self.plugins.rollback(&live);
        }
        result
    }

    fn submit(&mut self, doc: &Document) -> Result<()> {
        self.plugins.prepare(doc)?;
        let codec = super::project::Builtins;
        let processors = DspProcessorFactory::new();
        let forge = rizzdaw_cli::forge::ProjectForge::new(&self.project, &codec, &processors);
        let plan = recompile(
            doc,
            &MediaCacheProvider::new(self.cache.clone()),
            &forge,
            &rizz_engine::plugin_node::ClapPluginProvider::new(&self.plugins.host),
            self.config,
            &self.plan,
        )
        .map_err(|r| anyhow!("recompiling audio: {:?}", r.errors))?;
        self.plugins.validate(doc, &plan)?;
        let plan = Arc::new(plan);
        self.ensure_ready()?;
        self.handle.submit_plan(plan.clone())?;
        self.map = *plan.time_map();
        self.plan = plan;
        self.plugins.retire(doc);
        Ok(())
    }

    pub fn telemetry(&mut self) -> Telemetry {
        if self.ensure_ready().is_err() {
            return Telemetry {
                status: EngineStatusSnapshot {
                    fault_reset: !self.lost,
                    ..Default::default()
                },
                device_lost: self.lost,
                null_audio: true,
                ..Default::default()
            };
        }
        let position_ticks = self.position_ticks.load(Ordering::Acquire);
        let mut status = self.handle.status().snapshot();
        let backend = self.backend.snapshot();
        status.sample_rate = self.config.sample_rate;
        status.block_size = backend.block_size;
        status.xrun_count = status.xrun_count.saturating_add(backend.xrun_count);
        status.fault_reset |= backend.fault_reset;
        while let Some(frame) = self.handle.pop_meter() {
            match frame.target {
                MeterTarget::Track(id) => {
                    self.tracks.insert(id, frame);
                }
                MeterTarget::Master => self.master = Some(frame),
            }
        }
        let mut scope = Vec::new();
        while let Some(sample) = self.handle.pop_scope() {
            scope.push(sample);
        }
        Telemetry {
            status,
            position_ticks,
            tracks: self.tracks.clone(),
            master: self.master,
            scope,
            null_audio: !matches!(
                self.io.as_ref().map(AudioIo::state),
                Some(IoState::Running { .. })
            ),
            device_lost: false,
        }
    }
}

impl super::DocumentController {
    pub fn output_name(&self) -> &str {
        match self.audio.io.as_ref().map(AudioIo::state) {
            Some(IoState::Running { device_name, .. }) => device_name,
            None | Some(IoState::Lost { .. }) => "Device unavailable",
            _ => "Silent driver",
        }
    }

    pub fn configure_output(&mut self, request: Option<AudioSettings>) -> Result<()> {
        let driver: Box<dyn AudioBackend> = if request.is_some() {
            Box::new(CpalBackend::new()?)
        } else {
            Box::new(FakeBackend::new())
        };
        self.replace_output(request, driver)
    }

    pub(super) fn replace_output(
        &mut self,
        request: Option<AudioSettings>,
        driver: Box<dyn AudioBackend>,
    ) -> Result<()> {
        anyhow::ensure!(
            !self.needs_plugin_poll(),
            "Reopen with effects offline to change output"
        );
        anyhow::ensure!(!self.history.in_gesture(), "Finish the current edit first");
        anyhow::ensure!(
            self.audio.io.is_none() || !self.audio.handle.status().snapshot().playing,
            "Stop playback to change output"
        );
        // Stage the stream, engine, and immutable render plan before touching
        // the existing output. At the same rate, retain media from undo too.
        let mut warnings = Vec::new();
        let mut staged = Audio::configured(
            self.project(),
            self.source(),
            request.is_none(),
            &mut warnings,
            driver,
            request.unwrap_or_default(),
            Some((
                &self.audio,
                self.history.can_undo() || self.history.can_redo(),
            )),
        )?;
        staged.ensure_ready()?;
        if !Arc::ptr_eq(&staged.cache, &self.audio.cache) {
            self.import_remaining =
                super::project::snapshot_limit(self.project(), staged.config.sample_rate)?;
        }
        staged.plugins.host.adopt_cache(self.plugin_cache().clone());
        self.audio = staged;
        self.warnings = warnings;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{ProjectId, ProjectMeta};

    fn empty_doc() -> Document {
        Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Audio fallback",
            "2026-01-01T00:00:00Z",
            "0.1.0",
        ))
    }

    #[test]
    fn missing_output_device_falls_back_to_null_with_warning() -> Result<()> {
        let doc = empty_doc();
        let source = std::env::temp_dir().join("audio-fallback.rizz");
        let mut warnings = Vec::new();
        let mut audio = Audio::start_recovering(
            &doc,
            &source,
            &mut warnings,
            Err(anyhow::anyhow!("simulated absent device")),
        )?;
        assert!(
            audio.telemetry().null_audio,
            "falls back to the null driver"
        );
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("No audio output device")),
            "the musician sees why playback is silent: {warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("Settings")),
            "the warning points at the retry path: {warnings:?}"
        );
        Ok(())
    }

    #[test]
    fn failing_output_open_also_degrades_to_null() -> Result<()> {
        // Even when a device exists but the stream cannot be opened (driver
        // error, exclusive-mode grab), the project still opens — silent —
        // rather than refusing to load the musician's work.
        let doc = empty_doc();
        let source = std::env::temp_dir().join("audio-fallback.rizz");
        let mut warnings = Vec::new();
        let backend = FakeBackend::new();
        backend.add_device(rizz_audio_io::fake::FakeDevice::new("test", "Test"));
        backend.set_default(Some("test"));
        backend.set_fail_open(Some(rizz_audio_io::AudioIoError::NoDevice));
        let mut audio = Audio::start_recovering(
            &doc,
            &source,
            &mut warnings,
            Ok(Box::new(backend) as Box<dyn AudioBackend>),
        )?;
        assert!(
            audio.telemetry().null_audio,
            "open failure falls back to the null driver"
        );
        assert!(
            warnings.iter().any(|w| w.contains("failed to start")),
            "the warning names the open failure: {warnings:?}"
        );
        Ok(())
    }

    #[test]
    fn working_device_stays_real_without_warnings() -> Result<()> {
        let doc = empty_doc();
        let source = std::env::temp_dir().join("audio-fallback.rizz");
        let mut warnings = Vec::new();
        let backend = FakeBackend::new();
        backend.add_device(rizz_audio_io::fake::FakeDevice::new("test", "Test"));
        backend.set_default(Some("test"));
        let mut audio = Audio::start_recovering(
            &doc,
            &source,
            &mut warnings,
            Ok(Box::new(backend) as Box<dyn AudioBackend>),
        )?;
        assert!(
            !audio.telemetry().null_audio,
            "a working device never falls back"
        );
        assert!(warnings.is_empty(), "no fallback warnings: {warnings:?}");
        Ok(())
    }
}
