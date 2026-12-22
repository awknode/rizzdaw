use super::*;
use rizz_audio_io::fake::{FakeBackend, FakeDevice};
use rizz_engine::{MIX_PAN_SLOT, MIX_VOLUME_SLOT, mix::Role};
use rizzdaw_cli::Staging;

fn session(dir: &Staging) -> Result<(DocumentController, [TrackId; 2])> {
    let path = DocumentController::create(&dir.path().join("Linked.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    let a = ctl.project().tracks()[0].id();
    let b = ctl.add_track("Right")?;
    ctl.set_volume(a, -12.)?;
    ctl.set_volume(b, -6.)?;
    ctl.set_pan(a, -0.5)?;
    ctl.set_pan(b, 0.25)?;
    Ok((ctl, [a, b]))
}

fn stepped(ctl: &mut DocumentController) -> Result<FakeBackend> {
    let backend = FakeBackend::new();
    backend.add_device(FakeDevice::new("mix", "Mix"));
    backend.set_default(Some("mix"));
    ctl.replace_output(
        Some(rizz_audio_io::AudioSettings {
            sample_rate: Some(48_000),
            buffer_size: Some(512),
            ..Default::default()
        }),
        Box::new(backend.clone()),
    )?;
    Ok(backend)
}

fn routed_pair(dir: &Staging) -> Result<(DocumentController, [TrackId; 2], TrackId)> {
    let (mut ctl, [a, b]) = session(dir)?;
    // Independent signed channels expose a missing member or swapped values.
    for (track, name, pair) in [(a, "A.wav", [8192i16, 0]), (b, "B.wav", [0, -4096])] {
        let file = dir.path().join(name);
        let mut wav = hound::WavWriter::create(
            &file,
            hound::WavSpec {
                channels: 2,
                sample_rate: 48_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )?;
        for _ in 0..24_000 {
            wav.write_sample(pair[0])?;
            wav.write_sample(pair[1])?;
        }
        wav.finalize()?;
        ctl.import_audio(&file, track, 0)?;
    }
    let bus = ctl.add_mix_bus(Role::Group)?;
    ctl.set_mix_output(a, Some(bus))?;
    Ok((ctl, [a, b], bus))
}

fn settled(backend: &FakeBackend) -> [f32; 2] {
    // Read after the 20 ms gain and pan ramps, still inside both clips.
    let out = backend.render(4096).unwrap();
    [out[out.len() - 2], out[out.len() - 1]]
}

#[test]
fn common_output_and_gain_swap_both_signals_together_then_master_bypasses_bus() -> Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, ids @ [a, _], bus) = routed_pair(&dir)?;
    ctl.set_mix_output(a, None)?;
    ctl.set_volume(bus, -6.)?;
    let backend = stepped(&mut ctl)?;
    ctl.play()?;
    let dry = settled(&backend);
    assert!(dry[0] > 0.01 && dry[1] < -0.01);
    let before = ctl.project().clone();
    let revision = ctl.document_revision();
    let depth = ctl.undo_stack().undo_len();
    ctl.route_group_mix(&before, revision, &ids, Some(bus), [3., 0.], &[])?;
    let routed = ctl.project().clone();
    assert_eq!(ctl.document_revision(), revision + 1);
    assert_eq!(ctl.undo_stack().undo_len(), depth + 1);
    assert!(Arc::ptr_eq(
        before.track(bus).unwrap(),
        routed.track(bus).unwrap()
    ));
    let wet = settled(&backend);
    for (sample, original) in wet.into_iter().zip(dry) {
        assert!((sample - original * 10f32.powf(-3. / 20.)).abs() < 1e-6);
    }
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(&before, ctl.project()));
    assert_eq!(settled(&backend), dry);
    assert!(ctl.redo()?);
    assert_eq!(settled(&backend), wet);
    ctl.route_group_mix(&routed, ctl.document_revision(), &ids, None, [0.; 2], &[])?;
    for (sample, original) in settled(&backend).into_iter().zip(dry) {
        assert!((sample - original * 10f32.powf(3. / 20.)).abs() < 1e-6);
    }
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(&routed, ctl.project()));
    Ok(())
}

