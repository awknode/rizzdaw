//! Random access oscillators and spectral filters. No recursive state to warm
//! on a seek or a loop; every input (including noise) is a function of age.
use super::{Arp, Filter, Patch, Source, Target, Tone, Wave};
use std::sync::OnceLock;

const SIZE: usize = 1024;
const BANDS: usize = 7;
type Cycle = [f32; SIZE + 1];
type Table = [Cycle; BANDS];

fn amplitude(w: Wave, n: usize) -> f32 {
    let k = n as f32;
    let odd = n % 2 == 1;
    match w {
        Wave::Sine => f32::from(n == 1),
        Wave::Triangle if odd => (if n % 4 == 1 { 1. } else { -1. }) / (k * k),
        Wave::Saw => 0.63 / k,
        Wave::Pulse if odd => 0.9 / k,
        Wave::Reed if odd => 0.85 / k.sqrt(),
        Wave::Bell => match n {
            1 => 0.72,
            3 => 0.1,
            5 => 0.4,
            11 => -0.24,
            17 => 0.18,
            _ => 0.,
        },
        Wave::Wire if n % 3 == 1 => 0.8 / k.sqrt(),
        Wave::Comb if n % 5 < 2 => 0.76 / k.sqrt(),
        _ => 0.,
    }
}

/// Successive mip levels include 1, 2, 4 ... 64 harmonics. Build once on
/// the producer/compiler, never from the audio callback.
fn table(w: Wave) -> &'static Table {
    static TABLES: [OnceLock<Table>; 8] = [const { OnceLock::new() }; 8];
    TABLES[w as usize].get_or_init(|| {
        let mut cycle = [0.; SIZE + 1];
        let mut n = 1;
        std::array::from_fn(|band| {
            while n <= 1 << band {
                let weight = amplitude(w, n);
                if weight != 0. {
                    for (i, v) in cycle.iter_mut().enumerate() {
                        *v += weight
                            * (std::f32::consts::TAU * ((n * i) % SIZE) as f32 / SIZE as f32).sin();
                    }
                }
                n += 1;
            }
            cycle
        })
    })
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + t * (b - a)
}

fn sample(cycle: &Cycle, phase: f64) -> f32 {
    let pos = phase.fract().abs() * SIZE as f64;
    let i = pos as usize;
    let val = lerp(cycle[i], cycle[i + 1], (pos - i as f64) as f32);
    if phase < 0. { -val } else { val }
}

#[derive(Clone, Copy)]
struct Oscillator {
    table: &'static Table,
    band: usize,
    step: f64,
}

impl Oscillator {
    fn new(w: Wave, step: f64) -> Self {
        let mut band = 0;
        while band + 1 < BANDS && step * ((2 << band) as f64) < 0.48 {
            band += 1;
        }
        Self {
            table: table(w),
            band,
            step,
        }
    }

    // Key-tracking spectral filter: interpolate the two adjacent cumulative
    // spectra and emphasize the partials near their moving boundary.
    fn filtered(self, phase: f64, cutoff: f32, filter: Filter, resonance: f32) -> f32 {
        if self.step >= 0.5 {
            return 0.;
        }
        let at = (cutoff * 7.).min(self.band as f32 + 1.);
        let hi = (at as usize).min(self.band);
        let read = |i| sample(&self.table[i], phase);
        let low = hi.checked_sub(1).map_or(0., read);
        let high = read(hi);
        let frac = (at - hi as f32).min(1.);
        let lp = lerp(low, high, frac);
        let edge = lerp(low - hi.checked_sub(2).map_or(0., read), high - low, frac);
        let peak = resonance * edge;
        match filter {
            Filter::Low => lp + peak,
            Filter::High => read(self.band) - lp + peak,
            Filter::Band => edge + peak,
        }
    }
}

/// Prepared on the control thread. Contains only scalar state and immortal
/// table references. Safe to copy into a preallocated monitor voice slot.
#[derive(Clone, Copy)]
pub struct Voice {
    p: Patch,
    a: Oscillator,
    b: Oscillator,
    sine: &'static Cycle,
    ratios: [f64; 5],
    step_frames: f64,
    ms: f32,
    velocity: f32,
    key: f32,
    seed: u32,
}

impl Voice {
    /// Returns `None` for the legacy additive tones or invalid inputs.
    pub fn prepare(tone: Tone, key: u8, velocity: u8, rate: u32, bpm: f64) -> Option<Self> {
        let p = tone.patch()?;
        if key > 127 || !(1..=127).contains(&velocity) || rate == 0 || !bpm.is_finite() || bpm <= 0.
        {
            return None;
        }
        let pitch = 440. * ((f64::from(key) - 69.) / 12.).exp2() / f64::from(rate);
        let spread = (f64::from(p.detune) / 1200.) / (f64::from(p.unison) - 1.).max(1.);
        Some(Self {
            p,
            a: Oscillator::new(p.a, pitch),
            b: Oscillator::new(p.b, pitch * (f64::from(p.interval) / 12.).exp2()),
            sine: &table(Wave::Sine)[0],
            ratios: std::array::from_fn(|i| {
                ((2. * i as f64 + 1. - f64::from(p.unison)) * spread).exp2()
            }),
            step_frames: (f64::from(rate) * 60. / bpm / f64::from(p.division)).max(1.),
            ms: 1000. / rate as f32,
            velocity: f32::from(velocity) / 127.,
            key: (f32::from(key) - 60.) / 60.,
            seed: u32::from(key).wrapping_mul(0x9e3779b9),
        })
    }

