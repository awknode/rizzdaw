//! Shared helpers for `rizz-dsp` integration tests.
#![allow(dead_code)]

pub mod alloc_guard;

use rizz_core::processor::{ParamBlock, Processor};

pub const SR: u32 = 48_000;

/// Deterministic uniform noise in `[-amp, amp)` (xorshift32).
pub fn noise(n: usize, seed: u32, amp: f32) -> Vec<f32> {
    let mut s = seed.max(1);
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s as f32 / u32::MAX as f32 * 2.0 - 1.0) * amp
        })
        .collect()
}

/// A sine of `freq` Hz with peak `amp`.
pub fn sine(freq: f64, amp: f32, sr: u32, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| {
            (amp as f64 * (2.0 * std::f64::consts::PI * freq * i as f64 / f64::from(sr)).sin())
                as f32
        })
        .collect()
}

/// Processes `l`/`r` in place in chunks of `chunk` frames.
pub fn run(p: &mut dyn Processor, params: &ParamBlock, l: &mut [f32], r: &mut [f32], chunk: usize) {
    let n = l.len();
    let mut i = 0;
    while i < n {
        let len = chunk.min(n - i);
        p.process(&mut l[i..i + len], &mut r[i..i + len], len, params);
        i += len;
    }
}

pub fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len() as f64).sqrt() as f32
}

pub fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

pub fn db(x: f32) -> f32 {
    20.0 * x.log10()
}

/// A parameter block for `p` with `(key, value)` overrides.
pub fn block_with(p: &dyn Processor, values: &[(&str, f32)]) -> ParamBlock {
    let descs = p.params();
    let b = ParamBlock::from_descs(descs);
    for (k, v) in values {
        set(&b, descs, k, *v);
    }
    b
}

pub fn set(b: &ParamBlock, descs: &[rizz_core::params::ParamDesc], key: &str, v: f32) {
    let (i, _) = rizz_core::params::find_param(descs, key)
        .unwrap_or_else(|| panic!("unknown key {key}"));
    b.set(i, v);
}
