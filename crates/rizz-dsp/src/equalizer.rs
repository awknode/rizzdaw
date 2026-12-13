//! Eight-band parametric EQ with parallel frequency audition (R-P3-04).
//! State-variable sections use trapezoidal integration; the integrator states
//! keep their meaning through a frequency sweep. The graph uses the very same
//! damping, pre-warp and output mix as the audio path.

use std::f64::consts::PI;

use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

use crate::util::{BOOL_CHOICES, DEFAULT_SAMPLE_RATE, ramp_samples};
use crate::{DEFAULT_Q, FilterMode, LogSmoother, Smoother};

/// Band count in the series cascade.
pub const BANDS: usize = 8;
/// Stable mode order matching the `bandN_mode` choice index.
pub const MODES: [FilterMode; 6] = [
    FilterMode::Peak,
    FilterMode::LowShelf,
    FilterMode::HighShelf,
    FilterMode::Notch,
    FilterMode::HighPass,
    FilterMode::LowPass,
];
const CONTINUOUS_MS: f32 = 20.0;
const FREQUENCY_MS: f32 = 30.0;
const SWITCH_MS: f32 = 5.0;

const fn switch(key: &'static str, name: &'static str, default: f32) -> ParamDesc {
    ParamDesc {
        key,
        name,
        default,
        min: 0.0,
        max: 1.0,
        choices: BOOL_CHOICES,
        unit: ParamUnit::None,
        scale: ParamScale::Linear,
        smoothing_ms: 0.0,
    }
}

macro_rules! band {
    ($n:literal, $hz:literal, $mode:literal) => {
        [
            switch(
                concat!("band", $n, "_enabled"),
                concat!("Band ", $n, " enabled"),
                1.0,
            ),
            ParamDesc {
                key: concat!("band", $n, "_mode"),
                name: concat!("Band ", $n, " type"),
                unit: ParamUnit::None,
                scale: ParamScale::Linear,
                smoothing_ms: 0.0,
                min: 0.0,
                max: 5.0,
                default: $mode,
                choices: &[
                    "bell",
                    "low_shelf",
                    "high_shelf",
                    "notch",
                    "high_pass",
                    "low_pass",
                ],
            },
            ParamDesc {
                key: concat!("band", $n, "_freq_hz"),
                name: concat!("Band ", $n, " frequency"),
                unit: ParamUnit::Hz,
                scale: ParamScale::Log,
                smoothing_ms: FREQUENCY_MS,
                min: 20.0,
                max: 20_000.0,
                default: $hz,
                choices: &[],
            },
            ParamDesc {
                key: concat!("band", $n, "_gain_db"),
                name: concat!("Band ", $n, " gain"),
                unit: ParamUnit::Db,
                scale: ParamScale::Db,
                smoothing_ms: CONTINUOUS_MS,
                min: -18.0,
                max: 18.0,
                default: 0.0,
                choices: &[],
            },
            ParamDesc {
                key: concat!("band", $n, "_q"),
                name: concat!("Band ", $n, " Q"),
                unit: ParamUnit::None,
                scale: ParamScale::Log,
                smoothing_ms: CONTINUOUS_MS,
                min: 0.1,
                max: 18.0,
                default: DEFAULT_Q,
                choices: &[],
            },
            switch(
                concat!("band", $n, "_solo"),
                concat!("Band ", $n, " solo"),
                0.0,
            ),
        ]
    };
}

/// Descriptor rows in enabled, mode, frequency, gain, Q, solo order.
pub static ROWS: [[ParamDesc; 6]; BANDS] = [
    band!(1, 50.0, 1.0),
    band!(2, 120.0, 0.0),
    band!(3, 250.0, 0.0),
    band!(4, 500.0, 0.0),
    band!(5, 1000.0, 0.0),
    band!(6, 2500.0, 0.0),
    band!(7, 6000.0, 0.0),
    band!(8, 12000.0, 2.0),
];

/// Persisted descriptors in processor slot order.
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    ROWS.as_flattened()
}

/// Build a stereo, zero-latency equalizer off the audio thread.
#[must_use]
pub fn create() -> Box<dyn Processor> {
    Box::new(Equalizer::new(DEFAULT_SAMPLE_RATE))
}

/// Plain values for one band, shared by the processor and editor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// Bypassed bands also suppress their solo.
    pub enabled: bool,
    /// Shape from [`MODES`].
    pub mode: FilterMode,
    /// Centre or corner frequency in Hz.
    pub hz: f32,
    /// Bell or shelf gain in dB.
    pub db: f32,
    /// Quality factor.
    pub q: f32,
    /// Audition the region around `hz`.
    pub solo: bool,
}

