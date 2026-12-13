//! T-32 RT1/RT2: newest-only installation, processor ownership and recovery.

mod common;

use std::sync::Arc;

use common::*;
use rizz_core::engine_api::{EngineCommandSink, SinkError, TransportCmd};
use rizz_core::{BuiltinKind, TempoBpm, Ticks};
use rizz_engine::{Engine, NoPlugins, recompile};

fn frame(e: &mut Engine) -> f32 {
    let mut l = [0.];
    assert_no_alloc(|| e.process_block(&mut [&mut l, &mut [0.]], 1));
    l[0]
}

#[test]
fn remove_and_undo_in_one_block_preserves_the_audible_release() {
    let mut p = Proj::new();
    let m = p.mono(impulse(25));
    let d = builtin(BuiltinKind::Filter);
    let f = TestFactory::default().with(d.id(), || Box::new(OnePoleProc::new(1.)));
    let t = hard_left(track(vec![clip(m, 0, 1)]));
    p.add_track(t.clone().with_devices(vec![Arc::new(d)]));
    let (reference, _) = render(p.compile_with(&f, 1), 1, 128);
    assert!(reference[1] > 0.);

    let first = p.compile_with(&f, 1);
    let removed = p.doc.clone().with_tracks(vec![Arc::new(t)]);
    let mid = recompile(&removed, &p.media, &f, &NoPlugins, cfg(1), &first).unwrap();
    let last = recompile(&p.doc, &p.media, &f, &NoPlugins, cfg(1), &mid).unwrap();
    let parts = Engine::create(cfg(1)).unwrap();
    let (mut e, mut h, mut retired) = (parts.engine, parts.handle, parts.retired);
    e.start_without_fade();
    h.submit_plan(Arc::new(first)).unwrap();
    assert_eq!(frame(&mut e), reference[0]);
    h.submit_plan(Arc::new(mid)).unwrap();
    h.submit_plan(Arc::new(last)).unwrap();
    for &expected in &reference[1..] {
        assert_eq!(frame(&mut e), expected);
    }
    assert_eq!(retired.drain(), 2);
    assert!(!e.is_faulted());
}

#[test]
fn skipped_add_supplies_processor_through_edits_and_retirement_backpressure() {
    let mut c = cfg(1);
    c.retire_queue_capacity = 1;
    let parts = Engine::create(c).unwrap();
    let (mut e, mut h, mut retired) = (parts.engine, parts.handle, parts.retired);
    let mut p = Proj::new();
    let m = p.mono(dc(0.5, 25));
    let t = hard_left(track(vec![clip(m, 0, 1)]));
    p.add_track(t.clone());
    let d = builtin(BuiltinKind::GainPan);
    let f = TestFactory::default().with(d.id(), || Box::new(AffineProc { mul: 0.5, add: 0. }));
    let mut prev = Arc::new(p.compile_with(&f, 1));
    let initial = prev.generation();
    h.submit_plan(prev.clone()).unwrap();
    e.start_without_fade();
    assert_eq!(frame(&mut e), 0.5);

    p.replace_track(t.with_devices(vec![Arc::new(d)]));
    let mut ids = Vec::new();
    for i in 1..=4 {
        prev = Arc::new(recompile(&p.doc, &p.media, &f, &NoPlugins, c, &prev).unwrap());
        ids.push(prev.generation());
        h.submit_plan(prev.clone()).unwrap();
        if i >= 3 {
            // P1 fills the queue; P2 goes to holding. P3 stays staged,
            // keeping P1's processor. Even a new P4 cannot replace P0 yet.
            assert_eq!(frame(&mut e), 0.5);
            assert!(e.has_held_plan());
            assert_eq!(e.active_plan().unwrap().generation(), initial);
        }
    }
    drop(prev);
    assert_eq!(f.created.get(), 1);
    assert_eq!(retired.pop().unwrap().generation(), ids[0]);
    assert_eq!(frame(&mut e), 0.5); // P2 to queue, P3 to holding
    assert_eq!(retired.pop().unwrap().generation(), ids[1]);
    assert_eq!(frame(&mut e), 0.25); // P3 to queue, P4 installed, P0 to holding
    assert_eq!(e.active_plan().unwrap().generation(), ids[3]);
    assert_eq!(retired.pop().unwrap().generation(), ids[2]);
    assert_eq!(frame(&mut e), 0.25);
    assert_eq!(retired.pop().unwrap().generation(), initial);
    assert!(!e.has_held_plan());
    assert_eq!(h.status().snapshot().missed_plan_count, 3);
}

