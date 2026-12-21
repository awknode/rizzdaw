//! Shared test doubles and fixture builders for `rizz-engine` integration
//! tests. Expected values in the tests come from SPEC examples.

#![allow(dead_code)]

pub mod alloc_guard;

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

use rizz_core::document::Blake3Hex;
use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::plugin_api::{ParamEvent, PluginProcessor};
use rizz_core::processor::{ParamBlock, Processor};
use rizz_core::{
    BuiltinKind, Clip, ClipId, DeviceId, DeviceKind, DeviceSlot, Document, MediaId, MediaRef,
    PluginInstanceId, ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId,
};
use rizz_engine::{
    EngineConfig, MediaBuffer, MediaProvider, OfflineRenderer, PluginDevice, PluginProvider,
    ProcessorFactory, RenderPlan, VecMediaBuffer, compile,
};

pub use alloc_guard::assert_no_alloc;

pub const SR: u32 = 48_000;
pub const BEAT: i64 = 960;
pub const BAR: i64 = 3840;

pub fn cfg(max_block: usize) -> EngineConfig {
    EngineConfig::new(SR, max_block)
}

// ---------------------------------------------------------------------------
// Test processors
// ---------------------------------------------------------------------------

pub const GAIN_PARAMS: &[ParamDesc] = &[ParamDesc {
    key: "gain_db",
    name: "Gain",
    unit: ParamUnit::Db,
    min: -60.0,
    max: 24.0,
    default: 0.0,
    scale: ParamScale::Db,
    smoothing_ms: 20.0,
    choices: &[],
}];

/// Gain with a per-sample linear smoother (20 ms), like the real devices.
pub struct GainProc {
    cur: f32,
    target: f32,
    step: f32,
    remaining: u32,
    ramp: u32,
}

impl GainProc {
    pub fn new() -> Self {
        Self {
            cur: 1.0,
            target: 1.0,
            step: 0.0,
            remaining: 0,
            ramp: 960,
        }
    }
}

impl Processor for GainProc {
    fn params(&self) -> &'static [ParamDesc] {
        GAIN_PARAMS
    }
    fn set_sample_rate(&mut self, sr: u32, _: usize) {
        self.ramp = (sr / 50).max(1);
        self.reset();
    }
    fn reset(&mut self) {
        self.cur = 1.0;
        self.target = 1.0;
        self.remaining = 0;
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], n: usize, p: &ParamBlock) {
        let t = 10f32.powf(p.get(0) / 20.0);
        if t != self.target {
            self.target = t;
            self.remaining = self.ramp;
            self.step = (t - self.cur) / self.ramp as f32;
        }
        for i in 0..n {
            if self.remaining > 0 {
                self.remaining -= 1;
                self.cur = if self.remaining == 0 {
                    self.target
                } else {
                    self.cur + self.step
                };
            }
            l[i] *= self.cur;
            r[i] *= self.cur;
        }
    }
}

/// Pure delay of `n` samples that reports latency `n`.
pub struct LatencyProc {
    n: usize,
    bl: Vec<f32>,
    br: Vec<f32>,
    pos: usize,
}

impl LatencyProc {
    pub fn new(n: usize) -> Self {
        Self {
            n,
            bl: vec![0.0; n.max(1)],
            br: vec![0.0; n.max(1)],
            pos: 0,
        }
    }
}

impl Processor for LatencyProc {
    fn params(&self) -> &'static [ParamDesc] {
        &[]
    }
    fn set_sample_rate(&mut self, _: u32, _: usize) {
        self.reset();
    }
    fn reset(&mut self) {
        self.bl.fill(0.0);
        self.br.fill(0.0);
        self.pos = 0;
    }
    fn latency_samples(&self) -> u32 {
        self.n as u32
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], frames: usize, _: &ParamBlock) {
        if self.n == 0 {
            return;
        }
        for i in 0..frames {
            std::mem::swap(&mut self.bl[self.pos], &mut l[i]);
            std::mem::swap(&mut self.br[self.pos], &mut r[i]);
            self.pos = (self.pos + 1) % self.n;
        }
    }
}

/// Emits NaN on every sample.
pub struct NanProc;

impl Processor for NanProc {
    fn params(&self) -> &'static [ParamDesc] {
        &[]
    }
    fn set_sample_rate(&mut self, _: u32, _: usize) {}
    fn reset(&mut self) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32], n: usize, _: &ParamBlock) {
        l[..n].fill(f32::NAN);
        r[..n].fill(f32::INFINITY);
    }
}

/// Stateful one-pole low-pass ("envelope with release"), time constant
/// `tau_ms`. Its state must survive plan swaps (R-RT-02 Example B).
pub struct OnePoleProc {
    tau_ms: f64,
    c: f32,
    yl: f32,
    yr: f32,
}

impl OnePoleProc {
    pub fn new(tau_ms: f64) -> Self {
        Self {
            tau_ms,
            c: 0.0,
            yl: 0.0,
            yr: 0.0,
        }
    }
}

