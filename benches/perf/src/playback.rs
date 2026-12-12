//! Read-only shell model for R-PERF-02. No generated waveform placeholders.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use rizz_core::engine_api::{EngineCommandSink, MeterTarget, TransportCmd};
use rizz_engine::{Engine, EngineHandle, NullAudioIo};
use rizz_media::{DecodedBuffer, MediaCache};
use rizz_ui::model::{
    ActionResult, Banner, DocView, DocumentController, EngineStatusSnapshot, MeterReading,
    ModelAction, PeakAtlas, PeakBin, UiModel,
};

use crate::fixture::{self, BLOCK, CONFIG};

pub struct Playback {
    _driver: NullAudioIo,
    handle: EngineHandle,
    controller: DocumentController,
    tracks: Vec<MeterReading>,
    master: MeterReading,
    scope: Vec<f32>,
}

impl Playback {
    pub fn start(dir: Option<&Path>) -> Result<Self> {
        let (mut controller, cache) = match dir {
            Some(dir) => {
                let doc = fixture::load(dir)?;
                let cache = fixture::import(&doc)?;
                let mut controller = DocumentController::new(doc.clone());
                for m in doc.media().values() {
                    let audio = cache
                        .get(m.id(), m.native_rate())
                        .context("missing audio")?;
                    controller.add_peaks(
                        m.id(),
                        m.path_absolute(),
                        m.native_rate(),
                        m.length_frames(),
                        &bins(&audio),
                    );
                }
                (controller, cache)
            }
            None => (DocumentController::empty(), Arc::new(MediaCache::new())),
        };
        controller.banners.push(Banner::NullAudio);
        let mut parts = Engine::create(CONFIG)?;
        parts
            .handle
            .submit_plan(fixture::plan(controller.document(), cache)?)?;
        if dir.is_some() {
            parts.handle.transport(TransportCmd::Play)?;
        }
        Ok(Self {
            _driver: NullAudioIo::start(parts.engine, BLOCK)?,
            handle: parts.handle,
            tracks: vec![MeterReading::default(); controller.doc().tracks.len()],
            controller,
            master: MeterReading::default(),
            scope: Vec::new(),
        })
    }

    pub fn update(&mut self) {
        self.controller
            .set_engine_status(self.handle.status().snapshot());
        while let Some(m) = self.handle.pop_meter() {
            let value = MeterReading {
                peak_l: m.peak_l,
                peak_r: m.peak_r,
                rms_l: m.rms_l,
                rms_r: m.rms_r,
            };
            match m.target {
                MeterTarget::Master => self.master = value,
                MeterTarget::Track(id) => {
                    if let Some(i) = self.doc().track_index(id) {
                        self.tracks[i] = value;
                    }
                }
            }
        }
        self.scope.clear();
        while let Some(x) = self.handle.pop_scope() {
            self.scope.push(x);
        }
    }
}

impl UiModel for Playback {
    fn doc(&self) -> &DocView {
        self.controller.doc()
    }
    fn engine(&self) -> EngineStatusSnapshot {
        self.controller.engine()
    }
    fn banners(&self) -> Vec<Banner> {
        self.controller.banners()
    }
    fn track_meter(&self, index: usize) -> MeterReading {
        self.tracks.get(index).copied().unwrap_or_default()
    }
    fn master_meter(&self) -> MeterReading {
        self.master
    }
    fn peaks(&self) -> Arc<PeakAtlas> {
        self.controller.peaks()
    }
    fn scope(&self, out: &mut Vec<f32>) {
        out.extend_from_slice(&self.scope);
    }
    fn is_dirty(&self) -> bool {
        false
    }
    fn apply(&mut self, _: ModelAction) -> ActionResult {
        Err("read-only performance probe".into())
    }
}

// The UI's level zero needs 16-frame extrema + RMS. The on-disk media cache
// stores only extrema over 64 frames, so use the decoded source directly.
fn bins(audio: &DecodedBuffer) -> Vec<PeakBin> {
    let n = PeakAtlas::BASE_SPP as usize;
    audio
        .channel(0)
        .chunks(n)
        .zip(audio.channel(1).chunks(n))
        .map(|(l, r)| {
            let (mut lo, mut hi, mut squares) = (f32::MAX, f32::MIN, 0.0);
            for &x in l.iter().chain(r) {
                lo = lo.min(x);
                hi = hi.max(x);
                squares += x * x;
            }
            [lo, hi, (squares / (l.len() + r.len()) as f32).sqrt(), 0.0]
        })
        .collect()
}
