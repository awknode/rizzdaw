//! X4 Auto Filter: zero-delay-feedback filter, transport-synced V4 LFO and
//! envelope follower.
//!
//! Use [`AutoFilter::process_at`] when the transport is available: it calls
//! the supplied closure once per frame with the absolute frame number and
//! preserves its signed absolute `Frame` and optional M7 `PatternPhase`.
//! Without a pattern, free Hz uses integrated phase. [`Processor::process`]
//! is the transport-free fallback: free-rate LFOs run from sample elapsed
//! time, while a synced LFO stays neutral because no project tempo is guessed.

use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use crate::delay::Controls;
use crate::forge::Seed;
use crate::motion::division::{Division, Feel};
use crate::motion::lfo::{
    Clock, Frame, Lfo, LfoParams, Modulator, Origin, PatternPhase, Rate, Shape,
};
use crate::template_effect::{Meter, MeterWriter};
use crate::util::{DEFAULT_SAMPLE_RATE, ramp_samples};
use crate::zdf::{Filter as ZdfFilter, FilterParams, Mode, Zdf};

const MODE: usize = 0;
const CUTOFF: usize = 1;
const RESONANCE: usize = 2;
const DRIVE: usize = 3;
const VOWEL: usize = 4;
const SHAPE: usize = 5;
const SYNC: usize = 6;
const RATE_HZ: usize = 7;
const DEPTH: usize = 8;
const PHASE_DEG: usize = 9;
const F_AMOUNT: usize = 10;
const F_ATTACK: usize = 11;
const F_RELEASE: usize = 12;
const MIX: usize = 13;
const COUNT: usize = 14;

const MAX_OCTAVES: f32 = 3.0;
/// Reference tempo for the free-rate `Processor::process` fallback only.
/// Free Hz depends on elapsed seconds, so this scale cancels.
const FREE_REFERENCE_BPM: f64 = 120.0;
const MINUS_3DB: f64 = 0.707_945_800_156_104_4;

const MODES: [&str; 5] = ["low_pass", "band_pass", "high_pass", "notch", "formant"];
const SHAPE_NAMES: [&str; 9] = [
    "sine",
    "triangle",
    "saw_up",
    "saw_down",
    "square",
    "pulse",
    "hold",
    "smooth_random",
    "steps",
];
const SYNC_NAMES: [&str; 22] = [
    "free",
    "whole",
    "whole_dotted",
    "whole_triplet",
    "half",
    "half_dotted",
    "half_triplet",
    "quarter",
    "quarter_dotted",
    "quarter_triplet",
    "eighth",
    "eighth_dotted",
    "eighth_triplet",
    "sixteenth",
    "sixteenth_dotted",
    "sixteenth_triplet",
    "thirty_second",
    "thirty_second_dotted",
    "thirty_second_triplet",
    "sixty_fourth",
    "sixty_fourth_dotted",
    "sixty_fourth_triplet",
];

const fn linear(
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

const fn log(
    key: &'static str,
    name: &'static str,
    unit: ParamUnit,
    min: f32,
    max: f32,
    default: f32,
) -> ParamDesc {
    ParamDesc {
        key,
        name,
        unit,
        min,
        max,
        default,
        scale: ParamScale::Log,
        smoothing_ms: 30.0,
        choices: &[],
    }
}

const fn choice(
    key: &'static str,
    name: &'static str,
    choices: &'static [&'static str],
    default: f32,
) -> ParamDesc {
    ParamDesc {
        key,
        name,
        unit: ParamUnit::None,
        min: 0.0,
        max: (choices.len() - 1) as f32,
        default,
        scale: ParamScale::Linear,
        smoothing_ms: 0.0,
        choices,
    }
}

static PARAMS: [ParamDesc; COUNT] = [
    choice("mode", "Mode", &MODES, 0.0),
    log("cutoff_hz", "Cutoff", ParamUnit::Hz, 20.0, 20_000.0, 1000.0),
    linear(
        "resonance",
        "Resonance",
        ParamUnit::Percent,
        0.0,
        100.0,
        25.0,
        20.0,
    ),
    linear("drive_db", "Drive", ParamUnit::Db, 0.0, 36.0, 0.0, 20.0),
    linear("vowel", "Vowel", ParamUnit::Percent, 0.0, 100.0, 0.0, 20.0),
    choice("lfo_shape", "LFO Shape", &SHAPE_NAMES, 0.0),
    choice("lfo_sync", "LFO Sync", &SYNC_NAMES, 10.0),
    log("lfo_rate_hz", "LFO Rate", ParamUnit::Hz, 0.01, 40.0, 1.0),
    linear(
        "lfo_depth",
        "LFO Depth",
        ParamUnit::Percent,
        0.0,
        100.0,
        75.0,
        20.0,
    ),
    linear(
        "lfo_phase_deg",
        "LFO Phase",
        ParamUnit::None,
        0.0,
        360.0,
        0.0,
        0.0,
    ),
    linear(
        "follower_amount",
        "Follower Amount",
        ParamUnit::Percent,
        -100.0,
        100.0,
        0.0,
        20.0,
    ),
    linear(
        "follower_attack_ms",
        "Follower Attack",
        ParamUnit::Ms,
        0.1,
        500.0,
        10.0,
        20.0,
    ),
    linear(
        "follower_release_ms",
        "Follower Release",
        ParamUnit::Ms,
        1.0,
        2000.0,
        100.0,
        20.0,
    ),
    // Keep the appended control fully wet in existing projects. A bounded
    // insertion can use a sample-exact dry step while keeping the filter warm.
    linear("mix", "Mix", ParamUnit::Percent, 0., 100., 100., 0.),
];

/// Stable Auto Filter parameter descriptors (snake_case keys and choices).
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

const SHAPES: [Shape; 9] = [
    Shape::Sine,
    Shape::Triangle,
    Shape::SawUp,
    Shape::SawDown,
    Shape::Square,
    Shape::Pulse,
    Shape::Hold,
    Shape::SmoothRandom,
    Shape::Steps,
];

const LFO_STEPS: [(f32, f32); 32] = {
    let mut steps = [(0.0, 0.0); 32];
    let mut i = 0;
    while i < 32 {
        if i < 16 {
            steps[i] = (-1.0 + 2.0 * (i as f32) / 15.0, 0.05);
        }
        i += 1;
    }
    steps
};

fn sync_division(choice_index: usize) -> Option<Division> {
    if !(1..SYNC_NAMES.len()).contains(&choice_index) {
        return None;
    }
    let k = choice_index - 1;
    let denominator = 1_u8 << (k / 3) as u32;
    let feel = match k % 3 {
        0 => Feel::Straight,
        1 => Feel::Dotted,
        _ => Feel::Triplet,
    };
    Division::new(denominator, feel)
}

