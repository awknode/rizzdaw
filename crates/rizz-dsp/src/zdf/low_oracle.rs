//! Frozen scalar Low: no production sanitizers, solver, prewarp or cache.
use super::{Filter, FilterParams, Mode, PreparedLow, Zdf};

fn scalar(state: &mut [f32; 2], rate: u32, x: f32, p: FilterParams) -> f32 {
    let clean = |v: f32| {
        if v.is_finite() && v.abs() >= 1e-20 {
            v
        } else {
            0.
        }
    };
    let limit = |v| clean(v).clamp(-16., 16.);
    let hz = clean(p.cutoff_hz).clamp(20., 20000.);
    let db = clean(p.drive_db).clamp(0., 36.);
    let gain = if db == 0. { 1. } else { 10_f32.powf(db / 20.) };
    let input = (limit(x) * gain).tanh();
    let g = (std::f32::consts::PI * hz / rate.clamp(44100, 192000) as f32).tan();
    let damping = std::f32::consts::SQRT_2 * (1. - 0.95 * clean(p.resonance).clamp(0., 1.));
    let [b, l] = *state;
    let band = (b + g * (input - l)) / (1. + g * (g + damping));
    let low = l + g * band;
    *state = [limit(2. * band - b), limit(2. * low - l)];
    limit(low)
}

fn params() -> FilterParams {
    FilterParams {
        mode: Mode::Low,
        cascade: false,
        cutoff_hz: 800.,
        resonance: 0.35,
        drive_db: 0.,
        vowel: 0.,
        negative_feedback: false,
    }
}

#[test]
fn prepared_low_excludes_cascade_and_other_modes() {
    assert!(
        PreparedLow::prepare(FilterParams {
            cascade: true,
            ..params()
        })
        .is_none()
    );
    for mode in [
        Mode::Band,
        Mode::High,
        Mode::Notch,
        Mode::Peak,
        Mode::Ladder,
        Mode::Comb,
        Mode::Formant,
    ] {
        assert!(PreparedLow::prepare(FilterParams { mode, ..params() }).is_none());
    }
}

#[test]
fn shared_low_hit_refreshes_local_cache_for_same_hz_generic_calls() {
    let rate = 48000;
    let mut donor = [Zdf::prepare(rate), Zdf::prepare(rate)];
    let mut pair = [Zdf::prepare(rate), Zdf::prepare(rate)];
    let mut history = [[0.; 2]; 2];
    let driven = FilterParams {
        drive_db: 12.,
        ..params()
    };
    let stage = PreparedLow::prepare(driven).unwrap();
    crate::alloc_guard::assert_no_alloc(|| {
        for hz in [800., 3100., 210., 800.] {
            let p = FilterParams {
                cutoff_hz: hz,
                ..driven
            };
            let mut frame = stage.frame();
            frame.process(&mut donor, [0.7; 2], hz);
            // Same frame and rate, but the recipient has neither local key.
            assert_ne!(pair[0].pair_hz, hz);
            assert_ne!(pair[0].pair_db, driven.drive_db);
            let input = [0.13, -0.31];
            let shared = frame.process(&mut pair, input, hz);
            assert_eq!(pair[0].pair_hz, hz);
            assert_eq!(pair[0].pair_db, driven.drive_db);
            assert_eq!(pair[0].pair_g.to_bits(), donor[0].pair_g.to_bits());
            assert_eq!(pair[0].pair_gain.to_bits(), donor[0].pair_gain.to_bits());
            // First reuse both local coefficients; then change only drive.
            let changed = FilterParams { drive_db: 3., ..p };
            let same = Zdf::process_pair(&mut pair, input, p);
            let next = Zdf::process_pair(&mut pair, input, changed);
            for (actual, controls) in [(shared, p), (same, p), (next, changed)] {
                for (ch, state) in history.iter_mut().enumerate() {
                    let expected = scalar(state, rate, input[ch], controls);
                    assert_eq!(actual[ch].to_bits(), expected.to_bits());
                }
                assert!(actual.iter().any(|v| v.abs() > 0.0001));
            }
        }
    });
}

#[test]
fn prepared_low_matches_frozen_scalar_through_divergence_and_swaps() {
    let rates = [
        [48000; 2],
        [48000; 2],
        [48000; 2],
        [44100; 2],
        [192000; 2],
        [44100, 96000],
    ];
    let mut pairs = rates.map(|r| r.map(Zdf::prepare));
    let mut states = [[[0.; 2]; 2]; 6];
    for (resonance, drive_db) in [
        (0.35, 0.),
        (1., 12.),
        (-0., -0.),
        (2., 40.),
        (f32::NAN, f32::INFINITY),
        (0.8, -3.),
    ] {
        let p = FilterParams {
            resonance,
            drive_db,
            ..params()
        };
        let stage = PreparedLow::prepare(p).unwrap();
        crate::alloc_guard::assert_no_alloc(|| {
            for i in 0..512 {
                if i == 125 {
                    pairs.swap(0, 2);
                    states.swap(0, 2);
                }
                let mut frame = stage.frame();
                let hz = match i % 64 {
                    0 => -0.,
                    1 => f32::NAN,
                    2 => f32::INFINITY,
                    3 => 24000.,
                    4..=11 => 800.,
                    _ => 20. + (i * 113 % 19980) as f32,
                };
                for (v, pair) in pairs.iter_mut().enumerate() {
                    if i == 200 + v {
                        for channel in pair.iter_mut() {
                            channel.reset();
                        }
                        states[v] = [[0.; 2]; 2];
                    }
                    // A/B/A at adjacent cutoffs; equal Hz again at other rates.
                    let cutoff_hz = if v == 1 && (50..150).contains(&i) {
                        hz.next_up()
                    } else {
                        hz
                    };
                    let x = ((i + 3 * v) % 31) as f32 / 16. - 1.;
                    let input = match i % 128 {
                        32 => [0., -0.],
                        33 => [f32::NAN, f32::NEG_INFINITY],
                        34 => [1e-20, -1e-22],
                        35 => [30., -20.],
                        36..=60 => [x, -x],
                        95..=127 => [0.; 2],
                        _ => [x; 2],
                    };
                    pair[1].sections[1].band = -0.25;
                    let controls = FilterParams { cutoff_hz, ..p };
                    // Interleave generic calls to exercise both local cache directions.
                    let out = if i % 47 == 13 {
                        Zdf::process_pair(pair, input, controls)
                    } else {
                        frame.process(pair, input, cutoff_hz)
                    };
                    for ch in 0..2 {
                        let history = &mut states[v][ch];
                        let expected = scalar(history, rates[v][ch], input[ch], controls);
                        let s = pair[ch].sections[0];
                        assert_eq!(out[ch].to_bits(), expected.to_bits());
                        assert_eq!(
                            [s.band, s.low].map(f32::to_bits),
                            (*history).map(f32::to_bits)
                        );
                    }
                    assert_eq!(pair[1].sections[1].band, -0.25);
                }
            }
        });
    }
}
