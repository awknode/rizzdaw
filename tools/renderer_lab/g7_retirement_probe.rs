//! Downstream black-box tests; copy into manifold-native/tests/ in scratch only.
use manifold_native::resource_budget::{
    ResourceBudgetError, ResourceCategory, ResourceCharge, ResourceLedger, ResourceLimits,
};

fn charge(bytes: usize) -> ResourceCharge {
    ResourceCharge {
        graph_buffer_bytes: bytes,
        ..ResourceCharge::default()
    }
}

fn pair(aggregate: ResourceLimits) -> ResourceLedger {
    let mut ledger = ResourceLedger::new(ResourceLimits::with_total_bytes(256), aggregate);
    ledger.admit(1, charge(40)).unwrap();
    ledger.admit(2, charge(40)).unwrap();
    ledger
}

fn compete(
    first: u64,
    limits: ResourceLimits,
    category: ResourceCategory,
    requested: usize,
    limit: usize,
) {
    let second = 3 - first;
    let mut ledger = pair(limits);
    ledger.stage_replacement(first, charge(20)).unwrap();
    let before = ledger.current_aggregate().unwrap();
    let reserved = ledger.current_reserved_post_swap_aggregate().unwrap();
    assert_eq!(before, charge(100));
    assert_eq!(
        reserved,
        ResourceCharge {
            retained_generations: 1,
            retained_generations_bytes: 40,
            ..charge(60)
        }
    );
    assert_eq!(
        ledger.stage_replacement(second, charge(20)),
        Err(ResourceBudgetError::AggregateLimitExceeded {
            instance_id: second,
            category,
            requested,
            limit
        })
    );
    assert_eq!(
        ledger.current_reserved_post_swap_aggregate().unwrap(),
        reserved
    );
    assert_eq!(ledger.current_aggregate().unwrap(), before);
    assert!(
        ledger.commit_swap(second).is_err(),
        "rejection left a candidate"
    );
    ledger.abort_replacement(first).unwrap();
    assert_eq!(
        ledger.current_reserved_post_swap_aggregate().unwrap(),
        charge(80)
    );
    ledger.stage_replacement(second, charge(20)).unwrap();
    let after = ledger.commit_swap(second).unwrap();
    assert_eq!(
        (after.retained_generations, after.retained_generations_bytes),
        (1, 40)
    );
    assert_eq!(after.checked_total_bytes().unwrap(), 100);
    assert!(ledger.stage_replacement(first, charge(20)).is_err());
    assert!(ledger.release(second).is_err());
    assert_eq!(ledger.current_aggregate().unwrap(), after);
    ledger.reclaim_retired(second).unwrap();
    ledger.stage_replacement(first, charge(20)).unwrap();
    ledger.commit_swap(first).unwrap();
    ledger.reclaim_retired(first).unwrap();
    assert_eq!(ledger.current_aggregate().unwrap(), charge(40));
}

#[test]
fn count_credit_reserved_before_publication() {
    compete(
        1,
        ResourceLimits::with_total_bytes(512).max_retained_generations(1),
        ResourceCategory::RetainedGenerations,
        2,
        1,
    );
}

#[test]
fn byte_credit_reserved_in_reverse_order() {
    compete(
        2,
        ResourceLimits::with_total_bytes(512).max_retained_generations_bytes(79),
        ResourceCategory::RetainedGenerationsBytes,
        80,
        79,
    );
}

#[test]
fn exact_fit_two_devices_both_commit_orders() {
    for first in [1, 2] {
        let mut ledger = pair(
            ResourceLimits::with_total_bytes(120)
                .max_retained_generations(2)
                .max_retained_generations_bytes(80),
        );
        for id in [1, 2] {
            ledger.stage_replacement(id, charge(20)).unwrap();
            assert!(ledger.release(id).is_err());
        }
        ledger.commit_swap(first).unwrap();
        let peak = ledger.commit_swap(3 - first).unwrap();
        assert_eq!(
            (peak.retained_generations, peak.retained_generations_bytes),
            (2, 80)
        );
        assert_eq!(peak.checked_total_bytes().unwrap(), 120);
        for id in [3 - first, first] {
            ledger.reclaim_retired(id).unwrap();
            ledger.release(id).unwrap();
        }
        assert_eq!(
            ledger.current_aggregate().unwrap(),
            ResourceCharge::default()
        );
        assert_eq!(ledger.high_water().peak_total_bytes, 120);
    }
}

#[test]
fn closing_while_staged_preserves_original_until_abort() {
    let mut ledger = pair(ResourceLimits::with_total_bytes(120));
    let before = ledger.current_aggregate().unwrap();
    ledger.stage_replacement(1, charge(40)).unwrap();
    assert!(ledger.release(1).is_err());
    assert_eq!(ledger.active_instance_count(), 2);
    assert!(ledger.stage_replacement(2, charge(1)).is_err());
    assert_eq!(ledger.abort_replacement(1).unwrap(), before);
    assert!(ledger.commit_swap(1).is_err());
    assert_eq!(ledger.release(1).unwrap(), charge(40));
}
