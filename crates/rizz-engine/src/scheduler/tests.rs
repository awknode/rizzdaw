use super::model::{Abort, Model, Phase, Ticket, ready_sets};
use crate::{NodeKind, PlanNode};
use rizz_core::TrackId;

fn graph() -> Vec<PlanNode> {
    // Track 3 can start before 2. Master also advances hidden PDC lines.
    [vec![], vec![], vec![0, 1], vec![], vec![2], vec![3]]
        .into_iter()
        .enumerate()
        .map(|(i, deps)| PlanNode {
            kind: if i == 5 { NodeKind::Master } else { NodeKind::Track(TrackId::new()) },
            deps,
        })
        .collect()
}

#[test]
fn levels_keep_compiled_ties_and_final_barrier() {
    let mut nodes = graph();
    assert_eq!(ready_sets(&nodes).unwrap(), [vec![0, 1, 3], vec![2], vec![4], vec![5]]);
    for invalid in [2, 3, usize::MAX] {
        nodes[2].deps = vec![invalid];
        assert!(ready_sets(&nodes).is_none());
    }
    assert!(ready_sets(&nodes[..2]).is_none());
    assert!(ready_sets(&[]).is_none());
}

#[test]
fn full_queues_do_not_transfer_or_render_twice() {
    let mut m = Model::new(7, [0u32]);
    assert!(m.begin(4, 1));
    m.fill_request(0);
    assert_eq!(m.assign(0), None);
    assert_eq!(m.home(0), Some(&0));
    m.clear_request(0);
    let job = m.assign(0).unwrap();
    assert!(m.start(job, |s| *s += 1));
    m.fill_reply(0);
    assert!(!m.finish(job));
    assert_eq!(m.phase(0), Phase::Processing);
    assert!(!m.start(job, |s| *s += 1));
    assert!(!m.reclaim(job));
    m.clear_reply(0);
    assert!(m.finish(job));
    assert!(m.reclaim(job));
    assert!(!m.reclaim(job));
    assert_eq!(m.home(0), Some(&1));
    assert!(m.publish());
    assert!(!m.publish());
    assert!(!m.begin(4, 1));
}

#[test]
fn every_identity_component_matters_even_after_slot_reuse() {
    let mut m = Model::new(7, [0u32]);
    let mut stale = None;
    for (block, segment) in [(4, 0), (4, 1), (5, 0)] {
        assert!(m.begin(block, segment));
        let job = m.assign(0).unwrap();
        assert!(m.start(job, |s| *s += 1));
        assert!(m.finish(job));
        for wrong in [
            Ticket { slot: 1, ..job },
            Ticket { generation: job.generation - 1, ..job },
            Ticket { plan: 6, ..job },
            Ticket { block: 3, ..job },
            Ticket { segment: 2, ..job },
        ].into_iter().chain(stale) {
            assert!(!m.reclaim(wrong));
            assert!(!m.publish());
        }
        assert!(m.reclaim(job));
        assert!(m.publish());
        stale = Some(job);
    }
    assert_eq!(m.home(0), Some(&3));
}

#[test]
fn miss_defers_rapid_edits_even_when_reply_is_already_queued() {
    let mut m = Model::new(7, [0u32]);
    assert!(m.begin(4, 1));
    let job = m.assign(0).unwrap();
    assert!(m.start(job, |s| *s += 1));
    m.abort(Abort::Deadline);
    assert!(!m.install(8, false));
    assert!(m.finish(job));
    assert!(!m.install(9, false));
    assert!(!m.begin(5, 0));
    assert!(m.reclaim(job));
    assert!(!m.publish());
    assert!(!m.install(10, true)); // occupied retirement holding slot
    assert!(!m.install(11, false)); // must reset discontinuous DSP first
    assert!(m.recover_serial(|s| *s = 0));
    assert!(!m.install(11, true));
    assert!(m.install(12, false));
    assert!(!m.begin(5, 0)); // stays serial
    assert_eq!(m.home(0), Some(&0));
}