#[test]
fn group_output_rejects_feedback_bad_endpoints_and_stale_marks_before_publication() -> Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, ids @ [a, b]) = session(&dir)?;
    let bus = ctl.add_mix_bus(Role::Group)?;
    let other = ctl.add_mix_bus(Role::Group)?;
    let effect = ctl.add_mix_bus(Role::Echo)?;
    ctl.set_mix_send(a, Some(other), -9.)?;
    // Bus already keys B. B → bus would close a control dependency cycle,
    // even though the first member A could route there in isolation.
    ctl.set_mix_duck(b, Some(bus), 6.)?;
    let before = ctl.project().clone();
    let stale = ctl.document_revision();
    ctl.set_track_locked(b, true)?;
    let locked = ctl.project().clone();
    assert!(
        ctl.route_group_mix(&locked, ctl.document_revision(), &ids, None, [1., 0.], &[])
            .is_err()
    );
    assert!(ctl.undo()?);
    let revision = ctl.document_revision();
    let plan = ctl.audio.plan.clone();
    let cycle = ctl
        .route_group_mix(&before, revision, &ids, Some(bus), [1., 0.], &[])
        .unwrap_err();
    assert!(cycle.to_string().contains("cycle"), "{cycle}");
    let missing = TrackId::new();
    for (members, target, rev) in [
        (ids, None, stale),
        (ids, Some(missing), revision),
        ([a, missing], None, revision),
        ([a, bus], Some(bus), revision),
        (ids, Some(effect), revision),
        (ids, Some(other), revision), // conflicts with an existing send
    ] {
        assert!(
            ctl.route_group_mix(
                &before,
                rev,
                &members,
                target,
                [0.; 2],
                &[TrackMix::Mute(true)]
            )
            .is_err()
        );
    }
    ctl.route_group_mix(&before, revision, &ids, None, [0.; 2], &[])?;
    assert_eq!(ctl.document_revision(), revision);
    assert!(Arc::ptr_eq(&before, ctl.project()));
    assert!(Arc::ptr_eq(&plan, &ctl.audio.plan));
    assert!(ctl.redo()?);
    assert!(Arc::ptr_eq(&locked, ctl.project()));
    Ok(())
}

#[test]
fn linked_mix_changes_both_signals_in_one_undoable_plan() -> Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, [a, b], bus) = routed_pair(&dir)?;
    let backend = stepped(&mut ctl)?;
    ctl.play()?;
    let original = settled(&backend);
    assert!(original[0] > 0.01 && original[1] < -0.01);
    let before = ctl.project().clone();
    let revision = ctl.document_revision();
    let depth = ctl.undo_stack().undo_len();
    let old_plan = ctl.audio.plan.clone();
    ctl.adjust_group_mix(&before, revision, &[b, a], 3., 0.25)?;
    let after = ctl.project().clone();
    assert_eq!(ctl.document_revision(), revision + 1);
    assert_eq!(ctl.undo_stack().undo_len(), depth + 1);
    assert!(Arc::ptr_eq(
        before.track(bus).unwrap(),
        after.track(bus).unwrap()
    ));
    assert!(Arc::ptr_eq(before.master(), after.master()));
    for (id, db, pan) in [(a, -9., -0.25), (b, -3., 0.5)] {
        let prior = before.track(id).unwrap();
        let now = after.track(id).unwrap();
        assert_eq!((now.volume_db().get(), now.pan()), (db, pan));
        assert_eq!(now.passthrough(), prior.passthrough());
        assert!(Arc::ptr_eq(&now.clips()[0], &prior.clips()[0]));
        let live = old_plan.track_mix_params(id).unwrap();
        assert_eq!(live.get(MIX_VOLUME_SLOT), prior.volume_db().get());
        assert_eq!(live.get(MIX_PAN_SLOT), prior.pan());
    }
    assert_eq!(
        ctl.audio.handle.installed_generation(),
        Some(old_plan.generation())
    );
    let adjusted = settled(&backend);
    assert_eq!(
        ctl.audio.handle.installed_generation(),
        Some(ctl.audio.plan.generation())
    );
    // Constant-power pan: left at -0.25 and right at +0.5, unity bus/master.
    let expected = [
        0.25 * 10f32.powf(-9. / 20.) * (0.75 * std::f32::consts::FRAC_PI_4).cos(),
        -0.125 * 10f32.powf(-3. / 20.) * (1.5 * std::f32::consts::FRAC_PI_4).sin(),
    ];
    for (actual, target) in adjusted.into_iter().zip(expected) {
        assert!((actual - target).abs() < 1e-6, "{actual} vs {target}");
    }
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(ctl.project(), &before));
    assert_eq!(settled(&backend), original);
    assert!(ctl.redo()?);
    assert!(Arc::ptr_eq(ctl.project(), &after));
    assert_eq!(settled(&backend), adjusted);
    Ok(())
}