fn lfo_params(values: &[f32; COUNT]) -> LfoParams {
    let shape_index = values[SHAPE].round().clamp(0.0, 8.0) as usize;
    let sync_index = values[SYNC].round().clamp(0.0, 21.0) as usize;
    let hz = f64::from(values[RATE_HZ]);
    let rate = match sync_division(sync_index) {
        Some(division) => Rate::Sync(division),
        None => Rate::FreeHz(if hz.is_finite() && hz > 0.0 { hz } else { 1.0 }),
    };
    LfoParams {
        shape: SHAPES[shape_index],
        rate,
        fine: 1.0,
        phase_deg: f64::from(values[PHASE_DEG].clamp(0.0, 360.0)),
        origin: Origin::Transport,
        delay_bars: 0.0,
        fade_bars: 0.0,
        bipolar: true,
        width: 0.5,
        steps: LFO_STEPS,
        count: 16,
    }
}

/// V4 assumes supplied patterns have already rounded their discrete edges.
/// Compare in Hz-frames so exact half-frame ties survive integration. Promote
/// only the readout, never the accumulator or the interior of a step glide.
fn free_readout(phase: f64, rate: f64, sr: f64, frame: i64, params: &LfoParams) -> PatternPhase {
    let position = phase + sr * (params.phase_deg / 360.0);
    let cycles = position / sr;
    let boundary = match params.shape {
        Shape::Square | Shape::Pulse => {
            let width = if matches!(params.shape, Shape::Square) {
                0.5
            } else {
                f64::from(params.width)
            };
            let start = cycles.floor();
            if cycles < start + width {
                start + width
            } else {
                start + 1.0
            }
        }
        Shape::Hold => cycles.floor() + 1.0,
        Shape::Steps => {
            let count = f64::from(params.count);
            ((cycles * count).floor() + 1.0) / count
        }
        _ => return pattern_phase(cycles),
    };
    let edge = boundary * sr;
    let midpoint = position + 0.5 * rate;
    if edge < midpoint || (edge == midpoint && frame < 0) {
        pattern_phase(boundary)
    } else {
        pattern_phase(cycles)
    }
}

fn pattern_phase(cycles: f64) -> PatternPhase {
    if !cycles.is_finite() {
        return PatternPhase {
            cycle: 0,
            fraction: 0.0,
        };
    }
    let floor = cycles.floor();
    let fraction = cycles - floor;
    let cycle = floor.clamp(i64::MIN as f64, i64::MAX as f64) as i64;
    if !fraction.is_finite() || fraction <= 0.0 {
        PatternPhase {
            cycle,
            fraction: 0.0,
        }
    } else if fraction >= 1.0 {
        PatternPhase {
            cycle: cycle.wrapping_add(1),
            fraction: 0.0,
        }
    } else {
        PatternPhase { cycle, fraction }
    }
}

fn filter_mode(choice_index: f32) -> Mode {
    match choice_index.round() as i32 {
        1 => Mode::Band,
        2 => Mode::High,
        3 => Mode::Notch,
        4 => Mode::Formant,
        _ => Mode::Low,
    }
}

struct Follower {
    envelope: f32,
    attack: f32,
    release: f32,
    attack_ms: f32,
    release_ms: f32,
}

impl Follower {
    fn new(sample_rate: u32) -> Self {
        let mut follower = Self {
            envelope: 0.0,
            attack: 0.0,
            release: 0.0,
            attack_ms: -1.0,
            release_ms: -1.0,
        };
        follower.set_times(sample_rate, 10.0, 100.0);
        follower
    }

    fn reset(&mut self) {
        self.envelope = 0.0;
    }

    fn set_times(&mut self, sample_rate: u32, attack_ms: f32, release_ms: f32) {
        if attack_ms == self.attack_ms && release_ms == self.release_ms {
            return;
        }
        self.attack_ms = attack_ms;
        self.release_ms = release_ms;
        let n_a = f64::from(ramp_samples(attack_ms, sample_rate).max(1));
        let n_r = f64::from(ramp_samples(release_ms, sample_rate).max(1));
        self.attack = (1.0 - (1.0 - MINUS_3DB).powf(1.0 / n_a)) as f32;
        self.release = (1.0 - MINUS_3DB.powf(1.0 / n_r)) as f32;
    }

    /// Local copy of the M1 follower spec: stereo peak envelope, -3 dB at the
    /// stated attack/release times, non-finite input treated as silence.
    fn push(&mut self, input: [f32; 2], sample_rate: u32, attack_ms: f32, release_ms: f32) -> f32 {
        self.set_times(sample_rate, attack_ms, release_ms);
        let magnitude = input
            .into_iter()
            .map(|x| if x.is_finite() { x.abs() } else { 0.0 })
            .fold(0.0_f32, f32::max);
        let coefficient = if magnitude > self.envelope {
            self.attack
        } else {
            self.release
        };
        self.envelope += coefficient * (magnitude - self.envelope);
        if !self.envelope.is_finite() || self.envelope < 1e-30 {
            self.envelope = 0.0;
        } else if self.envelope > 1.0 {
            // M0 source mapping clips the follower envelope to full scale.
            self.envelope = 1.0;
        }
        self.envelope
    }
}

/// Single UI consumer. Both values come from the same final sample.
#[derive(Clone, Default)]
pub struct Trace(Arc<AtomicU64>);
impl Trace {
    pub fn take(&self) -> Option<(f32, f32)> {
        let bits = self.0.swap(0, Ordering::Relaxed);
        (bits != 0).then(|| {
            (
                f32::from_bits((bits >> 32) as u32),
                f32::from_bits(bits as u32),
            )
        })
    }
}

/// Auto Filter processor. Also implements [`Processor`] for host-less use.
pub struct AutoFilter {
    sample_rate: u32,
    controls: Controls<COUNT>,
    filters: [Zdf; 2],
    follower: Follower,
    meter: MeterWriter,
    last_cutoff: f32,
    last_lfo: f32,
    trace: Option<Trace>,
    fallback_frame: i64,
    free_phase: f64, // accumulated Hz-frames (one cycle = sample_rate)
    free_last_frame: Option<i64>,
}

impl Default for AutoFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl AutoFilter {
    /// Creates an Auto Filter at the default sample rate (non-RT).
    #[must_use]
    pub fn new() -> Self {
        Self::with_meter().0
    }

    /// Creates an Auto Filter and its read-only cutoff meter (Hz) (non-RT).
    #[must_use]
    pub fn with_meter() -> (Self, Meter) {
        let sample_rate = DEFAULT_SAMPLE_RATE;
        let mut effect = Self {
            sample_rate,
            controls: Controls::new(&PARAMS, sample_rate),
            filters: [Zdf::prepare(sample_rate), Zdf::prepare(sample_rate)],
            follower: Follower::new(sample_rate),
            meter: MeterWriter::new(PARAMS[CUTOFF].default),
            last_cutoff: PARAMS[CUTOFF].default,
            last_lfo: 0.,
            trace: None,
            fallback_frame: 0,
            free_phase: 0.0,
            free_last_frame: None,
        };
        effect.reset();
        let reader = effect.meter.reader();
        (effect, reader)
    }

    /// Read-only telemetry: the last applied cutoff in Hz.
    #[must_use]
    pub fn meter(&self) -> Meter {
        self.meter.reader()
    }

    /// Attach during plan construction, never in the render callback.
    pub fn trace(&mut self) -> Trace {
        self.trace.get_or_insert_with(Trace::default).clone()
    }

