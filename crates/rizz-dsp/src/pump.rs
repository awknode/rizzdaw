//! X5: tempo-synced volume shaper (Pump).
//!
//! Standard curves duck to full depth at the cycle start and recover to unity
//! over 75% of a 1/4 (960 ticks), 1/8 (480 ticks) or 1/2 (1920 ticks) cycle.
//! A 16-point custom curve spans one beat, with a tension per point for the
//! segment starting there. `depth` scales the duck depth (0 = unity, 100% =
//! silence at full duck); `offset` shifts the cycle in percent of its period.
//! `smoothing_ms` slews the applied gain.
//!
//! [`Pump::process_at`] is the transport-aware entry: the caller supplies the
//! absolute frame and a [`Clock`] per sample. The [`Processor`] fallback has no
//! transport clock, so it passes audio through at unity rather than inventing
//! a tempo. [`Processor::process_with_key`] implements the optional key trigger
//! as a stereo-linked peak envelope; key audio is never mixed into the output.

use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use crate::Smoother;
use crate::motion::lfo::{Clock, Frame};
use crate::template_effect::{Meter, MeterWriter};
use crate::util::{DEFAULT_SAMPLE_RATE, read_param};

const CURVE: usize = 0;
const DEPTH: usize = 1;
const OFFSET: usize = 2;
const SMOOTHING: usize = 3;
const POINT_BASE: usize = 4;
const TENSION_BASE: usize = 20;
const PARAM_COUNT: usize = 36;

const QUARTER_TICKS: f64 = 960.0;
const EIGHTH_TICKS: f64 = 480.0;
const HALF_TICKS: f64 = 1920.0;
const RELEASE_FRACTION: f64 = 0.75;
const KEY_RELEASE_S: f64 = 0.12;

const POINT_KEYS: [&str; 16] = [
    "point_01", "point_02", "point_03", "point_04", "point_05", "point_06", "point_07", "point_08",
    "point_09", "point_10", "point_11", "point_12", "point_13", "point_14", "point_15", "point_16",
];
const POINT_NAMES: [&str; 16] = [
    "Point 1", "Point 2", "Point 3", "Point 4", "Point 5", "Point 6", "Point 7", "Point 8",
    "Point 9", "Point 10", "Point 11", "Point 12", "Point 13", "Point 14", "Point 15", "Point 16",
];
const TENSION_KEYS: [&str; 16] = [
    "tension_01",
    "tension_02",
    "tension_03",
    "tension_04",
    "tension_05",
    "tension_06",
    "tension_07",
    "tension_08",
    "tension_09",
    "tension_10",
    "tension_11",
    "tension_12",
    "tension_13",
    "tension_14",
    "tension_15",
    "tension_16",
];
const TENSION_NAMES: [&str; 16] = [
    "Tension 1",
    "Tension 2",
    "Tension 3",
    "Tension 4",
    "Tension 5",
    "Tension 6",
    "Tension 7",
    "Tension 8",
    "Tension 9",
    "Tension 10",
    "Tension 11",
    "Tension 12",
    "Tension 13",
    "Tension 14",
    "Tension 15",
    "Tension 16",
];

const fn continuous(
    key: &'static str,
    name: &'static str,
    unit: ParamUnit,
    min: f32,
    max: f32,
    default: f32,
    smoothing_ms: f32,
) -> ParamDesc {
    ParamDesc {
        key,
        name,
        unit,
        min,
        max,
        default,
        scale: ParamScale::Linear,
        smoothing_ms,
        choices: &[],
    }
}

const fn build_params() -> [ParamDesc; PARAM_COUNT] {
    let mut out = [continuous(
        "point_01",
        "Point 1",
        ParamUnit::Percent,
        0.0,
        100.0,
        100.0,
        0.0,
    ); PARAM_COUNT];
    out[CURVE] = ParamDesc {
        key: "curve",
        name: "Curve",
        unit: ParamUnit::None,
        min: 0.0,
        max: 3.0,
        default: 0.0,
        scale: ParamScale::Linear,
        smoothing_ms: 0.0,
        choices: &["quarter", "eighth", "half", "custom"],
    };
    out[DEPTH] = continuous("depth", "Depth", ParamUnit::Percent, 0.0, 100.0, 75.0, 20.0);
    out[OFFSET] = continuous(
        "offset",
        "Offset",
        ParamUnit::Percent,
        0.0,
        100.0,
        0.0,
        20.0,
    );
    out[SMOOTHING] = continuous(
        "smoothing_ms",
        "Smoothing",
        ParamUnit::Ms,
        0.0,
        100.0,
        0.0,
        0.0,
    );
    let mut i = 0;
    while i < 16 {
        out[POINT_BASE + i] = continuous(
            POINT_KEYS[i],
            POINT_NAMES[i],
            ParamUnit::Percent,
            0.0,
            100.0,
            100.0,
            0.0,
        );
        out[TENSION_BASE + i] = continuous(
            TENSION_KEYS[i],
            TENSION_NAMES[i],
            ParamUnit::Percent,
            -100.0,
            100.0,
            0.0,
            0.0,
        );
        i += 1;
    }
    out
}

