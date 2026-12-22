//! Standalone downstream adversarial probes for manifold-native at 7ced6ea1.
//! Each failure names a violated requirement. No extension or DSP code is loaded.
use manifold_native::parameter_transactions::{
    ParameterEdit, ParameterTransactionRing as Ring, TransactionOutcome as Outcome,
};

fn edit() -> ParameterEdit {
    ParameterEdit {
        node: 1,
        param_id: 0,
        value: 0.5,
    }
}

fn receipts(ring: &mut Ring) -> Vec<(u64, Outcome)> {
    std::iter::from_fn(|| ring.pop_receipt())
        .map(|r| (r.sequence, r.outcome))
        .collect()
}

#[test]
fn two_acknowledged_cancellations_both_take_effect() {
    let mut ring = Ring::new(2);
    let a = ring.submit_single(41, 0, edit()).unwrap();
    let b = ring.submit_single(41, 0, edit()).unwrap();
    assert!(ring.cancel(a));
    assert!(ring.cancel(b));
    let mut out = Vec::with_capacity(2);
    ring.drain_for_block(41, 64, &mut out);
    assert!(out.is_empty(), "acknowledged cancellation staged: {out:?}");
    assert_eq!(
        receipts(&mut ring),
        [(a, Outcome::Cancelled), (b, Outcome::Cancelled)]
    );
}

#[test]
fn expired_timed_edit_cannot_slip_into_next_block() {
    let mut ring = Ring::new(1);
    let id = ring.submit_single(41, 63, edit()).unwrap();
    ring.set_retirement_stalled(true);
    let mut out = Vec::with_capacity(1);
    ring.drain_for_block(41, 64, &mut out);
    assert!(out.is_empty());
    ring.set_retirement_stalled(false);
    ring.drain_for_block(41, 64, &mut out);
    assert!(out.is_empty(), "expired edit would sound at frame 127");
    assert_eq!(receipts(&mut ring), [(id, Outcome::Rejected)]);
}

#[test]
fn untimed_boundary_edit_can_defer_once() {
    let mut ring = Ring::new(1);
    let id = ring.submit_single(41, 0, edit()).unwrap();
    ring.set_retirement_stalled(true);
    let mut out = Vec::with_capacity(1);
    ring.drain_for_block(41, 64, &mut out);
    assert!(out.is_empty());
    ring.set_retirement_stalled(false);
    ring.drain_for_block(41, 64, &mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].sequence, id);
    assert!(ring.pop_receipt().is_none());
    assert!(ring.record_commit_outcome(id, Outcome::Applied));
    assert_eq!(receipts(&mut ring), [(id, Outcome::Applied)]);
    out.clear();
    ring.drain_for_block(41, 64, &mut out);
    assert!(out.is_empty());
}

#[test]
fn invalid_value_is_never_reported_committed() {
    let mut ring = Ring::new(1);
    let bad = ParameterEdit {
        value: f32::NAN,
        ..edit()
    };
    if let Ok(id) = ring.submit_single(41, 0, bad) {
        let mut out = Vec::with_capacity(1);
        ring.drain_for_block(41, 64, &mut out);
        assert!(out.is_empty());
        assert_eq!(receipts(&mut ring), [(id, Outcome::Invalid)]);
        assert!(!ring.cancel(id));
    }
}

#[test]
fn busy_flood_does_not_lose_cancellation_receipt() {
    let mut ring = Ring::new(1);
    let id = ring.submit_single(41, 0, edit()).unwrap();
    for _ in 0..16 {
        assert!(ring.submit_single(41, 0, edit()).is_err());
    }
    assert!(ring.cancel(id));
    let mut out = Vec::with_capacity(1);
    ring.drain_for_block(41, 64, &mut out);
    let mut all = receipts(&mut ring);
    // Also allow a design that waits for receipt space before consuming.
    ring.drain_for_block(41, 64, &mut out);
    all.extend(receipts(&mut ring));
    assert!(out.is_empty());
    let mine: Vec<_> = all.into_iter().filter(|r| r.0 == id).collect();
    assert_eq!(mine, [(id, Outcome::Cancelled)]);
}

#[test]
fn paused_reader_reserves_commit_and_expires_hidden_timed_edit() {
    let (mut control, mut audio) = Ring::new(2).split();
    let mut out = Vec::with_capacity(2);
    // Fill 15/16 receipts with genuine rejections, leaving a single credit.
    let mut expected = Vec::new();
    for _ in 0..15 {
        let id = control.submit_single(41, 64, edit()).unwrap();
        audio.drain_for_block(41, 64, &mut out);
        assert!(out.is_empty());
        expected.push((id, Outcome::Invalid));
    }
    let a = control.submit_single(41, 0, edit()).unwrap();
    let b = control.submit_single(41, 63, edit()).unwrap();
    audio.drain_for_block(41, 64, &mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].sequence, a);
    assert!(!control.cancel(a));
    assert_eq!(audio.pending_staged_receipts(), 1);
    assert!(audio.record_commit_outcome(a, Outcome::Applied));
    expected.push((a, Outcome::Applied));
    out.clear();
    audio.drain_for_block(41, 64, &mut out);
    assert!(out.is_empty());
    for (id, status) in expected {
        let receipt = control.pop_receipt().unwrap();
        assert_eq!((receipt.sequence, receipt.outcome), (id, status));
    }
    assert!(control.pop_receipt().is_none());
    audio.drain_for_block(41, 64, &mut out);
    assert!(out.is_empty());
    let receipt = control.pop_receipt().unwrap();
    assert_eq!((receipt.sequence, receipt.outcome), (b, Outcome::Rejected));
    assert!(!control.cancel(b));
    assert_eq!(audio.pending_staged_receipts(), 0);
    assert!(control.pop_receipt().is_none());
}

#[test]
fn timed_behind_stalled_boundary_never_stages_late() {
    let mut ring = Ring::new(2);
    let a = ring.submit_single(41, 0, edit()).unwrap();
    let b = ring.submit_single(41, 63, edit()).unwrap();
    let mut out = Vec::with_capacity(2);
    ring.set_retirement_stalled(true);
    ring.drain_for_block(41, 64, &mut out);
    assert!(out.is_empty());
    ring.set_retirement_stalled(false);
    ring.drain_for_block(41, 64, &mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].sequence, a);
    assert_eq!(receipts(&mut ring), [(b, Outcome::Rejected)]);
    assert!(ring.record_commit_outcome(a, Outcome::Applied));
    assert_eq!(receipts(&mut ring), [(a, Outcome::Applied)]);
}

#[test]
fn explicit_sequence_must_not_alias_an_unrelated_cancellation() {
    let mut ring = Ring::new(1);
    let high = (1_u64 << 62) + 1;
    // A synchronous range rejection is valid. If accepted, only the actual
    // submitted ID may cancel this edit. Exercise both debug and release.
    if ring.submit_with_sequence(41, high, 0, &[edit()]).is_ok() {
        assert!(!ring.cancel(1), "unknown ID cancelled a different edit");
        assert!(ring.cancel(high));
    }
}

#[test]
fn mixed_explicit_and_automatic_ids_must_remain_distinct() {
    let mut ring = Ring::new(2);
    ring.submit_with_sequence(41, 1, 0, &[edit()]).unwrap();
    if let Ok(id) = ring.submit_single(41, 0, edit()) {
        assert_ne!(id, 1, "two live transactions have the same receipt ID");
    }
}
