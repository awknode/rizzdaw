use super::model::{Abort, Model, Phase, Ticket, ready_sets};
use crate::{NodeKind, PlanNode};
use rizz_core::TrackId;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn graph() -> Vec<PlanNode> {
    // Track 3 can start before 2. Master also advances hidden PDC lines.
    [vec![], vec![], vec![0, 1], vec![], vec![2], vec![3]]
        .into_iter()
        .enumerate()
        .map(|(i, deps)| PlanNode {
            kind: if i == 5 {
                NodeKind::Master
            } else {
                NodeKind::Track(TrackId::new())
            },
            deps,
        })
        .collect()
}

#[test]
fn levels_keep_compiled_ties_and_final_barrier() {
    let mut nodes = graph();
    assert_eq!(
        ready_sets(&nodes).unwrap(),
        [vec![0, 1, 3], vec![2], vec![4], vec![5]]
    );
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
            Ticket {
                generation: job.generation - 1,
                ..job
            },
            Ticket { plan: 6, ..job },
            Ticket { block: 3, ..job },
            Ticket { segment: 2, ..job },
        ]
        .into_iter()
        .chain(stale)
        {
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

struct Probe {
    id: usize,
    calls: usize,
    drops: Arc<AtomicUsize>,
}

impl Drop for Probe {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn two_lane_interleavings_preserve_every_owner_and_publish_only_whole_segments() {
    assert!(crate::alloc_guard::is_installed());
    // All C(6,3) merges of two ordered triples (start, finish, reclaim)
    // and all seven positions for a single interruption, plus no fault.
    let mut cases = 0;
    for mask in (0u32..64).filter(|m| m.count_ones() == 3) {
        for fault in [
            Abort::Cancel,
            Abort::Deadline,
            Abort::Reset,
            Abort::Shutdown,
        ] {
            for cut in 0..=7 {
                let drops = [Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0))];
                let mut m = Model::new(
                    1,
                    std::array::from_fn::<_, 2, _>(|id| Probe {
                        id,
                        calls: 0,
                        drops: drops[id].clone(),
                    }),
                );
                crate::alloc_guard::assert_no_alloc(|| {
                    assert!(m.begin(1, 0));
                    let jobs = [m.assign(0).unwrap(), m.assign(1).unwrap()];
                    let mut steps = [0; 2];
                    let mut expected = [0; 2];
                    for step in 0..=6 {
                        if step == cut {
                            m.abort(fault);
                        }
                        if step == 6 {
                            break;
                        }
                        assert!(!m.publish());
                        assert!(!m.install(2, false));
                        assert!(!m.recover_serial(|_| panic!("outstanding")));
                        let i = ((mask >> step) & 1) as usize;
                        let job = jobs[i];
                        assert!(m.assign(i).is_none());
                        assert!(m.home(i).is_none());
                        match steps[i] {
                            0 => {
                                expected[i] = usize::from(step < cut);
                                assert!(m.start(job, |s| s.calls += 1));
                                assert!(!m.start(job, |_| panic!("duplicate render")));
                            }
                            1 => {
                                assert!(m.finish(job));
                                assert!(!m.finish(job));
                            }
                            _ => {
                                assert!(m.reclaim(job));
                                assert!(!m.reclaim(job));
                                assert!(m.assign(i).is_none());
                            }
                        }
                        steps[i] += 1;
                    }
                    assert!(m.drained());
                    assert_eq!(m.publish(), cut == 7);
                    assert!(!m.publish());
                    for (i, calls) in expected.into_iter().enumerate() {
                        let p = m.home(i).unwrap();
                        assert_eq!((p.id, p.calls), (i, calls));
                        assert_eq!(p.drops.load(Ordering::Relaxed), 0);
                    }
                });
                drop(m);
                assert_eq!(drops.map(|d| d.load(Ordering::Relaxed)), [1, 1]);
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 640);
}

#[test]
fn timeout_is_sticky_and_control_can_still_collect_a_late_return() {
    let mut m = Model::new(1, [0u32, 0]);
    assert!(m.begin(1, 0));
    let job = m.assign(1).unwrap();
    assert!(m.start(job, |s| *s += 1));
    m.abort(Abort::Deadline);
    assert!(m.assign(0).is_none());
    m.boundary();
    assert!(!m.quarantined());
    m.abort(Abort::Reset);
    m.boundary();
    assert!(m.quarantined());
    for plan in 2..100 {
        m.boundary();
        assert!(!m.install(plan, false));
        assert!(!m.drained());
    }
    assert!(m.finish(job));
    assert!(m.reclaim(job));
    assert!(m.drained());
    assert!(!m.recover_serial(|_| panic!("quarantined")));
    assert!(!m.install(100, false));
    assert!(!m.publish());
}

#[test]
fn compatible_swap_keeps_state_and_invalidates_old_work() {
    let mut m = Model::new(1, [Box::new(10u32)]);
    let mut previous = None;
    for block in 1..=32 {
        assert!(m.begin(block, 0));
        let job = m.assign(0).unwrap();
        assert_eq!(job.plan, block);
        if let Some(old) = previous {
            assert!(!m.start(old, |_| panic!("stale")));
        }
        assert!(m.start(job, |s| **s += 1));
        if let Some(old) = previous {
            assert!(!m.finish(old));
        }
        assert!(m.finish(job));
        if let Some(old) = previous {
            assert!(!m.reclaim(old));
        }
        assert!(m.reclaim(job));
        assert!(m.publish());
        assert!(!m.install(block + 1, true));
        assert!(m.install(block + 1, false));
        previous = Some(job);
    }
    assert_eq!(**m.home(0).unwrap(), 42);
}

#[test]
fn compiled_edges_cover_actual_reads_including_solo_and_sidechain() {
    use crate::mix::{Patch, Role};
    use crate::{DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, compile};
    use rizz_core::document::{ProjectMeta, Rgb};
    use rizz_core::{Document, ProjectId, Track};

    let track = || Track::new(TrackId::new(), "strip", Rgb::new(1, 2, 3));
    let group = Patch {
        role: Role::Group,
        ..Patch::default()
    }
    .apply(&track())
    .unwrap();
    let echo = Patch {
        role: Role::Echo,
        ..Patch::default()
    }
    .apply(&track())
    .unwrap();
    let key = track();
    let src = Patch {
        output: Some(group.id()),
        send: Some(echo.id()),
        send_db: 0.,
        duck_from: Some(key.id()),
        ..Patch::default()
    }
    .apply(&track())
    .unwrap();
    let dry = Patch {
        send: Some(echo.id()),
        send_db: 0.,
        ..Patch::default()
    }
    .apply(&track())
    .unwrap();
    let media = MediaCacheProvider::from(rizz_media::MediaCache::new());
    for frames in [64, 256, 480, 512, 4096] {
        for solo in [false, true] {
            let doc = Document::new(ProjectMeta::new(
                ProjectId::new(),
                "I2",
                "2026-12-14T00:00:00Z",
                "1",
            ))
            .with_tracks(
                [
                    group.clone(),
                    echo.clone().with_solo(solo),
                    src.clone(),
                    key.clone(),
                    dry.clone(),
                ]
                .into_iter()
                .map(Arc::new)
                .collect(),
            );
            let config = EngineConfig {
                max_block: frames,
                ..EngineConfig::default()
            };
            let plan = compile(&doc, &media, &DspProcessorFactory, &NoPlugins, config).unwrap();
            assert_eq!(
                plan.track_ids().collect::<Vec<_>>(),
                [key.id(), src.id(), group.id(), dry.id(), echo.id()]
            );
            let nodes = plan.nodes();
            assert_eq!(
                ready_sets(nodes).unwrap(),
                [vec![0, 3], vec![1], vec![2, 4], vec![5]]
            );
            assert_eq!(nodes[5].deps, [0, 2, 3, 4]);
            assert!(plan.claim());
            assert!(!plan.claim());
            // SAFETY: fresh local plan claimed successfully above. Only this
            // test has access and this is its sole runtime borrow.
            let rt = unsafe { plan.rt_mut() };
            assert_eq!(rt.tracks[1].side.as_ref().unwrap().source, 0);
            assert_eq!(rt.tracks[2].inputs.len(), usize::from(!solo));
            assert_eq!(
                rt.tracks[4]
                    .inputs
                    .iter()
                    .map(|input| input.source)
                    .collect::<Vec<_>>(),
                [1, 3]
            );
            assert_eq!(plan.tracks[3].to_master, !solo);
            for (i, t) in rt.tracks.iter().enumerate() {
                for input in t.inputs.iter().chain(&t.side) {
                    assert!(input.source < i && nodes[i].deps.contains(&input.source));
                }
                if plan.tracks[i].to_master {
                    assert!(nodes[5].deps.contains(&i));
                }
            }
        }
    }
}