#[test]
fn pending_seek_uses_only_the_winning_tempo_and_duplicate_claims_retire() {
    let parts = Engine::create(cfg(1)).unwrap();
    let (mut e, mut h, mut retired) = (parts.engine, parts.handle, parts.retired);
    h.transport(TransportCmd::Seek(Ticks::BEAT)).unwrap();
    h.transport(TransportCmd::Play).unwrap();
    frame(&mut e);
    let mut p = Proj::new();
    h.submit_plan(Arc::new(p.compile(1))).unwrap();
    p.doc = p.doc.with_tempo(TempoBpm::new(60.).unwrap());
    let winner = Arc::new(p.compile(1));
    h.submit_plan(winner.clone()).unwrap();
    h.submit_plan(winner.clone()).unwrap();
    frame(&mut e);
    assert_eq!(e.position_samples(), 48_001);
    assert_eq!(retired.drain(), 2);
    let mut other = Engine::create(cfg(1)).unwrap();
    other.handle.submit_plan(winner).unwrap();
    frame(&mut other.engine);
    assert!(other.engine.active_plan().is_none());
    assert_eq!(other.retired.drain(), 1);
    frame(&mut e);
    assert_eq!(e.position_samples(), 48_002);
}

#[test]
fn skipped_draft_does_not_invert_the_audible_graph() {
    use rizz_core::{Db, ParamValues};
    use rizz_engine::{DspProcessorFactory, compile};
    let mut c = cfg(1);
    c.retire_queue_capacity = 1;
    let parts = Engine::create(c).unwrap();
    let (mut e, mut h, mut retired) = (parts.engine, parts.handle, parts.retired);
    let mut p = Proj::new();
    let m = p.mono(dc(0.5, 25));
    let t = hard_left(track(vec![clip(m, 0, 1)]));
    let d = builtin(BuiltinKind::GainPan);
    p.add_track(t.clone().with_devices(vec![Arc::new(d.clone())]));
    let mut prev =
        Arc::new(compile(&p.doc, &p.media, &DspProcessorFactory, &NoPlugins, c).unwrap());
    h.submit_plan(prev.clone()).unwrap();
    e.start_without_fade();
    let expected = frame(&mut e);
    assert!(expected > 0.);
    let inverted = d.with_params(ParamValues::new().with("phase_invert_l", 1.));
    let changed = t
        .clone()
        .with_devices(vec![Arc::new(inverted)])
        .with_pan(0.)
        .unwrap();
    let master = p
        .doc
        .master()
        .as_ref()
        .clone()
        .with_volume_db(Db::new(-6.).unwrap())
        .unwrap();
    let draft = p
        .doc
        .clone()
        .with_tracks(vec![Arc::new(changed)])
        .with_master(Arc::new(master));
    let removed = p.doc.clone().with_tracks(vec![Arc::new(t)]);
    for doc in [&draft, &removed, &p.doc] {
        prev =
            Arc::new(recompile(doc, &p.media, &DspProcessorFactory, &NoPlugins, c, &prev).unwrap());
        h.submit_plan(prev.clone()).unwrap();
    }
    assert_eq!(frame(&mut e), expected, "P0 must remain audible unchanged");
    assert!(e.has_held_plan());
    assert_eq!(retired.drain(), 1);
    assert_eq!(frame(&mut e), expected);
    assert_eq!(e.active_plan().unwrap().generation(), prev.generation());
}

#[test]
fn seek_and_play_wait_for_staged_tempo_under_pressure() {
    for (play, cancel) in [(false, false), (true, false), (true, true)] {
        let mut c = cfg(1);
        c.retire_queue_capacity = 1;
        let parts = Engine::create(c).unwrap();
        let (mut e, mut h, mut retired) = (parts.engine, parts.handle, parts.retired);
        let mut p = Proj::new();
        let m = p.mono(impulse(48_000));
        p.add_track(hard_left(track(vec![clip(m, BEAT, BEAT)])));
        h.submit_plan(Arc::new(p.compile(1))).unwrap(); // active at 120 BPM
        frame(&mut e);
        for bpm in [90., 80., 60.] {
            p.doc = p.doc.with_tempo(TempoBpm::new(bpm).unwrap());
            h.submit_plan(Arc::new(p.compile(1))).unwrap();
        }
        h.transport(TransportCmd::Seek(Ticks::BEAT)).unwrap();
        if play {
            h.transport(TransportCmd::Play).unwrap();
        }
        let held = frame(&mut e);
        assert!(e.has_held_plan());
        if cancel {
            h.transport(TransportCmd::Stop).unwrap();
            assert_eq!(frame(&mut e), 0.);
        }
        assert_eq!(retired.drain(), 1);
        let released = frame(&mut e);
        if !play || cancel {
            assert!(!e.is_playing());
            assert_eq!(e.position_samples(), 48_000, "stopped seek at 60 BPM");
            h.transport(TransportCmd::Play).unwrap();
        }
        assert_eq!(held, 0., "no playback under the old tempo");
        let first = if play && !cancel {
            released
        } else {
            frame(&mut e)
        };
        assert_eq!(first, 1. / 240., "first sample of the play fade");
        assert_eq!(e.position_samples(), 48_001);
    }
}

