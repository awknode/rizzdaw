//! Standalone downstream adversarial probes for manifold-native at 937e0b0b.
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

fn receipts(ring: &Ring) -> Vec<(u64, Outcome)> {
    std::iter::from_fn(|| ring.pop_receipt())
        .map(|r| (r.sequence, r.outcome))
        .collect()
}

#[test]
fn two_acknowledged_cancellations_both_take_effect() {
    let ring = Ring::new(2);
    let a = ring.submit_single(41, 0, edit()).unwrap();
    let b = ring.submit_single(41, 0, edit()).unwrap();
    assert!(ring.cancel(a));
    assert!(ring.cancel(b));
    let mut out = Vec::with_capacity(2);
    ring.drain_for_block(41, 64, &mut out);
    assert!(out.is_empty(), "acknowledged cancellation staged: {out:?}");
    assert_eq!(
        receipts(&ring),
        [(a, Outcome::Cancelled), (b, Outcome::Cancelled)]
    );
}

#[test]
fn expired_timed_edit_cannot_slip_into_next_block() {
    let ring = Ring::new(1);
    let id = ring.submit_single(41, 63, edit()).unwrap();
    ring.set_retirement_stalled(true);
    let mut out = Vec::with_capacity(1);
    ring.drain_for_block(41, 64, &mut out);
    assert!(out.is_empty());
    ring.set_retirement_stalled(false);
    ring.drain_for_block(41, 64, &mut out);
    assert!(out.is_empty(), "expired edit would sound at frame 127");
    assert_eq!(receipts(&ring), [(id, Outcome::Rejected)]);
}

#[test]
fn untimed_boundary_edit_can_defer_once() {
    let ring = Ring::new(1);
    let id = ring.submit_single(41, 0, edit()).unwrap();
    ring.set_retirement_stalled(true);
    let mut out = Vec::with_capacity(1);
    ring.drain_for_block(41, 64, &mut out);
    assert!(out.is_empty());
    ring.set_retirement_stalled(false);
    ring.drain_for_block(41, 64, &mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].sequence, id);
    out.clear();
    ring.drain_for_block(41, 64, &mut out);
    assert!(out.is_empty());
}

#[test]
fn invalid_value_is_never_reported_committed() {
    let ring = Ring::new(1);
    let bad = ParameterEdit {
        value: f32::NAN,
        ..edit()
    };
    if let Ok(id) = ring.submit_single(41, 0, bad) {
        let mut out = Vec::with_capacity(1);
        ring.drain_for_block(41, 64, &mut out);
        assert!(
            !receipts(&ring).contains(&(id, Outcome::Applied)),
            "acknowledged before validation"
        );
    }
}

#[test]
fn busy_flood_does_not_lose_cancellation_receipt() {
    let ring = Ring::new(1);
    let id = ring.submit_single(41, 0, edit()).unwrap();
    for _ in 0..16 {
        assert!(ring.submit_single(41, 0, edit()).is_err());
    }
    assert!(ring.cancel(id));
    let mut out = Vec::with_capacity(1);
    ring.drain_for_block(41, 64, &mut out);
    let mut all = receipts(&ring);
    // Also allow a design that waits for receipt space before consuming.
    ring.drain_for_block(41, 64, &mut out);
    all.extend(receipts(&ring));
    assert!(out.is_empty());
    let mine: Vec<_> = all.into_iter().filter(|r| r.0 == id).collect();
    assert_eq!(mine, [(id, Outcome::Cancelled)]);
}
