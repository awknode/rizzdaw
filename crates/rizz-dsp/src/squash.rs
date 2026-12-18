//! Squash: stereo-linked three-band upward and downward compression.
//!
//! The low band brings up bass tails; a lower treble threshold keeps
//! cymbal peaks in check. At 100% depth the default knees are -20/-24/-36
//! dBFS. Time scales the 0.04 ms attack and 5 ms release of the gain stage.
//! Upward lift tops out at 24 dB and fades to zero from -70 to -90 dBFS.
//!
//! Independent 48 kHz reference (cascaded Butterworth SOS, peak-equivalent
//! RMS over the last 250 ms of a 600 Hz mid solo): -40, -18 and -6 dBFS
//! gave -32.01, -22.50 and -19.50 dBFS. The synthetic drum bar measured
//! 16.56 → 11.97 dB crest. See `measurements` for processor checks.

use crate::key::{self, KeyedProcessor, StereoKey};
use crate::multiband::dynamics::{Envelope, Svf, Tuning, control, switch};
use crate::template_effect::{Meter, MeterWriter};
use crate::{
    Smoother, db_to_lin,
    util::{DEFAULT_SAMPLE_RATE, read_param},
};
use rizz_core::params::{
    ParamDesc,
    ParamUnit::{Db, Hz, Percent, Ratio},
};
use rizz_core::processor::{ParamBlock, Processor};
use std::f64::consts::SQRT_2;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
struct Split(Svf, Svf);

impl Split {
    fn tick(&mut self, x: f64, t: Tuning) -> (f64, f64) {
        // At Butterworth Q, LP4 + HP4 = AP2. Subtract the cascaded
        // low-pass from that all-pass instead of running a third section.
        let (lp, bp, _) = self.0.tick(x, t);
        let low = self.1.tick(lp, t).0;
        (low, x - 2. * bp - low)
    }
}

#[derive(Default)]
struct Bank([(Split, Split, Svf); 2]);

impl Bank {
    fn split(&mut self, input: [f64; 2], [a, b]: [Tuning; 2]) -> [[f64; 3]; 2] {
        std::array::from_fn(|i| {
            let (bottom, top, align) = &mut self.0[i];
            let (low, rest) = bottom.tick(input[i], a);
            let (mid, high) = top.tick(rest, b);
            // Rotate the low branch by the second split's all-pass too.
            [low - 2. * align.tick(low, b).1, mid, high]
        })
    }
}

const KEY: usize = 28;
macro_rules! band {
    ($k:literal,$n:literal,$threshold:expr,$down:expr,$up:expr) => {
        [
            control(
                concat!($k, "_down_threshold_db"),
                concat!($n, " downward threshold"),
                Db,
                -60.,
                0.,
                $threshold,
            ),
            control(
                concat!($k, "_down_ratio"),
                concat!($n, " downward ratio"),
                Ratio,
                1.,
                20.,
                $down,
            ),
            control(
                concat!($k, "_up_threshold_db"),
                concat!($n, " upward threshold"),
                Db,
                -80.,
                0.,
                $threshold,
            ),
            control(
                concat!($k, "_up_ratio"),
                concat!($n, " upward ratio"),
                Ratio,
                1.,
                20.,
                $up,
            ),
            control(
                concat!($k, "_gain_db"),
                concat!($n, " gain"),
                Db,
                -24.,
                24.,
                0.,
            ),
            switch(concat!($k, "_solo"), concat!($n, " solo")),
            switch(concat!($k, "_bypass"), concat!($n, " bypass")),
        ]
    };
}

static PARAMS: [ParamDesc; KEY + 1] = {
    let mut p = [control("depth", "Depth", Percent, 0., 100., 100.); KEY + 1];
    p[1] = control("time", "Time", Percent, 10., 1000., 100.);
    p[2] = control("input_db", "Input", Db, -24., 24., 0.);
    p[3] = control("output_db", "Output", Db, -24., 24., 0.);
    p[4] = control("mix", "Mix", Percent, 0., 100., 100.);
    p[5] = control("low_hz", "Low crossover", Hz, 40., 800., 120.);
    p[6] = control("high_hz", "High crossover", Hz, 1000., 12000., 2500.);
    let bands = [
        band!("low", "Low", -20., 10., 6.),
        band!("mid", "Mid", -24., 4., 2.),
        band!("high", "High", -36., 4., 2.),
    ];
    let mut i = 0;
    while i < 21 {
        p[7 + i] = bands[i / 7][i % 7];
        i += 1;
    }
    p[KEY] = key::KEY;
    p
};

