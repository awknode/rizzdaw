//! Lifted RizzDAW DSP, clip source, track strip, and external plugin adapters
//! running directly on Manifold's `manifold-node-v1` (`CustomNode`) contract.
//!
//! Zero locks, zero `unsafe impl Sync`, and zero audio-thread allocations:
//! `rizz_core::Processor` and `rizz_core::plugin_api::PluginProcessor` are both
//! `Send` (not `Sync`), which maps 1:1 onto the relaxed `CustomNode: Send + 'static`.

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeCapabilities,
};
use rizz_core::plugin_api::PluginProcessor;
use rizz_core::processor::{ParamBlock, Processor};
use rizz_core::time::TICKS_PER_BAR;
use rizz_core::{BuiltinKind, Clip, ConstantTempoMap, FadeShape, Samples, Ticks, TimeMap};
use rizz_dsp::BypassState;
use rizz_engine::MediaBuffer;
use rizz_engine::inspire::{Tone, Voice as InspireVoice};
use serde_json::Value;

pub const TRACK_PARAM_VOLUME_DB: u32 = 0;
pub const TRACK_PARAM_PAN: u32 = 1;
pub const TRACK_PARAM_AUDIBLE: u32 = 2;
pub const MASTER_PARAM_VOLUME_DB: u32 = 0;
pub const DEVICE_PARAM_ENABLED: u32 = u32::MAX;

pub const VOLUME_FLOOR_DB: f32 = -150.0;

#[inline]
pub fn volume_to_linear(db: f32) -> f32 {
    if !db.is_finite() || db <= VOLUME_FLOOR_DB {
        0.0
    } else {
        10f32.powf(db / 20.0)
    }
}

#[inline]
fn scrub_stereo(l: &mut [f32], r: &mut [f32]) -> u64 {
    let mut bad = 0u64;
    for s in l.iter_mut().chain(r.iter_mut()) {
        if !s.is_finite() {
            *s = 0.0;
            bad += 1;
        }
    }
    bad
}

// ---------------------------------------------------------------------------
// 1. Linear parameter smoother matching RizzDAW's R-DSP-05 ramp timing
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct RampSmoother {
    current: f32,
    target: f32,
    step: f32,
    remaining: usize,
    ramp_samples: usize,
}

