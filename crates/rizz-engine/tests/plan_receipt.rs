//! Control-side plan identity follows completed callbacks, not submissions.
mod common;

use common::*;
use rizz_core::{BuiltinKind, engine_api::EngineCommandSink};
use rizz_engine::{Engine, EngineHandle, RenderPlan};
use std::sync::Arc;

const BLOCK: usize = 64;

fn block(engine: &mut Engine) {
    let (mut l, mut r) = ([0.; BLOCK], [0.; BLOCK]);
    assert_no_alloc(|| engine.process_block(&mut [&mut l, &mut r], BLOCK));
}

fn submit(handle: &mut EngineHandle, plan: RenderPlan) -> u64 {
    let generation = plan.generation();
    handle.submit_plan(Arc::new(plan)).unwrap();
    generation
}

#[test]
fn only_the_installed_winner_is_acknowledged_until_disconnect() {
    let parts = Engine::create(cfg(BLOCK)).unwrap();
    let (mut engine, mut handle) = (parts.engine, parts.handle);
    let p = Proj::new();
    assert_eq!(handle.installed_generation(), None);
    block(&mut engine);
    assert_eq!(handle.installed_generation(), None);
    let first = submit(&mut handle, p.compile(BLOCK));
    assert_eq!(handle.installed_generation(), None);
    block(&mut engine);
    assert_eq!(handle.installed_generation(), Some(first));

    // Submission order wins even when generation order is reversed.
    let winner = p.compile(BLOCK);
    submit(&mut handle, p.compile(BLOCK));
    let last = submit(&mut handle, winner);
    assert_eq!(handle.installed_generation(), Some(first));
    block(&mut engine);
    assert_eq!(handle.installed_generation(), Some(last));
    drop(engine);
    assert_eq!(handle.installed_generation(), None);
}

#[test]
fn retirement_pressure_keeps_the_audible_receipt_until_install() {
    let mut config = cfg(BLOCK);
    config.retire_queue_capacity = 1;
    let parts = Engine::create(config).unwrap();
    let (mut engine, mut handle, mut retired) = (parts.engine, parts.handle, parts.retired);
    let p = Proj::new();
    let active = submit(&mut handle, p.compile(BLOCK));
    block(&mut engine);
    // Skipping two candidates fills the queue and holding slot. The third
    // candidate is claimed and staged but has not displaced the active plan.
    submit(&mut handle, p.compile(BLOCK));
    submit(&mut handle, p.compile(BLOCK));
    let staged = submit(&mut handle, p.compile(BLOCK));
    block(&mut engine);
    assert!(engine.has_held_plan());
    assert_eq!(handle.installed_generation(), Some(active));
    block(&mut engine);
    assert_eq!(handle.installed_generation(), Some(active));
    assert_eq!(retired.drain(), 1);
    block(&mut engine);
    assert!(engine.has_held_plan()); // now holding the former active plan
    assert_eq!(handle.installed_generation(), Some(staged));
}

#[test]
fn prepared_install_supersedes_ordinary_swap_in_the_same_block() {
    let parts = Engine::create(cfg(BLOCK)).unwrap();
    let (mut engine, mut handle) = (parts.engine, parts.handle);
    let p = Proj::new();
    let ordinary = submit(&mut handle, p.compile(BLOCK));
    let ready = handle
        .request_playback(Arc::new(p.doc.clone()), 7, 128)
        .prepare(&p.media)
        .unwrap();
    let pin = ready.receipt();
    handle.submit_prepared(ready, 7).unwrap();
    assert_eq!(handle.installed_generation(), None);
    block(&mut engine);
    let prepared = pin.settle().unwrap();
    assert_ne!(prepared.generation(), ordinary);
    assert_eq!(handle.installed_generation(), Some(prepared.generation()));
}

#[test]
fn fault_hides_even_a_retained_graph_until_recovery() {
    let mut config = cfg(BLOCK);
    config.retire_queue_capacity = 1;
    let parts = Engine::create(config).unwrap();
    let (mut engine, mut handle, mut retired) = (parts.engine, parts.handle, parts.retired);
    let p = Proj::new();
    submit(&mut handle, p.compile(BLOCK));
    block(&mut engine);
    let active = submit(&mut handle, p.compile(BLOCK));
    block(&mut engine); // fill retirement queue
    assert_eq!(handle.installed_generation(), Some(active));

    let mut bad = Proj::new();
    let media = bad.mono(dc(0.5, 24000));
    let device = builtin(BuiltinKind::GainPan);
    let factory = TestFactory::default().with(device.id(), || Box::new(PanicProc));
    bad.add_track(track(vec![clip(media, 0, BEAT)]).with_devices(vec![device.into()]));
    let failed = submit(&mut handle, bad.compile_with(&factory, BLOCK));
    // As in rt_safety, only the injected panic is unguarded (unwinding allocates).
    let (mut l, mut r) = ([0.; BLOCK], [0.; BLOCK]);
    engine.process_block(&mut [&mut l, &mut r], BLOCK);
    assert!(engine.is_faulted() && engine.has_held_plan());
    assert_eq!(engine.active_plan().unwrap().generation(), failed);
    assert_eq!(handle.installed_generation(), None);
    block(&mut engine);
    assert_eq!(handle.installed_generation(), None);
    assert_eq!(retired.drain(), 1);
    block(&mut engine); // failed graph moves to holding
    assert_eq!(handle.installed_generation(), None);
    assert_eq!(retired.drain(), 1);
    let recovered = submit(&mut handle, p.compile(BLOCK));
    block(&mut engine);
    assert_eq!(handle.installed_generation(), Some(recovered));
}
