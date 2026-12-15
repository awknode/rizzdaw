//! Stereo three-band compressor with phase-matched LR4 splits (R-P3-03).

use std::f64::consts::SQRT_2;

use rizz_core::params::{ParamDesc, ParamUnit::*};
use rizz_core::processor::Processor;

use self::dynamics::{Effect, Envelope, Svf, Tuning, control, device, switch};
use crate::template_effect::Meter;
use crate::{db_to_lin, static_curve_gain_db};

// Keep the three bands identical apart from persisted keys and labels.
macro_rules! band_controls {
    ($key:literal, $name:literal) => {
        [
            control(
                concat!($key, "_threshold_db"),
                concat!($name, " threshold"),
                Db,
                -60.,
                0.,
                -18.,
            ),
            control(
                concat!($key, "_ratio"),
                concat!($name, " ratio"),
                Ratio,
                1.,
                20.,
                2.,
            ),
            control(
                concat!($key, "_attack_ms"),
                concat!($name, " attack"),
                Ms,
                0.1,
                200.,
                10.,
            ),
            control(
                concat!($key, "_release_ms"),
                concat!($name, " release"),
                Ms,
                5.,
                2000.,
                120.,
            ),
            control(
                concat!($key, "_makeup_db"),
                concat!($name, " makeup"),
                Db,
                -12.,
                12.,
                0.,
            ),
            switch(concat!($key, "_solo"), concat!($name, " solo")),
            switch(concat!($key, "_bypass"), concat!($name, " bypass")),
        ]
    };
}

static PARAMS: [ParamDesc; 23] = {
    let mut table = [control("low_hz", "Low crossover", Hz, 40., 800., 160.); 23];
    table[1] = control("high_hz", "High crossover", Hz, 1000., 12000., 3200.);
    let bands = [
        band_controls!("low", "Low"),
        band_controls!("mid", "Mid"),
        band_controls!("high", "High"),
    ];
    let mut i = 0;
    while i < 21 {
        table[2 + i] = bands[i / 7][i % 7];
        i += 1;
    }
    table
};

/// Stable controls: two crossovers, then seven controls per band, low to high.
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

/// Creates a stereo-linked three-band compressor (non-RT).
#[must_use]
pub fn create() -> Box<dyn Processor> {
    create_with_meter().0
}

/// Signed band changes including makeup and bypass fade, before solo routing.
#[must_use]
pub fn create_with_meter() -> (Box<dyn Processor>, [Meter; 3]) {
    device::<Multiband, 23, 3>(&PARAMS)
}

/// All X10 readers retain their last block when host bypass skips processing.
/// Read through this gate using the active slot's enable bit on the UI thread.
#[must_use]
pub fn gain_change_db(meter: &Meter, enabled: bool) -> f32 {
    if enabled { meter.load() } else { 0. }
}

#[derive(Default)]
struct Split {
    first: Svf,
    low: Svf,
    high: Svf,
}

impl Split {
    // Squared second-order Butterworth responses; share the first section.
    fn tick(&mut self, x: f64, tuning: Tuning) -> (f64, f64) {
        let (lo, _, hi) = self.first.tick(x, tuning);
        (self.low.tick(lo, tuning).0, self.high.tick(hi, tuning).2)
    }
}

#[derive(Default)]
struct Crossover {
    lower: Split,
    upper: Split,
    align: Svf,
}

impl Crossover {
    fn bands(&mut self, x: f64, lower: Tuning, upper: Tuning) -> [f64; 3] {
        let (low, rest) = self.lower.tick(x, lower);
        let (mid, high) = self.upper.tick(rest, upper);
        // LP4 + HP4 = AP2 = 1 - 2·BP2 at the Butterworth Q. Give low
        // exactly the same phase rotation as the recombined mid and high.
        let aligned = low - 2.0 * self.align.tick(low, upper).1;
        [aligned, mid, high]
    }
}

#[derive(Default)]
struct Multiband {
    applied: [f32; 3],
    cross: [Crossover; 2],
    tuning: [Tuning; 2],
    envelopes: [Envelope; 3],
}

