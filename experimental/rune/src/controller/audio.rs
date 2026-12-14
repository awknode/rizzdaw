use std::collections::HashMap;
use std::path::Path;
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
    handle: EngineHandle,
    plan: Arc<RenderPlan>,
    _collector: Collector,
    backend: Arc<EngineStatus>,
    config: EngineConfig,
    position_ticks: Arc<AtomicI64>,
    // Validate queued seeks against the most recently submitted plan.
    pub map: ConstantTempoMap,
    pub cache: Arc<MediaCache>,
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
        let driver: Box<dyn AudioBackend> = if null {
            Box::new(FakeBackend::new())
        } else {
            Box::new(CpalBackend::new()?)
        };
        Self::with_backend(doc, path, null, warnings, driver)
    }

    pub(super) fn with_backend(
        doc: &Document,
        path: &Path,
        null: bool,
        warnings: &mut Vec<String>,
        driver: Box<dyn AudioBackend>,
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
            null_sample_rate: 48_000,
            ..Default::default()
        };
        let mut io = AudioIo::new(driver, renderer, backend.clone(), settings);
        if !null {
            io.open(AudioSettings::default())
                .context("opening default output")?;
        }
        let (config, mut handle, retired) =
            rx.try_iter().last().context("audio not prepared")??;
        let collector = Collector::spawn(retired)?;
        let cache = super::project::decode(doc, path, config.sample_rate, warnings)?;
        let plan = compile(
            doc,
            &MediaCacheProvider::new(cache.clone()),
            &DspProcessorFactory::new(),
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
        let plan = recompile(
            doc,
            &MediaCacheProvider::new(self.cache.clone()),
            &DspProcessorFactory::new(),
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
