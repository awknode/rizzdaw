//! Arrangement playback through Studio's own plan, transport and renderer.
//! The first sixteenth is empty. Neither an audio clip nor a keyboard attack
//! is needed to make the scheduled Gold Finch note reach the master.
use crate::controller::{Controller, MidiNote, forge};
use anyhow::{Context, Result};
use rizz_audio_io::{
    AudioSettings,
    fake::{FakeBackend, FakeDevice},
};
use rizz_core::TrackId;
use rizzdaw_cli::Staging;
use std::time::{Duration, Instant};

// 48 kHz, 120 BPM, 960 ticks/beat. The onset falls inside a 512-frame block.
const ONSET: usize = 6_000;
const WINDOW: usize = 24_000;
const NOTE: MidiNote = MidiNote {
    start: 240,
    duration: 960,
    key: 76,
    velocity: 92,
};

fn song(dir: &Staging) -> Result<(Controller, TrackId)> {
    let path = Controller::create(&dir.path().join("Blank.rizz"))?;
    let mut ctl = Controller::open(path, true)?;
    ctl.set_tempo(120.)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    ctl.record_midi(id, 0, vec![NOTE])?;
    Ok((ctl, id))
}

fn check_score(ctl: &Controller, id: TrackId) -> Result<()> {
    let track = ctl.project().track(id).context("missing Forge track")?;
    assert!(forge::live_midi(track));
    assert_eq!(track.name(), "Gold Finch");
    assert_eq!(track.clips().len(), 1);
    assert_eq!(Controller::midi_grid(&track.clips()[0])?.notes, [NOTE]);
    assert!(
        ctl.project()
            .tracks()
            .iter()
            .all(|t| t.id() == id || t.clips().is_empty())
    );
    Ok(())
}

// NullDriver discards the device buffer. The engine pushes the mono fold of
// its final stereo samples to scope, and separate post-fader meters. Observe
// each new meter window only once; telemetry retains its last window at idle.
fn null_window(mut ctl: Controller, id: TrackId, muted: bool) -> Result<()> {
    check_score(&ctl, id)?;
    ctl.set_mute(id, muted)?;
    let baseline = ctl.telemetry();
    assert!(baseline.null_audio && !baseline.status.playing);
    let mut serial = baseline.meter_serial;
    let mut track_peak = None::<f32>;
    let mut master_peak = None::<f32>;
    let mut active_samples = 0;
    let mut observed = 0;
    ctl.seek(0)?;
    ctl.play()?;
    // Only engine progress defines the measurement window. The deadline is
    // a watchdog for a stopped driver, never an assumption about cadence.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let t = ctl.telemetry();
        assert!(t.null_audio && !t.device_lost && !t.status.fault_reset);
        assert_eq!(t.status.sample_rate, 48_000);
        if t.meter_serial != serial {
            serial = t.meter_serial;
            for (peak, frame) in [
                (&mut track_peak, t.tracks.get(&id)),
                (&mut master_peak, t.master.as_ref()),
            ] {
                if let Some(frame) = frame {
                    assert!(frame.peak_l.is_finite() && frame.peak_r.is_finite());
                    *peak = Some(peak.unwrap_or(0.).max(frame.peak_l).max(frame.peak_r));
                }
            }
        }
        for sample in t.scope {
            assert!(sample.is_finite());
            observed += 1;
            if sample.abs() > 1e-5 {
                active_samples += 1;
            }
        }
        if t.status.playing && t.status.position_samples >= WINDOW as i64 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "null transport stalled: {:?}",
            t.status
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    ctl.stop()?;
    assert!(observed >= WINDOW, "only {observed} scope samples");
    let track = track_peak.context("no fresh Forge meter")?;
    let master = master_peak.context("no fresh master meter")?;
    if muted {
        assert_eq!((track, master, active_samples), (0., 0., 0));
    } else {
        assert!(
            track > 1e-4 && master > 1e-4 && active_samples > 128,
            "track={track}, master={master}, active scope samples={active_samples}"
        );
    }
    Ok(())
}

#[test]
fn gold_finch_null_transport_before_reopen_after_reopen_and_muted() -> Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, id) = song(&dir)?;
    let saved = dir.path().join("Scheduled.rizz");
    ctl.save_as(&saved)?;
    null_window(ctl, id, false)?;
    // Independent engines: no retained meter, DSP tail or unread scope
    // sample from the positive control can satisfy the reopened cases.
    null_window(Controller::open(&saved, true)?, id, false)?;
    null_window(Controller::open(&saved, true)?, id, true)
}

