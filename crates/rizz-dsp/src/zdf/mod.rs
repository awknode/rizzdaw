//! V2: topology-preserving filters shared by instruments and effects.
mod low_pair;
pub use low_pair::{LowFrame, PreparedLow};

#[derive(Clone, Copy)]
pub enum Mode {
    Low,
    Band,
    High,
    Notch,
    Peak,
    Ladder,
    Comb,
    Formant,
}

#[derive(Clone, Copy)]
pub struct FilterParams {
    pub mode: Mode,
    pub cascade: bool,
    pub cutoff_hz: f32,
    pub resonance: f32,
    pub drive_db: f32,
    pub vowel: f32,
    pub negative_feedback: bool,
}

pub trait Filter: Send + Sized {
    fn prepare(sample_rate: u32) -> Self;
    fn reset(&mut self);
    fn process(&mut self, input: f32, params: FilterParams) -> f32;
}

fn flush(x: f32) -> f32 {
    if x.abs() < 1e-20 || !x.is_finite() {
        0.
    } else {
        x
    }
}

// Limit internal overload as well as the output, particularly when a
// resonant first section is driving a second at the same frequency.
fn bounded(x: f32) -> f32 {
    flush(x).clamp(-16., 16.)
}

#[derive(Default, Copy, Clone)]
struct Svf {
    band: f32,
    low: f32,
}

impl Svf {
    fn tick(&mut self, input: f32, g: f32, damping: f32, mode: Mode) -> f32 {
        // Solve HP = input - damping*BP - LP with both trapezoidal
        // integrators evaluated at this sample. Store twice the midpoint
        // minus the previous state for the next step.
        let band = (self.band + g * (input - self.low)) / (1. + g * (g + damping));
        let low = self.low + g * band;
        let high = input - damping * band - low;
        self.band = bounded(2. * band - self.band);
        self.low = bounded(2. * low - self.low);
        match mode {
            Mode::Low => low,
            Mode::High => high,
            Mode::Notch => low + high,
            Mode::Peak => low - high,
            _ => band,
        }
    }
}

/// One channel. Prepare off-thread; reset invalidates delay history in O(1).
pub struct Zdf {
    rate: f32,
    // Only pure coefficients: independent of resets and section history.
    // Rate belongs to this channel and cannot change after prepare.
    pair_hz: f32,
    pair_g: f32,
    pair_db: f32,
    pair_gain: f32,
    sections: [Svf; 2],
    bands: [Svf; 3],
    poles: [f32; 4],
    delay: Box<[f32]>,
    write: usize,
    valid: usize,
}

/// One exact SVF prewarp, reusable across voices with independent histories.
/// The zero default cannot match a prepared rate or a sanitized cutoff.
#[derive(Default)]
pub struct Prewarp {
    rate: f32,
    hz: f32,
    g: f32,
}

impl Zdf {
    /// Stereo instrument pair with common controls. Equal SVF states and
    /// inputs have identical next states. Only copy sections that ticked:
    /// a disabled second stage may retain different left/right history.
    #[inline]
    pub fn process_pair(pair: &mut [Self; 2], input: [f32; 2], p: FilterParams) -> [f32; 2] {
        Self::process_pair_shared(pair, input, p, &mut Prewarp::default())
    }

    /// As `process_pair`, sharing only the pure tangent on a local cache miss.
    #[inline]
    pub fn process_pair_shared(
        [left, right]: &mut [Self; 2],
        input: [f32; 2],
        p: FilterParams,
        shared: &mut Prewarp,
    ) -> [f32; 2] {
        if matches!(p.mode, Mode::Comb | Mode::Ladder | Mode::Formant) || left.rate != right.rate {
            return [left.process(input[0], p), right.process(input[1], p)];
        }
        let hz = flush(p.cutoff_hz).clamp(20., 20000.);
        let r = flush(p.resonance).clamp(0., 1.);
        let db = flush(p.drive_db).clamp(0., 36.);
        // Both keys are finite after flush/clamp, with zero canonicalized.
        if left.pair_db != db {
            left.pair_db = db;
            left.pair_gain = if db == 0. { 1. } else { 10_f32.powf(db / 20.) };
        }
        if left.pair_hz != hz {
            if shared.hz != hz || shared.rate != left.rate {
                shared.hz = hz;
                shared.rate = left.rate;
                shared.g = left.warp(hz);
            }
            left.pair_hz = hz;
            left.pair_g = shared.g;
        }
        let gain = left.pair_gain;
        let g = left.pair_g;
        let damping = std::f32::consts::SQRT_2 * (1. - 0.95 * r);
        let same = |a: Svf, b: Svf| {
            a.band.to_bits() == b.band.to_bits() && a.low.to_bits() == b.low.to_bits()
        };
        let mono = input[0].to_bits() == input[1].to_bits()
            && same(left.sections[0], right.sections[0])
            && (!p.cascade || same(left.sections[1], right.sections[1]));
        let tick = |filter: &mut Self, x: f32| {
            let first = filter.sections[0].tick((bounded(x) * gain).tanh(), g, damping, p.mode);
            bounded(if p.cascade {
                filter.sections[1].tick(first, g, damping, p.mode)
            } else {
                first
            })
        };
        let l = tick(left, input[0]);
        if mono {
            right.sections[0] = left.sections[0];
            if p.cascade {
                right.sections[1] = left.sections[1];
            }
            [l, l]
        } else {
            [l, tick(right, input[1])]
        }
    }

    fn warp(&self, hz: f32) -> f32 {
        (std::f32::consts::PI * hz / self.rate).tan()
    }