impl Processor for OnePoleProc {
    fn params(&self) -> &'static [ParamDesc] {
        &[]
    }
    fn set_sample_rate(&mut self, sr: u32, _: usize) {
        self.c = (-1.0 / (self.tau_ms * 1e-3 * f64::from(sr))).exp() as f32;
        self.reset();
    }
    fn reset(&mut self) {
        self.yl = 0.0;
        self.yr = 0.0;
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], n: usize, _: &ParamBlock) {
        for i in 0..n {
            self.yl = self.c * self.yl + (1.0 - self.c) * l[i];
            self.yr = self.c * self.yr + (1.0 - self.c) * r[i];
            l[i] = self.yl;
            r[i] = self.yr;
        }
    }
}

/// Multiplies by `mul` then adds `add` (order-sensitive chain tests).
pub struct AffineProc {
    pub mul: f32,
    pub add: f32,
}

impl Processor for AffineProc {
    fn params(&self) -> &'static [ParamDesc] {
        &[]
    }
    fn set_sample_rate(&mut self, _: u32, _: usize) {}
    fn reset(&mut self) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32], n: usize, _: &ParamBlock) {
        for s in l[..n].iter_mut().chain(r[..n].iter_mut()) {
            *s = *s * self.mul + self.add;
        }
    }
}

/// Panics in `process` (fault handling, SPEC §8).
pub struct PanicProc;

impl Processor for PanicProc {
    fn params(&self) -> &'static [ParamDesc] {
        &[]
    }
    fn set_sample_rate(&mut self, _: u32, _: usize) {}
    fn reset(&mut self) {}
    fn process(&mut self, _: &mut [f32], _: &mut [f32], _: usize, _: &ParamBlock) {
        panic!("test device panic");
    }
}

type MakeProc = Arc<dyn Fn() -> Box<dyn Processor> + Send + Sync>;

/// Built-in factory double: `GainPan` → [`GainProc`], `Filter` →
/// [`OnePoleProc`] (50 ms), `Compressor` → [`LatencyProc`] (64), unless a
/// per-`DeviceId` override is registered.
#[derive(Default)]
pub struct TestFactory {
    overrides: HashMap<DeviceId, MakeProc>,
    pub created: Cell<usize>,
}

impl TestFactory {
    pub fn with(
        mut self,
        id: DeviceId,
        f: impl Fn() -> Box<dyn Processor> + Send + Sync + 'static,
    ) -> Self {
        self.overrides.insert(id, Arc::new(f));
        self
    }
}

impl ProcessorFactory for TestFactory {
    fn create(&self, kind: BuiltinKind, slot: &DeviceSlot) -> Result<Box<dyn Processor>, String> {
        self.created.set(self.created.get() + 1);
        if let Some(f) = self.overrides.get(&slot.id()) {
            return Ok(f());
        }
        Ok(match kind {
            BuiltinKind::GainPan => Box::new(GainProc::new()),
            BuiltinKind::Filter => Box::new(OnePoleProc::new(50.0)),
            BuiltinKind::Compressor => Box::new(LatencyProc::new(64)),
            other => rizz_dsp::create_builtin(other)?,
        })
    }
}

/// Plugin processor double: a pure delay of `n` samples.
pub struct DelayPlugin {
    n: usize,
    bl: Vec<f32>,
    br: Vec<f32>,
    pos: usize,
}

impl PluginProcessor for DelayPlugin {
    fn process(
        &mut self,
        inputs: &[&[f32]],
        outputs: &mut [&mut [f32]],
        frames: usize,
        _: &[ParamEvent],
    ) {
        for i in 0..frames {
            let (xl, xr) = (inputs[0][i], inputs[1][i]);
            if self.n == 0 {
                outputs[0][i] = xl;
                outputs[1][i] = xr;
                continue;
            }
            outputs[0][i] = self.bl[self.pos];
            outputs[1][i] = self.br[self.pos];
            self.bl[self.pos] = xl;
            self.br[self.pos] = xr;
            self.pos = (self.pos + 1) % self.n;
        }
    }
}

/// Plugin provider double: plugin id `test.latency<N>` gives a delay plugin
/// reporting latency N; anything else is "missing".
#[derive(Default)]
pub struct TestPlugins {
    pub created: Cell<usize>,
}

impl PluginProvider for TestPlugins {
    fn processor(&self, slot: &DeviceSlot, _: u32, _: usize) -> Result<PluginDevice, String> {
        let DeviceKind::Clap { plugin_id, .. } = slot.kind() else {
            return Err("not a plugin".into());
        };
        let n: usize = plugin_id
            .strip_prefix("test.latency")
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("plugin {plugin_id} not installed"))?;
        self.created.set(self.created.get() + 1);
        Ok(PluginDevice {
            processor: Box::new(DelayPlugin {
                n,
                bl: vec![0.0; n.max(1)],
                br: vec![0.0; n.max(1)],
                pos: 0,
            }),
            latency_samples: n as u32,
        })
    }
}

pub fn plugin_slot(plugin_id: &str) -> DeviceSlot {
    DeviceSlot::new(
        DeviceId::new(),
        DeviceKind::Clap {
            plugin_id: plugin_id.into(),
            plugin_name: plugin_id.into(),
            instance: PluginInstanceId::new(),
            state: None,
        },
    )
}

