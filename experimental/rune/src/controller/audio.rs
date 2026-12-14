use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, mpsc};

use anyhow::{Context, Result, anyhow, ensure};
use rizz_audio_io::{
    AudioIo, AudioIoConfig, AudioRenderer, AudioSettings, IoState, fake::FakeBackend,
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
        }
    }
}

pub(super) struct Audio {
    // Drop the stream/engine before the producer, plan pin and retire collector.
    io: AudioIo,
    handle: EngineHandle,
    plan: Arc<RenderPlan>,
    _collector: Collector,
    backend: Arc<EngineStatus>,
    config: EngineConfig,
    pub map: ConstantTempoMap,
    pub cache: Arc<MediaCache>,
    master: Option<MeterFrame>,
    tracks: HashMap<TrackId, MeterFrame>,
}

impl Audio {
    pub fn start(
        doc: &Document,
        path: &Path,
        null: bool,
        warnings: &mut Vec<String>,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let renderer = Box::new(Renderer {
            engine: None,
            prepared: tx,
        });
        let backend = Arc::new(EngineStatus::new());
        let settings = AudioIoConfig {
            auto_reconnect: false,
            null_sample_rate: 48_000,
            ..Default::default()
        };
        let io = if null {
            AudioIo::new(
                Box::new(FakeBackend::new()),
                renderer,
                backend.clone(),
                settings,
            )
        } else {
            let mut io = AudioIo::with_cpal(renderer, backend.clone(), settings)?;
            io.open(AudioSettings::default())
                .context("opening default output")?;
            io
        };
        let (config, mut handle, retired) =
            rx.try_iter().last().context("audio not prepared")??;
        let collector = Collector::spawn(retired)?;
        let map = ConstantTempoMap::new(doc.tempo(), config.sample_rate)?;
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
        let plan = Arc::new(plan);
        handle.submit_plan(plan.clone())?;
        Ok(Self {
            io,
            handle,
            plan,
            _collector: collector,
            backend,
            config,
            map,
            cache,
            master: None,
            tracks: HashMap::new(),
        })
    }

    pub fn send(&mut self, command: TransportCmd) -> Result<()> {
        if command == TransportCmd::Play {
            ensure!(
                !matches!(self.io.state(), IoState::Lost { .. }),
                "audio device lost; reopen project"
            );
            ensure!(
                !self.handle.status().snapshot().fault_reset
                    && !self.backend.snapshot().fault_reset,
                "audio fault; reopen project"
            );
        }
        self.handle.transport(command)?;
        Ok(())
    }

    pub fn fast_mix(&self, command: &EditCommand) -> bool {
        let EditCommand::SetTrackMix { track, mix } = command else {
            return false;
        };
        let Some(params) = self.plan.track_mix_params(*track) else {
            return false;
        };
        match mix {
            TrackMix::Volume(db) => params.set(MIX_VOLUME_SLOT, db.get().max(VOLUME_FLOOR_DB)),
            TrackMix::Pan(pan) => params.set(MIX_PAN_SLOT, *pan),
            _ => return false,
        }
        true
    }

    pub fn rebuild(&mut self, doc: &Document) -> Result<()> {
        let plan = recompile(
            doc,
            &MediaCacheProvider::new(self.cache.clone()),
            &DspProcessorFactory::new(),
            &NoPlugins,
            self.config,
            &self.plan,
        )
        .map_err(|r| anyhow!("recompiling audio: {:?}", r.errors))?;
        let plan = Arc::new(plan);
        self.handle.submit_plan(plan.clone())?;
        self.plan = plan;
        Ok(())
    }

    pub fn telemetry(&mut self) -> Telemetry {
        self.io.poll();
        let lost = matches!(self.io.state(), IoState::Lost { .. });
        let mut status = self.handle.status().snapshot();
        if lost && status.playing {
            let _ = self.handle.transport(TransportCmd::Stop);
        }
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
            position_ticks: self
                .map
                .samples_to_ticks(Samples(status.position_samples))
                .get(),
            tracks: self.tracks.clone(),
            master: self.master,
            scope,
            null_audio: !matches!(self.io.state(), IoState::Running { .. }),
            device_lost: lost,
        }
    }
}