    /// Transport-aware processing. Calls `clock` once per frame with
    /// `start_frame + frame_index` (saturating). Synced LFO clocks are passed
    /// unchanged to V4; free-rate LFOs integrate continuous phase across rate
    /// edits and re-anchor deterministically when absolute frames jump. M7
    /// patterns work by returning a `Clock` with `pattern: Some(...)`. The
    /// closure and this path do not allocate.
    pub fn process_at<F>(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        frames: usize,
        params: &ParamBlock,
        start_frame: i64,
        mut clock: F,
    ) where
        F: FnMut(i64) -> Clock,
    {
        if frames == 0 || left.is_empty() || right.is_empty() {
            return;
        }
        self.controls.update(params);
        for (i, (l, r)) in left.iter_mut().zip(right).take(frames).enumerate() {
            let absolute = start_frame.saturating_add(i as i64);
            let time = clock(absolute);
            let values = self.controls.tick();
            let cutoff = self.render_frame(absolute, l, r, &values, Some(time));
            self.last_cutoff = cutoff;
        }
        self.meter.publish(self.last_cutoff);
        if let Some(trace) = &self.trace {
            trace.0.store(
                (u64::from(self.last_lfo.to_bits()) << 32) | u64::from(self.last_cutoff.to_bits()),
                Ordering::Relaxed,
            );
        }
    }

    fn render_frame(
        &mut self,
        absolute: i64,
        l: &mut f32,
        r: &mut f32,
        values: &[f32; COUNT],
        clock: Option<Clock>,
    ) -> f32 {
        let lfo = match clock {
            Some(mut time) => {
                let params = lfo_params(values);
                if let Rate::FreeHz(rate) = params.rate {
                    let sample_rate = f64::from(self.sample_rate);
                    if self.free_last_frame != Some(absolute.saturating_sub(1)) {
                        self.free_phase = absolute as f64 * rate;
                    }
                    if time.pattern.is_none() {
                        time.pattern = Some(free_readout(
                            self.free_phase,
                            rate,
                            sample_rate,
                            absolute,
                            &params,
                        ));
                    }
                    self.free_last_frame = Some(absolute);
                    self.free_phase += rate;
                } else {
                    self.free_last_frame = None;
                }
                Lfo::value(time, &params)
            }
            None => {
                self.free_last_frame = None;
                0.0
            }
        };
        self.last_lfo = lfo;
        let lfo_octaves = lfo * (MAX_OCTAVES * values[DEPTH] * 0.01);
        let envelope = self
            .follower
            .push(
                [*l, *r],
                self.sample_rate,
                values[F_ATTACK],
                values[F_RELEASE],
            )
            .clamp(0.0, 1.0);
        let follower_octaves = envelope * (MAX_OCTAVES * values[F_AMOUNT] * 0.01);
        let exponent = (lfo_octaves + follower_octaves).clamp(-8.0, 8.0);
        let cutoff = (values[CUTOFF] * 2.0_f32.powf(exponent)).clamp(20.0, 20_000.0);
        let filter_params = FilterParams {
            mode: filter_mode(values[MODE]),
            cascade: false,
            cutoff_hz: cutoff,
            resonance: values[RESONANCE] * 0.01,
            drive_db: values[DRIVE],
            vowel: values[VOWEL] * 0.01,
            negative_feedback: false,
        };
        let out_l = self.filters[0].process(*l, filter_params);
        let out_r = self.filters[1].process(*r, filter_params);
        if values[MIX] >= 100. {
            *l = out_l;
            *r = out_r;
        } else if values[MIX] > 0. {
            let wet = values[MIX] * 0.01;
            *l += wet * (out_l - *l);
            *r += wet * (out_r - *r);
        }
        cutoff
    }

    fn configure(&mut self, sample_rate: u32) {
        let rate = sample_rate.max(1);
        self.sample_rate = rate;
        self.controls = Controls::new(&PARAMS, rate);
        self.filters = [Zdf::prepare(rate), Zdf::prepare(rate)];
        self.follower = Follower::new(rate);
        self.reset();
    }
}

impl Processor for AutoFilter {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }

    fn set_sample_rate(&mut self, sample_rate: u32, _max_block: usize) {
        self.configure(sample_rate);
    }

    fn reset(&mut self) {
        self.controls.reset();
        for filter in &mut self.filters {
            filter.reset();
        }
        self.follower.reset();
        self.fallback_frame = 0;
        self.free_phase = 0.0;
        self.free_last_frame = None;
        self.last_cutoff = PARAMS[CUTOFF].default;
        if let Some(trace) = &self.trace {
            trace.0.store(0, Ordering::Relaxed);
        }
        self.meter.publish(self.last_cutoff);
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, params: &ParamBlock) {
        if frames == 0 || left.is_empty() || right.is_empty() {
            return;
        }
        self.controls.update(params);
        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let values = self.controls.tick();
            let absolute = self.fallback_frame;
            let sync_index = values[SYNC].round().clamp(0.0, 21.0) as usize;
            let clock = if sync_index == 0 {
                let tick = absolute as f64 * FREE_REFERENCE_BPM * 960.0
                    / (60.0 * f64::from(self.sample_rate));
                Some(Clock {
                    tick,
                    frame: Some(Frame {
                        absolute,
                        sample_rate: self.sample_rate,
                    }),
                    pattern: None,
                    bpm: FREE_REFERENCE_BPM,
                    voice_start: 0,
                    seed: Seed {
                        note_tick: 0,
                        key: 60,
                    },
                })
            } else {
                None
            };
            self.fallback_frame = self.fallback_frame.saturating_add(1);
            let cutoff = self.render_frame(absolute, l, r, &values, clock);
            self.last_cutoff = cutoff;
        }
        self.meter.publish(self.last_cutoff);
    }
}

/// Descriptor-driven factory.
#[must_use]
pub fn create() -> Box<dyn Processor> {
    Box::new(AutoFilter::new())
}

