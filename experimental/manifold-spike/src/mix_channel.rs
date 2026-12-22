//! Lifted RizzDAW v1/v2 mix-channel DSP (`Echo`, `Room`, `Duck`, volume/pan
//! lanes) running as a zero-alloc `!Sync` `CustomNode` on `manifold-core`.

use std::any::Any;
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::f64::consts::{PI, SQRT_2};
use std::sync::Arc;

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, GraphError, NodeCapabilities,
};
use rizz_core::time::{ConstantTempoMap, PPQ, Ticks, TimeMap};
use rizz_dsp::db_to_lin;
use rizz_engine::mix::v2::{Duck as DuckSettings, Patch, Role, Tap as MixTap};

use crate::nodes::SharedTimelineCursor;

#[inline]
fn clean(x: f32) -> f32 {
    if x.is_normal() { x } else { 0.0 }
}

#[inline]
fn finite(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

struct Line {
    data: Box<[f32]>,
    head: usize,
    full: bool,
}

impl Line {
    fn new(frames: usize) -> Self {
        Self {
            data: vec![0.0; frames.max(1)].into_boxed_slice(),
            head: 0,
            full: false,
        }
    }

    #[inline]
    fn read(&self) -> f32 {
        if self.full {
            self.data.get(self.head).copied().unwrap_or_default()
        } else {
            0.0
        }
    }

    #[inline]
    fn write(&mut self, sample: f32) {
        if let Some(slot) = self.data.get_mut(self.head) {
            *slot = clean(sample);
        }
        self.head += 1;
        if self.head == self.data.len() {
            self.head = 0;
            self.full = true;
        }
    }

    #[inline]
    fn diffuse(&mut self, input: f32) -> f32 {
        const G: f32 = 0.62;
        let output = self.read() - G * input;
        self.write(input + G * output);
        output
    }

    fn reset(&mut self) {
        self.head = 0;
        self.full = false;
    }
}

struct DelayTap {
    line: Line,
    filtered: f32,
    coefficient: f32,
    gain: f32,
}

impl DelayTap {
    fn new(frames: usize, rate: f32, cutoff: f32, gain: f32) -> Self {
        Self {
            line: Line::new(frames),
            filtered: 0.0,
            coefficient: -(-TAU * cutoff / rate).exp_m1(),
            gain,
        }
    }

    #[inline]
    fn push(&mut self, input: f32, feedback: f32) {
        self.filtered = clean(self.filtered + self.coefficient * (feedback - self.filtered));
        self.line.write(input + self.gain * self.filtered);
    }

    fn reset(&mut self) {
        self.line.reset();
        self.filtered = 0.0;
    }
}

struct Room {
    taps: [DelayTap; 4],
    diffusers: [Line; 4],
}

impl Room {
    fn new(rate: f32) -> Self {
        let frames = |ms: f32| (rate * ms * 0.001).round() as usize;
        Self {
            taps: [17.29, 23.71, 30.11, 36.79].map(|ms| {
                let gain = 10_f32.powf(-3.0 * ms / 900.0);
                DelayTap::new(frames(ms), rate, 3800.0, gain)
            }),
            diffusers: [3.17, 5.33, 4.39, 6.73].map(|ms| Line::new(frames(ms))),
        }
    }

    #[inline]
    fn step(&mut self, l: f32, r: f32) -> (f32, f32) {
        let [a, b, c, d] = self.taps.each_ref().map(|tap| tap.line.read());
        let mix = [a + b + c + d, a - b + c - d, a + b - c - d, a - b - c + d];
        for ((tap, feedback), input) in self.taps.iter_mut().zip(mix).zip([l, r, r, -l]) {
            tap.push(0.5 * input, 0.5 * feedback);
        }
        let [l1, l2, r1, r2] = &mut self.diffusers;
        (l2.diffuse(l1.diffuse(a + c)), r2.diffuse(r1.diffuse(b - d)))
    }
}

enum WetEffect {
    Dry,
    Echo(Box<[DelayTap; 2]>),
    Room(Box<Room>),
}

impl WetEffect {
    fn new(role: Role, map: &ConstantTempoMap) -> Self {
        let rate = map.sample_rate() as f32;
        match role {
            Role::Echo => {
                let delay = map.ticks_to_samples(Ticks(PPQ / 2)).get() as usize;
                Self::Echo(Box::new(
                    [0.35, 0.43].map(|gain| DelayTap::new(delay, rate, 5200.0, gain)),
                ))
            }
            Role::Room => Self::Room(Box::new(Room::new(rate))),
            Role::Track | Role::Group | Role::Return => Self::Dry,
        }
    }

    #[inline]
    fn step(&mut self, l: f32, r: f32) -> (f32, f32) {
        match self {
            Self::Dry => (l, r),
            Self::Echo(taps) => {
                let [a, b] = taps.as_mut();
                let out = (a.line.read(), b.line.read());
                a.push(l, out.1);
                b.push(r, out.0);
                out
            }
            Self::Room(room) => room.step(l, r),
        }
    }

    fn reset(&mut self) {
        match self {
            Self::Dry => {}
            Self::Echo(taps) => taps.iter_mut().for_each(DelayTap::reset),
            Self::Room(room) => {
                room.taps.iter_mut().for_each(DelayTap::reset);
                room.diffusers.iter_mut().for_each(Line::reset);
            }
        }
    }

    fn carry(&mut self, old: &mut Self) {
        match (self, old) {
            (Self::Echo(a), Self::Echo(b)) if a[0].line.data.len() == b[0].line.data.len() => {
                std::mem::swap(a, b);
            }
            (Self::Room(a), Self::Room(b)) => std::mem::swap(a, b),
            _ => {}
        }
    }
}

struct Lane(Vec<(i64, f32)>);

impl Lane {
    fn new(points: &[rizz_engine::mix::Point], map: &ConstantTempoMap) -> Self {
        let mut samples = Vec::with_capacity(points.len());
        for point in points {
            let at = map.ticks_to_samples(Ticks(point.tick)).get();
            if let Some((last, value)) = samples.last_mut()
                && *last == at
            {
                *value = point.value;
            } else {
                samples.push((at, point.value));
            }
        }
        Self(samples)
    }

    #[inline]
    fn at(&self, at: i64) -> f32 {
        if at < 0 || self.0.is_empty() {
            return 0.0;
        }
        let end = self.0.partition_point(|&(sample, _)| sample <= at);
        match (self.0.get(end.wrapping_sub(1)), self.0.get(end)) {
            (Some(&(a, x)), Some(&(b, y))) => x + (y - x) * ((at - a) as f32 / (b - a) as f32),
            (Some(&(_, value)), _) | (_, Some(&(_, value))) => value,
            _ => 0.0,
        }
    }
}

#[derive(Default, Copy, Clone)]
struct LpIntegrators {
    band: f64,
    low: f64,
}

impl LpIntegrators {
    #[inline]
    fn step(&mut self, input: f32, g: f64, norm: f64) -> f32 {
        let band = (self.band + g * (f64::from(input) - self.low)) * norm;
        let low = self.low + g * band;
        self.band = clean_f64(2.0 * band - self.band);
        self.low = clean_f64(2.0 * low - self.low);
        low as f32
    }
}

#[inline]
fn clean_f64(x: f64) -> f64 {
    if x.is_finite() && x.abs() > 1e-30 {
        x
    } else {
        0.0
    }
}

#[derive(Default, Copy, Clone)]
struct LowPassState {
    current: Option<f64>,
    left: LpIntegrators,
    right: LpIntegrators,
}

struct LowPass {
    octaves: Lane,
    rate: f64,
    max_step: f64,
    state: LowPassState,
}

impl LowPass {
    fn new(points: &[rizz_engine::mix::Point], map: &ConstantTempoMap) -> Self {
        let mut octaves = Lane::new(points, map);
        for (_, hz) in &mut octaves.0 {
            *hz = hz.log2();
        }
        let rate = f64::from(map.sample_rate());
        Self {
            octaves,
            rate,
            max_step: 1000_f64.log2() / (0.030 * rate),
            state: LowPassState::default(),
        }
    }

    fn carry(&mut self, old: &Self) {
        self.state = old.state;
    }

    fn reset(&mut self) {
        self.state = LowPassState::default();
    }

    #[inline]
    fn step(&mut self, input: (f32, f32), at: i64) -> (f32, f32) {
        let current = &mut self.state.current;
        if at >= 0 {
            let target = f64::from(self.octaves.at(at));
            let prev = current.unwrap_or(target);
            *current = Some(target.clamp(prev - self.max_step, prev + self.max_step));
        }
        let Some(log_hz) = *current else {
            return input;
        };
        let g = (PI * (log_hz.exp2() / self.rate).min(0.49)).tan();
        let norm = (1.0 + g * (g + SQRT_2)).recip();
        (
            self.state.left.step(input.0, g, norm),
            self.state.right.step(input.1, g, norm),
        )
    }
}

struct Duck {
    amount_db: f32,
    envelope: f32,
    attack: f32,
    release: f32,
    scale: f32,
    tap: MixTap,
}

impl Duck {
    fn from_settings(rate: u32, settings: DuckSettings) -> Self {
        let attack = if settings.attack_ms == 6.0 {
            Self::coefficient(0.006, rate)
        } else {
            Self::coefficient(settings.attack_ms / 1000.0, rate)
        };
        let release = if settings.release_ms == 140.0 {
            Self::coefficient(0.140, rate)
        } else {
            Self::coefficient(settings.release_ms / 1000.0, rate)
        };
        let scale = if settings.full_depth_dbfs == -6.0 {
            2.0
        } else {
            10_f32.powf(-settings.full_depth_dbfs / 20.0)
        };
        Self {
            amount_db: settings.amount_db,
            envelope: 0.0,
            attack,
            release,
            scale,
            tap: settings.key_tap,
        }
    }

    fn coefficient(seconds: f32, rate: u32) -> f32 {
        -(-1.0 / (seconds * rate as f32)).exp_m1()
    }

    #[inline]
    fn step(&mut self, (l, r): (f32, f32)) -> f32 {
        let target = (self.scale * finite(l).abs().max(finite(r).abs())).min(1.0);
        let coeff = if target > self.envelope {
            self.attack
        } else {
            self.release
        };
        self.envelope += (target - self.envelope) * coeff;
        if self.envelope < 1e-12 {
            self.envelope = 0.0;
        }
        self.amount_db * self.envelope
    }
}

pub struct PreparedMixChannel {
    pub patch: Patch,
    pub time_map: ConstantTempoMap,
}

pub struct RizzMixChannelNode {
    role: Role,
    rate: u32,
    effect: WetEffect,
    filter: Option<LowPass>,
    duck: Option<Duck>,
    volume: Lane,
    pan: Lane,
    cursor: Arc<SharedTimelineCursor>,
    departure_delay: i64,
}

impl CustomNode for RizzMixChannelNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let start = self.cursor.get() - self.departure_delay;
        let input = ctx.input_audio(0);
        let side = ctx.input_audio(1);
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            for i in 0..frames {
                let (in_l, in_r) = input.as_ref().map_or((0.0, 0.0), |[il, ir]| (il[i], ir[i]));
                let at = start + i as i64;
                let wet = self.effect.step(finite(in_l), finite(in_r));
                let (a, b) = self.filter.as_mut().map_or(wet, |lp| lp.step(wet, at));
                let reduction = self.duck.as_mut().map_or(0.0, |duck| {
                    let key = side.as_ref().map_or((0.0, 0.0), |[kl, kr]| (kl[i], kr[i]));
                    duck.step(key)
                });
                let db = self.volume.at(at) - reduction;
                let gain = if db == 0.0 { 1.0 } else { db_to_lin(db) };
                let pan = self.pan.at(at);
                out_l[i] = finite(a * gain * (1.0 - pan.max(0.0)));
                out_r[i] = finite(b * gain * (1.0 + pan.min(0.0)));
            }
        }
    }

    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }

    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }

    fn reset(&mut self) {
        self.effect.reset();
        if let Some(lp) = &mut self.filter {
            lp.reset();
        }
        if let Some(d) = &mut self.duck {
            d.envelope = 0.0;
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        if self.rate != prev.rate || self.role != prev.role {
            return false;
        }
        self.effect.carry(&mut prev.effect);
        if let (Some(new_lp), Some(old_lp)) = (&mut self.filter, &prev.filter) {
            new_lp.carry(old_lp);
        }
        if let (Some(new_d), Some(old_d)) = (&mut self.duck, &prev.duck)
            && new_d.tap == old_d.tap
        {
            new_d.envelope = old_d.envelope;
        }
        true
    }
}