#[test]
fn absolute_base_mix_keeps_relative_automation_audible_across_history() -> Result<()> {
    use crate::controller::routing::MixAutomationLane;
    use rizz_engine::mix::Point;

    let dir = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, ids @ [a, b], bus) = routed_pair(&dir)?;
    for (id, lane, value) in [
        (a, MixAutomationLane::Volume, -6.),
        (b, MixAutomationLane::Pan, -0.5),
    ] {
        ctl.edit_mix_automation(id, lane, None, Some(Point { tick: 0, value }))?;
    }
    ctl.set_mute(a, true)?;
    ctl.set_solo(b, true)?;
    let backend = stepped(&mut ctl)?;
    ctl.play()?;
    let original = settled(&backend);
    assert!(original[0] == 0. && original[1] < -0.01);
    let before = ctl.project().clone();
    let depth = ctl.undo_stack().undo_len();
    let settings = [
        TrackMix::Volume(Db::UNITY),
        TrackMix::Pan(0.),
        TrackMix::Mute(false),
        TrackMix::Solo(true),
    ];
    ctl.edit_group_mix(&before, ctl.document_revision(), &ids, 0., 0., &settings)?;
    let after = ctl.project().clone();
    assert_eq!(ctl.undo_stack().undo_len(), depth + 1);
    assert!(Arc::ptr_eq(
        before.track(bus).unwrap(),
        after.track(bus).unwrap()
    ));
    for id in ids {
        let track = after.track(id).unwrap();
        assert_eq!((track.volume_db().get(), track.pan()), (0., 0.));
        assert!(track.solo() && !track.mute());
        assert_eq!(track.passthrough(), before.track(id).unwrap().passthrough());
    }
    // The base pan is centred on both strips. The separate Mix Map lanes
    // still attenuate A by 6 dB and balance B halfway to the left.
    let mix = settled(&backend);
    let center = std::f32::consts::FRAC_1_SQRT_2;
    assert!((mix[0] - 0.25 * 10f32.powf(-6. / 20.) * center).abs() < 1e-6);
    assert!((mix[1] + 0.125 * 0.5 * center).abs() < 1e-6);
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(&before, ctl.project()));
    assert_eq!(settled(&backend), original);
    assert!(ctl.redo()?);
    assert!(Arc::ptr_eq(&after, ctl.project()));
    assert_eq!(settled(&backend), mix);
    Ok(())
}