/// Read a snapshot by slot or descriptor, defaulting missing values.
pub fn bands(mut value: impl FnMut(usize, &ParamDesc) -> Option<f32>) -> [Band; BANDS] {
    let mut slot = 0;
    ROWS.each_ref().map(|row| {
        let [on, mode, hz, db, q, solo] = row.each_ref().map(|d| {
            let v = value(slot, d).map_or(d.default, |v| d.clamp(v));
            slot += 1;
            v
        });
        Band {
            enabled: on > 0.0,
            mode: MODES[mode as usize],
            hz,
            db,
            q,
            solo: solo > 0.0,
        }
    })
}

#[derive(Clone, Copy)]
struct Section {
    g: f64,
    k: f64,
    norm: f64,
    // Mix of input, band-pass and low-pass outputs.
    mix: [f64; 3],
}

impl Section {
    fn new(mode: FilterMode, hz: f32, db: f32, q: f32, rate: u32) -> Self {
        let mut g = (PI * (f64::from(hz) / f64::from(rate)).min(0.49)).tan();
        let mut k = 1.0 / f64::from(q);
        let a = 10.0_f64.powf(f64::from(db) / 40.0);
        let mix = match mode {
            FilterMode::Peak => {
                k /= a;
                [1.0, k * (a * a - 1.0), 0.0]
            }
            FilterMode::LowShelf => {
                g /= a.sqrt();
                [1.0, k * (a - 1.0), a * a - 1.0]
            }
            FilterMode::HighShelf => {
                g *= a.sqrt();
                [a * a, k * (a - a * a), 1.0 - a * a]
            }
            FilterMode::Notch => [1.0, -k, 0.0],
            FilterMode::HighPass => [1.0, -k, -1.0],
            FilterMode::LowPass => [0.0, 0.0, 1.0],
            FilterMode::BandPass => [0.0, k, 0.0],
        };
        Self {
            g,
            k,
            norm: (1.0 + g * (g + k)).recip(),
            mix,
        }
    }

    fn transfer(self, warped: f64) -> (f64, f64) {
        // Substitution s = j·tan(πf/fs)/g; denominator 1 + ks + s².
        let x = warped / self.g;
        let (r, i) = (1.0 - x * x, self.k * x);
        let den = r * r + i * i;
        let [dry, bp, lp] = self.mix;
        (
            dry + (lp * r + bp * x * i) / den,
            (bp * x * r - lp * i) / den,
        )
    }
}

/// Precomputed target response including band bypass and solo phase summation.
pub struct Response {
    rate: u32,
    sections: [Option<Section>; BANDS],
    solos: usize,
}

impl Response {
    /// Prepare once per graph, off the audio thread.
    #[must_use]
    pub fn new(bands: &[Band; BANDS], rate: u32) -> Self {
        let rate = rate.max(1);
        let solos = solo_count(bands);
        let sections = bands.map(|b| {
            if !b.enabled || (solos > 0 && !b.solo) {
                return None;
            }
            let mode = if solos > 0 {
                FilterMode::BandPass
            } else {
                b.mode
            };
            Some(Section::new(mode, b.hz, b.db, b.q, rate))
        });
        Self {
            rate,
            sections,
            solos,
        }
    }

    /// Magnitude at `hz`, in dB. Deep nulls are floored at -300 dB.
    #[must_use]
    pub fn magnitude_db(&self, hz: f32) -> f32 {
        let w = (PI * (f64::from(hz) / f64::from(self.rate)).clamp(0.0, 0.5)).tan();
        let mut z = if self.solos == 0 {
            (1.0, 0.0)
        } else {
            (0.0, 0.0)
        };
        for section in self.sections.iter().flatten() {
            let (r, i) = section.transfer(w);
            z = if self.solos == 0 {
                (z.0 * r - z.1 * i, z.0 * i + z.1 * r)
            } else {
                (z.0 + r, z.1 + i)
            };
        }
        let mag = z.0.hypot(z.1) / self.solos.max(1) as f64;
        (20.0 * mag.max(1e-15).log10()) as f32
    }
}

fn solo_count(bands: &[Band; BANDS]) -> usize {
    bands.iter().filter(|b| b.enabled && b.solo).count()
}

#[derive(Default, Clone, Copy)]
struct Memory {
    bp: f64,
    lp: f64,
}

impl Memory {
    #[inline]
    fn tick(&mut self, x: f64, c: Section) -> f64 {
        let bp = (self.bp + c.g * (x - self.lp)) * c.norm;
        let lp = self.lp + c.g * bp;
        self.bp = 2.0 * bp - self.bp;
        self.lp = 2.0 * lp - self.lp;
        let [m0, m1, m2] = c.mix;
        m0 * x + m1 * bp + m2 * lp
    }
}