pub struct MixChannelFactory {
    spec: CustomNodeSpec,
    channels: Arc<HashMap<u32, PreparedMixChannel>>,
    cursor: Arc<SharedTimelineCursor>,
}

impl MixChannelFactory {
    pub fn new(
        channels: Arc<HashMap<u32, PreparedMixChannel>>,
        cursor: Arc<SharedTimelineCursor>,
    ) -> Self {
        let spec = CustomNodeSpec {
            type_id: "rizz/mix-channel".into(),
            display_name: "Rizz Mix Channel".into(),
            version: "0.9.2".into(),
            inputs: vec![
                CustomPortSpec::audio("in"),
                CustomPortSpec::audio("sidechain"),
            ],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };
        Self {
            spec,
            channels,
            cursor,
        }
    }

    pub fn spec_arc(&self) -> Arc<CustomNodeSpec> {
        Arc::new(self.spec.clone())
    }
}

impl CustomNodeFactory for MixChannelFactory {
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
        _sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let idx = config.get("track_index").unwrap_or(0.0).round() as u32;
        let prep = self
            .channels
            .get(&idx)
            .ok_or(GraphError::InvalidPreparation)?;
        let rate = prep.time_map.sample_rate();
        let duck = prep
            .patch
            .duck_from
            .map(|_| Duck::from_settings(rate, prep.patch.duck));
        let filter = (!prep.patch.cutoff.is_empty())
            .then(|| LowPass::new(&prep.patch.cutoff, &prep.time_map));
        Ok(Box::new(RizzMixChannelNode {
            role: prep.patch.role,
            rate,
            effect: WetEffect::new(prep.patch.role, &prep.time_map),
            filter,
            duck,
            volume: Lane::new(&prep.patch.volume, &prep.time_map),
            pan: Lane::new(&prep.patch.pan, &prep.time_map),
            cursor: Arc::clone(&self.cursor),
            departure_delay: 0,
        }))
    }
}