impl Effect<23, 3> for Multiband {
    fn gains(&self) -> [f32; 3] {
        self.applied
    }
    fn frame(&mut self, [l, r]: [f64; 2], p: [f32; 23], sr: u32) -> [f64; 2] {
        let lower = self.tuning[0].at(p[0], SQRT_2, sr);
        let upper = self.tuning[1].at(p[1], SQRT_2, sr);
        let left = self.cross[0].bands(l, lower, upper);
        let right = self.cross[1].bands(r, lower, upper);
        let solo_mix = p[7].max(p[14]).max(p[21]);
        let mut sum = [0.; 2];
        for (i, env) in self.envelopes.iter_mut().enumerate() {
            let k = 2 + i * 7;
            let level = env.peak_db(left[i], right[i], sr);
            let target = static_curve_gain_db(level, p[k], p[k + 1], 6.0);
            let gr = env.smooth(target, p[k + 2], p[k + 3], sr);
            let gain = db_to_lin(gr + p[k + 4]);
            // Bypass fades out compression AND makeup. Keep every detector
            // running during bypass and solo to avoid cold starts.
            let wet = 1.0 - p[k + 6];
            let audible = 1.0 - solo_mix + p[k + 5];
            self.applied[i] = 1.0 + wet * (gain - 1.0);
            let g = f64::from(audible * self.applied[i]);
            sum[0] += g * left[i];
            sum[1] += g * right[i];
        }
        sum
    }
}