impl RampSmoother {
    pub fn new(initial: f32, ramp_ms: f32, sample_rate: f32) -> Self {
        let ramp_samples = ((ramp_ms * 0.001 * sample_rate).round() as usize).max(1);
        Self {
            current: initial,
            target: initial,
            step: 0.0,
            remaining: 0,
            ramp_samples,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        if (target - self.target).abs() <= f32::EPSILON {
            return;
        }
        self.target = target;
        self.remaining = self.ramp_samples;
        self.step = (target - self.current) / self.ramp_samples as f32;
    }

    #[inline]
    pub fn value(&self) -> f32 {
        self.current
    }

    #[inline]
    pub fn is_ramping(&self) -> bool {
        self.remaining > 0
    }

    #[inline]
    pub fn next_value(&mut self) -> f32 {
        if self.remaining > 0 {
            self.current += self.step;
            self.remaining -= 1;
            if self.remaining == 0 {
                self.current = self.target;
            }
        }
        self.current
    }

    pub fn continue_from(&mut self, old: &Self) {
        let target = self.target;
        self.current = old.current;
        self.target = old.current;
        self.remaining = 0;
        self.step = 0.0;
        self.set_target(target);
    }
}

// ---------------------------------------------------------------------------
// 2. Lifted `rizz_core::Processor` CustomNode (Send, !Sync, zero locks/unsafe)
// ---------------------------------------------------------------------------

pub struct RizzProcessorNode {
    kind_tag: String,
    proc: Box<dyn Processor>,
    params: ParamBlock,
    bypass: BypassState,
    enabled: bool,
    latency: usize,
    max_frames: usize,
    nonfinite: Arc<AtomicU64>,
    key_peak: f32,
    key_release: f32,
}

impl RizzProcessorNode {
    pub fn new(
        kind_tag: String,
        mut proc: Box<dyn Processor>,
        initial_values: &[(u32, f32)],
        enabled: bool,
        sample_rate: f32,
        max_frames: usize,
    ) -> Self {
        let descs = proc.params();
        let params = ParamBlock::from_descs(descs);
        for &(slot, val) in initial_values {
            if (slot as usize) < descs.len() {
                params.set(slot as usize, val);
            }
        }
        let sr_u32 = sample_rate.round() as u32;
        proc.set_sample_rate(sr_u32, max_frames);
        let latency = proc.latency_samples() as usize;
        Self {
            kind_tag,
            proc,
            params,
            bypass: BypassState::new(latency as u32),
            enabled,
            latency,
            max_frames,
            nonfinite: Arc::new(AtomicU64::new(0)),
            key_peak: 0.0,
            key_release: 0.1_f32.powf(1.0 / (0.3 * sr_u32 as f32)),
        }
    }
}

impl CustomNode for RizzProcessorNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.max_frames);
        let input = ctx.input_audio(0);
        let key = ctx
            .input_audio(1)
            .map(|[kl, kr]| (&kl[..frames], &kr[..frames]));
        if let Some((kl, kr)) = key {
            let mut peak = self.key_peak;
            for i in 0..frames {
                let fl = if kl[i].is_finite() { kl[i].abs() } else { 0.0 };
                let fr = if kr[i].is_finite() { kr[i].abs() } else { 0.0 };
                peak = (peak * self.key_release).max(fl).max(fr);
                if peak < 1e-10 {
                    peak = 0.0;
                }
            }
            self.key_peak = peak;
        }
        let proc = &mut self.proc;
        let params = &self.params;
        let nonfinite = &self.nonfinite;
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            if let Some([in_l, in_r]) = input {
                out_l[..frames].copy_from_slice(&in_l[..frames]);
                out_r[..frames].copy_from_slice(&in_r[..frames]);
            }
            self.bypass.process(
                self.enabled,
                &mut out_l[..frames],
                &mut out_r[..frames],
                |l, r| {
                    if key.is_some() {
                        proc.process_with_key(l, r, frames, params, key);
                    } else {
                        proc.process(l, r, frames, params);
                    }
                    let bad = scrub_stereo(l, r);
                    if bad > 0 {
                        nonfinite.fetch_add(bad, Ordering::Relaxed);
                    }
                },
            );
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == DEVICE_PARAM_ENABLED {
            self.enabled = value >= 0.5;
            return true;
        }
        let slot = id as usize;
        if slot < self.params.len() {
            self.params.set(slot, value);
            true
        } else {
            false
        }
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        if id == DEVICE_PARAM_ENABLED {
            return Some(if self.enabled { 1.0 } else { 0.0 });
        }
        let slot = id as usize;
        (slot < self.params.len()).then(|| self.params.get(slot))
    }

    fn reset(&mut self) {
        self.proc.reset();
    }

    fn latency_samples(&self) -> usize {
        self.latency
    }

    fn meter(&self, band: usize) -> Option<f32> {
        (band == 0).then_some(self.key_peak)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        if prev.kind_tag != self.kind_tag
            || prev.latency != self.latency
            || prev.max_frames != self.max_frames
        {
            return false;
        }
        std::mem::swap(&mut self.proc, &mut prev.proc);
        std::mem::swap(&mut self.bypass, &mut prev.bypass);
        true
    }
}

pub struct BuiltinNodeFactory {
    spec: CustomNodeSpec,
    kind: BuiltinKind,
}

impl BuiltinNodeFactory {
    pub fn new(kind: BuiltinKind) -> Self {
        let descs = rizz_dsp::builtin_params(kind);
        let mut parameters: Vec<CustomParamSpec> = descs
            .iter()
            .enumerate()
            .map(|(idx, d)| {
                CustomParamSpec::float(idx as u32, d.key, d.name, d.min, d.max, d.default, "")
            })
            .collect();
        parameters.push(CustomParamSpec::float(
            DEVICE_PARAM_ENABLED,
            "enabled",
            "Enabled",
            0.0,
            1.0,
            1.0,
            "",
        ));
        let type_id = format!("rizz/builtin/{:?}", kind).to_lowercase();
        let spec = CustomNodeSpec {
            type_id,
            display_name: format!("Rizz {:?}", kind),
            version: "0.9.2".into(),
            inputs: vec![
                CustomPortSpec::audio("in"),
                CustomPortSpec::audio("sidechain"),
            ],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters,
        };
        Self { spec, kind }
    }

