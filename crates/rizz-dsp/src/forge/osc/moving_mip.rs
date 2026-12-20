//! Moving, unwarped unison carriers only. Hold the log of each *actual*
//! detune ratio, then evaluate one carrier logarithm for the whole stack.
//! Phase and stereo accumulation still run in the existing lane order.
//! The guard is a trial heuristic, not a cross-platform libm error proof.

use super::*;
use crate::forge::tables::{CYCLE, TableBank};
use std::time::Instant;

#[derive(Default)]
struct Offsets {
    key: Option<[u32; 5]>,
    log: [f64; 16],
    last: Option<f64>,
}

impl Offsets {
    fn prime(&mut self, osc: &mut Osc, step: f64, p: OscParams) -> usize {
        let n = usize::from(p.unison.clamp(1, 16));
        if n == 1 || !matches!(p.warp, Warp::None) || !(1e-6..0.45).contains(&step.abs()) {
            self.last = None;
            return 0;
        }
        osc.stack.update(p, n);
        if self.key != osc.stack.key {
            self.key = osc.stack.key;
            for (dst, ratio) in self.log[..n].iter_mut().zip(&osc.stack.ratios) {
                *dst = ratio.log2();
            }
        } else if self.last == Some(step) {
            return 0;
        }
        self.last = Some(step);
        let octave = (0.5 / step.abs()).log2();
        let mut reused = 0;
        for (i, mip) in osc.mips[..n].iter_mut().enumerate() {
            let rate = step * osc.stack.ratios[i];
            reused += usize::from(mip.prime_trial(rate, octave - self.log[i]));
        }
        reused
    }
}

fn bank() -> std::sync::Arc<Tables> {
    // Rich spectra expose wrong level selection even when the carrier's
    // fundamental is unchanged. Traverse a morph between dissimilar frames.
    let ramp = std::array::from_fn(|i| 2. * i as f32 / CYCLE as f32 - 1.);
    Tables::build(&[ramp, ramp.map(|v| if v < 0. { -1. } else { 1. })]).unwrap()
}

const P: OscParams = OscParams {
    unison: 3,
    detune_cents: 13.,
    curve: 1.,
    blend: 0.7,
    spread: 0.9,
    amount: 0.,
    pos: 0.37,
    random: 0.6,
    warp: Warp::None,
};

#[test]
fn moving_mip_exact_levels_and_stereo() {
    let tables = bank();
    let [mut old, mut new] = [Osc::default(), Osc::default()];
    let mut offsets = Offsets::default();
    let mut primed = 0;
    crate::alloc_guard::assert_no_alloc(|| {
        for i in 0..32768_usize {
            if i % 4096 == 0 {
                let seed = Seed {
                    note_tick: i as i64,
                    key: 57,
                };
                old.reset(seed);
                new.reset(seed);
            }
            let p = OscParams {
                unison: [1, 3, 7, 16][i / 512 % 4],
                pos: (i % 197) as f32 / 196.,
                detune_cents: [0., 7.5, 22., 100.][i / 173 % 4],
                curve: [0.25, 1., 4.][i / 379 % 3],
                warp: if i % 1009 < 12 {
                    Warp::Sync
                } else {
                    Warp::None
                },
                ..P
            };
            let rate = match i % 41 {
                0 => 0.,
                1 => 0.5,
                2..=4 => 0.5 / (1 << (1 + i / 41 % 11)) as f64,
                _ => 0.0001 * (12. * (i % 1024) as f64 / 1024.).exp2(),
            };
            let step = if i % 307 < 100 { -rate } else { rate };
            primed += offsets.prime(&mut new, step, p);
            let a = old.next(&tables, step, p);
            let b = new.next(&tables, step, p);
            assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits), "frame {i}");
            assert_eq!(
                old.mips.map(Mip::coordinates),
                new.mips.map(Mip::coordinates),
                "frame {i}"
            );
        }
    });
    assert!(primed > 100_000);
}

#[test]
#[ignore = "serialized release comparison, isolated oscillator only"]
fn moving_mip_paired_service() {
    const BLOCK: usize = 256;
    let tables = bank();
    for unison in [1, 3, 7, 16] {
        let p = OscParams { unison, ..P };
        let mut pair = [Osc::default(), Osc::default()];
        for osc in &mut pair {
            osc.reset(Seed {
                note_tick: 0,
                key: 60,
            });
        }
        let mut offsets = Offsets::default();
        let mut elapsed = [Vec::with_capacity(1125), Vec::with_capacity(1125)];
        let mut output = [[[0.; 2]; BLOCK]; 2];
        for block in 0..1189 {
            // Same triangle bend as the eight-track score, with pitch
            // conversion outside both timed sections to isolate mip work.
            let steps: [f64; BLOCK] = std::array::from_fn(|i| {
                let phase = ((block * BLOCK + i) % 48_000) as f64 / 24_000.;
                let bend = (0.32 * (phase - 1.).abs() - 0.16) as f32;
                440. * 2f64.powf((f64::from(60. + bend) - 69.) / 12.) / 48_000.
            });
            for side in [block % 2, 1 - block % 2] {
                let start = Instant::now();
                for (out, &step) in output[side].iter_mut().zip(&steps) {
                    if side == 1 {
                        offsets.prime(&mut pair[side], step, p);
                    }
                    *out = pair[side].next(&tables, step, p);
                }
                let ns = start.elapsed().as_nanos();
                if block >= 64 {
                    elapsed[side].push(ns);
                }
            }
            for (a, b) in output[0].iter().zip(&output[1]) {
                assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits));
            }
        }
        for (side, mut times) in elapsed.into_iter().enumerate() {
            times.sort_unstable();
            let mean = times.iter().sum::<u128>() as f64 / times.len() as f64;
            let pct = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
            println!(
                "unison={unison} candidate={} mean_ns={mean:.1} p50={} p95={} p99={} max={}",
                side == 1,
                pct(50),
                pct(95),
                pct(99),
                pct(100)
            );
        }
    }
}
