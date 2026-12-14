//! R-DSP §4.3 stability: random in-range parameters on noise never produce
//! non-finite output (proptest), for every built-in device.

mod common;

use common::noise;
use proptest::prelude::*;
use rizz_core::BuiltinKind;
use rizz_core::processor::{ParamBlock, Processor};
use rizz_dsp::create_builtin;

const KINDS: [BuiltinKind; 3] = [
    BuiltinKind::GainPan,
    BuiltinKind::Filter,
    BuiltinKind::Compressor,
];

/// Writes in-range values to `block` from normalized positions in [0, 1].
fn apply(p: &dyn Processor, block: &ParamBlock, norm: &[f32]) {
    for (i, d) in p.params().iter().enumerate() {
        block.set(i, d.denormalize(norm[i % norm.len()]));
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    #[test]
    fn random_in_range_params_on_noise_stay_finite(
        kind in 0usize..3,
        first in prop::collection::vec(0.0f32..=1.0, 8),
        second in prop::collection::vec(0.0f32..=1.0, 8),
        seed in 1u32..u32::MAX,
        amp in prop_oneof![Just(1.0f32), 0.0f32..4.0, Just(1e-30f32)],
        chunk in 1usize..2048,
        sr in prop_oneof![Just(44_100u32), Just(48_000), Just(96_000), Just(22_050)],
    ) {
        let mut p = create_builtin(KINDS[kind]).unwrap();
        p.set_sample_rate(sr, 2048);
        let block = ParamBlock::from_descs(p.params());
        apply(p.as_ref(), &block, &first);
        let n = 6000;
        let mut l = noise(n, seed, amp);
        let mut r = noise(n, seed.wrapping_mul(7).max(1), amp);
        let mut i = 0;
        while i < n {
            if i >= n / 2 && i < n / 2 + chunk {
                apply(p.as_ref(), &block, &second);
            }
            let len = chunk.min(n - i);
            p.process(&mut l[i..i + len], &mut r[i..i + len], len, &block);
            i += len;
        }
        prop_assert!(l.iter().chain(&r).all(|v| v.is_finite()), "{:?}", KINDS[kind]);
    }

    /// Extreme corners of every parameter (all min/max combinations sampled).
    #[test]
    fn parameter_corners_stay_finite(
        kind in 0usize..3,
        corners in prop::collection::vec(prop::bool::ANY, 8),
        seed in 1u32..u32::MAX,
    ) {
        let mut p = create_builtin(KINDS[kind]).unwrap();
        p.set_sample_rate(48_000, 512);
        let block = ParamBlock::from_descs(p.params());
        let norm: Vec<f32> = corners.iter().map(|&c| if c { 1.0 } else { 0.0 }).collect();
        apply(p.as_ref(), &block, &norm);
        let mut l = noise(4096, seed, 1.0);
        let mut r = noise(4096, seed ^ 0x5555, 1.0);
        for k in 0..8 {
            p.process(&mut l[k * 512..(k + 1) * 512], &mut r[k * 512..(k + 1) * 512], 512, &block);
        }
        prop_assert!(l.iter().chain(&r).all(|v| v.is_finite()));
    }
}

#[test]
fn nan_input_does_not_poison_state() {
    for kind in KINDS {
        let mut p = create_builtin(kind).unwrap();
        p.set_sample_rate(48_000, 512);
        let block = ParamBlock::from_descs(p.params());
        let (mut l, mut r) = (vec![f32::NAN; 64], vec![f32::INFINITY; 64]);
        p.process(&mut l, &mut r, 64, &block);
        let (mut l, mut r) = (noise(512, 3, 0.5), noise(512, 4, 0.5));
        p.process(&mut l, &mut r, 512, &block);
        assert!(
            l.iter().chain(&r).all(|v| v.is_finite()),
            "{kind:?} recovers after NaN"
        );
    }
}