#[cfg(test)]
use crate::alloc_guard;

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::processor::ParamBlock;

    #[test]
    fn x10_last_frame_gain_matches_output_and_host_bypass() {
        for (index, (mut processor, meter)) in [
            crate::limiter::create_with_meter(),
            crate::gate::create_with_meter(),
            crate::de_esser::create_with_meter(),
        ]
        .into_iter()
        .enumerate()
        {
            let b = ParamBlock::from_descs(processor.params());
            let mut x = [1.; 8192];
            match index {
                0 => b.set(1, -9.),
                1 => b.set(1, 100.),
                _ => {
                    b.set(0, 6000.);
                    for (i, v) in x.iter_mut().rev().enumerate() {
                        *v = (std::f32::consts::FRAC_PI_4 * (i % 8) as f32).cos();
                    }
                }
            }
            processor.set_sample_rate(48000, 8192);
            let mut r = [0.; 8192];
            let n = if index == 1 { 240 } else { 8192 };
            alloc_guard::assert_no_alloc(|| processor.process(&mut x, &mut r, n, &b));
            let measured = 20. * x[n - 1].abs().log10();
            assert!(
                measured < -3. && (gain_change_db(&meter, true) - measured).abs() < 0.1,
                "{index}: {measured}"
            );
            assert_eq!(gain_change_db(&meter, false), 0.);
            alloc_guard::assert_no_alloc(|| processor.reset());
            assert_eq!(meter.load(), 0.);
        }
    }

    #[test]
    fn x10_multiband_gain_and_bypass() {
        let (mut p, meters) = create_with_meter();
        let b = ParamBlock::from_descs(params());
        for i in [3, 10, 17] {
            b.set(i, 1.);
            b.set(i + 3, -6.);
        }
        let mut l = [0.25; 8192];
        let mut r = [0.; 8192];
        alloc_guard::assert_no_alloc(|| p.process(&mut l, &mut r, 8192, &b));
        let measured = 20. * (l[8191] * 4.).abs().log10();
        assert!((measured + 6.).abs() < 0.1);
        for m in &meters {
            assert!((m.load() - measured).abs() < 0.1);
            assert_eq!(gain_change_db(m, false), 0.);
        }
        for i in [8, 15, 22] {
            b.set(i, 1.);
        }
        p.process(&mut l, &mut r, 8192, &b);
        assert!(meters.iter().all(|m| m.load() == 0.));
    }

    // Measure using the impulse response so the all-pass phase rotation
    // does not distort the magnitude comparison at a crossover.
    fn response(p: &ParamBlock, freqs: &[f64]) -> Vec<f64> {
        let mut proc = create();
        let mut l = [0.; 8192];
        let mut r = [0.; 8192];
        l[0] = 1.;
        proc.process(&mut l, &mut r, 8192, p);
        assert!(r.iter().all(|&x| x == 0.));
        freqs
            .iter()
            .map(|hz| {
                let mut re = 0.;
                let mut im = 0.;
                for (n, x) in l.iter().enumerate() {
                    let (s, c) = (std::f64::consts::TAU * hz * n as f64 / 48000.).sin_cos();
                    re += c * f64::from(*x);
                    im += s * f64::from(*x);
                }
                re.hypot(im)
            })
            .collect()
    }

    #[test]
    fn bypassed_crossovers_sum_flat_even_at_closest_spacing() {
        let p = ParamBlock::from_descs(params());
        for i in [8, 15, 22] {
            p.set(i, 1.);
            p.set(i - 2, 12.); // bypass must remove makeup too
        }
        for (low, high) in [(160., 3200.), (800., 1000.), (40., 12000.)] {
            p.set(0, low);
            p.set(1, high);
            for gain in response(
                &p,
                &[20., 40., 160., 800., 900., 1000., 3200., 12000., 22000.],
            ) {
                assert!((gain - 1.).abs() < 1e-5, "{gain}");
            }
        }
    }

    #[test]
    fn lr4_solos_have_half_amplitude_at_crossover_and_are_additive() {
        let p = ParamBlock::from_descs(params());
        for i in [8, 15, 22] {
            p.set(i, 1.);
        }
        p.set(7, 1.);
        let low = response(&p, &[160., 3200.]);
        assert!((low[0] - 0.5).abs() < 1e-5 && low[1] < 0.0001);
        p.set(14, 1.);
        let combined = response(&p, &[160., 3200.]);
        assert!((combined[0] - 1.).abs() < 1e-4 && (combined[1] - 0.5).abs() < 1e-4);
        p.set(7, 0.);
        p.set(14, 0.);
        p.set(21, 1.);
        let high = response(&p, &[160., 3200.]);
        assert!(high[0] < 0.0001 && (high[1] - 0.5).abs() < 1e-4);
    }

    #[test]
    fn low_band_compresses_at_set_ratio_with_stereo_link() {
        let p = ParamBlock::from_descs(params());
        p.set(2, -20.);
        p.set(3, 4.);
        p.set(4, 1.);
        p.set(5, 5.);
        // Allow the initial crossover step overshoot to leave the detector.
        let mut l = [1.; 9600];
        let mut r = [-0.5; 9600];
        create().process(&mut l, &mut r, 9600, &p);
        assert!((l[9599] - 0.177828).abs() < 1e-4); // -15 dB
        assert_eq!(l[9599], -2. * r[9599]);
    }

    #[test]
    fn dynamics_are_allocation_free_finite_and_partition_invariant() {
        for mut proc in [
            create(),
            crate::de_esser::create(),
            crate::gate::create(),
            crate::limiter::create(),
        ] {
            let descs = proc.params();
            let p = ParamBlock::from_descs(descs);
            for (i, d) in descs.iter().enumerate() {
                assert_eq!(d.check(), Ok(()));
                assert!(descs[..i].iter().all(|other| other.key != d.key));
            }
            for sr in [22050, 48000, 192000] {
                proc.set_sample_rate(sr, 4096);
                let mut render = |chunk: usize| {
                    let mut l: Vec<_> = (0..8192).map(|i| (0.431 * i as f32).sin()).collect();
                    let mut r: Vec<_> = (0..8192).map(|i| (0.293 * i as f32).cos()).collect();
                    l[618] = f32::NAN;
                    r[203] = f32::INFINITY;
                    alloc_guard::assert_no_alloc(|| {
                        proc.reset();
                        for (block, (lc, rc)) in
                            l.chunks_mut(4096).zip(r.chunks_mut(4096)).enumerate()
                        {
                            for (i, d) in descs.iter().enumerate() {
                                p.set(i, if block == 0 { d.min } else { d.max });
                            }
                            for (a, b) in lc.chunks_mut(chunk).zip(rc.chunks_mut(chunk)) {
                                proc.process(a, b, a.len(), &p);
                            }
                        }
                    });
                    assert!(l.iter().chain(&r).all(|x| x.is_finite()));
                    (l, r)
                };
                assert_eq!(render(4096), render(37));
            }
        }
    }
}