/// Stable descriptor order: globals, crossovers, low/mid/high, detector.
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

#[derive(Default)]
struct State {
    main: Bank,
    detector: Bank,
    tuning: [Tuning; 2],
    env: [Envelope; 3],
    applied: [f32; 3],
}

struct Squash {
    sr: u32,
    state: State,
    controls: [Smoother; KEY],
    active: Smoother,
    meters: [MeterWriter; 3],
    effective: Option<[MeterWriter; 3]>,
    fresh: Option<Arc<AtomicBool>>,
}

/// Non-RT factory, zero latency.
#[must_use]
pub fn create() -> Box<dyn Processor> {
    create_with_meter().0
}

/// Signed wet gain changes in dB, low to high, before solo and global trims.
#[must_use]
pub fn create_with_meter() -> (Box<dyn Processor>, [Meter; 3]) {
    build(None, None)
}

/// Publish freshness after all three existing applied meters have been updated.
pub fn create_observed(fresh: Arc<AtomicBool>) -> (Box<dyn Processor>, [Meter; 3]) {
    build(Some(fresh), None)
}

/// X9 reports wet band gain. X10 includes the smoothed mix and activation
/// fade, still excluding global trims and solo routing. These are signed dB
/// changes in the band coefficients, not full-band output level estimates.
/// Gate both sets on host enable when bypass skips processing.
pub struct BandMeters {
    pub wet: [Meter; 3],
    pub effective: [Meter; 3],
}

/// Plan-time factory for both displays. Freshness follows both publications.
#[must_use]
pub fn create_with_band_meters(fresh: Arc<AtomicBool>) -> (Box<dyn Processor>, BandMeters) {
    let writers = std::array::from_fn(|_| MeterWriter::new(0.));
    let effective = writers.each_ref().map(MeterWriter::reader);
    let (processor, wet) = build(Some(fresh), Some(writers));
    (processor, BandMeters { wet, effective })
}

fn build(
    fresh: Option<Arc<AtomicBool>>,
    effective: Option<[MeterWriter; 3]>,
) -> (Box<dyn Processor>, [Meter; 3]) {
    let mut p = Squash {
        fresh,
        effective,
        sr: DEFAULT_SAMPLE_RATE,
        state: State::default(),
        controls: [Smoother::new(0., 0); KEY],
        active: Smoother::new(0., 0),
        meters: std::array::from_fn(|_| MeterWriter::new(0.)),
    };
    p.set_sample_rate(DEFAULT_SAMPLE_RATE, 0);
    let readers = p.meters.each_ref().map(MeterWriter::reader);
    (Box::new(p), readers)
}

impl Processor for Squash {
    fn params(&self) -> &'static [ParamDesc] {
        params()
    }
    fn latency_samples(&self) -> u32 {
        0
    }
    fn set_sample_rate(&mut self, sr: u32, _: usize) {
        self.sr = sr.max(1);
        self.active.set_ramp_ms(20., self.sr);
        for (s, d) in self.controls.iter_mut().zip(params()) {
            // Discrete targets still get an audio-rate transition.
            s.set_ramp_ms(d.smoothing_ms.max(20.), self.sr);
        }
        self.reset();
    }
    fn reset(&mut self) {
        self.state = State::default();
        self.active.reset();
        for s in &mut self.controls {
            s.reset();
        }
        for m in &mut self.meters {
            m.publish(0.);
        }
        if let Some(meters) = &mut self.effective {
            for meter in meters {
                meter.publish(0.);
            }
        }
        if let Some(fresh) = &self.fresh {
            fresh.store(false, Ordering::Release);
        }
    }
    fn process(&mut self, l: &mut [f32], r: &mut [f32], frames: usize, b: &ParamBlock) {
        self.process_keyed(l, r, frames, b, None);
    }
    fn process_with_key(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        frames: usize,
        b: &ParamBlock,
        key: Option<(&[f32], &[f32])>,
    ) {
        self.process_keyed(l, r, frames, b, key.map(StereoKey::from));
    }
}

fn clean(x: f32) -> f64 {
    if x.is_finite() {
        f64::from(x.clamp(-64., 64.))
    } else {
        0.
    }
}

