//! Wet-only returns. Delay memory belongs to the plan and resets in constant time.

use super::Role;
use rizz_core::{ConstantTempoMap, PPQ, Ticks, TimeMap};
use std::f32::consts::TAU;

pub(super) enum Effect {
    Dry,
    Echo(Box<[Tap; 2]>),
    Room(Box<Room>),
}

impl Effect {
    pub(super) fn new(role: Role, map: &ConstantTempoMap) -> Self {
        let rate = map.sample_rate() as f32;
        match role {
            Role::Track | Role::Group => Self::Dry,
            Role::Echo => {
                let delay = map.ticks_to_samples(Ticks(PPQ / 2)).get() as usize;
                // Slightly asymmetric, darkening cross-feedback. The first
                // repeat preserves the full stereo input, including transients.
                Self::Echo(Box::new(
                    [0.35, 0.43].map(|gain| Tap::new(delay, rate, 5200., gain)),
                ))
            }
            Role::Room => Self::Room(Box::new(Room::new(rate))),
        }
    }

    pub(super) fn step(&mut self, l: f32, r: f32) -> (f32, f32) {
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

    pub(super) fn reset(&mut self) {
        match self {
            Self::Dry => (),
            Self::Echo(taps) => taps.iter_mut().for_each(Tap::reset),
            Self::Room(room) => {
                room.taps.iter_mut().for_each(Tap::reset);
                room.diffusers.iter_mut().for_each(Line::reset);
            }
        }
    }

    // Caller checked rate and role. Only the echo delay also depends on tempo.
    pub(super) fn carry(&mut self, old: &mut Self) {
        match (self, old) {
            (Self::Echo(a), Self::Echo(b)) if a[0].line.data.len() == b[0].line.data.len() => {
                std::mem::swap(a, b);
            }
            (Self::Room(a), Self::Room(b)) => std::mem::swap(a, b),
            _ => (),
        }
    }
}

pub(super) struct Room {
    taps: [Tap; 4],
    diffusers: [Line; 4],
}

impl Room {
    fn new(rate: f32) -> Self {
        let frames = |ms: f32| (rate * ms * 0.001).round() as usize;
        Self {
            taps: [17.29, 23.71, 30.11, 36.79].map(|ms| {
                // Low-frequency decay of 60 dB over roughly 0.9 seconds.
                let gain = 10_f32.powf(-3. * ms / 900.);
                Tap::new(frames(ms), rate, 3800., gain)
            }),
            diffusers: [3.17, 5.33, 4.39, 6.73].map(|ms| Line::new(frames(ms))),
        }
    }

    fn step(&mut self, l: f32, r: f32) -> (f32, f32) {
        // Orthogonal feedback mixes all four paths without adding energy.
        let [a, b, c, d] = self.taps.each_ref().map(|tap| tap.line.read());
        let mix = [a + b + c + d, a - b + c - d, a + b - c - d, a - b - c + d];
        for ((tap, feedback), input) in self.taps.iter_mut().zip(mix).zip([l, r, r, -l]) {
            tap.push(0.5 * input, 0.5 * feedback);
        }
        // Different all-pass pairs spread the early reflections on each side.
        let [l1, l2, r1, r2] = &mut self.diffusers;
        (l2.diffuse(l1.diffuse(a + c)), r2.diffuse(r1.diffuse(b - d)))
    }
}

pub(super) struct Tap {
    line: Line,
    filtered: f32,
    coefficient: f32,
    gain: f32,
}

impl Tap {
    fn new(frames: usize, rate: f32, cutoff: f32, gain: f32) -> Self {
        Self {
            line: Line::new(frames),
            filtered: 0.,
            coefficient: -(-TAU * cutoff / rate).exp_m1(),
            gain,
        }
    }

    fn push(&mut self, input: f32, feedback: f32) {
        self.filtered = clean(self.filtered + self.coefficient * (feedback - self.filtered));
        self.line.write(input + self.gain * self.filtered);
    }

    fn reset(&mut self) {
        self.line.reset();
        self.filtered = 0.;
    }
}

struct Line {
    data: Box<[f32]>,
    head: usize,
    full: bool,
}

impl Line {
    fn new(frames: usize) -> Self {
        Self {
            data: vec![0.; frames.max(1)].into_boxed_slice(),
            head: 0,
            full: false,
        }
    }

    fn read(&self) -> f32 {
        if self.full {
            self.data.get(self.head).copied().unwrap_or_default()
        } else {
            0.
        }
    }

    fn write(&mut self, sample: f32) {
        // Non-empty, fixed storage; head always wraps before the next access.
        if let Some(slot) = self.data.get_mut(self.head) {
            *slot = clean(sample);
        }
        self.head += 1;
        if self.head == self.data.len() {
            self.head = 0;
            self.full = true;
        }
    }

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

// Keep both non-finite samples and denormal tails out of recursive state.
fn clean(x: f32) -> f32 {
    if x.is_normal() { x } else { 0. }
}