    pub fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for BuiltinNodeFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_live_state: true,
            ..NodeCapabilities::NONE
        }
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let proc =
            rizz_dsp::create_builtin(self.kind).map_err(|_| GraphError::InvalidPreparation)?;
        let enabled = config.get("enabled").is_none_or(|v| v >= 0.5);
        let mut initials = Vec::new();
        for (idx, desc) in proc.params().iter().enumerate() {
            if let Some(v) = config.get_f32(desc.key) {
                initials.push((idx as u32, v));
            }
        }
        Ok(Box::new(RizzProcessorNode::new(
            self.spec.type_id.clone(),
            proc,
            &initials,
            enabled,
            sample_rate,
            max_frames,
        )))
    }
}

/// Factory for `rizz_dsp::LatencyTestDevice` (used in RizzDAW's PDC fixtures).
pub struct LatencyTestNodeFactory {
    spec: CustomNodeSpec,
}

impl LatencyTestNodeFactory {
    pub fn new() -> Self {
        let spec = CustomNodeSpec {
            type_id: "rizz/test/latency".into(),
            display_name: "Rizz Latency Test".into(),
            version: "0.9.2".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(
                DEVICE_PARAM_ENABLED,
                "enabled",
                "Enabled",
                0.0,
                1.0,
                1.0,
                "",
            )],
        };
        Self { spec }
    }

    pub fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl Default for LatencyTestNodeFactory {
    fn default() -> Self {
        Self::new()
    }
}

impl CustomNodeFactory for LatencyTestNodeFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_live_state: true,
            ..NodeCapabilities::NONE
        }
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let latency = config.get("latency").unwrap_or(64.0).max(0.0).round() as u32;
        let enabled = config.get("enabled").is_none_or(|v| v >= 0.5);
        let proc: Box<dyn Processor> = Box::new(rizz_dsp::LatencyTestDevice::new(latency));
        Ok(Box::new(RizzProcessorNode::new(
            format!("rizz/test/latency/{latency}"),
            proc,
            &[],
            enabled,
            sample_rate,
            max_frames,
        )))
    }
}

// ---------------------------------------------------------------------------
// 3. External `!Sync` `PluginProcessor` adapter (CLAP hosting proof)
// ---------------------------------------------------------------------------

pub struct RizzPluginNode {
    plugin_key: String,
    proc: Box<dyn PluginProcessor>,
    bypass: BypassState,
    enabled: bool,
    latency: usize,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
}

impl RizzPluginNode {
    pub fn new(
        plugin_key: String,
        proc: Box<dyn PluginProcessor>,
        latency: usize,
        enabled: bool,
        max_frames: usize,
    ) -> Self {
        Self {
            plugin_key,
            proc,
            bypass: BypassState::new(latency as u32),
            enabled,
            latency,
            in_l: vec![0.0; max_frames],
            in_r: vec![0.0; max_frames],
        }
    }
}

impl CustomNode for RizzPluginNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.in_l.len());
        if let Some([l, r]) = ctx.input_audio(0) {
            self.in_l[..frames].copy_from_slice(&l[..frames]);
            self.in_r[..frames].copy_from_slice(&r[..frames]);
        } else {
            self.in_l[..frames].fill(0.0);
            self.in_r[..frames].fill(0.0);
        }
        let in_l = &self.in_l[..frames];
        let in_r = &self.in_r[..frames];
        let proc = &mut self.proc;
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            out_l[..frames].copy_from_slice(in_l);
            out_r[..frames].copy_from_slice(in_r);
            self.bypass.process(
                self.enabled,
                &mut out_l[..frames],
                &mut out_r[..frames],
                |l, r| {
                    let inputs: [&[f32]; 2] = [in_l, in_r];
                    let mut outputs: [&mut [f32]; 2] = [l, r];
                    proc.process(&inputs, &mut outputs, frames, &[]);
                    let _ = scrub_stereo(l, r);
                },
            );
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == DEVICE_PARAM_ENABLED {
            self.enabled = value >= 0.5;
            true
        } else {
            false
        }
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        (id == DEVICE_PARAM_ENABLED).then_some(if self.enabled { 1.0 } else { 0.0 })
    }

    fn latency_samples(&self) -> usize {
        self.latency
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        if prev.plugin_key != self.plugin_key || prev.latency != self.latency {
            return false;
        }
        std::mem::swap(&mut self.proc, &mut prev.proc);
        std::mem::swap(&mut self.bypass, &mut prev.bypass);
        true
    }
}

