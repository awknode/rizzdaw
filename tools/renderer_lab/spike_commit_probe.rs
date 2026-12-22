//! Copy into experimental/manifold-spike/tests/ on a scratch copy of 128ac813.
//! Exercise the real backend callback, with no receipt rewriting by the driver.
use manifold_core::graph::CompileLimits;
use manifold_native::parameter_transactions::{ParameterEdit, TransactionOutcome};
use rizz_core::{Document, MediaRef, ProjectId, ProjectMeta, Rgb, Track, TrackId};
use rizz_engine::alloc_guard::{CountingAllocator, assert_no_alloc};
use rizz_engine::{MediaBuffer, MediaProvider};
use rizz_manifold_spike::compiler::{ManifoldDawBackend, SpikeOverrides};
use rizz_manifold_spike::nodes::TRACK_PARAM_VOLUME_DB;
use std::sync::Arc;

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator;

struct Empty;
impl MediaProvider for Empty {
    fn decoded(&self, _: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
        None
    }
}

fn probe(count: usize, invalid_last: bool) {
    let tid = TrackId::from_u128(2);
    let doc = Document::new(ProjectMeta::new(
        ProjectId::from_u128(1),
        "transaction",
        "2026-12-22T00:00:00Z",
        "0.9.2",
    ))
    .with_tracks(vec![Arc::new(Track::new(tid, "strip", Rgb::new(1, 2, 3)))]);
    let mut backend = ManifoldDawBackend::compile(
        &doc,
        &Empty,
        48000,
        64,
        41,
        CompileLimits::default(),
        &SpikeOverrides::default(),
        vec![],
    )
    .unwrap();
    let node = backend.session.track_strip_nodes[&tid];
    let param_id = TRACK_PARAM_VOLUME_DB;
    let before = backend
        .session
        .plan
        .parameter_target(node, param_id)
        .unwrap();
    let mut edits = vec![
        ParameterEdit {
            node,
            param_id,
            value: -12.
        };
        count
    ];
    edits[count - 1].value = -6.;
    if invalid_last {
        edits[count - 1].param_id = u32::MAX;
    }
    let seq = backend.transactions.submit_batch(41, 63, &edits).unwrap();
    let mut left = [0.; 64];
    let mut right = [0.; 64];
    assert_no_alloc(|| backend.process_block(&mut left, &mut right));
    let value = backend
        .session
        .plan
        .parameter_target(node, param_id)
        .unwrap();
    let receipt = backend
        .transactions
        .pop_receipt()
        .expect("missing terminal receipt");
    assert_eq!(receipt.sequence, seq);
    assert!(backend.transactions.pop_receipt().is_none());
    match receipt.outcome {
        TransactionOutcome::Applied => {
            assert!(
                !invalid_last,
                "invalid last edit reported Applied; base {before} -> {value}"
            );
            assert_eq!(value, -6., "lost last edit of {count}");
        }
        TransactionOutcome::Invalid | TransactionOutcome::Rejected if invalid_last => {
            assert_eq!(value, before)
        }
        TransactionOutcome::Capacity if count > 64 => assert_eq!(value, before),
        other => panic!("unexpected terminal outcome {other:?}"),
    }
}

#[test]
fn valid_64() {
    probe(64, false);
}
#[test]
fn valid_65() {
    probe(65, false);
}
#[test]
fn invalid_64() {
    probe(64, true);
}
#[test]
fn invalid_65() {
    probe(65, true);
}
#[test]
fn valid_512() {
    probe(512, false);
}
#[test]
fn over_staging_limit() {
    probe(513, false);
}