    /// `age` is the frame since note-on. `off` is the gate length, or None
    /// while a monitored key is held. Caller supplies the final release fade.
    #[inline]
    pub fn at(&self, age: u64, off: Option<u64>, pitch_offset: f64) -> f32 {
        let p = self.p;
        let held = age.min(off.unwrap_or(age));
        let mut tick = held as f64;
        let mut gate = 1.;
        let mut ratio = 1.;
        if p.arp != Arp::Off {
            let index = (tick / self.step_frames).floor();
            tick -= index * self.step_frames;
            const FIFTH: f64 = 1.4983070768766815;
            let line = match p.arp {
                Arp::Off | Arp::Pulse => [1.; 4],
                Arp::Fifths => [1., FIFTH, 2., FIFTH],
                Arp::Octaves => [1., 2., 1., 2.],
                Arp::Pendulum => [1., 2., FIFTH, 2.],
                Arp::Minor => [1., 1.189207115, FIFTH, 2.],
                Arp::Major => [1., 1.25992105, FIFTH, 2.],
            };
            ratio = line[(index as usize) % 4];
            let remaining = self.step_frames * f64::from(p.gate) * 0.01 - tick;
            gate = (remaining as f32 * self.ms * 0.25).clamp(0., 1.);
        }
        let time = tick as f32 * self.ms;
        let envelope = |a: u16, d: u16, s: f32| {
            let decay = (1. - (time - f32::from(a)) / f32::from(d)).clamp(0., 1.);
            if time < f32::from(a) {
                time / f32::from(a)
            } else {
                lerp(s, 1., decay * decay)
            }
        };
        let env = envelope(p.rise, p.fall, 0.);
        let level = gate * envelope(p.attack, p.decay, f32::from(p.sustain) * 0.01);
        if level <= 0. {
            return 0.;
        }
        let secs = age as f64 * f64::from(self.ms) * 0.001;
        let lfo =
            sample(self.sine, secs * f64::from(p.lfo) * 0.1) * (1. + f32::from(p.motion) * 0.01);
        let mut cutoff = f32::from(p.cutoff) * 0.01 + f32::from(p.brightness) * 0.005;
        let mut blend = f32::from(p.blend) * 0.01;
        let mut ring = f32::from(p.ring) * 0.01;
        let mut gain = 1.;
        let mut phase = 0.;
        for r in p.matrix {
            let value = match r.source {
                Source::Lfo => lfo,
                Source::Envelope => env,
                Source::Key => self.key,
                Source::Velocity => self.velocity - 0.65,
            } * f32::from(r.depth)
                * 0.01;
            match r.target {
                Target::Blend => blend += value,
                Target::Cutoff => cutoff += value,
                Target::Ring => ring += value,
                Target::Level => gain += value,
                Target::Phase => phase += value,
            }
        }
        let cutoff = cutoff.clamp(0.01, 1.);
        let res = f32::from(p.resonance) * 0.006;
        let frames = tick + (age - held) as f64 + pitch_offset;
        let mut a = self.a;
        let mut b = self.b;
        if ratio > 1. {
            for osc in [&mut a, &mut b] {
                osc.step *= ratio;
                osc.band = osc.band.saturating_sub(1);
            }
        }
        let mut stack = 0.;
        for detune in self.ratios.iter().take(p.unison as usize) {
            stack += a.filtered(
                frames * a.step * detune + f64::from(phase),
                cutoff,
                p.filter,
                res,
            );
        }
        let mut primary = stack / f32::from(p.unison);
        let chorus = (f32::from(p.chorus) + 0.6 * f32::from(p.space)).clamp(0., 100.);
        if chorus > 0. {
            // A modulated short delay of oscillator A; evaluate directly at
            // its displaced phase rather than allocating a delay per note.
            let delay = (9. + 2. * sample(self.sine, secs * 0.67)) / self.ms;
            let wet = a.filtered(
                (frames - f64::from(delay)) * a.step + f64::from(phase),
                cutoff,
                p.filter,
                res,
            );
            primary = lerp(primary, wet, chorus * 0.004);
        }
        let secondary = b.filtered(frames * b.step + f64::from(phase), cutoff, p.filter, res);
        let dry = lerp(primary, secondary, blend.clamp(0., 1.));
        let mut mix = lerp(dry, primary * secondary, ring.clamp(0., 1.));
        let sub = (f32::from(p.sub) + f32::from(p.body) * 0.6).clamp(0., 100.) * 0.007;
        if sub > 0. && a.step < 1. {
            mix += sub * sample(self.sine, frames * a.step * 0.5);
        }
        if p.noise > 0 {
            let mut noise = (age as u32) ^ self.seed;
            noise = (noise ^ (noise >> 16)).wrapping_mul(0x7feb352d);
            noise = (noise ^ (noise >> 15)).wrapping_mul(0x846ca68b);
            mix += f32::from(p.noise) * 0.007 * (noise as i32 as f32 / i32::MAX as f32);
        }
        let drive = f32::from(p.drive) * 0.05;
        let shaped = mix * (1. + drive) / (1. + drive * mix.abs());
        0.16 * self.velocity * level * gain.clamp(0., 1.5) * shaped
    }
}