// ---------------------------------------------------------------------------
// 4. RizzDAW Clip Source CustomNode (decoded clips + built-in synth patterns)
// ---------------------------------------------------------------------------

const SYNTH_BITS: u32 = 12;
const SYNTH_SIZE: usize = 1 << SYNTH_BITS;
type SynthWave = [f32; SYNTH_SIZE + 1];

fn synth_wavetable(tone: usize, pitch: f64) -> &'static SynthWave {
    static TABLES: [[OnceLock<SynthWave>; 3]; 3] = [const { [const { OnceLock::new() }; 3] }; 3];
    let band = usize::from(2.0 * pitch < 0.5) + usize::from(3.0 * pitch < 0.5);
    TABLES[tone][band].get_or_init(|| {
        let (second, third) = [(0.12, 0.04), (0.5, 0.24), (0.0, 0.42)][tone];
        let b = if band >= 1 { second } else { 0.0 };
        let c = if band >= 2 { third } else { 0.0 };
        std::array::from_fn(|i| {
            let phase = std::f64::consts::TAU * (i % SYNTH_SIZE) as f64 / SYNTH_SIZE as f64;
            (phase.sin() + b * (2.0 * phase).sin() + c * (3.0 * phase).sin()) as f32
        })
    })
}

struct PreparedSynthVoice {
    start: i64,
    end: i64,
    release_at: i64,
    release: f32,
    gain: f32,
    step: u64,
    wave: &'static SynthWave,
    native: Option<InspireVoice>,
}

impl PreparedSynthVoice {
    fn mix(&self, first: i64, out: &mut [f32], attack: f32) {
        let age = first - self.start;
        let last = self.end - self.start - 1;
        if let Some(native) = &self.native {
            for (sample, i) in out.iter_mut().zip(age..) {
                let fall = ((last - i) as f32 / self.release).min(1.0);
                *sample += native.at(i as u64, Some(self.release_at as u64), 0.0) * fall * fall;
            }
            return;
        }
        let mut phase = self.step.wrapping_mul(age as u64);
        for (sample, i) in out.iter_mut().zip(age..) {
            let index = (phase >> (64 - SYNTH_BITS)) as usize;
            let frac = ((phase << SYNTH_BITS) >> 40) as f32 * (1.0 / 16_777_216.0);
            let a = self.wave[index];
            let wave = a + (self.wave[index + 1] - a) * frac;
            let rise = (i.min(self.release_at) as f32 / attack).min(1.0);
            let fall = ((last - i) as f32 / self.release).min(1.0);
            *sample += wave * self.gain * rise * fall * fall;
            phase = phase.wrapping_add(self.step);
        }
    }
}

pub struct PreparedSynth {
    pub frames: i64,
    lanes: Vec<Vec<PreparedSynthVoice>>,
    attack: f32,
}

impl PreparedSynth {
    fn render(&self, src: i64, out: &mut [f32]) {
        out.fill(0.0);
        let end = src + out.len() as i64;
        for lane in &self.lanes {
            let first = lane.partition_point(|v| v.end <= src);
            for voice in &lane[first..] {
                if voice.start >= end {
                    break;
                }
                let a = src.max(voice.start);
                let b = end.min(voice.end);
                voice.mix(
                    a,
                    &mut out[(a - src) as usize..(b - src) as usize],
                    self.attack,
                );
            }
        }
    }
}

#[derive(Default)]
pub struct SynthClipBudget {
    notes: usize,
    lanes: BTreeMap<i64, usize>,
}

impl SynthClipBudget {
    fn available(&mut self, start: i64, end: i64) -> usize {
        for frame in [start, end] {
            let previous = self
                .lanes
                .range(..=frame)
                .next_back()
                .map_or(0, |(_, n)| *n);
            self.lanes.insert(frame, previous);
        }
        let peak = self
            .lanes
            .range(start..end)
            .map(|(_, n)| *n)
            .max()
            .unwrap_or(0);
        32usize.min(256usize.saturating_sub(peak))
    }

