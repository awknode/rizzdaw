use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_engine::{
    alloc_guard,
    forge_node::{CompiledNote, Error, ForgeNode, Patch},
};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;

fn map(bpm: f64) -> ConstantTempoMap {
    ConstantTempoMap::new(TempoBpm::new(bpm).unwrap(), 48000).unwrap()
}
fn note(lane: u8, start: i64, off: i64) -> CompiledNote {
    CompiledNote {
        lane,
        start,
        off,
        note_tick: start / 25,
        key: 48 + lane,
        velocity: 96,
    }
}
fn node(bpm: f64) -> ForgeNode {
    ForgeNode::prepare(
        map(bpm),
        Patch::wobble(),
        &[
            note(0, 0, 31000),
            note(1, 512, 23500),
            note(0, 31000, 32000),
        ],
    )
    .unwrap()
}

#[test]
fn reject_bad_score_before_activation() {
    for notes in [
        vec![note(0, 0, 10); 4097],
        vec![note(32, 0, 10)],
        vec![note(0, 0, 10), note(0, 9, 11)],
    ] {
        assert!(ForgeNode::prepare(map(120.), Patch::wobble(), &notes).is_err());
    }
    assert_eq!(ForgeNode::check_prefix(48000, 28_800_000), Ok(()));
    assert_eq!(
        ForgeNode::check_prefix(48000, 28_800_001),
        Err(Error::ChaseWindowExceeded)
    );
}

fn render(n: &mut ForgeNode, start: i64, len: usize, block: usize) -> Vec<[f32; 2]> {
    let positions: Vec<_> = (start..start + len as i64).collect();
    let mut left = vec![0.; len];
    let mut right = left.clone();
    alloc_guard::assert_no_alloc(|| {
        for ((p, l), r) in positions
            .chunks(block)
            .zip(left.chunks_mut(block))
            .zip(right.chunks_mut(block))
        {
            n.render(p, l, r);
        }
    });
    left.into_iter().zip(right).map(|(l, r)| [l, r]).collect()
}

#[test]
fn exact_prefix_and_swap() {
    assert!(alloc_guard::is_installed());
    let full = render(&mut node(120.), 0, 34000, 64);
    assert!(full.iter().any(|[l, r]| (l - r).abs() > 0.001));
    assert!(full[32000..].iter().flatten().any(|v| v.abs() > 0.001));
    for size in [64, 256, 480, 512, 4096] {
        let mut old = node(120.);
        let mut new = node(120.);
        let prefix = render(&mut old, 0, 24000, size);
        assert!(prefix == full[..24000]);
        alloc_guard::assert_no_alloc(|| assert!(new.transfer_from(&mut old)));
        assert!(render(&mut new, 24000, 10000, size) == full[24000..]);
    }
    let live = render(&mut node(120.), 24000, 2048, 512);
    assert!(live != full[24000..26048]);
    assert!(live == render(&mut node(120.), 24000, 2048, 64));
    assert!(live.iter().flatten().any(|v| v.abs() > 0.001));
}

#[test]
fn tempo_changes_filter_and_audio() {
    let mut slow = node(120.);
    let mut fast = node(150.);
    let a = render(&mut slow, 0, 8000, 480);
    let b = render(&mut fast, 0, 8000, 512);
    assert!((slow.cutoff_hz(0) - fast.cutoff_hz(0)).abs() > 50.);
    assert!(a.iter().zip(b).any(|(x, y)| (x[0] - y[0]).abs() > 0.001));
}

#[test]
fn guarded_polyphony_wrap_and_invalid_sample_recovery() {
    use rizz_engine::forge_node::{Hooks, Stereo};
    struct Bad;
    impl Hooks for Bad {
        fn inserts(&mut self, frame: i64, mix: Stereo) -> Stereo {
            if frame == 3 {
                [f32::INFINITY, f32::NAN]
            } else {
                mix
            }
        }
    }
    let mut p = Patch::wobble();
    for osc in &mut p.oscillators {
        osc.unison = 16;
        osc.detune_cents = 100.;
    }
    let mut score = Vec::new();
    for lane in 0..32 {
        score.extend([note(lane, 0, 8), note(lane, 8, 16), note(lane, 16, 900000)]);
    }
    let mut n = ForgeNode::prepare(map(120.), p, &score).unwrap();
    let positions: Vec<_> = (767960..768000).chain(0..100).collect();
    let mut left = [0.; 140];
    let mut right = left;
    alloc_guard::assert_no_alloc(|| n.render_with(&positions, &mut left, &mut right, &mut Bad));
    assert_eq!(n.invalid_samples(), 2);
    assert!(
        left.iter()
            .chain(&right)
            .all(|v| v.is_finite() && v.abs() < 100.)
    );
    assert!(left[100..].iter().any(|v| v.abs() > 0.001));
}
