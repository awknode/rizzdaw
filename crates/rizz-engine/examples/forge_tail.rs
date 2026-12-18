//! Focused offline callback probe. Compare PCM digests before comparing timings.
//! cargo run --locked -p rizz-engine --example forge_tail --release
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_engine::forge_node::{CompiledNote, ForgeNode, Patch};
use std::time::Instant;

fn prepare(rate: u32, voices: u8, held: bool) -> ForgeNode {
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, rate).unwrap();
    let mut patch = Patch::wobble();
    patch.envelopes[0].release_s = 0.001;
    let notes: Vec<_> = (0..voices)
        .map(|lane| CompiledNote {
            lane,
            start: 0,
            off: if held && lane == 0 {
                i64::from(rate) * 60
            } else {
                1000
            },
            key: 36 + lane,
            velocity: 90,
            note_tick: 0,
        })
        .collect();
    ForgeNode::prepare(map, patch, &notes).unwrap()
}

fn run(rate: u32, voices: u8, held: bool, block: usize, frames: usize) -> blake3::Hash {
    let start = Instant::now();
    let mut node = prepare(rate, voices, held);
    let prep = start.elapsed();
    let positions: Vec<_> = (0..frames as i64).collect();
    let mut l = vec![0.; frames];
    let mut r = l.clone();
    let mut times = Vec::with_capacity(frames.div_ceil(block));
    for (i, ((p, a), b)) in positions
        .chunks(block)
        .zip(l.chunks_mut(block))
        .zip(r.chunks_mut(block))
        .enumerate()
    {
        let t = Instant::now();
        node.render(p, a, b);
        let ns = t.elapsed().as_nanos();
        if i * block >= 4096 && p.len() == block {
            times.push(ns);
        }
    }
    assert_eq!(node.invalid_samples(), 0);
    assert_eq!(node.has_pending_tail(), held);
    let mut hash = blake3::Hasher::new();
    for ch in [l, r] {
        assert!(ch.iter().all(|x| x.is_finite()));
        assert_eq!(ch[..1000].iter().any(|x| *x != 0.), voices != 0);
        assert_eq!(ch[4096..].iter().any(|x| *x != 0.), held);
        for x in ch {
            hash.update(&x.to_le_bytes());
        }
    }
    times.sort_unstable();
    let n = times.len();
    let mean = times.iter().sum::<u128>() as f64 / (n * block) as f64;
    let p99 = times[(99 * n).div_ceil(100) - 1];
    let max = times[n - 1];
    let misses = times
        .iter()
        .filter(|&&ns| ns * u128::from(rate) >= block as u128 * 1_000_000_000)
        .count();
    let pcm = hash.finalize();
    println!(
        "{rate},{voices},{held},{block},{frames},{},{n},{mean:.3},{p99},{max},{misses},{pcm}",
        prep.as_micros()
    );
    pcm
}

fn main() {
    println!(
        "hz,voices,hold_one,block,frames,prep_us,calls,ns_per_frame,p99_ns,max_ns,misses,pcm_blake3"
    );
    if std::env::args().any(|a| a == "--matrix") {
        for rate in [44100, 48000, 88200, 96000] {
            for voices in [1, 4, 8, 16, 32] {
                let reference = run(rate, voices, false, 2048, 16384);
                for block in [32, 64, 127, 256, 511, 1024] {
                    assert_eq!(run(rate, voices, false, block, 16384), reference);
                }
            }
        }
    } else {
        for (voices, held) in [(0, false), (32, false), (32, true), (1, true)] {
            run(48000, voices, held, 480, 480 * 632);
        }
    }
}
