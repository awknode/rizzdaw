//! R-RT-01: no allocation in any `process`. R-ENG-06: block-size
//! independence (64 vs 512 vs 4096 frames gives the same output within 1e-6)
//! and run-to-run determinism.

mod common;

use common::alloc_guard::assert_no_alloc;
use common::*;
use rizz_core::processor::{ParamBlock, Processor};
use rizz_dsp::meter::StereoMeter;
use rizz_dsp::{Bypass, BypassDelay, Compressor, Filter, GainPan, LatencyTestDevice};

type Factory = fn() -> Box<dyn Processor>;
type Values = Vec<(&'static str, f32)>;
type Case = (&'static str, Factory, Values, Values);

/// Every processor under test, with two parameter sets (A and B) that are
/// switched mid-stream to exercise the smoothing paths.
fn cases() -> Vec<Case> {
    vec![
        (
            "gain_pan",
            || Box::new(GainPan::new()),
            vec![("gain_db", -6.0), ("pan", -0.5)],
            vec![
                ("gain_db", 12.0),
                ("pan", 0.8),
                ("phase_invert_l", 1.0),
                ("mono", 1.0),
            ],
        ),
        (
            "filter_lp",
            || Box::new(Filter::new()),
            vec![("mode", 0.0), ("freq_hz", 200.0), ("q", 4.0)],
            vec![
                ("mode", 0.0),
                ("freq_hz", 8000.0),
                ("q", 0.5),
                ("slope", 1.0),
            ],
        ),
        (
            "filter_peak_shelf",
            || Box::new(Filter::new()),
            vec![
                ("mode", 4.0),
                ("freq_hz", 300.0),
                ("q", 2.0),
                ("gain_db", 9.0),
            ],
            vec![
                ("mode", 6.0),
                ("freq_hz", 5000.0),
                ("q", 0.9),
                ("gain_db", -12.0),
            ],
        ),
        (
            "compressor_peak",
            || Box::new(Compressor::new()),
            vec![("threshold_db", -30.0), ("ratio", 8.0), ("attack_ms", 1.0)],
            vec![
                ("threshold_db", -10.0),
                ("ratio", 2.0),
                ("release_ms", 30.0),
                ("mix", 40.0),
                ("makeup_db", 6.0),
            ],
        ),
        (
            "compressor_rms",
            || Box::new(Compressor::new()),
            vec![
                ("detector", 1.0),
                ("threshold_db", -24.0),
                ("knee_db", 12.0),
            ],
            vec![
                ("detector", 0.0),
                ("threshold_db", -40.0),
                ("attack_ms", 150.0),
            ],
        ),
        (
            "bypass_enabled",
            || Box::new(Bypass::new(Box::new(Filter::new()))),
            vec![("freq_hz", 500.0)],
            vec![("freq_hz", 3000.0)],
        ),
        (
            "latency_test_device",
            || Box::new(LatencyTestDevice::new(32)),
            vec![],
            vec![],
        ),
    ]
}

const N: usize = 3 * 4096 + 1000; // ends with a partial chunk
const SWITCH_AT: usize = 8192; // a multiple of 64, 512, and 4096

/// Runs `p` over stereo noise in `chunk`-sized blocks, switching from
/// parameter set A to B at `SWITCH_AT`. Every `process` call runs under the
/// allocation guard.
fn render(
    f: Factory,
    a: &[(&str, f32)],
    b: &[(&str, f32)],
    chunk: usize,
    sr: u32,
) -> (Vec<f32>, Vec<f32>) {
    let mut p = f();
    p.set_sample_rate(sr, 4096);
    let block = block_with(p.as_ref(), a);
    let mut l = noise(N, 1, 0.8);
    let mut r = noise(N, 2, 0.8);
    let mut i = 0;
    while i < N {
        if i == SWITCH_AT {
            for (k, v) in b {
                set(&block, p.params(), k, *v);
            }
        }
        // Blocks are split at the parameter event, as the engine does.
        let mut len = chunk.min(N - i);
        if i < SWITCH_AT {
            len = len.min(SWITCH_AT - i);
        }
        let (lc, rc) = (&mut l[i..i + len], &mut r[i..i + len]);
        assert_no_alloc(|| p.process(lc, rc, len, &block));
        i += len;
    }
    assert!(l.iter().chain(&r).all(|v| v.is_finite()));
    (l, r)
}

#[test]
fn block_size_independence_r_eng_06() {
    for sr in [44_100, 48_000] {
        for (name, f, a, b) in cases() {
            let reference = render(f, &a, &b, 64, sr);
            for chunk in [512, 4096, 1, 777] {
                let out = render(f, &a, &b, chunk, sr);
                let max_diff = reference
                    .0
                    .iter()
                    .zip(&out.0)
                    .chain(reference.1.iter().zip(&out.1))
                    .map(|(x, y)| (x - y).abs())
                    .fold(0.0f32, f32::max);
                assert!(max_diff <= 1e-6, "{name} @ {sr} chunk {chunk}: {max_diff}");
            }
        }
    }
}

#[test]
fn renders_are_bit_identical_r_eng_06() {
    for (name, f, a, b) in cases() {
        let x = render(f, &a, &b, 512, 48_000);
        let y = render(f, &a, &b, 512, 48_000);
        let bits = |v: &[f32]| v.iter().map(|s| s.to_bits()).collect::<Vec<_>>();
        assert_eq!(bits(&x.0), bits(&y.0), "{name}");
        assert_eq!(bits(&x.1), bits(&y.1), "{name}");
    }
}

/// R-RT-01: `process` never allocates, including the first call (smoother
/// snap), parameter changes, bypass toggling, and `reset`.
#[test]
fn process_and_reset_do_not_allocate() {
    for (name, f, a, b) in cases() {
        let mut p = f();
        p.set_sample_rate(48_000, 4096);
        let block = block_with(p.as_ref(), &a);
        let (mut l, mut r) = (noise(4096, 3, 1.0), noise(4096, 4, 1.0));
        assert_no_alloc(|| {
            p.process(&mut l, &mut r, 4096, &block);
            for (k, v) in &b {
                set(&block, p.params(), k, *v);
            }
            p.process(&mut l[..100], &mut r[..100], 100, &block);
            p.reset();
            p.process(&mut l, &mut r, 4096, &block);
            let _ = p.latency_samples();
        });
        let _ = name;
    }
    let mut by = Bypass::new(Box::new(LatencyTestDevice::new(64)));
    by.set_sample_rate(48_000, 4096);
    let block = ParamBlock::from_descs(by.params());
    let (mut l, mut r) = (noise(512, 5, 1.0), noise(512, 6, 1.0));
    assert_no_alloc(|| {
        for i in 0..8 {
            by.set_enabled(i % 2 == 0);
            by.process(&mut l, &mut r, 512, &block);
        }
    });
}

#[test]
fn bypass_suppresses_stale_wet_only_until_latency_is_filled() {
    let mut switch = rizz_dsp::BypassState::new(3);
    let mut l = [1., 2., 3., 4., 5., 6., 7., 8.];
    let mut r = l.map(|x| -x);
    let mut calls = 0;
    for (start, end, enabled) in [(0, 3, true), (3, 4, false), (4, 6, true), (6, 8, true)] {
        assert_no_alloc(|| {
            switch.process(enabled, &mut l[start..end], &mut r[start..end], |x, y| {
                calls += 1;
                x.fill(10.);
                y.fill(-10.);
            })
        });
    }
    assert_eq!(calls, 3);
    assert_eq!(l, [10., 10., 10., 1., 2., 3., 4., 10.]);
    assert_eq!(r, l.map(|x| -x));
}

#[test]
fn filter_is_finite_even_below_the_engine_minimum_rate() {
    let mut filter = Filter::new();
    let params = ParamBlock::from_descs(filter.params());
    for rate in [0, 1, 2, 3] {
        filter.set_sample_rate(rate, 64);
        let (mut l, mut r) = ([0.5; 64], [0.25; 64]);
        assert_no_alloc(|| filter.process(&mut l, &mut r, 64, &params));
        assert!(l.iter().chain(&r).all(|v| v.is_finite()));
    }
}

#[test]
fn meters_and_delay_do_not_allocate() {
    let mut m = StereoMeter::new(48_000);
    let mut d = BypassDelay::new(100);
    let (mut l, mut r) = (sine(440.0, 1.0, 48_000, 4096), noise(4096, 8, 1.0));
    let reading = assert_no_alloc(|| {
        m.process(&l, &r);
        d.process(&mut l, &mut r, 4096);
        d.write(&l, &r, 4096);
        m.clip.clear();
        m.take_reading()
    });
    assert!(reading.0 > 0.99);
}

#[test]
fn guard_detects_allocation() {
    let caught = std::panic::catch_unwind(|| {
        assert_no_alloc(|| {
            let v = vec![1u8; 16];
            std::hint::black_box(&v);
        });
    });
    assert!(caught.is_err(), "the guard must fail on allocation");
}