#[test]
fn loop_override_expires_in_submission_order_even_when_staged() {
    for pressure in [false, true] {
        for after in [false, true] {
            let mut c = cfg(1);
            c.retire_queue_capacity = 1;
            let parts = Engine::create(c).unwrap();
            let (mut e, mut h, mut retired) = (parts.engine, parts.handle, parts.retired);
            let p = Proj::new();
            h.submit_plan(Arc::new(p.compile(1))).unwrap();
            frame(&mut e);
            let cmd = TransportCmd::SetLoop(Some((Ticks(0), Ticks(1))), true);
            if !after {
                h.transport(cmd).unwrap();
            }
            for _ in 0..if pressure { 3 } else { 1 } {
                h.submit_plan(Arc::new(p.compile(1))).unwrap();
            }
            if after {
                h.transport(cmd).unwrap();
            }
            h.transport(TransportCmd::Play).unwrap();
            if pressure {
                frame(&mut e);
                assert!(e.has_held_plan());
                assert_eq!(retired.drain(), 1);
            }
            for _ in 0..26 {
                frame(&mut e);
            }
            // One tick at 48 kHz and 120 bpm = 25 samples.
            assert_eq!(e.position_samples(), if after { 1 } else { 26 });
        }
    }
}

#[test]
fn fault_discards_failed_owners_and_requires_a_complete_replacement() {
    for pressure in [false, true] {
        let mut c = cfg(1);
        c.retire_queue_capacity = 1;
        let parts = Engine::create(c).unwrap();
        let (mut e, mut h, mut retired) = (parts.engine, parts.handle, parts.retired);
        let mut p = Proj::new();
        if pressure {
            for _ in 0..2 {
                h.submit_plan(Arc::new(p.compile(1))).unwrap();
                frame(&mut e);
            }
            assert_eq!(retired.len(), 1);
        }
        let m = p.mono(dc(0.5, 25));
        let d = builtin(BuiltinKind::GainPan);
        let bad = TestFactory::default().with(d.id(), || Box::new(PanicProc));
        let good =
            TestFactory::default().with(d.id(), || Box::new(AffineProc { mul: 0.5, add: 0. }));
        p.add_track(hard_left(track(vec![clip(m, 0, 1)])).with_devices(vec![Arc::new(d)]));
        let failed = p.compile_with(&bad, 1);
        let stale = recompile(&p.doc, &p.media, &good, &NoPlugins, c, &failed).unwrap();
        h.submit_plan(Arc::new(failed)).unwrap();
        let mut l = [1.];
        // Only the injected panic is unguarded (panic machinery allocates).
        e.process_block(&mut [&mut l], 1);
        assert_eq!(l, [0.]);
        assert!(e.is_faulted() && h.status().snapshot().fault_reset);
        assert_eq!(e.has_held_plan(), pressure);
        h.submit_plan(Arc::new(stale)).unwrap();
        let mut drained = 0;
        for _ in 0..5 {
            assert_eq!(frame(&mut e), 0.);
            assert!(e.is_faulted());
            drained += retired.drain();
        }
        assert_eq!(drained, if pressure { 4 } else { 2 });
        assert!(e.active_plan().is_none());
        h.status().set_fault_reset(false); // simulated UI acknowledgement
        h.submit_plan(Arc::new(p.compile_with(&good, 1))).unwrap();
        e.start_without_fade();
        assert_eq!(frame(&mut e), 0.25);
        assert!(!e.is_faulted() && !h.status().snapshot().fault_reset);
    }
}

#[test]
fn concurrent_refills_cannot_exceed_the_boundary_snapshot() {
    const COUNT: usize = 128;
    const CAP: usize = 2;
    let mut c = cfg(1);
    c.plan_queue_capacity = CAP;
    c.command_queue_capacity = CAP;
    c.retire_queue_capacity = COUNT;
    let parts = Engine::create(c).unwrap();
    let (mut e, mut h, mut retired) = (parts.engine, parts.handle, parts.retired);
    let p = Proj::new();
    let plans: Vec<_> = (0..COUNT).map(|_| Arc::new(p.compile(1))).collect();
    let ids: Vec<_> = plans.iter().map(|p| p.generation()).collect();
    let producer = std::thread::spawn(move || {
        for (i, plan) in plans.into_iter().enumerate() {
            while h.submit_plan(plan.clone()) == Err(SinkError::QueueFull) {
                std::thread::yield_now();
            }
            let seek = TransportCmd::Seek(Ticks(i as i64 + 1));
            while h.transport(seek) == Err(SinkError::QueueFull) {
                std::thread::yield_now();
            }
        }
    });
    let mut installed = 0;
    let mut sought = 0;
    loop {
        let last = producer.is_finished();
        frame(&mut e);
        if let Some(plan) = e.active_plan() {
            let i = ids.binary_search(&plan.generation()).unwrap() + 1;
            assert!((installed..=installed + CAP).contains(&i));
            installed = i;
        }
        let tick = e.position_samples() as usize / 25;
        assert!((sought..=sought + CAP).contains(&tick));
        sought = tick;
        if last {
            break;
        }
        std::thread::yield_now();
    }
    producer.join().unwrap();
    assert_eq!((installed, sought), (COUNT, COUNT));
    assert_eq!(retired.drain(), COUNT - 1);
    assert!(!e.is_faulted());
}
