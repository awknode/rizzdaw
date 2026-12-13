//! Stereo echo. The host writes project tempo to the `bpm` slot.
use crate::Smoother;
use crate::util::{BOOL_CHOICES, DEFAULT_SAMPLE_RATE, ramp_samples, read_param};
use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};

// Common descriptor and ramp helpers for the five time effects. Each instance
// owns its ramps, history and clocks; no global tables need lazy initialisation.
pub(crate) const fn knob(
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
        scale: ParamScale::Linear,
        smoothing_ms: 20.0,
        choices: &[],
    }
}

pub(crate) const fn log(d: ParamDesc) -> ParamDesc {
    ParamDesc {
        scale: ParamScale::Log,
        smoothing_ms: 30.0,
        ..d
    }
}

pub(crate) const fn choice(
    key: &'static str,
    name: &'static str,
    choices: &'static [&'static str],
    default: f32,
) -> ParamDesc {
    ParamDesc {
        choices,
        smoothing_ms: 0.0,
        ..knob(
            key,
            name,
            ParamUnit::None,
            0.0,
            (choices.len() - 1) as f32,
            default,
        )
    }
}

pub(crate) const fn percent(key: &'static str, name: &'static str, default: f32) -> ParamDesc {
    knob(key, name, ParamUnit::Percent, 0.0, 100.0, default)
}

pub(crate) struct Controls<const N: usize> {
    descs: &'static [ParamDesc; N],
    ramps: [Smoother; N],
}

impl<const N: usize> Controls<N> {
    pub(crate) fn new(descs: &'static [ParamDesc; N], sr: u32) -> Self {
        Self {
            descs,
            ramps: descs.map(|d| Smoother::new(d.default, ramp_samples(d.smoothing_ms, sr))),
        }
    }

    pub(crate) fn reset(&mut self) {
        for ramp in &mut self.ramps {
            ramp.reset();
        }
    }

    pub(crate) fn update(&mut self, block: &ParamBlock) {
        for (i, ramp) in self.ramps.iter_mut().enumerate() {
            let v = read_param(block, self.descs, i);
            ramp.set_target(if self.descs[i].scale == ParamScale::Log {
                v.ln()
            } else {
                v
            });
        }
    }

    #[inline]
    pub(crate) fn tick(&mut self) -> [f32; N] {
        std::array::from_fn(|i| {
            let v = self.ramps[i].next_value();
            if self.descs[i].scale == ParamScale::Log {
                v.exp()
            } else {
                v
            }
        })
    }
}

#[inline]
pub(crate) fn clean(x: f32) -> f32 {
    if x.is_finite() && x.abs() > 1e-25 {
        x
    } else {
        0.0
    }
}

#[inline]
pub(crate) fn blend(a: f32, b: f32, t: f32) -> f32 {
    a * (1.0 - t) + b * t
}

/// History with one-based tap distances. A valid count allows even the
/// six-second echo to reset in constant time without touching stale memory.
pub(crate) struct Line {
    samples: Box<[f32]>,
    write: usize,
    valid: usize,
}

impl Line {
    pub(crate) fn new(length: usize) -> Self {
        Self {
            samples: vec![0.0; length + 4].into_boxed_slice(),
            write: 0,
            valid: 0,
        }
    }
    pub(crate) fn reset(&mut self) {
        self.write = 0;
        self.valid = 0;
    }
    #[inline]
    pub(crate) fn push(&mut self, x: f32) {
        self.samples[self.write] = clean(x);
        self.write += 1;
        if self.write == self.samples.len() {
            self.write = 0;
        }
        self.valid = (self.valid + 1).min(self.samples.len());
    }
    #[inline]
    pub(crate) fn tap(&self, n: usize) -> f32 {
        if n == 0 || n > self.valid {
            return 0.0;
        }
        let i = if self.write >= n {
            self.write - n
        } else {
            self.write + self.samples.len() - n
        };
        self.samples[i]
    }
    // Convex interpolation keeps a moving feedback tap peak-bounded.
    #[inline]
    pub(crate) fn linear(&self, delay: f32) -> f32 {
        let n = delay as usize;
        blend(self.tap(n), self.tap(n + 1), delay - n as f32)
    }
}

/// Retiming via two stationary read heads avoids sweeping through old audio
/// at extreme speeds. Coalesce edits during a fade, never restart mid-fade.
pub(crate) struct Heads {
    old: usize,
    new: usize,
    requested: usize,
    fade: Smoother,
    started: bool,
}