    pub fn compile(
        &mut self,
        clip: &Clip,
        map: &ConstantTempoMap,
        src: i64,
    ) -> Option<Arc<PreparedSynth>> {
        let text = clip.passthrough().as_json()?;
        if text.len() > 1024 * 1024 {
            return None;
        }
        let data: Value = serde_json::from_str(text).ok()?;
        if data.get(rizz_engine::forge_score::KEY).is_some() {
            return None;
        }
        let wrapper = data.get("org.rizzdaw.pattern")?.as_object()?;
        if wrapper.len() != 3
            || wrapper.get("version")?.as_u64()? != 1
            || wrapper.get("instrument")?.as_str()? != "synth"
        {
            return None;
        }
        let midi = wrapper.get("midi")?.as_object()?;
        let bars = midi.get("bars")?.as_u64()?;
        let notes = midi.get("notes")?.as_array()?;
        if midi.len() != 7
            || midi.get("version")?.as_u64()? != 1
            || !(1..=u64::from(rizz_engine::music::MAX_PATTERN_BARS)).contains(&bars)
            || midi.get("root")?.as_u64()? >= 12
            || !matches!(
                midi.get("step")?.as_u64()?,
                960 | 480 | 320 | 240 | 160 | 120
            )
            || !matches!(
                midi.get("scale")?.as_str()?,
                "Chromatic" | "Major" | "Minor" | "Dorian" | "Pentatonic"
            )
            || notes.len() > 4096
        {
            return None;
        }
        let tone: Tone = serde_json::from_value(midi.get("tone")?.clone()).ok()?;
        let origin = clip
            .start()
            .get()
            .checked_sub(map.samples_to_ticks(Samples(src)).get())?;
        let base = map.ticks_to_samples(Ticks(origin)).get();
        let frame_of = |tick: i64| -> Option<i64> {
            let absolute = origin.checked_add(tick)?;
            map.ticks_to_samples(Ticks(absolute))
                .get()
                .checked_sub(base)
        };
        let ticks = bars as i64 * TICKS_PER_BAR;
        let frames = frame_of(ticks)?;
        let rate = map.sample_rate();
        if self.notes + notes.len() > 65536 {
            return None;
        }
        let clip_start = map.ticks_to_samples(clip.start()).get();
        let clip_end = map.ticks_to_samples(clip.end()).get();
        let limit = self.available(clip_start, clip_end);
        if limit == 0 {
            return None;
        }
        let mut voices = Vec::with_capacity(notes.len());
        for note in notes {
            let on = note.get("start")?.as_i64()?;
            let duration = note.get("duration")?.as_i64()?;
            let key = note.get("key")?.as_u64()?;
            let velocity = note.get("velocity")?.as_u64()?;
            if note.as_object()?.len() != 4
                || !(0..ticks).contains(&on)
                || !(1..=ticks - on).contains(&duration)
                || key >= 128
                || !(1..=127).contains(&velocity)
            {
                return None;
            }
            let start = frame_of(on)?;
            let off = frame_of(on + duration)?;
            let end = frames.min(off.saturating_add(tone.release_frames(rate) as i64));
            let pitch = 440.0 * 2_f64.powf((key as f64 - 69.0) / 12.0) / f64::from(rate);
            if pitch >= 0.5 || end <= start {
                continue;
            }
            voices.push(PreparedSynthVoice {
                start,
                end,
                release_at: off - start,
                release: 0.0,
                step: (pitch * (u64::MAX as f64)).round() as u64,
                gain: 0.16 * velocity as f32 / 127.0,
                wave: synth_wavetable(tone.classic_index().unwrap_or(0), pitch),
                native: InspireVoice::prepare(
                    tone,
                    key as u8,
                    velocity as u8,
                    rate,
                    map.tempo().get(),
                ),
            });
        }
        voices.sort_by_key(|v| v.start);
        let mut lanes: Vec<Vec<PreparedSynthVoice>> = Vec::new();
        for voice in voices {
            if let Some(lane) = lanes
                .iter_mut()
                .find(|lane| lane.last().is_none_or(|v| v.end <= voice.start))
            {
                lane.push(voice);
            } else if lanes.len() < limit {
                lanes.push(vec![voice]);
            } else {
                let lane = lanes
                    .iter_mut()
                    .filter(|lane| {
                        lane.last().is_some_and(|v| {
                            v.start < voice.start && v.start + v.release_at <= voice.start
                        })
                    })
                    .min_by_key(|lane| lane.last().map(|v| v.end))?;
                if let Some(tail) = lane.last_mut() {
                    tail.end = voice.start;
                }
                lane.push(voice);
            }
        }
        for v in lanes.iter_mut().flatten() {
            let last = v.end - v.start - 1;
            v.release_at = v.release_at.min(last - i64::from(rate / 200).min(last / 2));
            v.release = (last - v.release_at).max(1) as f32;
        }
        for (_, n) in self.lanes.range_mut(clip_start..clip_end) {
            *n += lanes.len().max(1);
        }
        self.notes += notes.len();
        Some(Arc::new(PreparedSynth {
            frames,
            lanes,
            attack: rate as f32 * 0.006,
        }))
    }
}

