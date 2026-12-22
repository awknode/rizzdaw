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

#[test]
fn linked_mix_changes_both_signals_in_one_undoable_plan() -> Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let (mut ctl, [a, b]) = session(&dir)?;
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
    let backend = stepped(&mut ctl)?;
    let settled = || {
        // Read after the 20 ms gain and pan ramps, still inside both clips.
        let out = backend.render(4096).unwrap();
        [out[out.len() - 2], out[out.len() - 1]]
    };
    ctl.play()?;
    let original = settled();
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
    let adjusted = settled();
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
    assert_eq!(settled(), original);
    assert!(ctl.redo()?);
    assert!(Arc::ptr_eq(ctl.project(), &after));
    assert_eq!(settled(), adjusted);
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
        .adjust_group_mix(&snapshot, revision, &ids, 1., -0.25)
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