impl KeyedProcessor for Squash {
    fn process_keyed(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        frames: usize,
        b: &ParamBlock,
        key: Option<StereoKey<'_>>,
    ) {
        if frames == 0 || l.is_empty() || r.is_empty() {
            return;
        }
        let external = key.filter(|_| read_param(b, params(), KEY) >= 0.5);
        if external.is_none() {
            self.state.detector = Bank::default();
        }
        for (i, s) in self.controls.iter_mut().enumerate() {
            s.set_target(read_param(b, params(), i));
        }
        let changed = [2, 3, 11, 12, 18, 19, 25, 26]
            .iter()
            .any(|&i| self.controls[i].target() != 0.);
        let enabled = self.controls[4].target() > 0. && (self.controls[0].target() > 0. || changed);
        self.active.set_target(if enabled { 1. } else { 0. });
        for (i, (a, c)) in l.iter_mut().zip(r).take(frames).enumerate() {
            let p = self.controls.each_mut().map(Smoother::next_value);
            let key_frame = external
                .map(|k| [k.left, k.right].map(|s| clean(s.get(i).copied().unwrap_or_default())));
            let dry = [clean(*a), clean(*c)];
            let wet = self.state.frame(dry, key_frame, p, self.sr);
            let active = f64::from(self.active.next_value());
            for ((out, x), y) in [a, c].into_iter().zip(dry).zip(wet) {
                *out = (x * (1. - active) + y * active).clamp(-64., 64.) as f32;
            }
        }
        // The wet detector stays warm even when the output is fully dry.
        let dry = self.controls[4].current() == 0. || self.active.current() == 0.;
        for (meter, db) in self.meters.iter_mut().zip(self.state.applied) {
            meter.publish(if dry { 0. } else { db });
        }
        if let Some(meters) = &mut self.effective {
            let mix = self.controls[4].current() * 0.01 * self.active.current();
            for (meter, db) in meters.iter_mut().zip(self.state.applied) {
                let gain = 1. - mix + mix * db_to_lin(db);
                meter.publish(crate::lin_to_db(gain));
            }
        }
        if let Some(fresh) = &self.fresh {
            fresh.store(true, Ordering::Release);
        }
    }
}