#[derive(Clone)]
pub enum ClipSourceKind {
    Media(Arc<dyn MediaBuffer>),
    Synth(Arc<PreparedSynth>),
}

#[derive(Clone)]
pub struct PreparedClip {
    pub start: i64,
    pub end: i64,
    pub source_offset: usize,
    pub gain: f32,
    pub fade_in: i64,
    pub fade_out: i64,
    pub fade_in_shape: FadeShape,
    pub fade_out_shape: FadeShape,
    pub source: ClipSourceKind,
}

impl PreparedClip {
    #[inline]
    fn gain_at(&self, pos: i64) -> f32 {
        let k = pos - self.start;
        let len = self.end - self.start;
        let mut g = self.gain;
        if k < self.fade_in {
            let x = k as f64 / self.fade_in as f64;
            g *= match self.fade_in_shape {
                FadeShape::Linear => x,
                FadeShape::EqualPower => (x * std::f64::consts::FRAC_PI_2).sin(),
            } as f32;
        }
        let fo_start = len - self.fade_out;
        if self.fade_out > 0 && k >= fo_start {
            let x = (k - fo_start) as f64 / self.fade_out as f64;
            g *= match self.fade_out_shape {
                FadeShape::Linear => 1.0 - x,
                FadeShape::EqualPower => (x * std::f64::consts::FRAC_PI_2).cos(),
            } as f32;
        }
        g
    }
}

pub struct SharedTimelineCursor {
    pub position_samples: AtomicU64,
}

impl SharedTimelineCursor {
    pub fn new(start: i64) -> Self {
        Self {
            position_samples: AtomicU64::new(start as u64),
        }
    }

    pub fn set(&self, pos: i64) {
        self.position_samples.store(pos as u64, Ordering::Release);
    }

    pub fn get(&self) -> i64 {
        self.position_samples.load(Ordering::Acquire) as i64
    }
}

pub struct RizzClipSourceNode {
    clips: Arc<[PreparedClip]>,
    cursor: Arc<SharedTimelineCursor>,
}

impl CustomNode for RizzClipSourceNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let pos0 = self.cursor.get();
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };
        out_l[..frames].fill(0.0);
        out_r[..frames].fill(0.0);
        let seg_end = pos0 + frames as i64;
        for clip in self.clips.iter() {
            if clip.end <= pos0 || clip.start >= seg_end {
                continue;
            }
            let from = pos0.max(clip.start);
            let to = seg_end.min(clip.end);
            match &clip.source {
                ClipSourceKind::Media(buffer) => {
                    let ch_l = buffer.channel(0);
                    let ch_r = if buffer.channel_count() >= 2 {
                        buffer.channel(1)
                    } else {
                        ch_l
                    };
                    for sample_pos in from..to {
                        let dst = (sample_pos - pos0) as usize;
                        let src = clip.source_offset + (sample_pos - clip.start) as usize;
                        let g = clip.gain_at(sample_pos);
                        let xl = ch_l.get(src).copied().unwrap_or(0.0) * g;
                        let xr = ch_r.get(src).copied().unwrap_or(0.0) * g;
                        // Latest-wins overwrite matching RizzDAW's R-ENG-02 clip semantics.
                        out_l[dst] = xl;
                        out_r[dst] = xr;
                    }
                }
                ClipSourceKind::Synth(synth) => {
                    let dst_a = (from - pos0) as usize;
                    let dst_b = (to - pos0) as usize;
                    let src0 = clip.source_offset as i64 + (from - clip.start);
                    synth.render(src0, &mut out_l[dst_a..dst_b]);
                    for (i, sample_pos) in (from..to).enumerate() {
                        let d = dst_a + i;
                        let v = out_l[d] * clip.gain_at(sample_pos);
                        out_l[d] = v;
                        out_r[d] = v;
                    }
                }
            }
        }
    }

    fn set_parameter(&mut self, _: u32, _: f32) -> bool {
        false
    }

    fn parameter_target(&self, _: u32) -> Option<f32> {
        None
    }
}