static PARAMS: [ParamDesc; PARAM_COUNT] = build_params();

/// Stable pump controls.
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

/// Last compensated clock tick, consumed once by the desktop.
#[derive(Clone)]
pub struct Playhead(Arc<AtomicU64>);
impl Playhead {
    pub fn take(&self) -> Option<f64> {
        let tick = f64::from_bits(self.0.swap(f64::NAN.to_bits(), Ordering::Relaxed));
        tick.is_finite().then_some(tick)
    }
}

/// Pump volume shaper with its own meter. Use [`Pump::process_at`] for the
/// tempo-synced path.
pub struct Pump {
    depth: Smoother,
    offset: Smoother,
    gain: f32,
    primed: bool,
    key_env: f32,
    key_release: f32,
    sample_rate: u32,
    meter: MeterWriter,
    playhead: Option<Playhead>,
}

impl Default for Pump {
    fn default() -> Self {
        Self::new()
    }
}

impl Pump {
    /// Creates a pump and prepares it for 48 kHz (non-RT).
    #[must_use]
    pub fn new() -> Self {
        let mut pump = Self {
            depth: Smoother::new(0.75, 0),
            offset: Smoother::new(0.0, 0),
            gain: 1.0,
            primed: false,
            key_env: 0.0,
            key_release: 0.0,
            sample_rate: DEFAULT_SAMPLE_RATE,
            meter: MeterWriter::new(1.0),
            playhead: None,
        };
        pump.set_sample_rate(DEFAULT_SAMPLE_RATE, 0);
        pump
    }

    /// Attach during plan construction.
    pub fn playhead(&mut self) -> Playhead {
        self.playhead
            .get_or_insert_with(|| Playhead(Arc::new(AtomicU64::new(f64::NAN.to_bits()))))
            .clone()
    }

    /// Creates a pump and its gain telemetry reader (non-RT).
    #[must_use]
    pub fn new_with_meter() -> (Self, Meter) {
        let pump = Self::new();
        let reader = pump.meter.reader();
        (pump, reader)
    }

    /// Transport-aware processing. `start_frame` is the absolute engine frame
    /// of `left[0]`; `clock_at` receives each absolute frame and returns its
    /// [`Clock`] (with `frame: Some(...)`, tick and real project BPM). It is
    /// called once per sample and must not allocate.
    pub fn process_at<F>(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        frames: usize,
        block: &ParamBlock,
        start_frame: i64,
        mut clock_at: F,
    ) where
        F: FnMut(i64) -> Clock,
    {
        let frames = frames.min(left.len()).min(right.len());
        if frames == 0 {
            return;
        }
        let descs = params();
        let curve = read_param(block, descs, CURVE).round().clamp(0.0, 3.0) as usize;
        self.depth
            .set_target((read_param(block, descs, DEPTH) / 100.0).clamp(0.0, 1.0));
        self.offset
            .set_target(read_param(block, descs, OFFSET).clamp(0.0, 100.0));
        let smoothing_ms = read_param(block, descs, SMOOTHING);
        let alpha = self.smoothing_alpha(smoothing_ms);
        let mut points = [1.0_f32; 16];
        let mut tensions = [0.0_f32; 16];
        if curve == 3 {
            for i in 0..16 {
                points[i] = read_param(block, descs, POINT_BASE + i) / 100.0;
                tensions[i] = read_param(block, descs, TENSION_BASE + i) / 100.0;
            }
        }
        let period = match curve {
            1 => EIGHTH_TICKS,
            2 => HALF_TICKS,
            _ => QUARTER_TICKS,
        };
        for i in 0..frames {
            let frame = start_frame.wrapping_add(i as i64);
            let depth = f64::from(self.depth.next_value().clamp(0.0, 1.0));
            let offset = f64::from(self.offset.next_value().clamp(0.0, 100.0)) / 100.0;
            let clock = clock_at(frame);
            if i + 1 == frames
                && let Some(reader) = &self.playhead
            {
                let tick = if phase_at(clock, period, offset).is_some() {
                    clock.tick
                } else {
                    f64::NAN
                };
                reader.0.store(tick.to_bits(), Ordering::Relaxed);
            }
            let raw = curve_value(curve, period, offset, clock, &points, &tensions);
            let target = (1.0 - depth * (1.0 - raw)).clamp(0.0, 1.0) as f32;
            let gain = self.apply_gain(target, alpha);
            if let Some(l) = left.get_mut(i) {
                *l = if l.is_finite() { *l * gain } else { 0.0 };
            }
            if let Some(r) = right.get_mut(i) {
                *r = if r.is_finite() { *r * gain } else { 0.0 };
            }
        }
        self.meter.publish(self.gain);
    }