/// Common sample loop, control smoothing and detector primitives for the
/// dynamics family. Only the processor factories and descriptors are public.
pub(crate) mod dynamics {
    use crate::template_effect::{Meter, MeterWriter};
    use crate::util::{BOOL_CHOICES, DEFAULT_SAMPLE_RATE, ramp_samples, read_param};
    use crate::{LogSmoother, Smoother};
    use rizz_core::params::{ParamDesc, ParamScale, ParamUnit};
    use rizz_core::processor::{ParamBlock, Processor};

    pub const fn control(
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
            scale: match unit {
                ParamUnit::Db => ParamScale::Db,
                ParamUnit::Hz | ParamUnit::Ratio | ParamUnit::Ms if min > 0. => ParamScale::Log,
                _ => ParamScale::Linear,
            },
            smoothing_ms: if matches!(unit, ParamUnit::Hz) {
                30.
            } else {
                20.
            },
            choices: &[],
        }
    }

    pub const fn switch(key: &'static str, name: &'static str) -> ParamDesc {
        ParamDesc {
            choices: BOOL_CHOICES,
            smoothing_ms: 0.,
            ..control(key, name, ParamUnit::None, 0., 1., 0.)
        }
    }

    enum Ramp {
        Plain(Smoother),
        Frequency(LogSmoother),
    }

    impl Ramp {
        fn new(d: ParamDesc, sr: u32) -> Self {
            // The switch itself is discrete; crossfade its audio paths.
            let n = ramp_samples(if d.is_discrete() { 5. } else { d.smoothing_ms }, sr);
            if d.unit == ParamUnit::Hz {
                Self::Frequency(LogSmoother::new(d.default, n))
            } else {
                Self::Plain(Smoother::new(d.default, n))
            }
        }

        fn next(&mut self) -> f32 {
            match self {
                Self::Plain(s) => s.next_value(),
                Self::Frequency(s) => s.next_value(),
            }
        }
    }

    pub trait Effect<const N: usize, const M: usize>: Default + Send + 'static {
        fn gains(&self) -> [f32; M];
        const LATENCY: u32 = 0;
        fn frame(&mut self, input: [f64; 2], p: [f32; N], sr: u32) -> [f64; 2];
        fn clear(&mut self) {
            *self = Self::default();
        }
    }

    struct Device<E, const N: usize, const M: usize> {
        meters: [MeterWriter; M],
        effect: E,
        descs: &'static [ParamDesc; N],
        ramps: [Ramp; N],
        sr: u32,
    }

    pub fn device<E: Effect<N, M>, const N: usize, const M: usize>(
        descs: &'static [ParamDesc; N],
    ) -> (Box<dyn Processor>, [Meter; M]) {
        let meters = std::array::from_fn(|_| MeterWriter::new(0.));
        let readers = meters.each_ref().map(MeterWriter::reader);
        (
            Box::new(Device {
                meters,
                effect: E::default(),
                descs,
                ramps: descs.map(|d| Ramp::new(d, DEFAULT_SAMPLE_RATE)),
                sr: DEFAULT_SAMPLE_RATE,
            }),
            readers,
        )
    }

    impl<E: Effect<N, M>, const N: usize, const M: usize> Processor for Device<E, N, M> {
        fn params(&self) -> &'static [ParamDesc] {
            self.descs
        }

        fn latency_samples(&self) -> u32 {
            E::LATENCY
        }

        fn set_sample_rate(&mut self, sr: u32, _: usize) {
            self.sr = sr.max(1);
            self.reset();
        }

        fn reset(&mut self) {
            self.ramps = self.descs.map(|d| Ramp::new(d, self.sr));
            self.effect.clear();
            for meter in &mut self.meters {
                meter.publish(0.);
            }
        }

        fn process(
            &mut self,
            left: &mut [f32],
            right: &mut [f32],
            frames: usize,
            params: &ParamBlock,
        ) {
            if frames == 0 || left.is_empty() || right.is_empty() {
                return;
            }
            for (i, ramp) in self.ramps.iter_mut().enumerate() {
                let target = read_param(params, self.descs, i);
                match ramp {
                    Ramp::Plain(s) => s.set_target(target),
                    Ramp::Frequency(s) => s.set_target(target),
                }
            }
            for (l, r) in left.iter_mut().zip(right).take(frames) {
                // Never put a bad sample into recursive state or a delay.
                let input = [*l, *r].map(|x| if x.is_finite() { f64::from(x) } else { 0. });
                let values = std::array::from_fn(|i| self.ramps[i].next());
                let [a, b] = self.effect.frame(input, values, self.sr);
                *l = a as f32;
                *r = b as f32;
            }
            for (meter, gain) in self.meters.iter_mut().zip(self.effect.gains()) {
                meter.publish(crate::lin_to_db(gain));
            }
        }
    }

    // Topology-preserving state-variable filter: the integrator memories
    // remain meaningful while sweeping the cutoff. Cache the prewarp.
    #[derive(Default, Clone, Copy)]
    pub struct Tuning {
        hz: f32,
        g: f64,
        damping: f64,
        norm: f64,
    }

    impl Tuning {
        // Each filter has fixed damping and is reset on sample-rate changes.
        pub fn at(&mut self, hz: f32, damping: f64, sr: u32) -> Self {
            if hz != self.hz {
                let g = (std::f64::consts::PI * (f64::from(hz) / f64::from(sr)).min(0.48)).tan();
                *self = Self {
                    hz,
                    g,
                    damping,
                    norm: 1. / (1. + g * (g + damping)),
                };
            }
            *self
        }
    }

    #[derive(Default)]
    pub struct Svf {
        band: f64,
        low: f64,
    }

    impl Svf {
        /// Low, unity-peak band, high.
        pub fn tick(&mut self, x: f64, t: Tuning) -> (f64, f64, f64) {
            let band = (self.band + t.g * (x - self.low)) * t.norm;
            let low = self.low + t.g * band;
            self.band = flush(2. * band - self.band);
            self.low = flush(2. * low - self.low);
            let bp = t.damping * band;
            (low, bp, x - bp - low)
        }
    }

    fn flush(x: f64) -> f64 {
        if x.abs() < 1e-30 { 0. } else { x }
    }

    /// One-pole step fraction at a fixed sample rate, cached between edits.
    #[derive(Default)]
    pub struct Pole {
        ms: f32,
        step: f64,
    }

    impl Pole {
        pub fn step(&mut self, ms: f32, sr: u32) -> f64 {
            if self.ms != ms {
                self.ms = ms;
                self.step = 1. - (-1000. / (f64::from(sr) * f64::from(ms))).exp();
            }
            self.step
        }
    }

    #[derive(Default)]
    pub struct Envelope {
        peak: f64,
        reduction: f64,
        decay: Pole,
        attack: Pole,
        release: Pole,
    }

    impl Envelope {
        pub fn peak_db(&mut self, left: f64, right: f64, sr: u32) -> f32 {
            let x = left.abs().max(right.abs());
            // Fast peak capture, short decay to bridge zero crossings.
            self.peak = flush(x.max(self.peak + (x - self.peak) * self.decay.step(15., sr)));
            (20. * self.peak.max(1e-10).log10()) as f32
        }

        pub fn smooth(&mut self, db: f32, attack: f32, release: f32, sr: u32) -> f32 {
            let delta = f64::from(db) - self.reduction;
            let c = if delta < 0. {
                self.attack.step(attack, sr)
            } else {
                self.release.step(release, sr)
            };
            self.reduction = flush(self.reduction + c * delta);
            self.reduction as f32
        }
    }
}