pub struct ClipSourceFactory {
    spec: CustomNodeSpec,
    tracks: Arc<std::collections::HashMap<u32, Arc<[PreparedClip]>>>,
    cursor: Arc<SharedTimelineCursor>,
}

impl ClipSourceFactory {
    pub fn new(
        tracks: Arc<std::collections::HashMap<u32, Arc<[PreparedClip]>>>,
        cursor: Arc<SharedTimelineCursor>,
    ) -> Self {
        let spec = CustomNodeSpec {
            type_id: "rizz/clip-source".into(),
            display_name: "Rizz Clip Source".into(),
            version: "0.9.2".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };
        Self {
            spec,
            tracks,
            cursor,
        }
    }

    pub fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for ClipSourceFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        _sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let idx = config.get("track_index").unwrap_or(0.0).round() as u32;
        let clips = self
            .tracks
            .get(&idx)
            .cloned()
            .unwrap_or_else(|| Arc::from([]));
        Ok(Box::new(RizzClipSourceNode {
            clips,
            cursor: Arc::clone(&self.cursor),
        }))
    }
}

// ---------------------------------------------------------------------------
// 5. RizzDAW Track Strip (Volume + Pan + Audible smoother) & Master Out
// ---------------------------------------------------------------------------

pub struct RizzTrackStripNode {
    is_bus: bool,
    use_engine_pan: bool,
    volume_db: f32,
    pan_target: f32,
    audible_target: f32,
    vol: RampSmoother,
    pan: RampSmoother,
    audible: RampSmoother,
}

impl RizzTrackStripNode {
    #[inline]
    fn gains(&self, pan: f32) -> (f32, f32) {
        if self.is_bus {
            (1.0 - pan.max(0.0), 1.0 + pan.min(0.0))
        } else if self.use_engine_pan {
            rizz_engine::pan_gains(pan)
        } else {
            rizz_dsp::pan_gains(pan)
        }
    }
}

impl CustomNode for RizzTrackStripNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let input = ctx.input_audio(0);
        let mut cached = self.gains(self.pan.value());
        if let Some([out_l, out_r]) = ctx.output_audio(0)
            && let Some([in_l, in_r]) = input
        {
            for i in 0..frames {
                let g = self.vol.next_value() * self.audible.next_value();
                let (gl, gr) = if self.pan.is_ramping() {
                    let p = self.pan.next_value();
                    cached = self.gains(p);
                    cached
                } else {
                    cached
                };
                out_l[i] = in_l[i] * g * gl;
                out_r[i] = in_r[i] * g * gr;
            }
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        match id {
            TRACK_PARAM_VOLUME_DB => {
                self.volume_db = value;
                self.vol.set_target(volume_to_linear(value));
                true
            }
            TRACK_PARAM_PAN => {
                self.pan_target = value.clamp(-1.0, 1.0);
                self.pan.set_target(self.pan_target);
                true
            }
            TRACK_PARAM_AUDIBLE => {
                self.audible_target = if value >= 0.5 { 1.0 } else { 0.0 };
                self.audible.set_target(self.audible_target);
                true
            }
            _ => false,
        }
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        match id {
            TRACK_PARAM_VOLUME_DB => Some(self.volume_db),
            TRACK_PARAM_PAN => Some(self.pan_target),
            TRACK_PARAM_AUDIBLE => Some(self.audible_target),
            _ => None,
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        self.vol.continue_from(&prev.vol);
        self.pan.continue_from(&prev.pan);
        self.audible.continue_from(&prev.audible);
        true
    }
}

pub struct TrackStripFactory {
    spec: CustomNodeSpec,
}

