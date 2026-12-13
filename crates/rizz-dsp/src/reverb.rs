//! Stereo early reflections, input diffusion and an eight-path feedback
//! delay network. All time constants are specified in physical time.
use crate::Smoother;
use crate::chorus::{Lfo, sine};
use crate::delay::{Heads, Line, blend, choice, clean, knob, log, percent};
use crate::util::{DEFAULT_SAMPLE_RATE, ramp_samples, read_param};
use rizz_core::params::{ParamDesc, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

const PARAMS: [ParamDesc; 7] = [
    choice("mode", "Mode", &["room", "hall", "plate", "ambience"], 0.0),
    ParamDesc {
        smoothing_ms: 30.0,
        ..knob("predelay_ms", "Pre-delay", ParamUnit::Ms, 0.0, 250.0, 12.0)
    },
    log(knob(
        "decay_ms",
        "Decay",
        ParamUnit::Ms,
        150.0,
        12000.0,
        1800.0,
    )),
    ParamDesc {
        smoothing_ms: 30.0,
        ..percent("size", "Size", 55.0)
    },
    percent("damping", "Damping", 45.0),
    percent("width", "Width", 100.0),
    percent("mix", "Mix", 25.0),
];

#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

#[must_use]
pub fn create() -> Box<dyn Processor> {
    Box::new(Reverb::new(DEFAULT_SAMPLE_RATE))
}

// Modal voicings: path scale, early level, late level, diffusion, wobble (ms),
// and relative high-frequency loss. Ambience favours close reflections;
// plate suppresses them in favour of a dense, bright moving tail.
const MODES: [[f32; 6]; 4] = [
    [0.86, 0.65, 0.81, 0.57, 0.10, 1.0],
    [1.52, 0.40, 1.00, 0.66, 0.28, 0.88],
    [0.69, 0.14, 1.10, 0.73, 0.22, 0.64],
    [0.49, 0.91, 0.44, 0.48, 0.05, 1.15],
];

// Stagger the paths and their modulation periods independently. The largest
// delay is < 100 ms even at maximum hall size.
const LENGTHS: [f32; 8] = [15.71, 19.61, 24.37, 27.83, 31.49, 35.03, 40.57, 45.17];
const RATES: [f32; 8] = [0.31, 0.193, 0.41, 0.259, 0.137, 0.47, 0.229, 0.349];

struct Path {
    line: Line,
    heads: Heads,
    gain: Smoother,
    phase: Lfo,
    low: f32,
}

impl Path {
    fn new(sr: u32) -> Self {
        Self {
            line: Line::new(sr as usize / 10),
            heads: Heads::new(sr),
            gain: Smoother::new(0.0, ramp_samples(30.0, sr)),
            phase: Lfo::default(),
            low: 0.0,
        }
    }

    fn read(&mut self, offset: f32, alpha: f32) -> (f32, f32) {
        let (a, b, t) = self.heads.tick();
        let mut sample = self.line.linear(b as f32 + offset);
        if t < 1.0 {
            sample = blend(self.line.linear(a as f32 + offset), sample, t);
        }
        self.low = clean(blend(self.low, sample, alpha));
        let g = self.gain.next_value();
        // Complementary pickup makes very long decays less prone to level
        // build-up: a single path's ideal integrated energy is constant.
        (sample * (1.0 - g * g).sqrt(), self.low * g)
    }
}

// Normalised Hadamard butterfly. The feedback vector is permuted on write
// to break up repeated routes. Both transformations preserve energy.
fn scatter(x: &mut [f32; 8]) {
    for stride in [1, 2, 4] {
        for base in (0..8).step_by(2 * stride) {
            for i in base..base + stride {
                let (a, b) = (x[i], x[i + stride]);
                x[i] = a + b;
                x[i + stride] = a - b;
            }
        }
    }
    for v in x {
        *v *= 0.353_553_38;
    }
}

struct Entrance {
    pre: Line,
    early: Line,
    taps: [Heads; 4],
    diffusers: [(Line, usize); 4],
    dc: f32,
}

impl Entrance {
    fn new(sr: u32, ch: usize) -> Self {
        let times = [[1.13, 2.93, 4.79, 7.39], [1.57, 2.39, 5.23, 6.67]][ch];
        Self {
            pre: Line::new(sr as usize / 4),
            early: Line::new(sr as usize / 16),
            taps: std::array::from_fn(|_| Heads::new(sr)),
            diffusers: times.map(|ms| {
                let n = (ms * sr as f32 * 0.001).round() as usize;
                (Line::new(n), n)
            }),
            dc: 0.0,
        }
    }

    fn reset(&mut self, sr: u32) {
        self.pre.reset();
        self.early.reset();
        self.dc = 0.0;
        for h in &mut self.taps {
            *h = Heads::new(sr);
        }
        for (line, _) in &mut self.diffusers {
            line.reset();
        }
    }

    fn feed(
        &mut self,
        x: f32,
        pre: (usize, usize, f32),
        highpass: f32,
        diffusion: f32,
    ) -> (f32, f32) {
        let (a, b, t) = pre;
        self.pre.push(x);
        let input = blend(self.pre.tap(a + 1), self.pre.tap(b + 1), t);
        self.dc = clean(blend(self.dc, input, highpass));
        let mut signal = input - self.dc;
        let mut early = 0.0;
        for (tap, level) in self.taps.iter_mut().zip([0.66, -0.48, 0.38, 0.29]) {
            let (a, b, t) = tap.tick();
            early += level * blend(self.early.tap(a), self.early.tap(b), t);
        }
        self.early.push(signal);
        for ((line, n), sign) in self.diffusers.iter_mut().zip([1.0, -1.0, -1.0, 1.0]) {
            let g = sign * diffusion;
            let y = line.tap(*n) - g * signal;
            line.push(signal + g * y);
            signal = y;
        }
        (early, signal)
    }
}

struct Reverb {
    sr: u32,
    pre: Heads,
    entrance: [Entrance; 2],
    tank: [Path; 8],
    highpass: f32,
    controls: [Smoother; 7],
}

impl Reverb {
    fn new(sr: u32) -> Self {
        Self {
            sr,
            pre: Heads::new(sr),
            entrance: std::array::from_fn(|ch| Entrance::new(sr, ch)),
            tank: std::array::from_fn(|_| Path::new(sr)),
            highpass: 1.0 - (-std::f32::consts::TAU * 45.0 / sr as f32).exp(),
            controls: [Smoother::new(0.0, ramp_samples(20.0, sr)); 7],
        }
    }

    fn update(&mut self, p: &ParamBlock) {
        let get = |i| read_param(p, params(), i);
        let [scale, early, late, diffusion, wobble, loss] = MODES[get(0) as usize];
        let samples_ms = self.sr as f32 * 0.001;
        let size = scale * (0.55 + get(3) * 0.0085);
        let decay = get(2);
        self.pre.set((get(1) * samples_ms).round() as usize);
        for (path, length) in self.tank.iter_mut().zip(LENGTHS) {
            let ms = length * size;
            path.heads.set((ms * samples_ms).round() as usize);
            // Per-line amplitude drops to 0.001 after decay_ms of travel.
            path.gain.set_target(10.0_f32.powf(-3.0 * ms / decay));
        }
        let reflections = [[3.79, 8.41, 14.53, 24.47], [4.73, 10.31, 17.57, 22.13]];
        for (input, times) in self.entrance.iter_mut().zip(reflections) {
            for (h, ms) in input.taps.iter_mut().zip(times) {
                h.set((ms * size * samples_ms).round() as usize);
            }
        }
        let cutoff = 20000.0 * (-0.036 * get(4) * loss).exp();
        let alpha = 1.0 - (-std::f32::consts::TAU * cutoff / self.sr as f32).exp();
        for (ramp, v) in self.controls.iter_mut().zip([
            early,
            late,
            diffusion,
            wobble * samples_ms,
            alpha,
            get(5) * 0.01,
            get(6) * 0.01,
        ]) {
            ramp.set_target(v);
        }
    }
}

impl Processor for Reverb {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }
    fn set_sample_rate(&mut self, sr: u32, _: usize) {
        *self = Self::new(sr.clamp(8000, 384000));
    }
    fn reset(&mut self) {
        self.pre = Heads::new(self.sr);
        for ramp in &mut self.controls {
            ramp.reset();
        }
        for input in &mut self.entrance {
            input.reset(self.sr);
        }
        for path in &mut self.tank {
            path.line.reset();
            path.low = 0.0;
            path.phase = Lfo::default();
            path.heads = Heads::new(self.sr);
            path.gain.reset();
        }
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, p: &ParamBlock) {
        self.update(p);
        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let [early, late, diffusion, wobble, alpha, width, mix] =
                self.controls.each_mut().map(Smoother::next_value);
            let pre = self.pre.tick();
            let (el, il) = self.entrance[0].feed(*l, pre, self.highpass, diffusion);
            let (er, ir) = self.entrance[1].feed(*r, pre, self.highpass, diffusion);
            let mut feedback = [0.0; 8];
            let (mut wl, mut wr) = (0.0, 0.0);
            for (i, path) in self.tank.iter_mut().enumerate() {
                let phase = path.phase.advance(RATES[i], self.sr) + 0.125 * i as f32;
                let (out, send) = path.read(wobble * sine(phase), alpha);
                feedback[i] = send;
                wl += if i & 2 == 0 { out } else { -out };
                wr += if i & 4 == 0 { out } else { -out };
            }
            scatter(&mut feedback);
            for (i, path) in self.tank.iter_mut().enumerate() {
                let input = if i & 1 == 0 { il } else { ir };
                path.line.push(0.5 * input + feedback[(i + 3) % 8]);
            }
            let wet_l = early * (el + 0.23 * er) + 0.65 * late * wl;
            let wet_r = early * (er - 0.23 * el) + 0.65 * late * wr;
            let mid = 0.5 * (wet_l + wet_r);
            *l = blend(*l, blend(mid, wet_l, width), mix);
            *r = blend(*r, blend(mid, wet_r, width), mix);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::delay::tests::impulse;

    fn energy(x: &[f32]) -> f32 {
        x.iter().map(|v| v * v).sum()
    }

    #[test]
    fn modal_early_arrivals_predelay_and_stereo_decay() {
        let mut arrivals = Vec::new();
        for mode in [0.0, 1.0, 2.0, 3.0] {
            let (l, r) = impulse(
                create,
                &[
                    ("mode", mode),
                    ("predelay_ms", 50.0),
                    ("decay_ms", 900.0),
                    ("mix", 100.0),
                ],
                60000,
            );
            let first = l.iter().position(|&x| x != 0.0).unwrap();
            assert!((2400..2880).contains(&first));
            arrivals.push(first);
            let (a, b) = (&l[7200..14400], &r[7200..14400]);
            assert!(energy(a) > 0.00001 && energy(b) > 0.00001);
            let correlation =
                a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>() / (energy(a) * energy(b)).sqrt();
            assert!(
                correlation.abs() < 0.4,
                "mode {mode}: correlation {correlation}"
            );
            assert!(energy(&l[48000..]) < energy(a) * 0.001);
        }
        // Ambience is closest, then plate, room and hall.
        assert!(
            arrivals[3] < arrivals[2] && arrivals[2] < arrivals[0] && arrivals[0] < arrivals[1]
        );
        let (l, r) = impulse(
            create,
            &[("width", 0.0), ("predelay_ms", 0.0), ("mix", 100.0)],
            24000,
        );
        assert_eq!(l, r);
        assert_eq!(l.iter().position(|&x| x != 0.0), Some(arrivals[0] - 2400));
    }

    #[test]
    fn longer_decay_sustains_tail_and_damping_removes_highs() {
        let tail = |decay, damping| {
            impulse(
                create,
                &[("decay_ms", decay), ("damping", damping), ("mix", 100.0)],
                36000,
            )
            .0
        };
        let bright = tail(4000.0, 0.0);
        let dark = tail(4000.0, 100.0);
        let short = tail(300.0, 0.0);
        assert!(energy(&bright[24000..]) > 1000.0 * energy(&short[24000..]));
        let highs = |x: &[f32]| {
            x[12000..]
                .windows(2)
                .map(|s| (s[1] - s[0]).powi(2))
                .sum::<f32>()
                / energy(&x[12000..])
        };
        assert!(highs(&bright) > 5.0 * highs(&dark));
    }
}