impl State {
    fn frame(&mut self, dry: [f64; 2], key: Option<[f64; 2]>, p: [f32; KEY], sr: u32) -> [f64; 2] {
        let tuning = std::array::from_fn(|i| self.tuning[i].at(p[5 + i], SQRT_2, sr));
        let bands = self.main.split(dry, tuning);
        let input = f64::from(db_to_lin(p[2]));
        let [l, r] = match key {
            Some(k) => self.detector.split(k, tuning),
            None => bands.map(|ch| ch.map(|x| x * input)),
        };
        let solo = p[12].max(p[19]).max(p[26]);
        let time = p[1] * 0.01;
        let gains: [f64; 3] = std::array::from_fn(|i| {
            let j = 7 + i * 7;
            let env = &mut self.env[i];
            let db = env.peak_db(l[i], r[i], sr);
            let down = (db - p[j]).max(0.) * (1. - p[j + 1].recip());
            let up = (p[j + 2] - db).max(0.) * (1. - p[j + 3].recip());
            let target = up.min(24.) * ((db + 90.) / 20.).clamp(0., 1.) - down;
            let change = env.smooth(target, 0.04 * time, 5. * time, sr);
            self.applied[i] = (change * p[0] * 0.01 + p[j + 4]) * (1. - p[j + 6]);
            f64::from(db_to_lin(self.applied[i]) * (1. - solo + p[j + 5]))
        });
        let trim = input * f64::from(db_to_lin(p[3]));
        let mix = f64::from(p[4]) * 0.01;
        bands.map(|ch| {
            ch.into_iter()
                .zip(gains)
                .map(|(x, g)| x * (1. - mix + mix * g * trim))
                .sum()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bypass, alloc_guard::assert_no_alloc, lin_to_db};

    #[test]
    fn neutral_host_bypass_and_parameter_recall() {
        let mut p = Bypass::new(create());
        let b = ParamBlock::from_descs(params());
        for d in params() {
            assert_eq!(d.check(), Ok(()));
        }
        let dry = ([0.2, -0.25], [-0.3, 0.1]);
        let (mut l, mut r) = dry;
        for (depth, mix, enabled) in [(0., 100., true), (100., 0., true), (100., 100., false)] {
            b.set(0, depth);
            b.set(4, mix);
            p.set_enabled(enabled);
            let values = b.to_values(params());
            assert_eq!(values.get("depth"), Some(depth));
            let recall = ParamBlock::from_values(params(), &values);
            assert_no_alloc(|| {
                p.reset();
                p.process(&mut l, &mut r, 2, &recall);
            });
            assert_eq!((l, r), dry);
        }
    }

    #[test]
    fn key_selection_and_reset_match_fresh_internal() {
        let b = ParamBlock::from_descs(params());
        let mut p = create();
        let key = [1.; 4096];
        let mut run = |external, routed: bool| {
            b.set(KEY, external);
            let mut l = [0.01; 4096];
            let mut r = [-0.005; 4096];
            let route = routed.then_some((&key[..], &key[..]));
            assert_no_alloc(|| {
                p.reset();
                p.process_with_key(&mut l, &mut r, 4096, &b, route);
            });
            assert!(l.iter().zip(r).all(|(x, y)| *x == -2. * y));
            l
        };
        let internal = run(0., false);
        assert!(internal[4095] > 0.05);
        assert!(run(1., true)[4095] < 0.002);
        assert_eq!(run(1., false), internal);
        assert_eq!(run(0., true), internal);
    }

    #[test]
    fn x10_partial_mix_tracks_output_while_x9_stays_wet() {
        let fresh = Arc::new(AtomicBool::new(false));
        let (mut p, meters) = create_with_band_meters(fresh.clone());
        let b = ParamBlock::from_descs(params());
        b.set(4, 50.);
        // Settled unity DC lives in the low band. Its -20 dB threshold
        // and 10:1 ratio give -18 dB wet, roughly -5 dB at half mix.
        for bypass in [false, true] {
            b.set(13, f32::from(bypass));
            let mut l = [1.; 8192];
            let mut r = [0.; 8192];
            assert_no_alloc(|| p.process(&mut l, &mut r, 8192, &b));
            assert!(fresh.swap(false, Ordering::Acquire));
            let measured = 20. * l[8191].abs().log10();
            assert!((meters.effective[0].load() - measured).abs() < 0.1);
            assert_eq!(
                crate::multiband::gain_change_db(&meters.effective[0], false),
                0.
            );
            if bypass {
                assert_eq!(meters.effective[0].load(), 0.);
                assert_eq!(meters.wet[0].load(), 0.);
            } else {
                assert!((meters.wet[0].load() + 18.).abs() < 0.1);
                assert!((measured + 4.97).abs() < 0.1);
            }
        }
        assert_no_alloc(|| p.reset());
        assert!(meters.effective.iter().all(|m| m.load() == 0.));
    }

    #[test]
    fn x10_dry_and_host_bypass_clear_display() {
        let (mut p, meters) = create_with_meter();
        let b = ParamBlock::from_descs(params());
        for mix in [100., 0.] {
            b.set(4, mix);
            let mut l = [1.; 8192];
            p.process(&mut l, &mut [0.; 8192], 8192, &b);
            let measured = 20. * l[8191].abs().log10();
            assert!((meters[0].load() - measured).abs() < 0.1);
            assert_eq!(crate::multiband::gain_change_db(&meters[0], false), 0.);
            if mix == 0. {
                assert!(meters.iter().all(|m| m.load() == 0.));
            } else {
                assert!(measured < -3.);
            }
        }
    }

    #[test]
    fn keyed_bypass_meter_tracks_audio_during_ramp() {
        let (mut p, meters) = create_with_meter();
        let b = ParamBlock::from_descs(params());
        b.set(KEY, 1.);
        let mut run = |frames| {
            let mut l = [0.25; 8192];
            let mut r = [0.; 8192];
            assert_no_alloc(|| {
                p.process_with_key(&mut l, &mut r, frames, &b, Some((&[], &[1.; 8192])))
            });
            let measured = 20. * (4. * l[frames - 1]).log10();
            assert!((meters[0].load() - measured).abs() < 0.001);
            measured
        };
        assert!((run(8192) + 18.).abs() < 0.01);
        b.set(13, 1.);
        assert!((-18.0..-1.0).contains(&run(240)));
        assert!(run(8192).abs() < 0.001);
    }

    #[test]
    fn right_key_controls_low_only_and_never_mixes() {
        let (mut p, m) = create_with_meter();
        let b = ParamBlock::from_descs(params());
        b.set(0, 100.);
        b.set(KEY, 1.);
        let mut l = [0.1; 8192];
        let mut r = [0.; 8192];
        assert_no_alloc(|| {
            p.process_with_key(&mut l, &mut r, 8192, &b, Some((&[0.; 8192], &[1.; 8192])))
        });
        assert!(r.iter().all(|x| *x == 0.));
        assert!((m[0].load() + 18.).abs() < 0.1);
        assert!((lin_to_db(l[8191] / 0.1) - m[0].load()).abs() < 0.01);
        assert!(m[1].load() > m[0].load() && m[2].load() > m[0].load());
        assert_no_alloc(|| p.reset());
        assert!(m.iter().all(|x| x.load() == 0.));
    }
}

#[cfg(test)]
mod measurements {
    use super::*;
    use crate::{alloc_guard::assert_no_alloc, lin_to_db};
    use std::f32::consts::TAU;

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }
    fn crest(x: &[f32]) -> f32 {
        lin_to_db(x.iter().fold(0f32, |p, x| p.max(x.abs())) / rms(x))
    }

    #[test]
    fn curves() {
        for (level, expected) in [(-40., -32.), (-18., -22.5), (-6., -19.5)] {
            let (mut p, m) = create_with_meter();
            let b = ParamBlock::from_descs(params());
            b.set(0, 100.);
            b.set(19, 1.);
            let mut l: Vec<_> = (0..48000)
                .map(|i| db_to_lin(level) * (TAU * i as f32 / 80.).sin())
                .collect();
            let mut r = l.clone();
            assert_no_alloc(|| p.process(&mut l, &mut r, 48000, &b));
            let output = lin_to_db(rms(&l[36000..]) * 2f32.sqrt());
            assert!((output - expected).abs() <= 0.5, "{level} -> {output}");
            assert!((output - level - m[1].load()).abs() < 0.1);
            if level == -40. {
                assert!(output - level >= 6.);
            }
        }
    }

    // One 120 BPM bar: pitch-dropping kicks, alternating noise snares,
    // eighth-note closed hats and softer offbeats. No sample files.
    fn drums() -> Vec<f32> {
        let mut seed = 254u32;
        (0..96000)
            .map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = seed as i32 as f32 / i32::MAX as f32;
                let t = (i % 24000) as f32 / 48000.;
                let hat = 0.07 * noise * (-60. * (t % 0.25)).exp();
                hat + if i % 48000 < 24000 {
                    0.85 * (-12. * t).exp()
                        * (TAU * (58. * t + 1.5 * (1. - (-75. * t).exp()))).sin()
                } else {
                    0.45 * (-24. * t).exp() * (noise + 0.5 * (TAU * 185. * t).sin())
                }
            })
            .collect()
    }

    #[test]
    fn populated_ramps_survive_instance_transfer() {
        let dry = drums();
        let render = |size: usize, transfer: bool| {
            let b = ParamBlock::from_descs(params());
            let (mut p, meters) = create_with_meter();
            let mut spare = create();
            let mut l = dry[..8192].to_vec();
            let mut r = dry[24000..32192].to_vec();
            b.set(KEY, 1.);
            for (i, d) in params()[..KEY].iter().enumerate() {
                b.set(i, d.min + 0.42 * (d.max - d.min));
            }
            for (start, end) in [(0, 2000), (2000, 2317), (2317, 8192)] {
                if start == 2000 {
                    b.set(0, 88.);
                    b.set(5, 80.);
                    b.set(6, 2100.);
                    b.set(20, 1.);
                }
                assert_no_alloc(|| {
                    if start == 2317 && transfer {
                        std::mem::swap(&mut p, &mut spare);
                    }
                    let device = if start == 2317 && transfer {
                        &mut spare
                    } else {
                        &mut p
                    };
                    for i in (start..end).step_by(size) {
                        let j = (i + size).min(end);
                        let key = &dry[48000 + i..48000 + j];
                        device.process_with_key(
                            &mut l[i..j],
                            &mut r[i..j],
                            j - i,
                            &b,
                            Some((key, key)),
                        );
                    }
                });
            }
            assert!(l.iter().chain(&r).all(|x| x.abs() <= 64.));
            (l, r, meters.each_ref().map(Meter::load))
        };
        let reference = render(8192, false);
        for n in [64, 256, 480, 512, 4096] {
            assert_eq!(render(n, true), reference);
        }
    }

    #[test]
    fn j4_and_guarded_partitions() {
        let dry = drums();
        let b = ParamBlock::from_descs(params());
        let mut p = create();
        let mut render = |size, keyed| {
            let mut l = dry.clone();
            let mut r: Vec<_> = dry.iter().map(|x| -0.4 * x).collect();
            b.set(0, 100.);
            b.set(KEY, if keyed { 1. } else { 0. });
            assert_no_alloc(|| {
                p.reset();
                for ((a, c), k) in l
                    .chunks_mut(size)
                    .zip(r.chunks_mut(size))
                    .zip(dry.chunks(size))
                {
                    p.process_with_key(a, c, a.len(), &b, keyed.then_some((k, k)));
                }
            });
            assert!(l.iter().chain(&r).all(|x| x.is_finite()));
            assert!(rms(&l) > 0.001 && rms(&r) > 0.001);
            (l, r)
        };
        for keyed in [false, true] {
            let reference = render(4096, keyed);
            let (a, c) = (crest(&dry), crest(&reference.0));
            assert!(a - c >= 4., "{a} -> {c}");
            for size in [64, 256, 480, 512, 4096] {
                assert_eq!(render(size, keyed), reference);
            }
        }
    }

    #[test]
    fn transitions_on_dc_and_extremes() {
        let (mut p, m) = create_with_meter();
        let b = ParamBlock::from_descs(params());
        b.set(0, 100.);
        let mut last = 0.;
        for (slot, v, target) in [
            (0, 100., 0.12589),
            (13, 1., 1.),
            (19, 1., 0.),
            (19, 0., 1.),
            (13, 0., 0.12589),
        ] {
            b.set(slot, v);
            let mut l = [1.; 4096];
            assert_no_alloc(|| p.process(&mut l, &mut [0.; 4096], 4096, &b));
            if slot != 0 {
                for x in l {
                    assert!((x - last).abs() < 0.004);
                    last = x;
                }
            }
            last = l[4095];
            assert!((last - target).abs() < 0.001);
            if slot == 13 && v == 1. {
                assert_eq!(m[0].load(), 0.);
            }
        }
        for (i, d) in params().iter().enumerate() {
            b.set(i, d.max);
        }
        let mut l = [f32::MAX, f32::NAN, f32::INFINITY];
        let mut r = l;
        assert_no_alloc(|| {
            p.reset();
            p.process(&mut l, &mut r, usize::MAX, &b);
        });
        assert!(l.iter().chain(&r).all(|x| x.abs() <= 64.));
    }
}

