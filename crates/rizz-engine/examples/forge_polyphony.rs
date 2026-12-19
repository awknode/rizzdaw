//! Offline whole-ForgeNode regression for release, state transfer and slot reuse.
//! Compare digests only within a consumer before/after the isolated tail patch.
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::{presets, voice::Mode};
use rizz_engine::{forge_node::ForgeNode, forge_patch::RecipeBanks, forge_score::CompiledNote};
use std::time::Instant;

const FRAMES: usize = 16384;
const CHORD: [u8; 8] = [36, 43, 48, 51, 55, 58, 62, 67];

fn score(count: u8) -> Vec<CompiledNote> {
    let mut notes = Vec::new();
    for lane in 0..count {
        let key = CHORD[usize::from(lane % 8)] + (lane / 8) * 12;
        // Rearticulate while the previous chord is releasing (steals at capacity),
        // then reverse the voicing after the suffix has gone completely silent.
        for (start, off, note_tick, pitch) in [
            (0, 4101, 0, key),
            (4111, 5123, 211, key + 2),
            (10243, 13819, 509, 127 - key),
        ] {
            notes.push(CompiledNote {
                lane,
                key: pitch,
                start,
                off,
                note_tick,
                velocity: 96 - lane,
            });
        }
    }
    notes
}

fn run(banks: &mut RecipeBanks, hz: u32, count: u8, block: usize, transfer: bool) -> blake3::Hash {
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, hz).unwrap();
    let notes = score(count);
    let raw = presets::find("Bird Wire").unwrap().patch_json();
    let mut prepare = || {
        let mut patch = banks.bind(&raw).unwrap();
        patch.voices.mode = Mode::Poly;
        patch.voices.polyphony = 32;
        patch.envelopes[0].release_s = 0.008;
        ForgeNode::prepare(map, patch, &notes).unwrap()
    };
    let mut node = prepare();
    let mut next = prepare();
    let positions: Vec<i64> = (0..FRAMES as i64).collect();
    let mut left = vec![0.; FRAMES];
    let mut right = left.clone();
    let mut active = Vec::with_capacity(FRAMES.div_ceil(block));
    let mut idle = Vec::with_capacity(FRAMES.div_ceil(block));
    let mut late = 0;
    let mut swapped = false;
    for start in (0..FRAMES).step_by(block) {
        if transfer && !swapped && start >= 2048 {
            assert!(next.transfer_from(&mut node));
            std::mem::swap(&mut next, &mut node);
            swapped = true;
        }
        let stop = (start + block).min(FRAMES);
        let range = start..stop;
        let t = Instant::now();
        node.render(
            &positions[range.clone()],
            &mut left[range.clone()],
            &mut right[range],
        );
        let ns = t.elapsed().as_nanos();
        if stop - start == block {
            late += usize::from(ns * u128::from(hz) >= block as u128 * 1_000_000_000);
            if stop <= 4096 || (start >= 10243 && stop <= 13819) {
                active.push(ns);
            } else if start >= 6144 && stop <= 10240 {
                idle.push(ns);
            }
        }
    }
    assert_eq!(swapped, transfer);
    assert_eq!(node.invalid_samples(), 0);
    assert!(!node.has_pending_tail());
    let mut hash = blake3::Hasher::new();
    for ch in [&left, &right] {
        assert!(ch[..4096].iter().any(|&v| v != 0.));
        assert!(ch[6144..10240].iter().all(|&v| v == 0.));
        assert!(ch[10243..13819].iter().any(|&v| v != 0.));
        assert!(ch[15872..].iter().all(|&v| v == 0.));
        for v in ch {
            assert!(v.is_finite());
            hash.update(&v.to_le_bytes());
        }
    }
    let pcm = hash.finalize();
    let median = |samples: &mut [u128]| {
        samples.sort_unstable();
        samples[samples.len() / 2] as f64 / block as f64
    };
    let playing = median(&mut active);
    let silent = median(&mut idle);
    println!("{hz},{count},{block},{transfer},{playing:.3},{silent:.3},{late},{pcm}");
    pcm
}

fn main() {
    println!("hz,voices,block,transfer,active_ns_per_frame,idle_ns_per_frame,late_full_blocks,pcm");
    let mut banks = RecipeBanks::default();
    for hz in [44100, 48000, 88200, 96000] {
        for voices in [1, 4, 8, 16, 32] {
            let reference = run(&mut banks, hz, voices, 2048, false);
            for block in [32, 64, 127, 256, 511, 1024, 2048] {
                assert_eq!(run(&mut banks, hz, voices, block, true), reference);
            }
        }
    }
}