impl TrackStripFactory {
    pub fn new() -> Self {
        let spec = CustomNodeSpec {
            type_id: "rizz/track-strip".into(),
            display_name: "Rizz Track Strip".into(),
            version: "0.9.2".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![
                CustomParamSpec::float(
                    TRACK_PARAM_VOLUME_DB,
                    "volume_db",
                    "Volume",
                    VOLUME_FLOOR_DB,
                    6.0,
                    0.0,
                    "dB",
                ),
                CustomParamSpec::float(TRACK_PARAM_PAN, "pan", "Pan", -1.0, 1.0, 0.0, ""),
                CustomParamSpec::float(
                    TRACK_PARAM_AUDIBLE,
                    "audible",
                    "Audible",
                    0.0,
                    1.0,
                    1.0,
                    "",
                ),
            ],
        };
        Self { spec }
    }

    pub fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl Default for TrackStripFactory {
    fn default() -> Self {
        Self::new()
    }
}

impl CustomNodeFactory for TrackStripFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_live_state: true,
            ..NodeCapabilities::NONE
        }
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let is_bus = config.get("is_bus").is_some_and(|v| v >= 0.5);
        let use_engine_pan = config.get("use_engine_pan").unwrap_or(1.0) >= 0.5;
        let volume_db = config.get_f32("volume_db").unwrap_or(0.0);
        let pan = config.get_f32("pan").unwrap_or(0.0).clamp(-1.0, 1.0);
        let audible = if config.get("audible").unwrap_or(1.0) >= 0.5 {
            1.0
        } else {
            0.0
        };
        Ok(Box::new(RizzTrackStripNode {
            is_bus,
            use_engine_pan,
            volume_db,
            pan_target: pan,
            audible_target: audible,
            vol: RampSmoother::new(volume_to_linear(volume_db), 20.0, sample_rate),
            pan: RampSmoother::new(pan, 20.0, sample_rate),
            audible: RampSmoother::new(audible, 5.0, sample_rate),
        }))
    }
}

pub struct RizzMasterOutNode {
    volume_db: f32,
    vol: RampSmoother,
    clipped: Arc<AtomicU64>,
}

impl CustomNode for RizzMasterOutNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let input = ctx.input_audio(0);
        let mut clips = 0u64;
        if let Some([out_l, out_r]) = ctx.output_audio(0)
            && let Some([in_l, in_r]) = input
        {
            for i in 0..frames {
                let g = self.vol.next_value();
                let mut l = in_l[i] * g;
                let mut r = in_r[i] * g;
                if l.abs() > 1.0 {
                    l = l.clamp(-1.0, 1.0);
                    clips += 1;
                }
                if r.abs() > 1.0 {
                    r = r.clamp(-1.0, 1.0);
                    clips += 1;
                }
                out_l[i] = l;
                out_r[i] = r;
            }
        }
        if clips > 0 {
            self.clipped.fetch_add(clips, Ordering::Relaxed);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == MASTER_PARAM_VOLUME_DB {
            self.volume_db = value;
            self.vol.set_target(volume_to_linear(value));
            true
        } else {
            false
        }
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        (id == MASTER_PARAM_VOLUME_DB).then_some(self.volume_db)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        self.vol.continue_from(&prev.vol);
        true
    }
}

pub struct MasterOutFactory {
    spec: CustomNodeSpec,
}

impl MasterOutFactory {
    pub fn new() -> Self {
        let spec = CustomNodeSpec {
            type_id: "rizz/master-out".into(),
            display_name: "Rizz Master Out".into(),
            version: "0.9.2".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(
                MASTER_PARAM_VOLUME_DB,
                "volume_db",
                "Volume",
                VOLUME_FLOOR_DB,
                6.0,
                0.0,
                "dB",
            )],
        };
        Self { spec }
    }

    pub fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl Default for MasterOutFactory {
    fn default() -> Self {
        Self::new()
    }
}

impl CustomNodeFactory for MasterOutFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_live_state: true,
            ..NodeCapabilities::NONE
        }
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let volume_db = config.get_f32("volume_db").unwrap_or(0.0);
        Ok(Box::new(RizzMasterOutNode {
            volume_db,
            vol: RampSmoother::new(volume_to_linear(volume_db), 20.0, sample_rate),
            clipped: Arc::new(AtomicU64::new(0)),
        }))
    }
}