/// Plan-time factory returning the cutoff meter reader.
#[must_use]
pub fn create_with_meter() -> (Box<dyn Processor>, Meter) {
    let (effect, reader) = AutoFilter::with_meter();
    (Box::new(effect), reader)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Bypass;
    use crate::alloc_guard::assert_no_alloc;
    use rizz_core::params::find_param;

    fn set(block: &ParamBlock, key: &str, value: f32) {
        let (index, _) = find_param(params(), key).expect("parameter");
        block.set(index, value);
    }

    fn set_choice(block: &ParamBlock, key: &str, token: &str) {
        let (_, desc) = find_param(params(), key).expect("parameter");
        let index = desc.choice_index(token).expect("choice");
        set(block, key, index as f32);
    }

    fn clock_at(absolute: i64, bpm: f64, sample_rate: u32) -> Clock {
        Clock {
            tick: absolute as f64 * bpm * 960.0 / (60.0 * f64::from(sample_rate)),
            frame: Some(Frame {
                absolute,
                sample_rate,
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

    #[test]
    fn bounded_insert_returns_bit_exact_dry_stereo_at_both_edges() {
        let mut filter = AutoFilter::new();
        filter.set_sample_rate(48000, 4);
        let params = ParamBlock::from_descs(filter.params());
        assert_eq!(params.get(MIX), 100.);
        for mix in [0., 100., 0.] {
            set(&params, "mix", mix);
            let mut l = [0.7, -0., 0.3, -0.1];
            let mut r = [-0., 0.1, -0.5, 0.8];
            let dry = (l.map(f32::to_bits), r.map(f32::to_bits));
            filter.process(&mut l, &mut r, 4, &params);
            assert_eq!((l.map(f32::to_bits), r.map(f32::to_bits)) == dry, mix == 0.);
        }
    }

    #[test]
    fn x4_descriptor_table_bypass_and_round_trip() {
        assert_eq!(create().params(), params());
        let mut keys: Vec<_> = params().iter().map(|d| d.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), params().len());
        for desc in params() {
            assert_eq!(desc.check(), Ok(()), "{}", desc.key);
        }
        let mut bypass = Bypass::new(create());
        assert_eq!(bypass.latency_samples(), 0);
        let block = ParamBlock::from_descs(params());
        set_choice(&block, "mode", "formant");
        set(&block, "cutoff_hz", 321.0);
        set(&block, "resonance", 72.0);
        set(&block, "drive_db", 18.0);
        set(&block, "vowel", 40.0);
        set_choice(&block, "lfo_sync", "eighth_triplet");
        set(&block, "lfo_depth", 42.0);
        let values = block.to_values(params());
        let restored = ParamBlock::from_values(params(), &values);
        assert_eq!(restored.to_values(params()), values);
        assert_eq!(values.get("cutoff_hz"), Some(321.0));
        let mut l = [0.125, -0.75, 0.5];
        let mut r = [-1.0, 0.5, 0.25];
        let dry = (l, r);
        bypass.set_enabled(false);
        assert_no_alloc(|| bypass.process(&mut l, &mut r, 3, &restored));
        assert_eq!((l, r), dry);
        bypass.set_enabled(true);
        bypass.reset();
        assert_no_alloc(|| bypass.process(&mut l, &mut r, 3, &restored));
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    }

    #[test]
    fn x4_1_8_sync_at_140_bpm_peaks_every_480_ticks_exact() {
        let (mut filter, meter) = AutoFilter::with_meter();
        filter.set_sample_rate(44_100, 1);
        let block = ParamBlock::from_descs(params());
        set_choice(&block, "lfo_shape", "triangle");
        set_choice(&block, "lfo_sync", "eighth");
        set(&block, "lfo_depth", 100.0);
        set(&block, "follower_amount", 0.0);
        let mut cutoff = Vec::new();
        for frame in 0..=23_626_i64 {
            let (mut l, mut r) = ([0.0], [0.0]);
            filter.process_at(&mut l, &mut r, 1, &block, frame, |abs| {
                clock_at(abs, 140.0, 44_100)
            });
            cutoff.push(meter.load());
        }
        let peaks: Vec<usize> = (1..cutoff.len() - 1)
            .filter(|&i| cutoff[i] > cutoff[i - 1] && cutoff[i] > cutoff[i + 1])
            .collect();
        assert_eq!(peaks, [4725, 14_175, 23_625]);
        for pair in peaks.windows(2) {
            let frames = (pair[1] - pair[0]) as i128;
            assert_eq!(frames, 9450);
            assert_eq!(frames * 140 * 960, 480 * 60 * 44_100);
            let ticks = |frame: usize| frame as f64 * 140.0 * 960.0 / (60.0 * 44_100.0);
            assert!((ticks(pair[1]) - ticks(pair[0]) - 480.0).abs() < 1e-9);
        }
    }

    #[test]
    fn x4_signed_44100_half_frame_ties_follow_absolute_frames() {
        let (mut filter, meter) = AutoFilter::with_meter();
        filter.set_sample_rate(44_100, 1);
        let block = ParamBlock::from_descs(params());
        set_choice(&block, "lfo_shape", "square");
        set_choice(&block, "lfo_sync", "eighth_dotted");
        set(&block, "lfo_depth", 100.0);
        // 720 ticks at 120 BPM / 44.1 kHz is 16537.5 frames; half away from
        // zero puts the positive edge at frame 16538.
        let mut cutoff_at = |absolute: i64| {
            let (mut l, mut r) = ([0.0], [0.0]);
            filter.process_at(&mut l, &mut r, 1, &block, absolute, |abs| {
                clock_at(abs, 120.0, 44_100)
            });
            meter.load()
        };
        assert!(cutoff_at(16_537) < 250.0);
        assert!(cutoff_at(16_538) > 4000.0);
        // Signed absolute frame numbers reach the per-sample supplier intact.
        let mut seen = [0_i64; 2];
        let (mut l, mut r) = ([0.0; 2], [0.0; 2]);
        let mut index = 0;
        filter.process_at(&mut l, &mut r, 2, &block, -16_538, |abs| {
            seen[index] = abs;
            index += 1;
            clock_at(abs, 120.0, 44_100)
        });
        assert_eq!(seen, [-16_538, -16_537]);
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    }

    fn pink_noise(frames: usize) -> Vec<f32> {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let (mut b0, mut b1, mut b2) = (0.0_f64, 0.0_f64, 0.0_f64);
        let mut out = Vec::with_capacity(frames);
        for _ in 0..frames {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let white = ((state >> 11) as f64 / (1_u64 << 53) as f64) * 2.0 - 1.0;
            b0 = 0.99765 * b0 + white * 0.0990460;
            b1 = 0.96300 * b1 + white * 0.2965164;
            b2 = 0.57000 * b2 + white * 1.0526913;
            out.push(((b0 + b1 + b2 + white * 0.1848) * 0.1) as f32);
        }
        out
    }

    fn a3_band_db(mono: &[f32], sample_rate: u32) -> Vec<f64> {
        use rustfft::{FftPlanner, num_complex::Complex};
        use std::f64::consts::TAU;
        const N: usize = 2048;
        let window: Vec<f64> = (0..N)
            .map(|n| 0.5 - 0.5 * (TAU * n as f64 / N as f64).cos())
            .collect();
        let window_sq: f64 = window.iter().map(|w| w * w).sum();
        let bin_width = f64::from(sample_rate) / N as f64;
        let lo = (150.0_f64 / bin_width).ceil() as usize;
        let hi = (2000.0_f64 / bin_width).ceil() as usize;
        let frames =
            (((mono.len() - 1) as f64) * 200.0 / f64::from(sample_rate)).floor() as usize + 1;
        let fft = FftPlanner::<f64>::new().plan_fft_forward(N);
        let mut buf = vec![Complex::default(); N];
        let mut db = Vec::with_capacity(frames);
        for i in 0..frames {
            let center = (i as f64 * f64::from(sample_rate) / 200.0).round() as isize;
            for (n, slot) in buf.iter_mut().enumerate() {
                let idx = center + n as isize - 1024;
                let sample = usize::try_from(idx)
                    .ok()
                    .and_then(|k| mono.get(k))
                    .copied()
                    .unwrap_or(0.0);
                *slot = Complex::from(f64::from(sample) * window[n]);
            }
            fft.process(&mut buf);
            let mut power = 0.0;
            for (k, z) in buf.iter().enumerate().take(hi).skip(lo) {
                let c = if k == 0 || k == N / 2 { 1.0 } else { 2.0 };
                power += c * (z.re * z.re + z.im * z.im);
            }
            let power = power / (N as f64 * window_sq);
            db.push(10.0 * power.max(1e-12).log10());
        }
        db
    }

    fn a3_detect(db: &[f64], bpm: f64) -> (&'static str, f64, f64) {
        use std::cmp::Ordering;
        use std::f64::consts::TAU;
        const DIVISIONS: [(&str, f64); 8] = [
            ("1/2", 0.5),
            ("1/4", 1.0),
            ("1/4T", 1.5),
            ("1/8", 2.0),
            ("1/8T", 3.0),
            ("1/16", 4.0),
            ("1/16T", 6.0),
            ("1/32", 8.0),
        ];
        if db.len() < 8 {
            return ("none", 0.0, 0.0);
        }
        let n = db.len() as f64;
        let mut sorted = db.to_vec();
        sorted.sort_by(f64::total_cmp);
        let quantile = |p: f64| {
            let pos = (db.len() - 1) as f64 * p;
            let i = pos.floor() as usize;
            let next = sorted[(i + 1).min(db.len() - 1)];
            sorted[i] + (next - sorted[i]) * (pos - i as f64)
        };
        if quantile(0.9) - quantile(0.1) < 1.0 {
            return ("none", 0.0, 0.0);
        }
        let mid = (db.len() - 1) as f64 * 0.5;
        let times: Vec<f64> = (0..db.len()).map(|i| (i as f64 - mid) / 200.0).collect();
        let mean = db.iter().sum::<f64>() / n;
        let tt: f64 = times.iter().map(|t| t * t).sum();
        let ty: f64 = times.iter().zip(db).map(|(t, y)| t * y).sum();
        let slope = ty / tt;
        let residuals: Vec<f64> = times
            .iter()
            .zip(db)
            .map(|(t, y)| y - mean - slope * t)
            .collect();
        let total_sse: f64 = residuals.iter().map(|r| r * r).sum();
        let energy: f64 = db.iter().map(|y| y * y).sum::<f64>().max(1.0);
        if !total_sse.is_finite() || total_sse <= 1e-12 * energy {
            return ("none", 0.0, 0.0);
        }
        let r_sum: f64 = residuals.iter().sum();
        let tr_sum: f64 = times.iter().zip(&residuals).map(|(t, r)| t * r).sum();
        let mut best: Option<(f64, &'static str, f64, u32, usize)> = None;
        for (order, &(division, multiplier)) in DIVISIONS.iter().enumerate() {
            let ideal = multiplier * bpm / 60.0;
            for step in -32_i32..=32 {
                let rate = ideal * (1.0 + f64::from(step) * 0.0025);
                if !(rate > 0.0 && rate < 100.0) {
                    continue;
                }
                let omega = TAU * rate;
                let (mut ss, mut sc, mut cc, mut sr, mut cr) = (0.0, 0.0, 0.0, 0.0, 0.0);
                let (mut s_sum, mut c_sum, mut ts, mut tc) = (0.0, 0.0, 0.0, 0.0);
                for (&t, &r) in times.iter().zip(&residuals) {
                    let (s, c) = (omega * t).sin_cos();
                    s_sum += s;
                    c_sum += c;
                    ts += t * s;
                    tc += t * c;
                    ss += s * s;
                    sc += s * c;
                    cc += c * c;
                    sr += s * r;
                    cr += c * r;
                }
                let alpha_s = s_sum / n;
                let alpha_c = c_sum / n;
                let beta_s = ts / tt;
                let beta_c = tc / tt;
                let uu = ss - n * alpha_s * alpha_s - beta_s * beta_s * tt;
                let vv = cc - n * alpha_c * alpha_c - beta_c * beta_c * tt;
                let uv = sc - n * alpha_s * alpha_c - beta_s * beta_c * tt;
                let ur = sr - alpha_s * r_sum - beta_s * tr_sum;
                let vr = cr - alpha_c * r_sum - beta_c * tr_sum;
                let det = uu * vv - uv * uv;
                if uu <= 1e-12 * n || vv <= 1e-12 * n || det <= 1e-12 * uu * vv {
                    continue;
                }
                let sb = (ur * vv - vr * uv) / det;
                let cb = (vr * uu - ur * uv) / det;
                let explained = sb * ur + cb * vr;
                if !explained.is_finite() {
                    continue;
                }
                let score = (1.0 - (total_sse - explained).max(0.0) / total_sse).clamp(0.0, 1.0);
                let detune = step.unsigned_abs();
                let wins = match best {
                    None => true,
                    Some((bs, _, br, bdetune, border)) => {
                        if score > bs + 1e-12 {
                            true
                        } else if score < bs - 1e-12 {
                            false
                        } else {
                            (detune, order, rate.total_cmp(&br))
                                < (bdetune, border, Ordering::Equal)
                        }
                    }
                };
                if wins {
                    best = Some((score, division, rate, detune, order));
                }
            }
        }
        match best {
            Some((score, division, rate, _, _)) if score >= 0.3 => (division, rate, score),
            Some((score, _, _, _, _)) => ("none", 0.0, score),
            None => ("none", 0.0, 0.0),
        }
    }

    #[test]
    fn x4_a3_detector_reads_1_8_on_pink_noise() {
        let (mut filter, _) = AutoFilter::with_meter();
        let sample_rate = 44_100;
        let bpm = 140.0;
        filter.set_sample_rate(sample_rate, 4096);
        let block = ParamBlock::from_descs(params());
        set_choice(&block, "mode", "low_pass");
        set(&block, "cutoff_hz", 1000.0);
        set(&block, "resonance", 25.0);
        set(&block, "drive_db", 0.0);
        set_choice(&block, "lfo_shape", "sine");
        set_choice(&block, "lfo_sync", "eighth");
        set(&block, "lfo_depth", 100.0);
        set(&block, "follower_amount", 0.0);
        let frames = 8 * 18_900;
        let noise = pink_noise(frames);
        let mut left = noise.clone();
        let mut right = noise;
        filter.process_at(&mut left, &mut right, frames, &block, 0, |abs| {
            clock_at(abs, bpm, sample_rate)
        });
        assert!(left.iter().chain(&right).all(|x| x.is_finite()));
        let mono: Vec<f32> = left
            .iter()
            .zip(&right)
            .map(|(l, r)| 0.5 * (l + r))
            .collect();
        let db = a3_band_db(&mono, sample_rate);
        let (division, rate, confidence) = a3_detect(&db, bpm);
        let ideal = 2.0 * bpm / 60.0;
        assert_eq!(division, "1/8", "confidence {confidence}");
        assert!(confidence > 0.3, "confidence {confidence}");
        assert!(
            (rate - ideal).abs() <= ideal * 0.03,
            "rate {rate} vs {ideal} ±3%"
        );
    }

    fn render_at(
        filter: &mut AutoFilter,
        block: &ParamBlock,
        left: &[f32],
        right: &[f32],
        chunk: usize,
        sample_rate: u32,
    ) -> (Vec<f32>, Vec<f32>, f32) {
        let mut l = left.to_vec();
        let mut r = right.to_vec();
        let mut offset = 0;
        while offset < l.len() {
            let end = (offset + chunk).min(l.len());
            filter.process_at(
                &mut l[offset..end],
                &mut r[offset..end],
                end - offset,
                block,
                offset as i64,
                |abs| clock_at(abs, 140.0, sample_rate),
            );
            offset = end;
        }
        (l, r, filter.meter().load())
    }

    #[test]
    fn x4_block_size_invariance_and_reset() {
        let sample_rate = 44_100;
        let frame_count: usize = 8192;
        let left: Vec<f32> = (0..frame_count)
            .map(|i| {
                let t = i as f32 / sample_rate as f32;
                0.3 * (std::f32::consts::TAU * 110.0 * t).sin()
                    + 0.2 * (std::f32::consts::TAU * 997.0 * t).sin()
                    + 0.02 * ((i.wrapping_mul(2654435761) % 1024) as f32 / 512.0 - 1.0)
            })
            .collect();
        let right: Vec<f32> = (0..frame_count)
            .map(|i| {
                let t = i as f32 / sample_rate as f32;
                0.25 * (std::f32::consts::TAU * 220.0 * t).sin()
                    - 0.15 * (std::f32::consts::TAU * 1310.0 * t).sin()
            })
            .collect();
        let block = ParamBlock::from_descs(params());
        set_choice(&block, "mode", "band_pass");
        set(&block, "cutoff_hz", 650.0);
        set(&block, "resonance", 60.0);
        set(&block, "drive_db", 12.0);
        set(&block, "vowel", 30.0);
        set_choice(&block, "lfo_shape", "smooth_random");
        set_choice(&block, "lfo_sync", "eighth");
        set(&block, "lfo_depth", 80.0);
        set(&block, "lfo_phase_deg", 45.0);
        set(&block, "follower_amount", 40.0);
        set(&block, "follower_attack_ms", 5.0);
        set(&block, "follower_release_ms", 80.0);
        let mut filter = AutoFilter::new();
        filter.set_sample_rate(sample_rate, 4096);
        let expected = render_at(&mut filter, &block, &left, &right, 4096, sample_rate);
        for chunk in [64, 256, 480, 512, 4096] {
            filter.reset();
            let got = render_at(&mut filter, &block, &left, &right, chunk, sample_rate);
            assert_eq!(got.0, expected.0, "chunk {chunk}");
            assert_eq!(got.1, expected.1, "chunk {chunk}");
            assert_eq!(got.2, expected.2, "chunk {chunk}");
        }
        filter.reset();
        let repeated = render_at(&mut filter, &block, &left, &right, 256, sample_rate);
        assert_eq!(repeated, expected);
    }

    #[test]
    fn x4_guard_extremes_reset_and_fallback() {
        let (mut filter, meter) = AutoFilter::with_meter();
        filter.set_sample_rate(48_000, 512);
        let block = ParamBlock::from_descs(params());
        set(&block, "cutoff_hz", 20_000.0);
        set(&block, "resonance", 100.0);
        set(&block, "drive_db", 36.0);
        set(&block, "vowel", 100.0);
        set_choice(&block, "lfo_shape", "square");
        set_choice(&block, "lfo_sync", "eighth");
        set(&block, "lfo_depth", 100.0);
        set(&block, "follower_amount", 100.0);
        set(&block, "follower_attack_ms", 0.1);
        set(&block, "follower_release_ms", 1.0);
        let mut l = [0.25_f32; 64];
        let mut r = [-0.1_f32; 64];
        l[0] = f32::NAN;
        r[1] = f32::INFINITY;
        l[2] = -1e30;
        r[3] = 1e30;
        assert_no_alloc(|| {
            for mode in 0..5 {
                block.set(MODE, mode as f32);
                filter.process_at(&mut l, &mut r, 64, &block, 0, |abs| {
                    clock_at(abs, 140.0, 48_000)
                });
                assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() <= 16.0));
            }
            block.set(SYNC, 0.0);
            block.set(RATE_HZ, 4.0);
            l.fill(0.1);
            r.fill(-0.1);
            filter.process(&mut l, &mut r, 64, &block);
            assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() <= 16.0));
            block.set(SYNC, 10.0);
            filter.process(&mut l, &mut r, 64, &block);
            assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() <= 16.0));
            filter.reset();
        });
        assert_eq!(meter.load(), 1000.0);
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    }

    #[test]
    fn x4_free_rate_phase_continuity_at_large_offset() {
        let sample_rate = 48_000_u32;
        let start = 60_i64 * i64::from(sample_rate);
        let (mut filter, meter) = AutoFilter::with_meter();
        filter.set_sample_rate(sample_rate, 1);
        let block = ParamBlock::from_descs(params());
        set_choice(&block, "mode", "low_pass");
        set(&block, "cutoff_hz", 1000.0);
        set(&block, "resonance", 0.0);
        set(&block, "drive_db", 0.0);
        set_choice(&block, "lfo_shape", "sine");
        set_choice(&block, "lfo_sync", "free");
        set(&block, "lfo_rate_hz", 1.0);
        set(&block, "lfo_depth", 100.0);
        set(&block, "follower_amount", 0.0);
        let change = 4800_usize;
        let total = change + 6000;
        let mut trace = Vec::with_capacity(total);
        for i in 0..total {
            if i == change {
                set(&block, "lfo_rate_hz", 2.0);
            }
            let (mut l, mut r) = ([0.0_f32], [0.0_f32]);
            let absolute = start + i as i64;
            filter.process_at(&mut l, &mut r, 1, &block, absolute, |abs| {
                clock_at(abs, 120.0, sample_rate)
            });
            trace.push(meter.load());
        }
        let max_delta = trace
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_delta < 10.0,
            "audio-rate phase sweep: {max_delta} Hz/sample"
        );
        let low = trace.iter().copied().fold(f32::INFINITY, f32::min);
        let high = trace.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(high > 3000.0 && low < 1200.0, "cutoff range {low}..{high}");
    }

    fn free_automation_block() -> ParamBlock {
        let block = ParamBlock::from_descs(params());
        set_choice(&block, "mode", "low_pass");
        set(&block, "cutoff_hz", 1000.0);
        set(&block, "resonance", 30.0);
        set(&block, "drive_db", 3.0);
        set_choice(&block, "lfo_shape", "sine");
        set_choice(&block, "lfo_sync", "free");
        set(&block, "lfo_rate_hz", 1.0);
        set(&block, "lfo_depth", 80.0);
        set(&block, "follower_amount", 0.0);
        block
    }

    #[test]
    fn x4_free_discrete_edges_and_seek() {
        let block = free_automation_block();
        set(&block, "lfo_depth", 100.0);
        set(&block, "lfo_rate_hz", 13.0);
        for shape in ["square", "pulse"] {
            set_choice(&block, "lfo_shape", shape);
            let (mut filter, meter) = AutoFilter::with_meter();
            filter.set_sample_rate(48_000, 4096);
            // Absolute half-periods: round(n * 24000 / 13), never n * 1846.
            for (start, len, expected) in [
                (0, 1846, 8000.0),
                (1846, 1, 125.0),
                (1847, 1845, 125.0),
                (3692, 1, 8000.0),
                (7384, 1, 125.0),
                (7385, 1, 8000.0),
                (1846, 1, 125.0),
            ] {
                assert_no_alloc(|| {
                    filter.process_at(
                        &mut [0.0; 1846],
                        &mut [0.0; 1846],
                        len,
                        &block,
                        start,
                        |f| clock_at(f, 140.0, 48_000),
                    );
                });
                assert!((meter.load() - expected).abs() < 0.01, "{shape} {start}");
            }
            // 44100 / (2 * 4) = 5512.5 rounds away from zero.
            filter.set_sample_rate(44_100, 1);
            set(&block, "lfo_rate_hz", 4.0);
            for (frame, expected) in [(5512, 8000.0), (5513, 125.0)] {
                filter.process_at(&mut [0.0], &mut [0.0], 1, &block, frame, |f| {
                    clock_at(f, 140.0, 44_100)
                });
                assert!((meter.load() - expected).abs() < 0.01);
            }
            set(&block, "lfo_rate_hz", 13.0);
        }
    }

    #[test]
    fn free_square_opens_on_carrier_after_nonzero_start() {
        let block = free_automation_block();
        set_choice(&block, "lfo_shape", "square");
        set(&block, "lfo_depth", 100.0);
        set(&block, "lfo_rate_hz", 13.0);
        // Start inside the closed half-cycle. The next opening is frame 3692.
        for chunk in [64, 256, 480, 512, 4096] {
            let mut filter = AutoFilter::new();
            filter.set_sample_rate(48_000, 4096);
            let mut l: Vec<_> = (2400..5400)
                .map(|i| 0.1 * (std::f32::consts::TAU * i as f32 / 24.0).sin())
                .collect();
            let mut r = l.clone();
            assert_no_alloc(|| {
                for (i, (a, b)) in l.chunks_mut(chunk).zip(r.chunks_mut(chunk)).enumerate() {
                    let start = 2400 + (i * chunk) as i64;
                    filter.process_at(a, b, a.len(), &block, start, |f| clock_at(f, 140.0, 48_000));
                }
            });
            let power = |x: &[f32]| x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32;
            assert!(power(&l[800..1292]) < 0.0001);
            assert!(power(&l[1400..]) > 0.001);
            assert_eq!(l, r);
        }
    }

    #[test]
    fn x4_free_wrap_rounds_hold_and_steps_but_not_saw() {
        let block = free_automation_block();
        set(&block, "lfo_depth", 100.0);
        set(&block, "lfo_rate_hz", 13.0);
        let (mut filter, meter) = AutoFilter::with_meter();
        filter.set_sample_rate(48_000, 1);
        // At 3692, four Hz-frames remain until the wrap. Hold and the
        // final step glide should already have reached the next cycle.
        for shape in ["hold", "steps", "saw_up"] {
            set_choice(&block, "lfo_shape", shape);
            filter.reset();
            let [before, edge, after] = [3691, 3692, 3693].map(|frame| {
                assert_no_alloc(|| {
                    filter.process_at(&mut [0.0], &mut [0.0], 1, &block, frame, |f| {
                        clock_at(f, 140.0, 48_000)
                    });
                });
                meter.load()
            });
            if shape == "saw_up" {
                assert!(before < edge && edge > 7990.0 && after < 126.0);
            } else {
                assert_ne!(before, edge);
                assert_eq!(edge, after);
            }
        }
    }

    #[test]
    fn x4_free_rate_ramp_and_settled_period() {
        // A 30 ms log ramp contributes a geometric series of 1440 rates.
        let ratio = 2.0_f64.powf(1.0 / 1440.0);
        for transport in [true, false] {
            for chunk in [64, 256, 480, 512, 4096] {
                let block = free_automation_block();
                let (mut filter, meter) = AutoFilter::with_meter();
                filter.set_sample_rate(48_000, 4096);
                let mut offset = 0;
                let mut render_to = |end: usize| {
                    while offset < end {
                        let len = chunk.min(end - offset);
                        let mut l = [0.0; 4096];
                        let mut r = [0.0; 4096];
                        assert_no_alloc(|| {
                            if transport {
                                let start = 60 * 48_000 + offset as i64;
                                filter.process_at(&mut l, &mut r, len, &block, start, |f| {
                                    clock_at(f, 140.0, 48_000)
                                });
                            } else {
                                filter.process(&mut l, &mut r, len, &block);
                            }
                        });
                        offset += len;
                    }
                };
                render_to(5000);
                set(&block, "lfo_rate_hz", 2.0);
                for elapsed in [0_usize, 720, 1440, 7440, 13_440, 25_440] {
                    render_to(5000 + elapsed + 1);
                    let ramp = ratio * (ratio.powi(elapsed.min(1440) as i32) - 1.0) / (ratio - 1.0);
                    let settled = 2.0 * elapsed.saturating_sub(1440) as f64;
                    let phase = (5000.0 + ramp + settled) / 48_000.0;
                    let expected =
                        1000.0 * 2.0_f64.powf(2.4 * (std::f64::consts::TAU * phase).sin());
                    assert!(
                        (f64::from(meter.load()) - expected).abs() < 0.01,
                        "{transport} {chunk} {elapsed}"
                    );
                }
            }
        }
    }

    #[test]
    fn x4_free_rate_late_automation_partition_and_seek() {
        let sample_rate = 48_000_u32;
        let start = 60_i64 * i64::from(sample_rate);
        let change = 5000_usize;
        let total = 12_000_usize;
        let left: Vec<f32> = (0..total)
            .map(|i| {
                let t = i as f32 / sample_rate as f32;
                0.3 * (std::f32::consts::TAU * 440.0 * t).sin()
                    + 0.1 * (std::f32::consts::TAU * 1234.0 * t).sin()
            })
            .collect();
        let right: Vec<f32> = left.iter().map(|x| -0.5 * x).collect();
        let render = |filter: &mut AutoFilter, block: &ParamBlock, chunk: usize| {
            let mut l = left.clone();
            let mut r = right.clone();
            let mut offset = 0;
            while offset < total {
                if offset == change {
                    set(block, "lfo_rate_hz", 2.0);
                }
                let mut end = (offset + chunk).min(total);
                if offset < change && end > change {
                    end = change;
                }
                filter.process_at(
                    &mut l[offset..end],
                    &mut r[offset..end],
                    end - offset,
                    block,
                    start + offset as i64,
                    |abs| clock_at(abs, 120.0, sample_rate),
                );
                offset = end;
            }
            (l, r, filter.meter().load())
        };
        let mut renders = Vec::new();
        for chunk in [64, 256, 480, 512, 4096] {
            let mut filter = AutoFilter::new();
            filter.set_sample_rate(sample_rate, 4096);
            let block = free_automation_block();
            renders.push(render(&mut filter, &block, chunk));
        }
        for render in &renders[1..] {
            assert_eq!(render.0, renders[0].0);
            assert_eq!(render.1, renders[0].1);
            assert_eq!(render.2, renders[0].2);
        }
        // A noncontiguous seek re-anchors deterministically at the new frame.
        let seek_start = start + 10_000;
        let block = free_automation_block();
        let mut continuous = AutoFilter::new();
        continuous.set_sample_rate(sample_rate, 4096);
        let zeros_l = vec![0.0_f32; 1024];
        let zeros_r = vec![0.0_f32; 1024];
        continuous.process_at(
            &mut zeros_l.clone(),
            &mut zeros_r.clone(),
            1024,
            &block,
            0,
            |abs| clock_at(abs, 120.0, sample_rate),
        );
        let input_l = vec![0.1_f32; 2048];
        let input_r = vec![-0.1_f32; 2048];
        let mut seek_l = input_l.clone();
        let mut seek_r = input_r.clone();
        continuous.process_at(&mut seek_l, &mut seek_r, 2048, &block, seek_start, |abs| {
            clock_at(abs, 120.0, sample_rate)
        });
        let (mut fresh, _) = AutoFilter::with_meter();
        fresh.set_sample_rate(sample_rate, 4096);
        let mut fresh_l = input_l;
        let mut fresh_r = input_r;
        fresh.process_at(
            &mut fresh_l,
            &mut fresh_r,
            2048,
            &block,
            seek_start,
            |abs| clock_at(abs, 120.0, sample_rate),
        );
        assert_eq!(seek_l, fresh_l);
        assert_eq!(seek_r, fresh_r);
    }

    #[test]
    fn x4_follower_full_scale_signs_recovery_and_timing() {
        let sample_rate = 48_000_u32;
        let setup = |amount: f32| {
            let (mut filter, meter) = AutoFilter::with_meter();
            filter.set_sample_rate(sample_rate, 4800);
            let block = ParamBlock::from_descs(params());
            set_choice(&block, "mode", "low_pass");
            set(&block, "cutoff_hz", 1000.0);
            set(&block, "resonance", 0.0);
            set(&block, "drive_db", 0.0);
            set_choice(&block, "lfo_shape", "sine");
            set_choice(&block, "lfo_sync", "eighth");
            set(&block, "lfo_depth", 0.0);
            set(&block, "follower_amount", amount);
            set(&block, "follower_attack_ms", 10.0);
            set(&block, "follower_release_ms", 100.0);
            (filter, meter, block)
        };
        for (amount, expected) in [(100.0_f32, 8000.0_f32), (-100.0, 125.0)] {
            let (mut filter, meter, block) = setup(amount);
            let mut l = vec![2.0_f32; 4800];
            let mut r = vec![-2.0_f32; 4800];
            filter.process_at(&mut l, &mut r, 4800, &block, 0, |abs| {
                clock_at(abs, 140.0, sample_rate)
            });
            let cutoff = meter.load();
            assert!(
                (cutoff - expected).abs() <= 1.0,
                "amount {amount}: {cutoff} vs {expected}"
            );
        }
        let (mut filter, meter, block) = setup(100.0);
        let attack = 480_usize;
        let mut l = vec![1.0_f32; attack];
        let mut r = l.clone();
        filter.process_at(&mut l, &mut r, attack, &block, 0, |abs| {
            clock_at(abs, 140.0, sample_rate)
        });
        let expected = 1000.0 * 2.0_f32.powf(3.0 * 0.707_945_8);
        let at_attack = meter.load();
        assert!(
            (at_attack - expected).abs() <= 2.0,
            "attack timing: {at_attack} vs {expected}"
        );
        let settle = 4800_usize;
        let mut l = vec![1.0_f32; settle];
        let mut r = l.clone();
        filter.process_at(&mut l, &mut r, settle, &block, attack as i64, |abs| {
            clock_at(abs, 140.0, sample_rate)
        });
        assert!((meter.load() - 8000.0).abs() <= 1.0);
        let release = 4800_usize;
        let mut l = vec![0.0_f32; release];
        let mut r = l.clone();
        filter.process_at(
            &mut l,
            &mut r,
            release,
            &block,
            (attack + settle) as i64,
            |abs| clock_at(abs, 140.0, sample_rate),
        );
        let at_release = meter.load();
        assert!(
            (at_release - expected).abs() <= 2.0,
            "release timing: {at_release} vs {expected}"
        );
        let (mut filter, meter, block) = setup(100.0);
        let overload = 24_000_usize;
        let mut l = vec![1e30_f32; overload];
        let mut r = vec![-1e30_f32; overload];
        filter.process_at(&mut l, &mut r, overload, &block, 0, |abs| {
            clock_at(abs, 140.0, sample_rate)
        });
        assert!(
            (meter.load() - 8000.0).abs() <= 1.0,
            "overload {}",
            meter.load()
        );
        let mut l = vec![0.0_f32; release];
        let mut r = l.clone();
        filter.process_at(&mut l, &mut r, release, &block, overload as i64, |abs| {
            clock_at(abs, 140.0, sample_rate)
        });
        let recovered = meter.load();
        assert!(
            (recovered - expected).abs() <= 5.0,
            "recovery: {recovered} vs {expected}"
        );
    }

    #[test]
    fn x4_negative_frames_nonintegral_edges_and_pattern_phase() {
        let (mut filter, meter) = AutoFilter::with_meter();
        filter.set_sample_rate(44_100, 1);
        let block = ParamBlock::from_descs(params());
        set_choice(&block, "lfo_shape", "square");
        set_choice(&block, "lfo_sync", "eighth_dotted");
        set(&block, "lfo_depth", 100.0);
        let mut l = [0.0_f32];
        let mut r = [0.0_f32];
        filter.process_at(&mut l, &mut r, 1, &block, -16_538, |abs| {
            clock_at(abs, 120.0, 44_100)
        });
        assert!((meter.load() - 1000.0).abs() < 1.0, "negative gate");
        set_choice(&block, "lfo_sync", "free");
        set(&block, "lfo_rate_hz", 1.0);
        filter.reset();
        let pattern_cutoff = |filter: &mut AutoFilter, absolute: i64, fraction: f64| {
            let mut l = [0.0_f32];
            let mut r = [0.0_f32];
            filter.process_at(&mut l, &mut r, 1, &block, absolute, |abs| {
                let mut clock = clock_at(abs, 120.0, 44_100);
                clock.pattern = Some(PatternPhase { cycle: 0, fraction });
                clock
            });
            meter.load()
        };
        let high = pattern_cutoff(&mut filter, 0, 0.25);
        let low = pattern_cutoff(&mut filter, 1, 0.75);
        assert!(high > 4000.0, "pattern square high: {high}");
        assert!(low < 250.0, "pattern square low: {low}");

        let (mut filter, meter) = AutoFilter::with_meter();
        filter.set_sample_rate(48_000, 1);
        let block = ParamBlock::from_descs(params());
        set_choice(&block, "lfo_shape", "square");
        set_choice(&block, "lfo_sync", "eighth");
        set(&block, "lfo_depth", 100.0);
        let mut cutoff_at = |absolute: i64| {
            let mut l = [0.0_f32];
            let mut r = [0.0_f32];
            filter.process_at(&mut l, &mut r, 1, &block, absolute, |abs| {
                clock_at(abs, 140.0, 48_000)
            });
            meter.load()
        };
        assert!(cutoff_at(5_142) > 4000.0);
        assert!(cutoff_at(5_143) < 250.0);
        assert!(cutoff_at(10_285) < 250.0);
        assert!(cutoff_at(10_286) > 4000.0);
    }
}