impl Heads {
    pub(crate) fn new(sr: u32) -> Self {
        Self {
            old: 0,
            new: 0,
            requested: 0,
            fade: Smoother::new(0.0, ramp_samples(30.0, sr)),
            started: false,
        }
    }
    pub(crate) fn set(&mut self, n: usize) {
        self.requested = n;
    }
    pub(crate) fn tick(&mut self) -> (usize, usize, f32) {
        if !self.started {
            self.started = true;
            self.new = self.requested;
            self.old = self.new;
            self.fade.set_target(1.0);
        } else if self.new != self.requested && !self.fade.is_active() {
            self.old = self.new;
            self.new = self.requested;
            self.fade.snap(0.0);
            self.fade.set_target(1.0);
        }
        (self.old, self.new, self.fade.next_value())
    }
}

const DIVISIONS: &[&str] = &[
    "sixteenth",
    "eighth_triplet",
    "eighth",
    "quarter_triplet",
    "dotted_eighth",
    "quarter",
    "dotted_quarter",
    "half",
];
const BEATS: [f64; 8] = [0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 0.75, 1.0, 1.5, 2.0];
const PARAMS: [ParamDesc; 8] = [
    choice("sync", "Sync", BOOL_CHOICES, 1.0),
    choice("division", "Division", DIVISIONS, 4.0),
    log(knob("time_ms", "Time", ParamUnit::Ms, 1.0, 2000.0, 375.0)),
    knob("feedback", "Feedback", ParamUnit::Percent, 0.0, 95.0, 36.0),
    choice("ping_pong", "Ping pong", BOOL_CHOICES, 0.0),
    log(knob(
        "filter_hz",
        "Low pass",
        ParamUnit::Hz,
        200.0,
        20000.0,
        6500.0,
    )),
    percent("mix", "Mix", 25.0),
    knob("bpm", "Tempo", ParamUnit::None, 20.0, 999.0, 120.0),
];

#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

#[must_use]
pub fn create() -> Box<dyn Processor> {
    Box::new(Delay::new(DEFAULT_SAMPLE_RATE))
}

struct Delay {
    sr: u32,
    lines: [Line; 2],
    heads: Heads,
    filtered: [f32; 2],
    feedback: Smoother,
    ping: Smoother,
    cutoff: crate::LogSmoother,
    mix: Smoother,
}

impl Delay {
    fn new(sr: u32) -> Self {
        let ramp = Smoother::new(0.0, ramp_samples(20.0, sr));
        Self {
            sr,
            lines: std::array::from_fn(|_| Line::new(sr as usize * 6)),
            heads: Heads::new(sr),
            filtered: [0.0; 2],
            feedback: ramp,
            ping: ramp,
            cutoff: crate::LogSmoother::new(6500.0, ramp_samples(30.0, sr)),
            mix: ramp,
        }
    }
}

impl Processor for Delay {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }
    fn set_sample_rate(&mut self, sr: u32, _: usize) {
        *self = Self::new(sr.clamp(8000, 384000));
    }
    fn reset(&mut self) {
        for line in &mut self.lines {
            line.reset();
        }
        self.heads = Heads::new(self.sr);
        self.filtered = [0.0; 2];
        self.feedback.reset();
        self.ping.reset();
        self.cutoff.reset();
        self.mix.reset();
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], frames: usize, p: &ParamBlock) {
        let get = |i| read_param(p, params(), i);
        let seconds = if get(0) > 0.0 {
            60.0 * BEATS[get(1) as usize] / f64::from(get(7))
        } else {
            f64::from(get(2)) * 0.001
        };
        self.heads
            .set((seconds * f64::from(self.sr)).round() as usize);
        self.feedback.set_target(get(3) * 0.01);
        self.ping.set_target(get(4));
        self.cutoff.set_target(get(5));
        self.mix.set_target(get(6) * 0.01);
        for (l, r) in left.iter_mut().zip(right).take(frames) {
            let (a, b, t) = self.heads.tick();
            let feedback = self.feedback.next_value();
            let ping = self.ping.next_value();
            let mix = self.mix.next_value();
            let alpha =
                1.0 - (-std::f32::consts::TAU * self.cutoff.next_value() / self.sr as f32).exp();
            for (line, state) in self.lines.iter().zip(&mut self.filtered) {
                let echo = blend(line.tap(a), line.tap(b), t);
                *state = clean(blend(*state, echo, alpha));
            }
            let [wl, wr] = self.filtered;
            // Seed the left side with mid in ping-pong mode, then swap each
            // repeat. Straight mode maintains two independent stereo paths.
            self.lines[0].push(blend(*l, 0.5 * (*l + *r), ping) + feedback * blend(wl, wr, ping));
            self.lines[1].push(*r * (1.0 - ping) + feedback * blend(wr, wl, ping));
            *l = blend(*l, wl, mix);
            *r = blend(*r, wr, mix);
        }
    }
}