#[cfg(test)]
mod crossover_tests {
    use super::*;
    use crate::alloc_guard::assert_no_alloc;

    #[test]
    fn lr4_impulse_sum_and_half_amplitude_splits() {
        for (low, high) in [(120., 2500.), (800., 1000.)] {
            let mut bank = Bank::default();
            let tuning = [low, high].map(|hz| Tuning::default().at(hz, SQRT_2, 48000));
            let mut ir = vec![[0.; 3]; 8192];
            assert_no_alloc(|| {
                for (i, frame) in ir.iter_mut().enumerate() {
                    let [a, b] = bank.split([if i == 0 { 1. } else { 0. }, 0.], tuning);
                    assert_eq!(b, [0.; 3]);
                    *frame = a;
                }
            });
            for hz in (0..=24000)
                .step_by(100)
                .map(f64::from)
                .chain([low.into(), high.into()])
            {
                let mut response = [[0.; 2]; 3];
                for (i, frame) in ir.iter().enumerate() {
                    let (s, c) = (std::f64::consts::TAU * hz * i as f64 / 48000.).sin_cos();
                    for ([re, im], x) in response.iter_mut().zip(frame) {
                        *re += x * c;
                        *im += x * s;
                    }
                }
                let [re, im] = response
                    .iter()
                    .fold([0., 0.], |[a, b], [x, y]| [a + x, b + y]);
                assert!((20. * re.hypot(im).log10()).abs() <= 0.1, "{hz}");
                if hz == f64::from(low) || (low == 120. && hz == f64::from(high)) {
                    let [x, y] = response[if hz == f64::from(low) { 0 } else { 2 }];
                    assert!((x.hypot(y) - 0.5).abs() < 0.0001);
                }
            }
        }
    }
}
