//! No timer sleeps: the control thread chooses exactly which commands each
//! real callback sees. Keep setup, observation and reclamation outside it.
use super::*;
use crate::controller::Controller;
use rizz_audio_io::{StreamCallbacks, StreamFault, fake::FakeDevice};
use rizz_engine::alloc_guard;

fn device() -> FakeBackend {
    let backend = FakeBackend::new();
    backend.add_device(FakeDevice::new("studio", "Studio"));
    backend.set_default(Some("studio"));
    backend
}

fn render(cb: &StreamCallbacks) -> [f32; 1024] {
    let mut out = [f32::NAN; 1024];
    alloc_guard::assert_no_alloc(|| cb.render(&mut out, 2));
    assert!(out.iter().all(|x| x.is_finite()));
    out
}

#[test]
fn full_retirement_queue_keeps_sounding_then_installs_latest_plan() -> Result<()> {
    let track = direct(TrackId::new(), DeviceId::new());
    let mut studio = Studio::new(&track, true)?;
    // This fixture owns the real retire consumer instead of running a
    // concurrent collector. Fill it deterministically with lightweight plans.
    let capacity = studio
        .renderer
        .engine
        .as_ref()
        .unwrap()
        .config()
        .retire_queue_capacity;
    studio.block();
    for _ in 1..capacity {
        studio.replace(None)?;
        studio.block();
    }
    studio.replace(Some(track.clone()))?;
    studio.attack(&track)?;
    let audible = |block: [Vec<f32>; 2]| block.iter().all(|ch| ch.iter().any(|x| x.abs() > 1e-4));
    assert!(audible(studio.block()));
    assert_eq!(studio._retired.len(), capacity);
    let held = Arc::downgrade(&studio.plan);
    studio.replace(Some(track.clone()))?;
    assert!(audible(studio.block()));
    assert!(studio.renderer.engine.as_ref().unwrap().has_held_plan());
    let installed = studio.plan.generation();
    let before = studio.handle.status().snapshot();
    assert!(before.missed_plan_count > 0);

    // The next plans cannot install yet. Even a fresh monitor handoff must
    // run on the current graph, without allocating or freeing the old voice.
    studio.replace(Some(track.clone()))?;
    let skipped = Arc::downgrade(&studio.plan);
    studio.replace(Some(track.clone().with_mute(true)))?;
    for i in 1..=8 {
        if i == 4 {
            studio.attack(&track)?;
        }
        assert!(audible(studio.block()));
        assert_eq!(studio.handle.installed_generation(), Some(installed));
        assert_eq!(
            studio.handle.status().snapshot().position_samples,
            before.position_samples + i * FRAMES as i64
        );
    }
    assert_eq!(studio._retired.drain(), capacity);
    assert!(held.upgrade().is_some());
    let muted = studio.block();
    assert!(muted.iter().all(|ch| ch[960..].iter().all(|&x| x == 0.)));
    assert_eq!(
        studio.handle.installed_generation(),
        Some(studio.plan.generation())
    );
    assert!(!studio.renderer.engine.as_ref().unwrap().has_held_plan());
    // Held, skipped and formerly active plans remain owned until this
    // control-side drain. No new note is needed when unmuting the graph.
    assert!(held.upgrade().is_some() && skipped.upgrade().is_some());
    assert_eq!(studio._retired.drain(), 3);
    assert!(held.upgrade().is_none() && skipped.upgrade().is_none());
    studio.replace(Some(track))?;
    assert!(audible(studio.block()));
    Ok(())
}

#[test]
fn queued_play_survives_rejected_output_switch_and_device_loss_allows_recovery() -> Result<()> {
    assert!(alloc_guard::is_installed());
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = Controller::create(&dir.path().join("Switch.rizz"))?;
    let mut ctl = Controller::open(path, true)?;
    let first = device();
    ctl.replace_output(Some(Default::default()), Box::new(first.clone()))?;
    let cb = first.callbacks().unwrap();
    let next = device();
    let switch =
        |ctl: &mut Controller| ctl.replace_output(Some(Default::default()), Box::new(next.clone()));
    let track = direct(TrackId::new(), DeviceId::new());
    ctl.arm_monitor(&track.native_instrument().unwrap().patch_json)?;
    ctl.monitor_input(ON)?;
    ctl.play()?;
    // No callback yet. A status-only check discards both Play and the key.
    assert!(!ctl.telemetry().status.playing);
    assert!(switch(&mut ctl).is_err());
    assert_eq!(next.open_count(), 0);
    assert!(render(&cb).iter().any(|x| x.abs() > 1e-5));
    assert_eq!(ctl.telemetry().status.position_samples, 512);
    ctl.stop()?;
    assert!(switch(&mut ctl).is_err(), "stop fade still outstanding");
    render(&cb);
    assert!(!ctl.telemetry().status.playing);
    switch(&mut ctl)?;
    assert_eq!(render(&cb), [0.; 1024]);
    let old = next.callbacks().unwrap();
    alloc_guard::assert_no_alloc(|| old.report(StreamFault::Invalidated));
    assert!(!ctl.telemetry().device_lost);
    assert_eq!(next.open_count(), 2);
    let active = next.callbacks().unwrap();
    ctl.play()?;
    // A full command queue must not let a rejected Stop clear the guard.
    for _ in 1..ctl.audio.config.command_queue_capacity {
        ctl.seek(0)?;
    }
    assert!(ctl.stop().is_err());
    assert!(switch(&mut ctl).is_err());
    assert_eq!(render(&old), [0.; 1024]);
    assert!(!ctl.telemetry().status.playing);
    render(&active);
    assert!(ctl.telemetry().status.playing);
    alloc_guard::assert_no_alloc(|| active.report(StreamFault::DeviceNotAvailable));
    assert!(ctl.telemetry().device_lost);
    assert_eq!(render(&active), [0.; 1024]);
    // The disconnected engine cannot acknowledge Stop. Recovery must not
    // inherit its play request, preview, or commands from retained callbacks.
    let recovered = device();
    ctl.replace_output(Some(Default::default()), Box::new(recovered.clone()))?;
    let fresh = recovered.callbacks().unwrap();
    assert_eq!(render(&fresh), [0.; 1024]);
    assert!(!ctl.telemetry().status.playing);
    Ok(())
}