#[cfg(test)]
use crate::alloc_guard;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{chorus, flanger, phaser, reverb};
    use alloc_guard::assert_no_alloc;

    pub(crate) type Factory = fn() -> Box<dyn Processor>;
    const FACTORIES: [Factory; 5] = [
        create,
        chorus::create,
        flanger::create,
        phaser::create,
        reverb::create,
    ];

    pub(crate) fn settings(p: &dyn Processor, values: &[(&str, f32)]) -> ParamBlock {
        let block = ParamBlock::from_descs(p.params());
        for &(key, v) in values {
            let i = p.params().iter().position(|d| d.key == key).unwrap();
            block.set(i, v);
        }
        block
    }

    pub(crate) fn impulse(
        factory: Factory,
        values: &[(&str, f32)],
        n: usize,
    ) -> (Vec<f32>, Vec<f32>) {
        let mut device = factory();
        device.set_sample_rate(48000, 4096);
        let p = settings(&*device, values);
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        l[0] = 1.0;
        for (a, b) in l.chunks_mut(4096).zip(r.chunks_mut(4096)) {
            device.process(a, b, a.len(), &p);
        }
        (l, r)
    }

    #[test]
    fn divisions_follow_project_tempo_and_free_time_ignores_it() {
        for (division, at) in [6000, 8000, 12000, 16000, 18000, 24000, 36000, 48000]
            .into_iter()
            .enumerate()
        {
            let (l, r) = impulse(
                create,
                &[("division", division as f32), ("mix", 100.0)],
                at + 1,
            );
            assert!(l[..at].iter().all(|&x| x == 0.0));
            assert!(l[at] > 0.5 && r.iter().all(|&x| x == 0.0));
        }
        for (sync, bpm, at) in [(1.0, 20.0, 288000), (1.0, 96.0, 60000), (0.0, 96.0, 2400)] {
            let (l, _) = impulse(
                create,
                &[
                    ("sync", sync),
                    ("division", 7.0),
                    ("bpm", bpm),
                    ("time_ms", 50.0),
                    ("mix", 100.0),
                ],
                at + 1,
            );
            assert_eq!(l.iter().position(|&x| x > 0.0), Some(at));
        }
    }

    #[test]
    fn ping_pong_alternates_and_lowpass_conserves_dc() {
        let echo = |hz| {
            impulse(
                create,
                &[
                    ("mix", 100.0),
                    ("ping_pong", 1.0),
                    ("feedback", 50.0),
                    ("filter_hz", hz),
                ],
                56000,
            )
        };
        let (l, r) = echo(300.0);
        assert!(echo(16000.0).0[18000] > 10.0 * l[18000]);
        for (at, left, right) in [(18000, 0.5, 0.0), (36000, 0.0, 0.25), (54000, 0.125, 0.0)] {
            assert!((l[at..at + 2000].iter().sum::<f32>() - left).abs() < 1e-5);
            assert!((r[at..at + 2000].iter().sum::<f32>() - right).abs() < 1e-5);
        }
    }

    #[test]
    fn all_space_processors_are_dry_at_zero_mix() {
        for factory in FACTORIES {
            let mut device = factory();
            assert_eq!(device.latency_samples(), 0);
            for (i, d) in device.params().iter().enumerate() {
                d.check().unwrap();
                assert!(!device.params()[..i].iter().any(|other| other.key == d.key));
            }
            let p = settings(&*device, &[("mix", 0.0)]);
            device.set_sample_rate(44100, 1024);
            let (mut l, mut r) = ([0.251; 1024], [-0.4; 1024]);
            for _ in 0..20 {
                device.process(&mut l, &mut r, 1024, &p);
            }
            assert_eq!(l, [0.251; 1024]);
            assert_eq!(r, [-0.4; 1024]);
        }
    }

    #[test]
    fn all_space_processors_reset_and_render_identically_across_blocks_without_allocating() {
        for factory in FACTORIES {
            let mut device = factory();
            device.set_sample_rate(44100, 4096);
            let mut render = |chunk: usize| {
                let p = ParamBlock::from_descs(device.params());
                let mut l: Vec<_> = (0..32768).map(|i| (0.17 * i as f32).sin() * 0.4).collect();
                let mut r = vec![0.0; l.len()];
                assert_no_alloc(|| {
                    device.reset();
                    for (step, (a, b)) in l.chunks_mut(8192).zip(r.chunks_mut(8192)).enumerate() {
                        for (i, d) in device.params().iter().enumerate() {
                            p.set(
                                i,
                                match step {
                                    1 => d.max,
                                    2 => d.min,
                                    _ => d.default,
                                },
                            );
                        }
                        for (x, y) in a.chunks_mut(chunk).zip(b.chunks_mut(chunk)) {
                            device.process(x, y, x.len(), &p);
                        }
                    }
                });
                assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() < 100.0));
                (l, r)
            };
            let reference = render(64);
            for n in [512, 777, 4096] {
                assert_eq!(reference, render(n));
            }
        }
    }
}