#[test]
fn grouped_solo_and_mute_recompute_the_unmarked_gate_without_editing_it() -> Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, [a, b], bus) = routed_pair(&dir)?;
    let backend = stepped(&mut ctl)?;
    ctl.play()?;
    let original = settled(&backend);
    assert!(original[0] > 0.01 && original[1] < -0.01);
    let before = ctl.project().clone();
    let targets = [a, bus];
    ctl.edit_group_mix(
        &before,
        ctl.document_revision(),
        &targets,
        0.,
        0.,
        &[TrackMix::Solo(true)],
    )?;
    let isolated = ctl.project().clone();
    assert_eq!(ctl.track_gate_open(b), Some(false));
    assert_eq!(settled(&backend), [original[0], 0.]);
    ctl.edit_group_mix(
        &isolated,
        ctl.document_revision(),
        &targets,
        0.,
        0.,
        &[TrackMix::Mute(true), TrackMix::Solo(false)],
    )?;
    assert_eq!(ctl.track_gate_open(b), Some(true));
    assert!(Arc::ptr_eq(
        before.track(b).unwrap(),
        ctl.project().track(b).unwrap()
    ));
    assert_eq!(settled(&backend), [0., original[1]]);
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(&isolated, ctl.project()));
    assert_eq!(settled(&backend), [original[0], 0.]);
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(&before, ctl.project()));
    assert_eq!(settled(&backend), original);
    Ok(())
}

#[test]
fn saved_group_survives_pending_swap_reopen_and_fast_edits_after_undo() -> Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, ids @ [a, b], bus) = routed_pair(&dir)?;
    let backend = stepped(&mut ctl)?;
    ctl.play()?;
    let original = settled(&backend);
    let before = ctl.project().clone();
    ctl.adjust_group_mix(&before, ctl.document_revision(), &ids, 3., 0.25)?;
    let saved = ctl.project().clone();
    // Save before the next device block. The installed engine still has the
    // old mix, but the accepted document is already the save authority.
    let path = dir.path().join("Adjusted.rizz");
    ctl.save_as(&path)?;
    assert!(!ctl.undo_stack().is_dirty());
    let adjusted = settled(&backend);
    assert_ne!(adjusted, original);
    assert!(ctl.undo()? && ctl.undo_stack().is_dirty());
    let undone = ctl.save_copy()?;
    assert!(ctl.redo()? && !ctl.undo_stack().is_dirty());
    drop(ctl);

    let mut old = DocumentController::open(undone, true)?;
    let output = stepped(&mut old)?;
    old.play()?;
    assert_eq!(settled(&output), original);
    drop(old);

    let mut reopened = DocumentController::open(path, true)?;
    let output = stepped(&mut reopened)?;
    let current = reopened.project().clone();
    assert_eq!(current.track(a), saved.track(a));
    assert_eq!(current.track(b), saved.track(b));
    assert_eq!(current.track(bus), saved.track(bus));
    assert!(!reopened.undo_stack().can_undo());
    let revision = reopened.document_revision();
    assert!(
        reopened
            .adjust_group_mix(&saved, revision, &ids, 1., 0.)
            .is_err()
    );
    reopened.play()?;
    assert_eq!(settled(&output), adjusted);

    reopened.adjust_group_mix(&current, revision, &ids, -3., -0.25)?;
    assert_eq!(settled(&output), original);
    let installed = reopened.audio.plan.clone();
    assert!(reopened.undo()?);
    // The restored plan is queued but not installed. Both fast writes must
    // reach it, and the next unrelated rebuild must retain those values.
    reopened.set_pan(a, -1.)?;
    reopened.set_volume(b, f32::NEG_INFINITY)?;
    assert_eq!(
        installed.track_mix_params(a).unwrap().get(MIX_PAN_SLOT),
        -0.5
    );
    assert_eq!(
        installed.track_mix_params(b).unwrap().get(MIX_VOLUME_SLOT),
        -6.
    );
    let fast = settled(&output);
    assert!((fast[0] - 0.25 * 10f32.powf(-9. / 20.)).abs() < 1e-6);
    assert_eq!(fast[1], 0.);
    reopened.rename_track(a, "Left")?;
    assert_eq!(settled(&output), fast);
    for _ in 0..3 {
        assert!(reopened.undo()?);
    }
    assert!(!reopened.undo_stack().is_dirty());
    assert_eq!(settled(&output), adjusted);
    Ok(())
}

