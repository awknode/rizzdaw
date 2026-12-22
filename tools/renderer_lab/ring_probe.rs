//! Downstream black-box integration tests for manifold-native, first pin c5202220.
use manifold_native::parameter_transactions::{ParameterEdit, ParameterTransactionRing};

fn check(len: usize, free: usize, offset: u32, frames: usize) {
    let ring = ParameterTransactionRing::new(1);
    let edits: Vec<_> = (0..len)
        .map(|i| ParameterEdit {
            node: 1,
            param_id: i as u32,
            value: 0.25,
        })
        .collect();
    let mut out = Vec::with_capacity(free);
    assert_eq!(out.capacity(), free);
    let seq = ring.submit_batch(41, offset, &edits).unwrap();
    let summary = ring.drain_for_block(41, frames, &mut out);
    let fits = len <= free && (offset as usize) < frames;
    assert_eq!(
        out.len(),
        if fits { len } else { 0 },
        "partial, clamped or stalled: {summary:?}"
    );
    assert_eq!(summary.applied_transactions, usize::from(fits));
    for (i, item) in out.iter().enumerate() {
        assert_eq!(item.sequence, seq);
        assert_eq!(item.edit_index, i as u32);
        assert_eq!(item.edit, edits[i]);
        assert_eq!(item.sample_offset, offset);
    }
    assert_eq!(out.capacity(), free);
    ring.reclaim_retired();
}

#[test]
fn single_in_last_slot() {
    check(1, 1, 63, 64);
}
#[test]
fn heap_one_short() {
    check(17, 16, 63, 64);
}
#[test]
fn scene_one_short() {
    check(600, 599, 0, 64);
}
#[test]
fn exact_fit() {
    check(600, 600, 63, 64);
}
#[test]
fn end_exclusive() {
    check(2, 16, 64, 64);
}
#[test]
fn no_timed_edit_in_empty_block() {
    check(2, 16, 1, 0);
}