struct Stage {
    filter: [Memory; 2],
    listen: [Memory; 2],
    freq: LogSmoother,
    gain: Smoother,
    q: Smoother,
    wet: Smoother,
    solo: Smoother,
    mode: FilterMode,
    section: Section,
    audition: Section,
    initialized: bool,
}

impl Stage {
    fn new(rate: u32) -> Self {
        let switch = Smoother::new(0.0, ramp_samples(SWITCH_MS, rate));
        let smooth = Smoother::new(0.0, ramp_samples(CONTINUOUS_MS, rate));
        let flat = Section::new(FilterMode::Peak, 1000.0, 0.0, 1.0, rate);
        Self {
            filter: Default::default(),
            listen: Default::default(),
            freq: LogSmoother::new(1000.0, ramp_samples(FREQUENCY_MS, rate)),
            gain: smooth,
            q: smooth,
            wet: switch,
            solo: switch,
            mode: FilterMode::Peak,
            section: flat,
            audition: flat,
            initialized: false,
        }
    }

    fn target(&mut self, b: Band, solos: usize, rate: u32) {
        self.freq.set_target(b.hz);
        self.gain.set_target(b.db);
        self.q.set_target(b.q);
        self.solo.set_target(if b.enabled && b.solo {
            1.0 / solos.max(1) as f32
        } else {
            0.0
        });
        if !self.initialized {
            self.mode = b.mode;
            self.update(rate);
            self.initialized = true;
        }
        self.wet
            .set_target(f32::from(b.enabled && self.mode == b.mode));
    }

    fn update(&mut self, rate: u32) {
        let (hz, q) = (self.freq.current(), self.q.current());
        self.section = Section::new(self.mode, hz, self.gain.current(), q, rate);
        self.audition = Section::new(FilterMode::BandPass, hz, 0.0, q, rate);
    }

    #[inline]
    fn tick(
        &mut self,
        b: Band,
        rate: u32,
        dry: [f64; 2],
        chain: &mut [f64; 2],
        sum: &mut [f64; 2],
    ) {
        let wet = f64::from(self.wet.next_value());
        let solo = f64::from(self.solo.next_value());
        // Change topology only at zero wet mix, then fade the new shape in.
        let change = self.mode != b.mode && wet == 0.0;
        if change {
            self.mode = b.mode;
            self.filter = Default::default();
            self.wet.set_target(f32::from(b.enabled));
        }
        if change || self.freq.is_active() || self.gain.is_active() || self.q.is_active() {
            self.freq.next_value();
            self.gain.next_value();
            self.q.next_value();
            self.update(rate);
        }
        for ch in 0..2 {
            let x = chain[ch];
            let y = self.filter[ch].tick(x, self.section);
            chain[ch] = x + wet * (y - x);
            if solo > 0.0 {
                sum[ch] += solo * self.listen[ch].tick(dry[ch], self.audition);
            }
        }
        if solo == 0.0 {
            self.listen = Default::default();
        }
    }
}

struct Equalizer {
    rate: u32,
    stages: [Stage; BANDS],
    normal: Smoother,
}

impl Equalizer {
    fn new(rate: u32) -> Self {
        let rate = rate.max(1);
        Self {
            rate,
            stages: std::array::from_fn(|_| Stage::new(rate)),
            normal: Smoother::new(1.0, ramp_samples(SWITCH_MS, rate)),
        }
    }
}

impl Processor for Equalizer {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }

    fn set_sample_rate(&mut self, sample_rate: u32, _: usize) {
        *self = Self::new(sample_rate);
    }

    fn reset(&mut self) {
        *self = Self::new(self.rate);
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, params: &ParamBlock) {
        if frames == 0 {
            return;
        }
        let targets = bands(|i, _| params.try_get(i));
        let solos = solo_count(&targets);
        self.normal.set_target(f32::from(solos == 0));
        for (stage, &b) in self.stages.iter_mut().zip(&targets) {
            stage.target(b, solos, self.rate);
        }
        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let dry = [*l, *r].map(|v| if v.is_finite() { f64::from(v) } else { 0.0 });
            let mut chain = dry;
            let mut sum = [0.0; 2];
            for (stage, &b) in self.stages.iter_mut().zip(&targets) {
                stage.tick(b, self.rate, dry, &mut chain, &mut sum);
            }
            let normal = f64::from(self.normal.next_value());
            *l = (normal * chain[0] + sum[0]) as f32;
            *r = (normal * chain[1] + sum[1]) as f32;
        }
    }
}

#[cfg(test)]
mod tests;