    fn smoothing_alpha(&self, smoothing_ms: f32) -> f32 {
        if smoothing_ms <= 0.0 || self.sample_rate == 0 {
            return 0.0;
        }
        let t = f64::from(smoothing_ms) * 0.001 * f64::from(self.sample_rate);
        let alpha = 1.0 - (-1.0 / t).exp();
        if alpha.is_finite() {
            alpha.clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    fn apply_gain(&mut self, target: f32, alpha: f32) -> f32 {
        let target = if target.is_finite() {
            target.clamp(0.0, 1.0)
        } else {
            1.0
        };
        if alpha > 0.0 && self.primed {
            let next = self.gain + alpha * (target - self.gain);
            self.gain = if next.is_finite() {
                next.clamp(0.0, 1.0)
            } else {
                target
            };
        } else {
            self.gain = target;
            self.primed = true;
        }
        self.gain
    }

    fn process_key(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        frames: usize,
        block: &ParamBlock,
        key_l: &[f32],
        key_r: &[f32],
    ) {
        let descs = params();
        self.depth
            .set_target((read_param(block, descs, DEPTH) / 100.0).clamp(0.0, 1.0));
        let alpha = self.smoothing_alpha(read_param(block, descs, SMOOTHING));
        for i in 0..frames {
            let kl = key_l.get(i).copied().unwrap_or(0.0);
            let kr = key_r.get(i).copied().unwrap_or(0.0);
            let level = if kl.is_finite() && kr.is_finite() {
                kl.abs().max(kr.abs()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            if level >= self.key_env {
                self.key_env = level;
            } else {
                self.key_env = level + (self.key_env - level) * self.key_release;
            }
            let depth = f64::from(self.depth.next_value().clamp(0.0, 1.0));
            let target = (1.0 - depth * f64::from(self.key_env)).clamp(0.0, 1.0) as f32;
            let gain = self.apply_gain(target, alpha);
            if let Some(l) = left.get_mut(i) {
                *l = if l.is_finite() { *l * gain } else { 0.0 };
            }
            if let Some(r) = right.get_mut(i) {
                *r = if r.is_finite() { *r * gain } else { 0.0 };
            }
        }
        self.meter.publish(self.gain);
    }
}

/// Ordinary descriptor-driven factory.
#[must_use]
pub fn create() -> Box<dyn Processor> {
    create_with_meter().0
}

/// Plan-time hook; the reader reports the last applied linear gain.
#[must_use]
pub fn create_with_meter() -> (Box<dyn Processor>, Meter) {
    let (pump, meter) = Pump::new_with_meter();
    (Box::new(pump), meter)
}

impl Processor for Pump {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }

    fn set_sample_rate(&mut self, sample_rate: u32, _max_block: usize) {
        self.sample_rate = sample_rate.max(1);
        let descs = params();
        self.depth
            .set_ramp_ms(descs[DEPTH].smoothing_ms, self.sample_rate);
        self.offset
            .set_ramp_ms(descs[OFFSET].smoothing_ms, self.sample_rate);
        let c = (-1.0 / (KEY_RELEASE_S * f64::from(self.sample_rate))).exp();
        self.key_release = if c.is_finite() { c as f32 } else { 0.0 };
        self.reset();
    }

    fn reset(&mut self) {
        self.depth.reset();
        self.offset.reset();
        self.gain = 1.0;
        self.primed = false;
        self.key_env = 0.0;
        if let Some(reader) = &self.playhead {
            reader.0.store(f64::NAN.to_bits(), Ordering::Relaxed);
        }
        self.meter.publish(1.0);
    }

    fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        frames: usize,
        _params: &ParamBlock,
    ) {
        let frames = frames.min(left.len()).min(right.len());
        if frames == 0 {
            return;
        }
        for i in 0..frames {
            if let Some(l) = left.get_mut(i)
                && !l.is_finite()
            {
                *l = 0.0;
            }
            if let Some(r) = right.get_mut(i)
                && !r.is_finite()
            {
                *r = 0.0;
            }
        }
        self.gain = 1.0;
        self.meter.publish(1.0);
    }

    fn process_with_key(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        frames: usize,
        block: &ParamBlock,
        key: Option<(&[f32], &[f32])>,
    ) {
        let frames = frames.min(left.len()).min(right.len());
        if frames == 0 {
            return;
        }
        if let Some((key_l, key_r)) = key
            && !key_l.is_empty()
            && !key_r.is_empty()
        {
            self.process_key(left, right, frames, block, key_l, key_r);
            return;
        }
        self.process(left, right, frames, block);
    }
}

fn curve_value(
    curve: usize,
    period: f64,
    offset: f64,
    clock: Clock,
    points: &[f32; 16],
    tensions: &[f32; 16],
) -> f64 {
    let Some(phase) = phase_at(clock, period, offset) else {
        return 1.0;
    };
    let raw = if curve == 3 {
        custom_curve(phase, points, tensions)
    } else {
        standard_curve(phase)
    };
    if raw.is_finite() {
        raw.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

fn standard_curve(phase: f64) -> f64 {
    if phase >= RELEASE_FRACTION {
        1.0
    } else {
        let x = phase / RELEASE_FRACTION;
        1.0 - (1.0 - x) * (1.0 - x)
    }
}

fn custom_curve(phase: f64, points: &[f32; 16], tensions: &[f32; 16]) -> f64 {
    let scaled = phase.clamp(0.0, 1.0) * 16.0;
    let index = (scaled.floor() as usize).min(15);
    let u = (scaled - index as f64).clamp(0.0, 1.0);
    let a = f64::from(points[index]);
    let b = f64::from(points[(index + 1) % 16]);
    let t = f64::from(tensions[index]).clamp(-1.0, 1.0);
    let shaped = if t >= 0.0 {
        u.powf(1.0 + 2.0 * t)
    } else {
        1.0 - (1.0 - u).powf(1.0 - 2.0 * t)
    };
    a + (b - a) * shaped
}

fn phase_at(clock: Clock, period: f64, offset: f64) -> Option<f64> {
    if !clock.tick.is_finite()
        || !clock.bpm.is_finite()
        || !(20.0..=999.0).contains(&clock.bpm)
        || !period.is_finite()
        || period <= 0.0
    {
        return None;
    }
    let raw = clock.tick / period - offset;
    if !raw.is_finite() {
        return None;
    }
    let floor = raw.floor();
    if !floor.is_finite() {
        return None;
    }
    let frac = raw - floor;
    if !frac.is_finite() {
        return None;
    }
    if let Some(frame) = clock.frame
        && frame.sample_rate > 0
    {
        let b0 = (floor + offset) * period;
        if b0.is_finite() && on_boundary_frame(frame, clock.bpm, b0) {
            return Some(0.0);
        }
        let b1 = (floor + 1.0 + offset) * period;
        if b1.is_finite() && on_boundary_frame(frame, clock.bpm, b1) {
            return Some(0.0);
        }
    }
    Some(frac.clamp(0.0, 1.0))
}

fn on_boundary_frame(frame: Frame, bpm: f64, tick: f64) -> bool {
    if !reached_frame(frame, bpm, tick) {
        return false;
    }
    if frame.absolute == i64::MIN {
        return true;
    }
    let prev = Frame {
        absolute: frame.absolute - 1,
        sample_rate: frame.sample_rate,
    };
    !reached_frame(prev, bpm, tick)
}

/// Exact half-away comparison of a tick boundary with the frame's time.
fn reached_frame(frame: Frame, bpm: f64, tick_num: f64) -> bool {
    const SCALE: i128 = 1 << 48;
    if tick_num.fract() == 0.0 {
        let lhs = (tick_num as i128).checked_mul(i128::from(frame.sample_rate) * SCALE);
        let rhs =
            (2 * i128::from(frame.absolute) + 1).checked_mul((bpm * SCALE as f64) as i128 * 8);
        if let (Some(lhs), Some(rhs)) = (lhs, rhs) {
            return lhs < rhs || (lhs == rhs && frame.absolute < 0);
        }
    }
    let frames = tick_num * f64::from(frame.sample_rate) / (16.0 * bpm);
    frame.absolute as f64 >= frames.round()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloc_guard::assert_no_alloc;
    use crate::forge::Seed;

    fn clock_at(frame: i64, bpm: f64, sr: u32) -> Clock {
        Clock {
            tick: frame as f64 * bpm * 960.0 / (60.0 * f64::from(sr)),
            frame: Some(Frame {
                absolute: frame,
                sample_rate: sr,
            }),
            pattern: None,
            bpm,
            voice_start: 0,
            seed: Seed {
                note_tick: 0,
                key: 60,
            },
        }
    }

    fn render_at(
        pump: &mut Pump,
        block: &ParamBlock,
        sr: u32,
        bpm: f64,
        start: i64,
        frames: usize,
    ) -> Vec<f32> {
        let mut left = vec![1.0_f32; frames];
        let mut right = vec![-1.0_f32; frames];
        pump.process_at(&mut left, &mut right, frames, block, start, |f| {
            clock_at(f, bpm, sr)
        });
        left
    }

    #[test]
    fn x5_quarter_min_at_beats_and_release() {
        let (mut pump, meter) = Pump::new_with_meter();
        let block = ParamBlock::from_descs(params());
        let sr = 48_000;
        let frames = 72_000;
        let out = render_at(&mut pump, &block, sr, 120.0, 0, frames);
        for beat in [0usize, 24_000, 48_000] {
            assert!(
                (out[beat] - 0.25).abs() < 1e-6,
                "beat {beat}: {}",
                out[beat]
            );
        }
        // The frame before each beat is still the recovered tail.
        for before in [23_999usize, 47_999] {
            assert!((out[before] - 1.0).abs() < 1e-6);
        }
        // Release point: 75% of the 24,000-frame beat is 18,000 samples.
        let release = 18_000;
        let floor_db = 10.0_f32.powf(-0.5 / 20.0);
        assert!(out[24_000 + release] >= floor_db);
        assert!(out[24_000 + release] <= 1.0 + 1e-6);
        assert!((meter.load() - out[frames - 1]).abs() < 1e-6);
        assert_no_alloc(|| pump.reset());
        assert_eq!(meter.load(), 1.0);
    }

    #[test]
    fn x5_eighth_half_and_offset_periods() {
        let sr = 48_000;
        for (curve, period_frames) in [(1usize, 12_000usize), (2, 48_000)] {
            let mut pump = Pump::new();
            let block = ParamBlock::from_descs(params());
            block.set(CURVE, curve as f32);
            let out = render_at(&mut pump, &block, sr, 120.0, 0, period_frames * 2 + 1);
            for n in [0, period_frames, period_frames * 2] {
                assert!((out[n] - 0.25).abs() < 1e-6, "curve {curve} frame {n}");
            }
        }
        let mut pump = Pump::new();
        let block = ParamBlock::from_descs(params());
        block.set(OFFSET, 25.0);
        let out = render_at(&mut pump, &block, sr, 120.0, 0, 24_000);
        assert!((out[6_000] - 0.25).abs() < 1e-6);
        assert!((out[0] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn x5_custom_curve_tension_and_depth_extremes() {
        let mut pump = Pump::new();
        let block = ParamBlock::from_descs(params());
        block.set(CURVE, 3.0);
        block.set(POINT_BASE, 0.0);
        block.set(POINT_BASE + 1, 100.0);
        block.set(DEPTH, 100.0);
        block.set(TENSION_BASE, 100.0);
        let out = render_at(&mut pump, &block, 48_000, 120.0, 0, 1);
        assert!((out[0] - 0.0).abs() < 1e-7);
        // p = 0.5/16 of the beat -> u = 0.5, tension +1 => u^3 = 0.125.
        let mut points = [1.0_f32; 16];
        points[0] = 0.0;
        points[1] = 1.0;
        let mut tensions = [0.0_f32; 16];
        tensions[0] = 1.0;
        let v = custom_curve(0.5 / 16.0, &points, &tensions);
        assert!((v - 0.125).abs() < 1e-7);
        tensions[0] = 0.0;
        assert!((custom_curve(0.5 / 16.0, &points, &tensions) - 0.5).abs() < 1e-7);

        block.set(DEPTH, 0.0);
        block.set(TENSION_BASE, 0.0);
        let mut l = [0.25_f32, -0.75];
        let mut r = [1.0_f32, -0.5];
        let dry = (l, r);
        pump.reset();
        pump.process_at(&mut l, &mut r, 2, &block, 0, |f| clock_at(f, 120.0, 48_000));
        assert_eq!((l, r), dry);
        block.set(DEPTH, 100.0);
        pump.reset();
        pump.process_at(&mut l, &mut r, 2, &block, 0, |f| clock_at(f, 120.0, 48_000));
        assert_eq!(l[0], 0.0);
        assert_eq!(r[0], 0.0);
    }

    #[test]
    fn x5_j4_pad_dips_six_db() {
        let mut pump = Pump::new();
        let block = ParamBlock::from_descs(params());
        let sr = 48_000usize;
        let frames = 48_000usize;
        let mut l: Vec<f32> = (0..frames)
            .map(|n| (std::f64::consts::TAU * 1000.0 * n as f64 / sr as f64).sin() as f32)
            .collect();
        let mut r = l.clone();
        pump.process_at(&mut l, &mut r, frames, &block, 0, |f| {
            clock_at(f, 120.0, sr as u32)
        });
        let rms = |start: usize, end: usize| -> f64 {
            let sum: f64 = l[start..end]
                .iter()
                .map(|x| f64::from(*x) * f64::from(*x))
                .sum();
            (sum / (end - start) as f64).sqrt()
        };
        let before = rms(23_520, 24_000);
        let ducked = rms(24_000, 24_480);
        let dip_db = 20.0 * (before / ducked).log10();
        assert!(dip_db >= 6.0, "dip {dip_db}");
    }

    #[test]
    fn x5_key_trigger_and_fallback() {
        let (mut pump, meter) = Pump::new_with_meter();
        let block = ParamBlock::from_descs(params());
        block.set(DEPTH, 100.0);
        let mut l = [0.5_f32, -0.75, 0.25];
        let mut r = [-0.25_f32, 1.0, -0.5];
        let dry = (l, r);
        let silent_l = [0.0_f32; 3];
        let silent_r = [0.0_f32; 3];
        assert_no_alloc(|| {
            pump.process_with_key(&mut l, &mut r, 3, &block, Some((&silent_l, &silent_r)));
        });
        assert_eq!((l, r), dry);
        let mut l = [1.0_f32; 4];
        let mut r = [1.0_f32; 4];
        let key_l = [1.0_f32, 0.0, 0.0, 0.0];
        let key_r = [0.0_f32; 4];
        pump.reset();
        assert_no_alloc(|| {
            pump.process_with_key(&mut l, &mut r, 4, &block, Some((&key_l, &key_r)));
        });
        assert!(l[0].abs() < 1e-6);
        assert!(l[1] > l[0]);
        assert!(l[1] < 1.0);
        assert!(l.iter().all(|x| x.is_finite()));
        assert!(meter.load() <= 1.0 && meter.load() >= 0.0);
        // Standard Processor fallback is neutral: no transport clock is invented.
        let mut fallback = crate::Bypass::new(create());
        assert_eq!(fallback.params(), params());
        assert_eq!(fallback.latency_samples(), 0);
        for d in params() {
            assert_eq!(d.check(), Ok(()), "{}", d.key);
        }
        let values = block.to_values(params());
        assert_eq!(values.get("depth"), Some(100.0));
        let restored = ParamBlock::from_values(params(), &values);
        let mut l = [0.125_f32, -0.75];
        let mut r = [-1.0_f32, 0.5];
        let dry = (l, r);
        fallback.set_enabled(false);
        fallback.process(&mut l, &mut r, 2, &restored);
        assert_eq!((l, r), dry);
        fallback.set_enabled(true);
        fallback.process(&mut l, &mut r, 2, &restored);
        assert_eq!((l, r), dry);
    }

    #[test]
    fn x5_zero_length_calls_preserve_state() {
        let block = ParamBlock::from_descs(params());
        block.set(DEPTH, 100.0);
        block.set(SMOOTHING, 5.0);
        let key_l = [1.0_f32];
        let key_r = [0.0_f32];
        let (mut pump, meter) = Pump::new_with_meter();
        pump.set_sample_rate(48_000, 512);
        pump.reset();
        let mut l = [1.0_f32];
        let mut r = [1.0_f32];
        assert_no_alloc(|| {
            pump.process_with_key(&mut l, &mut r, 1, &block, Some((&key_l, &key_r)));
        });
        assert!(l[0].abs() < 1e-7);
        assert_eq!(meter.load(), 0.0);
        let mut empty_l = [0.0_f32; 0];
        let mut empty_r = [0.0_f32; 0];
        assert_no_alloc(|| {
            pump.process_with_key(
                &mut empty_l,
                &mut empty_r,
                0,
                &block,
                Some((&key_l, &key_r)),
            );
        });
        assert_eq!(meter.load(), 0.0);
        let mut untouched_l = [1.0_f32];
        let mut untouched_r = [1.0_f32];
        pump.process_with_key(
            &mut untouched_l,
            &mut untouched_r,
            0,
            &block,
            Some((&key_l, &key_r)),
        );
        assert_eq!((untouched_l[0], untouched_r[0]), (1.0, 1.0));
        assert_eq!(meter.load(), 0.0);
        pump.process(&mut untouched_l, &mut untouched_r, 0, &block);
        assert_eq!(meter.load(), 0.0);
        let zero = [0.0_f32];
        let mut next_l = [1.0_f32];
        let mut next_r = [1.0_f32];
        pump.process_with_key(&mut next_l, &mut next_r, 1, &block, Some((&zero, &zero)));
        let with_empty = (next_l[0], next_r[0], meter.load());
        assert!(with_empty.2 > 0.0 && with_empty.2 < 1.0);

        let (mut fresh, fresh_meter) = Pump::new_with_meter();
        fresh.set_sample_rate(48_000, 512);
        fresh.reset();
        let mut first_l = [1.0_f32];
        let mut first_r = [1.0_f32];
        fresh.process_with_key(
            &mut first_l,
            &mut first_r,
            1,
            &block,
            Some((&key_l, &key_r)),
        );
        let mut last_l = [1.0_f32];
        let mut last_r = [1.0_f32];
        fresh.process_with_key(&mut last_l, &mut last_r, 1, &block, Some((&zero, &zero)));
        assert_eq!(with_empty, (last_l[0], last_r[0], fresh_meter.load()));
    }

    #[test]
    fn x5_signed_tie_frames_at_44k1() {
        let mut pump = Pump::new();
        let block = ParamBlock::from_descs(params());
        // 1/4 at 672 BPM / 44.1 kHz: 960 ticks = 3937.5 frames.
        // Rounding half away from zero puts the edge at +3938 and -3938.
        for (edge, before) in [(3938_i64, 3937_i64), (-3938, -3939)] {
            let mut l = [1.0_f32];
            let mut r = [0.0_f32];
            pump.reset();
            pump.process_at(&mut l, &mut r, 1, &block, edge, |f| {
                clock_at(f, 672.0, 44_100)
            });
            assert!((l[0] - 0.25).abs() < 1e-6, "edge {edge}: {}", l[0]);
            let mut l = [1.0_f32];
            let mut r = [0.0_f32];
            pump.reset();
            pump.process_at(&mut l, &mut r, 1, &block, before, |f| {
                clock_at(f, 672.0, 44_100)
            });
            assert!((l[0] - 1.0).abs() < 1e-6, "before {before}: {}", l[0]);
        }
    }

    #[test]
    fn x5_keyed_partition_non_unity() {
        let block = ParamBlock::from_descs(params());
        block.set(DEPTH, 100.0);
        block.set(SMOOTHING, 5.0);
        const N: usize = 4096;
        let mut keys_l = vec![0.0_f32; N];
        let mut keys_r = vec![0.0_f32; N];
        keys_l[100] = 1.0;
        keys_r[2000] = 0.5;
        let mut ref_l = vec![0.0_f32; N];
        let mut ref_r = vec![0.0_f32; N];
        let (mut ref_pump, ref_meter) = Pump::new_with_meter();
        ref_pump.set_sample_rate(48_000, 4096);
        assert_no_alloc(|| {
            ref_pump.reset();
            for i in 0..N {
                let mut l = [1.0_f32];
                let mut r = [-0.5_f32];
                let kl = [keys_l[i]];
                let kr = [keys_r[i]];
                ref_pump.process_with_key(&mut l, &mut r, 1, &block, Some((&kl, &kr)));
                ref_l[i] = l[0];
                ref_r[i] = r[0];
            }
        });
        assert!(ref_l.iter().any(|&x| x > 0.0 && x < 0.5), "keyed dip");
        assert!(ref_l.iter().all(|x| x.is_finite()));
        for size in [64usize, 256, 480, 512, 4096] {
            let mut out_l = vec![0.0_f32; N];
            let mut out_r = vec![0.0_f32; N];
            let mut chunk_l = vec![1.0_f32; size];
            let mut chunk_r = vec![-0.5_f32; size];
            let (mut pump, meter) = Pump::new_with_meter();
            pump.set_sample_rate(48_000, 4096);
            assert_no_alloc(|| {
                pump.reset();
                let mut start = 0;
                while start < N {
                    let len = size.min(N - start);
                    let l = &mut chunk_l[..len];
                    let r = &mut chunk_r[..len];
                    l.fill(1.0);
                    r.fill(-0.5);
                    pump.process_with_key(
                        l,
                        r,
                        len,
                        &block,
                        Some((&keys_l[start..start + len], &keys_r[start..start + len])),
                    );
                    out_l[start..start + len].copy_from_slice(l);
                    out_r[start..start + len].copy_from_slice(r);
                    start += len;
                }
            });
            assert_eq!(out_l, ref_l, "keyed block {size} L");
            assert_eq!(out_r, ref_r, "keyed block {size} R");
            assert_eq!(
                meter.load().to_bits(),
                ref_meter.load().to_bits(),
                "block {size}"
            );
        }
    }

    #[test]
    fn x5_seek_across_boundary_partition() {
        let block = ParamBlock::from_descs(params());
        let start = 23_744_i64;
        const N: usize = 512;
        let mut ref_l = vec![0.0_f32; N];
        let mut ref_r = vec![0.0_f32; N];
        let (mut ref_pump, ref_meter) = Pump::new_with_meter();
        ref_pump.set_sample_rate(48_000, 4096);
        assert_no_alloc(|| {
            ref_pump.reset();
            for i in 0..N {
                let mut l = [1.0_f32];
                let mut r = [-0.5_f32];
                ref_pump.process_at(&mut l, &mut r, 1, &block, start + i as i64, |f| {
                    clock_at(f, 120.0, 48_000)
                });
                ref_l[i] = l[0];
                ref_r[i] = r[0];
            }
        });
        let boundary = (24_000 - start) as usize;
        assert!((ref_l[boundary] - 0.25).abs() < 1e-6);
        assert!((ref_l[boundary - 1] - 1.0).abs() < 1e-6);
        assert!(ref_l.iter().any(|&x| x < 0.9), "seek output non-unity");
        for size in [64usize, 256, 480, 512, 4096] {
            let mut out_l = vec![0.0_f32; N];
            let mut out_r = vec![0.0_f32; N];
            let mut chunk_l = vec![1.0_f32; size];
            let mut chunk_r = vec![-0.5_f32; size];
            let (mut pump, meter) = Pump::new_with_meter();
            pump.set_sample_rate(48_000, 4096);
            assert_no_alloc(|| {
                pump.reset();
                let mut at = 0;
                while at < N {
                    let len = size.min(N - at);
                    let l = &mut chunk_l[..len];
                    let r = &mut chunk_r[..len];
                    l.fill(1.0);
                    r.fill(-0.5);
                    let pos = start + at as i64;
                    pump.process_at(l, r, len, &block, pos, |f| clock_at(f, 120.0, 48_000));
                    out_l[at..at + len].copy_from_slice(l);
                    out_r[at..at + len].copy_from_slice(r);
                    at += len;
                }
            });
            assert_eq!(out_l, ref_l, "seek block {size} L");
            assert_eq!(out_r, ref_r, "seek block {size} R");
            assert_eq!(
                meter.load().to_bits(),
                ref_meter.load().to_bits(),
                "block {size}"
            );
        }
        for (frame, expected) in [(23_999_i64, 1.0_f32), (24_000, 0.25), (48_000, 0.25)] {
            let (mut pump, meter) = Pump::new_with_meter();
            pump.set_sample_rate(48_000, 4096);
            pump.reset();
            let mut l = [1.0_f32];
            let mut r = [-0.5_f32];
            assert_no_alloc(|| {
                pump.process_at(&mut l, &mut r, 1, &block, frame, |f| {
                    clock_at(f, 120.0, 48_000)
                });
            });
            assert!((l[0] - expected).abs() < 1e-6, "seek frame {frame}");
            assert!((r[0] + expected * 0.5).abs() < 1e-6, "seek frame {frame} R");
            assert!((meter.load() - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn x5_rt_safety_block_partition_and_guards() {
        let block = ParamBlock::from_descs(params());
        block.set(CURVE, 3.0);
        block.set(SMOOTHING, 5.0);
        for i in 0..16 {
            block.set(POINT_BASE + i, if i % 2 == 0 { 0.0 } else { 100.0 });
            block.set(TENSION_BASE + i, if i % 2 == 0 { 50.0 } else { -50.0 });
        }
        const N: usize = 50_000;
        let mut ref_l = vec![0.0_f32; N];
        let mut ref_r = vec![0.0_f32; N];
        let (mut ref_pump, ref_meter) = Pump::new_with_meter();
        ref_pump.set_sample_rate(48_000, 4096);
        assert_no_alloc(|| {
            ref_pump.reset();
            for i in 0..N {
                let mut l = [1.0_f32];
                let mut r = [-0.5_f32];
                ref_pump.process_at(&mut l, &mut r, 1, &block, i as i64, |f| {
                    clock_at(f, 120.0, 48_000)
                });
                ref_l[i] = l[0];
                ref_r[i] = r[0];
            }
        });
        assert!(ref_l.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
        assert!(
            ref_l.iter().any(|&x| x > 0.0 && x < 0.9),
            "tempo output non-unity"
        );
        assert!(ref_r.iter().all(|x| x.is_finite() && x.abs() <= 0.5 + 1e-6));
        for size in [64usize, 256, 480, 512, 4096] {
            let mut out_l = vec![0.0_f32; N];
            let mut out_r = vec![0.0_f32; N];
            let mut chunk_l = vec![1.0_f32; size];
            let mut chunk_r = vec![-0.5_f32; size];
            let (mut pump, meter) = Pump::new_with_meter();
            pump.set_sample_rate(48_000, 4096);
            assert_no_alloc(|| {
                pump.reset();
                let mut start = 0;
                while start < N {
                    let len = size.min(N - start);
                    let l = &mut chunk_l[..len];
                    let r = &mut chunk_r[..len];
                    l.fill(1.0);
                    r.fill(-0.5);
                    pump.process_at(l, r, len, &block, start as i64, |f| {
                        clock_at(f, 120.0, 48_000)
                    });
                    out_l[start..start + len].copy_from_slice(l);
                    out_r[start..start + len].copy_from_slice(r);
                    start += len;
                }
            });
            assert_eq!(out_l, ref_l, "tempo block {size} L");
            assert_eq!(out_r, ref_r, "tempo block {size} R");
            assert_eq!(
                meter.load().to_bits(),
                ref_meter.load().to_bits(),
                "block {size}"
            );
        }
        // Invalid clocks and non-finite samples stay finite and neutral.
        let mut l = [f32::NAN, 1.0, f32::INFINITY];
        let mut r = [1.0, f32::NEG_INFINITY, 0.5];
        let bad = Clock {
            tick: f64::NAN,
            frame: Some(Frame {
                absolute: i64::MAX,
                sample_rate: 0,
            }),
            pattern: None,
            bpm: f64::NAN,
            voice_start: i64::MIN,
            seed: Seed {
                note_tick: i64::MAX,
                key: 255,
            },
        };
        let (mut pump, _) = Pump::new_with_meter();
        pump.set_sample_rate(48_000, 4096);
        assert_no_alloc(|| {
            pump.reset();
            pump.process_at(&mut l, &mut r, 3, &block, i64::MAX, |_| bad);
        });
        assert!(l.iter().all(|x| x.is_finite()) && r.iter().all(|x| x.is_finite()));
        assert_eq!(l[1], 1.0);
        assert_eq!(r[2], 0.5);
    }
}