// Drive the existing AudioIo device callback manually for exact sample
// boundaries. No timer, direct engine calls, offline render or test DSP.
fn device(ctl: &mut Controller) -> Result<FakeBackend> {
    let backend = FakeBackend::new();
    backend.add_device(FakeDevice::new("transport", "Transport"));
    backend.set_default(Some("transport"));
    ctl.replace_output(
        Some(AudioSettings {
            sample_rate: Some(48_000),
            buffer_size: Some(512),
            ..Default::default()
        }),
        Box::new(backend.clone()),
    )?;
    Ok(backend)
}

fn device_window(mut ctl: Controller, id: TrackId, muted: bool) -> Result<()> {
    check_score(&ctl, id)?;
    let backend = device(&mut ctl)?;
    ctl.set_mute(id, muted)?;
    // Install the plan while stopped, and drain any startup telemetry before
    // comparing the next callback's exact frame count and sample sequence.
    let stopped = backend.render(512).context("device did not run")?;
    assert!(stopped.iter().all(|&x| x == 0.));
    assert!(!ctl.telemetry().status.playing);
    ctl.seek(0)?;
    ctl.play()?;
    let pcm = backend.render(WINDOW).context("device did not run")?;
    let t = ctl.telemetry();
    assert!(!t.null_audio && !t.device_lost && !t.status.fault_reset && t.status.playing);
    assert_eq!(t.status.position_samples, WINDOW as i64);
    assert_eq!(t.position_ticks, 960);
    assert_eq!(pcm.len(), WINDOW * 2);
    assert_eq!(t.scope.len(), WINDOW);
    assert!(pcm.iter().all(|x| x.is_finite()));
    assert!(pcm[..2 * ONSET].iter().all(|&x| x == 0.));
    for (pair, mono) in pcm.chunks_exact(2).zip(t.scope) {
        assert_eq!(0.5 * (pair[0] + pair[1]), mono);
    }
    if muted {
        assert!(pcm.iter().all(|&x| x == 0.));
    } else {
        for channel in 0..2 {
            let audible = pcm[2 * ONSET + channel..]
                .iter()
                .step_by(2)
                .filter(|x| x.abs() > 1e-5)
                .count();
            assert!(audible > 128, "channel {channel}: {audible} audible frames");
        }
    }
    Ok(())
}

#[test]
fn gold_finch_scheduled_stereo_matches_scope_across_reopen_and_mute() -> Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, id) = song(&dir)?;
    let saved = dir.path().join("Scheduled.rizz");
    ctl.save_as(&saved)?;
    device_window(ctl, id, false)?;
    device_window(Controller::open(&saved, true)?, id, false)?;
    device_window(Controller::open(&saved, true)?, id, true)
}

#[test]
fn stop_during_preview_handoff_cannot_seed_the_next_transport_block() -> Result<()> {
    use crate::controller::monitor::Input;
    let dir = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, id) = song(&dir)?;
    let backend = device(&mut ctl)?;
    ctl.set_mute(id, true)?;
    let patch = rizz_engine::forge_live::factory_patch();
    let attack = Input::NoteOn {
        sample: 0,
        channel: 0,
        pitch: 60,
        note_id: 7,
        velocity: 0.8,
    };
    ctl.arm_monitor(&patch)?;
    ctl.monitor_input(attack)?;
    let preview = backend.render(4096).context("preview callback")?;
    assert!(preview.iter().any(|x| x.abs() > 1e-4));
    // Unbound preview is mixed *after* engine scope. A silent scope alone
    // would miss a leaked preview voice in the device buffer.
    let stopped = ctl.telemetry();
    assert!(!stopped.status.playing && !stopped.status.fault_reset);
    assert!(stopped.scope.len() >= 4096);
    assert!(stopped.scope.iter().all(|&x| x == 0.));
    ctl.arm_monitor(&patch)?;
    ctl.monitor_input(attack)?;
    ctl.stop()?; // before the replacement or its attack reaches the renderer
    ctl.seek(0)?;
    ctl.play()?;
    let pcm = backend.render(WINDOW).context("playback callback")?;
    assert!(pcm.iter().all(|&x| x == 0.));
    assert_eq!(ctl.telemetry().status.position_samples, WINDOW as i64);
    ctl.monitor_input(attack)?;
    let fresh = backend.render(4096).context("fresh preview callback")?;
    assert!(fresh.iter().any(|x| x.abs() > 1e-4));
    Ok(())
}