pub fn builtin(kind: BuiltinKind) -> DeviceSlot {
    DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(kind))
}

// ---------------------------------------------------------------------------
// Media and documents
// ---------------------------------------------------------------------------

/// Media provider double: buffers are already at the engine rate.
#[derive(Default, Clone)]
pub struct TestMedia {
    pub buffers: HashMap<MediaId, Arc<VecMediaBuffer>>,
}

impl MediaProvider for TestMedia {
    fn decoded(&self, media: &MediaRef, _sr: u32) -> Option<Arc<dyn MediaBuffer>> {
        self.buffers
            .get(&media.id())
            .map(|b| Arc::clone(b) as Arc<dyn MediaBuffer>)
    }
}

pub struct Proj {
    pub doc: Document,
    pub media: TestMedia,
}

impl Default for Proj {
    fn default() -> Self {
        Self::new()
    }
}

impl Proj {
    pub fn new() -> Self {
        Self {
            doc: Document::new(ProjectMeta::new(
                ProjectId::new(),
                "Fixture",
                "2026-12-11T00:00:00Z",
                "0.1.0",
            )),
            media: TestMedia::default(),
        }
    }

    /// Adds media whose engine-rate buffer is `channels`, declared at
    /// `native_rate` with `native_frames` frames.
    pub fn add_media_native(
        &mut self,
        channels: Vec<Vec<f32>>,
        native_rate: u32,
        native_frames: u64,
    ) -> MediaId {
        let id = MediaId::new();
        let n = channels.len() as u16;
        let r = MediaRef::new(
            id,
            "C:/fixtures/synthetic.wav",
            Blake3Hex::new("ab".repeat(32)).unwrap(),
            n,
            native_rate,
            native_frames,
        )
        .unwrap();
        self.doc = self.doc.clone().with_media(Arc::new(r));
        self.media
            .buffers
            .insert(id, Arc::new(VecMediaBuffer::new(channels)));
        id
    }

    pub fn add_media(&mut self, channels: Vec<Vec<f32>>) -> MediaId {
        let frames = channels[0].len() as u64;
        self.add_media_native(channels, SR, frames)
    }

    pub fn mono(&mut self, samples: Vec<f32>) -> MediaId {
        self.add_media(vec![samples])
    }

    pub fn add_track(&mut self, t: Track) -> TrackId {
        let id = t.id();
        self.doc = self.doc.clone().with_track(Arc::new(t));
        id
    }

    pub fn replace_track(&mut self, t: Track) {
        let tracks = self
            .doc
            .tracks()
            .iter()
            .map(|x| {
                if x.id() == t.id() {
                    Arc::new(t.clone())
                } else {
                    Arc::clone(x)
                }
            })
            .collect();
        self.doc = self.doc.clone().with_tracks(tracks);
    }

    pub fn track(&self, id: TrackId) -> Track {
        (**self.doc.track(id).unwrap()).clone()
    }

    pub fn set_loop(&mut self, start: i64, end: i64) {
        self.doc = self
            .doc
            .clone()
            .with_loop(Some((Ticks(start), Ticks(end))), true)
            .unwrap();
    }

    pub fn compile_with(&self, f: &TestFactory, max_block: usize) -> RenderPlan {
        compile(
            &self.doc,
            &self.media,
            f,
            &TestPlugins::default(),
            cfg(max_block),
        )
        .unwrap()
    }

    pub fn compile(&self, max_block: usize) -> RenderPlan {
        self.compile_with(&TestFactory::default(), max_block)
    }
}

pub fn impulse(len: usize) -> Vec<f32> {
    let mut v = vec![0.0; len];
    v[0] = 1.0;
    v
}

pub fn dc(value: f32, len: usize) -> Vec<f32> {
    vec![value; len]
}

pub fn clip(media: MediaId, start: i64, len: i64) -> Clip {
    Clip::new(ClipId::new(), media, Ticks(start), Ticks(len)).unwrap()
}

/// A track with the given clips (sorted by the caller) at 0 dB.
pub fn track(clips: Vec<Clip>) -> Track {
    Track::new(TrackId::new(), "T", Rgb::new(1, 2, 3))
        .with_clips(clips.into_iter().map(Arc::new).collect())
}

pub fn hard_left(t: Track) -> Track {
    t.with_pan(-1.0).unwrap()
}

/// Offline render of `frames` frames with `block`-sized calls, every
/// `process_block` under the allocation guard (R-RT-01).
pub fn render(plan: RenderPlan, block: usize, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut r = OfflineRenderer::new(Arc::new(plan), block).unwrap();
    let (mut l, mut rr) = (vec![0.0; frames], vec![0.0; frames]);
    assert_no_alloc(|| r.render_into(&mut l, &mut rr));
    (l, rr)
}

pub fn nonzero(x: &[f32]) -> Vec<usize> {
    x.iter()
        .enumerate()
        .filter(|(_, v)| **v != 0.0)
        .map(|(i, _)| i)
        .collect()
}

pub fn approx(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

pub const CENTRE: f32 = std::f32::consts::FRAC_1_SQRT_2;