#[test]
fn locked_group_child_blocks_the_move_but_freeze_keeps_mix_live() -> Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, ids @ [a, b]) = session(&dir)?;
    ctl.append_midi(a)?;
    let clip = ctl.project().track(a).unwrap().clips()[0].clone();
    ctl.add_note(&clip, 0, 60, 120)?;
    ctl.freeze_track(a)?;
    // Folding a bus is presentation-only: a routed child still has to pass
    // the lock check when an existing selection includes it by identity.
    let bus = ctl.add_mix_bus(Role::Group)?;
    ctl.set_mix_output(b, Some(bus))?;
    ctl.set_track_locked(b, true)?;
    let mut loaded = DocumentController::open(ctl.save_copy()?, true)?;
    let locked = loaded.project().clone();
    loaded.set_track_locked(b, false)?;
    assert!(loaded.undo()? && loaded.track_locked(b)?);
    let plan = loaded.audio.plan.clone();
    let revision = loaded.document_revision();
    assert!(
        loaded
            .edit_group_mix(&locked, revision, &ids, 3., 0.25, &[TrackMix::Solo(true)])
            .is_err()
    );
    assert!(Arc::ptr_eq(&locked, loaded.project()));
    assert!(Arc::ptr_eq(&plan, &loaded.audio.plan));
    assert_eq!(loaded.document_revision(), revision);
    assert!(loaded.redo()?);

    let unlocked = loaded.project().clone();
    loaded.adjust_group_mix(&unlocked, loaded.document_revision(), &ids, 3., 0.25)?;
    let mut mixed = DocumentController::open(loaded.save_copy()?, true)?;
    assert!(!mixed.track_locked(b)?);
    let frozen = mixed.project().track(a).unwrap();
    assert!(rizz_engine::freeze::is_frozen(frozen));
    assert_eq!(frozen.clips(), locked.track(a).unwrap().clips());
    mixed.thaw_track(a)?;
    let live = mixed.project().track(a).unwrap();
    assert!(!rizz_engine::freeze::is_frozen(live));
    assert_eq!(live.clips()[0].id(), clip.id());
    for (id, db, pan) in [(a, -9., -0.25), (b, -3., 0.5)] {
        let t = mixed.project().track(id).unwrap();
        assert_eq!((t.volume_db().get(), t.pan()), (db, pan));
        let params = mixed.audio.plan.track_mix_params(id).unwrap();
        assert_eq!(
            (params.get(MIX_VOLUME_SLOT), params.get(MIX_PAN_SLOT)),
            (db, pan)
        );
    }
    Ok(())
}