    fn ladder(&mut self, x: f32, g: f32, resonance: f32) -> f32 {
        let a = g / (1. + g);
        // Each pole outputs a*u + (1-a)*state. Thus the last output is
        // a^4*u + history. Solve u = saturate(x - k*output) exactly:
        // monotone feedback clips the linear solution at the same rails.
        // At cutoff each pole contributes -45 degrees and gain 1/sqrt(2),
        // so the oscillation threshold is k=4.
        let [s0, s1, s2, s3] = self.poles;
        let history = (1. - a) * (s3 + a * (s2 + a * (s1 + a * s0)));
        // Excess loop gain speeds startup at low frequencies, but strong
        // clipping at short periods can lock the cycle to 3 or 4 samples.
        // Taper only the excess with prewarped frequency: at rate/4 (g=1)
        // the margin falls from 5% to ~0.56%, still above threshold.
        let k = (4. + 0.2 / (1. + 8. * g)) * resonance;
        let mut u = ((x - k * history) / (1. + k * a.powi(4))).clamp(-1., 1.);
        for state in &mut self.poles {
            let delta = a * (u - *state);
            u = *state + delta;
            *state = bounded(u + delta);
        }
        u
    }

    fn comb(&mut self, x: f32, hz: f32, feedback: f32) -> f32 {
        let period = self.rate / hz.min(5000.);
        let whole = period as usize;
        let len = self.delay.len();
        let tap = |age| {
            if age > self.valid {
                0.
            } else {
                self.delay[(self.write + len - age) % len]
            }
        };
        let recent = tap(whole);
        let delayed = recent + period.fract() * (tap(whole + 1) - recent);
        let y = flush((x + feedback * delayed).tanh());
        self.delay[self.write] = y;
        self.write = (self.write + 1) % len;
        self.valid = (self.valid + 1).min(len);
        y
    }

    fn formant(&mut self, x: f32, hz: f32, resonance: f32, vowel: f32) -> f32 {
        // Peterson & Barney (1952), JASA 24, 175–184, Table II, men:
        // F1–F3 in Hz for hod, head, heed, hawed, who'd. DOI 10.1121/1.1906875.
        const VOWELS: [[f32; 3]; 5] = [
            [730., 1090., 2440.],
            [530., 1840., 2480.],
            [270., 2290., 3010.],
            [570., 840., 2410.],
            [300., 870., 2240.],
        ];
        let position = 4. * vowel;
        let i = (position as usize).min(3);
        let mix = position - i as f32;
        let damping = 0.2 - 0.15 * resonance;
        let mut sum = 0.;
        for (j, weight) in [1., 0.65, 0.35].into_iter().enumerate() {
            let start = VOWELS[i][j];
            let center = start + mix * (VOWELS[i + 1][j] - start);
            // Default cutoff (1 kHz) leaves the vowel untransposed.
            let g = self.warp((center * hz / 1000.).clamp(20., 20000.));
            sum += weight * self.bands[j].tick(x, g, damping, Mode::Band);
        }
        sum * damping
    }
}

impl Filter for Zdf {
    fn prepare(sample_rate: u32) -> Self {
        let rate = sample_rate.clamp(44100, 192000);
        Self {
            rate: rate as f32,
            pair_hz: 0., // below the 20 Hz minimum
            pair_g: 0.,
            pair_db: 0.,
            pair_gain: 1.,
            sections: [Svf::default(); 2],
            bands: [Svf::default(); 3],
            poles: [0.; 4],
            delay: vec![0.; rate as usize / 20 + 2].into_boxed_slice(),
            write: 0,
            valid: 0,
        }
    }

    fn reset(&mut self) {
        self.sections = [Svf::default(); 2];
        self.bands = [Svf::default(); 3];
        self.poles = [0.; 4];
        self.write = 0;
        self.valid = 0;
    }

    fn process(&mut self, input: f32, p: FilterParams) -> f32 {
        let hz = flush(p.cutoff_hz).clamp(20., 20000.);
        let r = flush(p.resonance).clamp(0., 1.);
        let db = flush(p.drive_db).clamp(0., 36.);
        let x = bounded(input) * if db == 0. { 1. } else { 10_f32.powf(db / 20.) };
        bounded(match p.mode {
            Mode::Comb => self.comb(x, hz, if p.negative_feedback { -0.98 } else { 0.98 } * r),
            Mode::Ladder => self.ladder(x, self.warp(hz), r),
            Mode::Formant => self.formant(x.tanh(), hz, r, flush(p.vowel).clamp(0., 1.)),
            mode => {
                let g = self.warp(hz);
                let damping = std::f32::consts::SQRT_2 * (1. - 0.95 * r);
                let first = self.sections[0].tick(x.tanh(), g, damping, mode);
                if p.cascade {
                    self.sections[1].tick(first, g, damping, mode)
                } else {
                    first
                }
            }
        })
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod prewarp_oracle;

#[cfg(test)]
mod low_oracle;

#[test]
fn v2_butterworth_cutoff() {
    for mode in [Mode::Low, Mode::High] {
        let mut filter = Zdf::prepare(48000);
        let p = FilterParams {
            mode,
            cascade: false,
            cutoff_hz: 1000.,
            resonance: 0.,
            drive_db: 0.,
            vowel: 0.,
            negative_feedback: false,
        };
        let mut power = 0.;
        for i in 0..4800 {
            let y = filter.process(0.01 * (std::f32::consts::TAU * i as f32 / 48.).sin(), p);
            if i >= 2400 {
                power += y * y;
            }
        }
        let db = 10. * (power / (1200. * 0.01 * 0.01)).log10();
        assert!((db + 3.0103).abs() <= 0.5, "{db} dB");
    }
}