#[test]
fn invalid_or_stale_group_never_changes_live_params_history_or_redo() -> Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, [a, b]) = session(&dir)?;
    let snapshot = ctl.project().clone();
    let stale = ctl.document_revision();
    ctl.set_mute(a, true)?;
    let redo = ctl.project().clone();
    assert!(ctl.undo()?);
    assert!(Arc::ptr_eq(&snapshot, ctl.project()));
    let revision = ctl.document_revision();
    let depth = ctl.undo_stack().undo_len();
    let plan = ctl.audio.plan.clone();
    assert!(
        ctl.adjust_group_mix(&snapshot, stale, &[a, b], 1., 0.)
            .is_err()
    );
    assert!(
        ctl.adjust_group_mix(&redo, revision, &[a, b], 1., 0.)
            .is_err()
    );
    let missing = TrackId::new();
    for invalid in [
        TrackMix::Pan(f32::NAN),
        TrackMix::Pan(1.01),
        TrackMix::Volume(Db::new(6.01).unwrap()),
        TrackMix::Volume(Db::new(-151.).unwrap()),
        TrackMix::Mute(false), // duplicate, contradictory set
    ] {
        assert!(
            ctl.edit_group_mix(
                &snapshot,
                revision,
                &[a, b],
                0.,
                0.,
                &[TrackMix::Mute(true), invalid]
            )
            .is_err()
        );
    }
    assert!(
        ctl.edit_group_mix(&snapshot, revision, &[a, b], 0., 0.1, &[TrackMix::Pan(0.)])
            .is_err()
    );
    ctl.edit_group_mix(
        &snapshot,
        revision,
        &[a, b],
        0.,
        0.,
        &[TrackMix::Mute(false), TrackMix::Solo(false)],
    )?;
    for (ids, db, pan) in [
        (&[][..], 1., 0.),
        (&[a, missing], 1., 0.),
        (&[a, a], 1., 0.),
        (&[a, b], 13., 0.),
        (&[a, b], 1., 0.8),
        (&[a, b], f32::NEG_INFINITY, 0.),
        (&[a, b], f32::NAN, 0.),
        (&[a, b], -200., 0.),
        (&[a, b], 0., f32::INFINITY),
    ] {
        assert!(
            ctl.adjust_group_mix(&snapshot, revision, ids, db, pan)
                .is_err()
        );
    }
    ctl.begin_gesture("Other edit");
    assert!(
        ctl.adjust_group_mix(&snapshot, revision, &[a, b], 2., 0.)
            .is_err()
    );
    assert!(ctl.undo_stack().in_gesture());
    ctl.end_gesture();
    ctl.adjust_group_mix(&snapshot, revision, &[a, b], 0., 0.)?;
    assert!(Arc::ptr_eq(ctl.project(), &snapshot));
    assert!(Arc::ptr_eq(&ctl.audio.plan, &plan));
    assert_eq!(ctl.document_revision(), revision);
    assert_eq!(ctl.undo_stack().undo_len(), depth);
    for id in [a, b] {
        let track = snapshot.track(id).unwrap();
        let live = plan.track_mix_params(id).unwrap();
        assert_eq!(live.get(MIX_VOLUME_SLOT), track.volume_db().get());
        assert_eq!(live.get(MIX_PAN_SLOT), track.pan());
    }
    assert!(ctl.redo()?);
    assert!(Arc::ptr_eq(ctl.project(), &redo));
    Ok(())
}

#[test]
fn full_plan_queue_rejects_the_entire_move_and_preserves_redo() -> Result<()> {
    use rizz_core::engine_api::SinkError;

    let dir = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, ids) = session(&dir)?;
    let bus = ctl.add_mix_bus(Role::Group)?;
    ctl.set_solo(ids[0], true)?;
    let redo = ctl.project().clone();
    assert!(ctl.undo()?);
    let snapshot = ctl.project().clone();
    let revision = ctl.document_revision();
    let backend = stepped(&mut ctl)?;
    backend.render(512).unwrap();
    // Leave the callback paused between blocks so no queue slot can free up.
    for _ in 0..ctl.audio.plan.config().plan_queue_capacity {
        ctl.audio.rebuild(&snapshot)?;
    }
    let plan = ctl.audio.plan.clone();
    let err = ctl
        .route_group_mix(
            &snapshot,
            revision,
            &ids,
            Some(bus),
            [1., -0.25],
            &[TrackMix::Mute(true)],
        )
        .unwrap_err();
    assert_eq!(err.downcast_ref::<SinkError>(), Some(&SinkError::QueueFull));
    assert!(Arc::ptr_eq(&plan, &ctl.audio.plan));
    assert!(Arc::ptr_eq(&snapshot, ctl.project()));
    assert_eq!(ctl.document_revision(), revision);
    for id in ids {
        let mix = plan.track_mix_params(id).unwrap();
        let track = snapshot.track(id).unwrap();
        assert_eq!(mix.get(MIX_VOLUME_SLOT), track.volume_db().get());
        assert_eq!(mix.get(MIX_PAN_SLOT), track.pan());
    }
    backend.render(512).unwrap();
    assert!(ctl.redo()?);
    assert!(Arc::ptr_eq(ctl.project(), &redo));
    Ok(())
}
