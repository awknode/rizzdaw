use super::*;
use rizz_core::{ProjectId, ProjectMeta};
use rizz_engine::automation::Shape;
use rizz_persist::{
    Extensions, NoCodec,
    project::{decode_rizz, encode_rizz},
};
use serde_json::json;

fn document(tracks: Vec<Track>) -> Document {
    Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Strings",
        "2026-12-22T00:00:00Z",
        "0.9.2",
    ))
    .with_tracks(tracks.into_iter().map(Arc::new).collect())
}

fn track() -> Track {
    Track::new(TrackId::new(), "String", Rgb::new(1, 2, 3))
        .with_passthrough(Passthrough::from_json(r#"{"future":{"mix":42}}"#))
}

fn point(tick: i64, value: f64) -> Point {
    Point {
        tick,
        value,
        shape: Shape::Linear,
    }
}

#[test]
fn independent_instances_and_lane_base_survive_real_container() -> Result<()> {
    let a = track();
    let b = track();
    let mut first = Instrument::new(a.id());
    first.notes = vec![score::Note {
        occurrence: -23,
        channel: 2,
        key: 60,
        velocity: 109,
        start: 480,
        duration: 960,
    }];
    let second = Instrument::new(b.id());
    assert_ne!(first.instance(), second.instance());
    first.lanes.decay = vec![point(0, 1.), point(960, 7.)];
    first.lanes.brightness = vec![point(0, 0.), point(960, 1.)];
    let doc = document(vec![first.store(&a)?, second.store(&b)?]);
    let wire = encode_rizz(&doc, &Extensions::default(), &NoCodec)?;
    let loaded = decode_rizz(&wire, &NoCodec)?;
    assert_eq!(inspect(&loaded.document, a.id(), false)?, Source::Missing);
    assert_eq!(
        inspect(&loaded.document, b.id(), true)?,
        Source::Native(second)
    );
    let Source::Native(state) = inspect(&loaded.document, a.id(), true)? else {
        anyhow::bail!("lost instrument")
    };
    assert_eq!(state, first);
    assert_eq!(state.at_tick(480).decay, 4.);
    assert_eq!(state.at_tick(480).brightness, 0.5);
    assert_eq!(state.base().decay, 2.5);
    assert_eq!(state.base().brightness, 0.72);
    let restored = loaded.document.track(a.id()).unwrap();
    assert!(restored.native_instrument().is_none());
    assert_eq!(fields(restored)?["future"]["mix"], 42);
    assert_eq!(
        fields(restored)?[KEY],
        fields(doc.track(a.id()).unwrap())?[KEY]
    );
    Ok(())
}

#[test]
fn unsupported_state_is_inert_and_preserved_across_two_saves() -> Result<()> {
    let original = track();
    let state = Instrument::new(original.id());
    let good = serde_json::to_string(&state)?;
    for text in [
        good.replace(VERSION, "9.9.9"),
        good.replace(TYPE, "unknown/device"),
        good.replacen('{', "{\"script\":\"never run\",", 1),
        good.replacen('{', "{\"schema\":1,", 1),
        "  not json  ".into(),
        "a".repeat(MAX_BYTES + 1),
    ] {
        let mut props = fields(&original)?;
        props.insert(KEY.into(), text.clone().into());
        let modified = original
            .clone()
            .with_passthrough(Passthrough::from_json(serde_json::to_string(&props)?));
        let wire = encode_rizz(&document(vec![modified]), &Extensions::default(), &NoCodec)?;
        let loaded = decode_rizz(&wire, &NoCodec)?;
        let copy = encode_rizz(&loaded.document, &loaded.extensions, &NoCodec)?;
        let reopened = decode_rizz(&copy, &NoCodec)?;
        assert_eq!(
            inspect(&reopened.document, original.id(), true)?,
            Source::Incompatible
        );
        assert_eq!(
            fields(reopened.document.track(original.id()).unwrap())?[KEY].as_str(),
            Some(text.as_str())
        );
    }
    Ok(())
}

#[test]
fn copied_identity_never_steals_another_voice() -> Result<()> {
    let a = track();
    let b = track();
    let mut state = Instrument::new(a.id());
    assert!(state.store(&b).is_err());
    let first = state.store(&a)?;
    state.owner = b.id();
    let doc = document(vec![first, state.store(&b)?]);
    for id in [a.id(), b.id()] {
        assert_eq!(inspect(&doc, id, true)?, Source::Incompatible);
    }
    Ok(())
}

#[test]
fn reject_unsafe_drafts_without_touching_original() -> Result<()> {
    let source = track();
    let before = fields(&source)?;
    let mut state = Instrument::new(source.id());
    for value in [f32::NAN, f32::INFINITY, -0.1, 1.1] {
        state.patch.values.brightness = value;
        assert!(state.store(&source).is_err());
    }
    state.patch.values = Values::default();
    for bad in [
        vec![point(-1, 1.)],
        vec![point(10, 2.), point(10, 1.)],
        vec![point(7, 1.), point(6, 1.)],
        vec![point(0, 0.)],
        vec![point(0, f64::NAN)],
        vec![point(0, 21.)],
        (0..=automation::MAX_POINTS)
            .map(|t| point(t as i64, 1.))
            .collect(),
    ] {
        state.lanes.decay = bad;
        assert!(state.store(&source).is_err());
    }
    assert_eq!(before, fields(&source)?);
    Ok(())
}

struct Folder(std::path::PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn folder() -> Result<Folder> {
    let dir = std::env::temp_dir().join(format!("rizz-man-{}", ProjectId::new()));
    std::fs::create_dir(&dir)?;
    Ok(Folder(dir))
}

#[test]
fn strings_reject_generic_midi_before_media_or_history_changes() -> Result<()> {
    let dir = folder()?;
    let path = DocumentController::create(&dir.0.join("Empty.rizz"))?;
    let mut ctl = DocumentController::open(&path, true)?;
    let blank = ctl.project().clone();
    let id = ctl.add_manifold_track(&blank)?;
    let before = ctl.project().clone();
    let revision = ctl.document_revision();
    let files = std::fs::read_dir(&dir.0)?.count();
    let note = crate::controller::MidiNote {
        start: 0,
        duration: 240,
        key: 60,
        velocity: 96,
    };
    for attempt in [
        ctl.append_midi_bars(id, 4),
        ctl.import_midi(id, &dir.0.join("not-read.mid")),
        ctl.record_midi(id, 0, vec![note]),
    ] {
        assert!(
            attempt
                .unwrap_err()
                .to_string()
                .contains("Strings step grid")
        );
    }
    assert!(Arc::ptr_eq(ctl.project(), &before));
    assert_eq!(ctl.document_revision(), revision);
    assert_eq!(std::fs::read_dir(&dir.0)?.count(), files);
    assert!(ctl.project().media().is_empty());
    assert!(ctl.undo()?);
    assert_eq!(ctl.project(), &blank);
    Ok(())
}

#[test]
fn strings_separate_existing_midi_without_losing_edits_or_replacing_audio() -> Result<()> {
    let dir = folder()?;
    let (mut ctl, id, instance) = part(&dir)?;
    let track = ctl.project().tracks()[0].id();
    let cid = ctl.append_midi(track)?;
    let source = ctl.project().track(track).unwrap().clips()[0].clone();
    ctl.add_note(&source, 480, 67, 101)?;
    ctl.move_clip_to(cid, 960, Some(id))?;
    let saved = dir.0.join("Mixed.rizz");
    ctl.save_as(&saved)?;
    drop(ctl);
    let mut ctl = DocumentController::open(&saved, true)?;
    let mixed = ctl.project().clone();
    let original = mixed.track(id).unwrap();
    let clip = original.clips()[0].clone();
    let before = inspect(&mixed, id, true)?;
    let depth = ctl.undo_stack().undo_len();
    assert!(ctl.restore_manifold_part(&mixed, id, instance).is_err());
    assert!(
        ctl.separate_manifold_midi(&mixed, id, DeviceId::new())
            .is_err()
    );
    assert!(Arc::ptr_eq(ctl.project(), &mixed));
    ctl.separate_manifold_midi(&mixed, id, instance)?;
    let repaired = ctl.project().clone();
    assert_eq!(ctl.undo_stack().undo_len(), depth + 1);
    assert_eq!(repaired.tracks().len(), mixed.tracks().len() + 1);
    assert_eq!(repaired.media(), mixed.media());
    assert_eq!(inspect(&repaired, id, true)?, before);
    assert!(repaired.track(id).unwrap().clips().is_empty());
    assert_eq!(
        repaired.tracks().last().unwrap().clips(),
        std::slice::from_ref(&clip)
    );
    assert!(ctl.separate_manifold_midi(&mixed, id, instance).is_err());
    assert!(ctl.undo()?);
    assert_eq!(ctl.project(), &mixed);
    assert!(ctl.redo()?);
    assert_eq!(ctl.project(), &repaired);
    let job = ctl
        .prepare_manifold_print(id, instance, 960)?
        .render_native()?;
    let print = ctl.commit_manifold_print(job)?;
    ctl.move_clip(print, 240)?;
    let edited = ctl.project().clone();
    assert!(ctl.restore_manifold_part(&edited, id, instance).is_err());
    assert!(ctl.separate_manifold_midi(&edited, id, instance).is_err());
    assert!(Arc::ptr_eq(ctl.project(), &edited));
    assert_eq!(edited.tracks().last().unwrap().clips()[0], clip);
    Ok(())
}

// Recreate the old collision without bypassing the new MIDI destination guard.
// Use the real generated pattern WAV and persist foreign fields through the
// legacy side maps so the controller must recover them from the loaded file.
fn legacy_starter(dir: &Folder) -> Result<(Arc<Document>, Instrument, Extensions)> {
    let path = DocumentController::create(&dir.0.join("Blank.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    let blank = ctl.project().clone();
    let id = ctl.add_manifold_track(&blank)?;
    let Source::Native(part) = inspect(ctl.project(), id, true)? else {
        anyhow::bail!("missing Strings")
    };
    let cid = ctl.append_midi(blank.tracks()[0].id())?;
    ctl.move_clip_to(cid, 0, Some(id))?;
    let doc = ctl.project().clone();
    let mut ext = Extensions::default();
    ext.tracks.entry(id).or_default().insert(
        "example.vendor.track".into(),
        json!({"routing":[7, null, "A"]}),
    );
    ext.clips.entry(cid).or_default().insert(
        "example.vendor.clip".into(),
        json!({"labels":["keep", "空"], "locked":true}),
    );
    Ok((doc, part, ext))
}

#[test]
fn strings_empty_starter_survives_repair_history_print_and_reopen() -> Result<()> {
    let dir = folder()?;
    let (doc, part, ext) = legacy_starter(&dir)?;
    let (id, instance) = (part.owner, part.instance());
    let legacy = dir.0.join("Legacy.rizz");
    let bytes = encode_rizz(&doc, &ext, &NoCodec)?;
    std::fs::write(&legacy, &bytes)?;
    let mut ctl = DocumentController::open(&legacy, true)?;
    let mixed = ctl.project().clone();
    let clip = mixed.track(id).unwrap().clips()[0].clone();
    assert!(DocumentController::midi_grid(&clip)?.notes.is_empty());
    assert!(part.notes().is_empty() && !part.has_backing());
    assert_eq!(inspect(&mixed, id, true)?, Source::Native(part.clone()));
    assert_eq!(
        ctl.extensions().clips[&clip.id()]["example.vendor.clip"],
        ext.clips[&clip.id()]["example.vendor.clip"]
    );
    let fallback = &mixed.media()[&clip.media()];
    let wav = std::fs::read(fallback.path_absolute())?;
    assert!(!ctl.undo_stack().is_dirty());
    ctl.separate_manifold_midi(&mixed, id, instance)?;
    let repaired = ctl.project().clone();
    let destination = repaired.tracks().last().unwrap().id();
    assert_eq!(repaired.tracks().len(), mixed.tracks().len() + 1);
    assert_eq!(repaired.media(), mixed.media());
    assert_eq!(
        repaired.track(id).unwrap().passthrough(),
        mixed.track(id).unwrap().passthrough()
    );
    assert!(repaired.track(id).unwrap().clips().is_empty());
    assert_eq!(
        repaired.track(destination).unwrap().clips(),
        std::slice::from_ref(&clip)
    );
    assert!(ctl.undo_stack().is_dirty());
    assert!(ctl.undo()? && !ctl.undo_stack().is_dirty());
    assert!(Arc::ptr_eq(ctl.project(), &mixed));
    assert!(ctl.restore_manifold_part(&mixed, id, instance).is_err());
    assert!(ctl.redo()? && ctl.undo_stack().is_dirty());
    assert!(Arc::ptr_eq(ctl.project(), &repaired));
    let saved = dir.0.join("Separated.rizz");
    ctl.save_as(&saved)?;
    assert!(ctl.undo()? && ctl.undo_stack().is_dirty());
    assert!(ctl.redo()? && !ctl.undo_stack().is_dirty());
    drop(ctl);

    let mut ctl = DocumentController::open(&saved, true)?;
    let snapshot = ctl.project().clone();
    assert_eq!(inspect(&snapshot, id, true)?, Source::Native(part));
    assert_eq!(snapshot.track(destination).unwrap().clips()[0], clip);
    let note = score::Note {
        occurrence: 1,
        channel: 0,
        key: 60,
        velocity: 96,
        start: 0,
        duration: 480,
    };
    ctl.replace_manifold_notes(&snapshot, id, instance, vec![note])?;
    let prepared = ctl
        .prepare_manifold_print(id, instance, 3840)?
        .render_native()?;
    let print = ctl.commit_manifold_print(prepared)?;
    let printed = dir.0.join("Printed.rizz");
    ctl.save_as(&printed)?;
    drop(ctl);

    let mut ctl = DocumentController::open(&printed, true)?;
    let snapshot = ctl.project().clone();
    let Source::Native(state) = inspect(&snapshot, id, true)? else {
        anyhow::bail!("lost printed source")
    };
    assert_eq!(state.instance(), instance);
    assert_eq!(state.notes(), &[note]);
    assert!(state.backing_current(&snapshot, ctl.render_rate()));
    ctl.check_manifold_sources()?;
    let strings = snapshot.track(id).unwrap();
    assert_eq!(
        fields(strings)?["example.vendor.track"],
        ext.tracks[&id]["example.vendor.track"]
    );
    let dry = &strings.clips()[0];
    assert_eq!(dry.id(), print);
    assert_ne!(dry.media(), clip.media());
    let pcm = hound::WavReader::open(snapshot.media()[&dry.media()].path_absolute())?
        .into_samples::<f32>()
        .collect::<Result<Vec<_>, _>>()?;
    assert!(pcm.iter().all(|v| v.is_finite()) && pcm.iter().any(|v| v.abs() > 0.001));
    assert_eq!(snapshot.media()[&clip.media()], *fallback);
    assert_eq!(std::fs::read(fallback.path_absolute())?, wav);
    assert_eq!(std::fs::read(&legacy)?, bytes);
    ctl.restore_manifold_part(&snapshot, id, instance)?;
    assert!(ctl.project().track(id).unwrap().clips().is_empty());
    assert_eq!(
        ctl.project().track(destination).unwrap().clips(),
        std::slice::from_ref(&clip)
    );
    Ok(())
}

#[test]
fn strings_empty_starter_respects_saved_track_and_clip_locks() -> Result<()> {
    let dir = folder()?;
    let (doc, part, ext) = legacy_starter(&dir)?;
    let id = part.owner;
    let cid = doc.track(id).unwrap().clips()[0].id();
    for (i, (track_lock, key, value)) in [
        (true, "org.rizzdaw.locked", json!(true)),
        (false, "locked", json!(true)),
        (false, "org.rizzdaw.locked", json!(true)),
        (false, "locked", json!("true")),
        (false, "org.rizzdaw.locked", json!({"owner":7})),
    ]
    .into_iter()
    .enumerate()
    {
        let mut locked = ext.clone();
        let metadata = if track_lock {
            locked.tracks.get_mut(&id).unwrap()
        } else {
            locked.clips.get_mut(&cid).unwrap()
        };
        metadata.insert(key.into(), value);
        let path = dir.0.join(format!("Locked-{i}.rizz"));
        std::fs::write(&path, encode_rizz(&doc, &locked, &NoCodec)?)?;
        let mut ctl = DocumentController::open(path, true)?;
        let before = ctl.project().clone();
        let revision = ctl.document_revision();
        assert!(
            ctl.separate_manifold_midi(&before, id, part.instance())
                .is_err(),
            "case {i}"
        );
        assert!(Arc::ptr_eq(ctl.project(), &before));
        assert_eq!(ctl.document_revision(), revision);
        assert!(!ctl.undo_stack().is_dirty());
        if track_lock {
            ctl.set_track_locked(id, false)?;
            let unlocked = ctl.project().clone();
            ctl.separate_manifold_midi(&unlocked, id, part.instance())?;
            assert!(ctl.undo()? && ctl.undo()?);
            assert!(ctl.track_locked(id)?);
            assert!(
                ctl.separate_manifold_midi(&before, id, part.instance())
                    .is_err()
            );
            assert!(ctl.redo()? && ctl.redo()?);
            assert!(ctl.project().track(id).unwrap().clips().is_empty());
        }
    }
    Ok(())
}

#[test]
fn strings_empty_starter_cannot_replace_a_displaced_print_after_reopen() -> Result<()> {
    let dir = folder()?;
    let (mut ctl, id, instance) = part(&dir)?;
    let audio = ctl.project().tracks()[0].id();
    let job = ctl
        .prepare_manifold_print(id, instance, 960)?
        .render_native()?;
    let print = ctl.commit_manifold_print(job)?;
    ctl.move_clip_to(print, 0, Some(audio))?;
    let midi = ctl.append_midi(audio)?;
    ctl.move_clip_to(midi, 0, Some(id))?;
    let path = dir.0.join("Displaced.rizz");
    ctl.save_as(&path)?;
    drop(ctl);

    let mut ctl = DocumentController::open(path, true)?;
    let saved = ctl.project().clone();
    let track = saved.track(id).unwrap();
    let [only] = track.clips() else {
        anyhow::bail!("expected lone pattern")
    };
    assert_eq!(only.id(), midi);
    assert!(
        DocumentController::editable_midi_grid(track, only)?
            .notes
            .is_empty()
    );
    let Source::Native(state) = inspect(&saved, id, true)? else {
        anyhow::bail!("lost Strings")
    };
    assert!(state.has_backing() && !state.backing_current(&saved, ctl.render_rate()));
    assert!(ctl.separate_manifold_midi(&saved, id, instance).is_err());
    assert!(ctl.restore_manifold_part(&saved, id, instance).is_err());
    assert!(Arc::ptr_eq(ctl.project(), &saved));
    assert!(!ctl.undo_stack().is_dirty());
    assert_eq!(saved.track(audio).unwrap().clips()[0].id(), print);
    Ok(())
}

#[test]
fn controller_undo_stale_draft_and_save_as() -> Result<()> {
    let dir = folder()?;
    let path = DocumentController::create(&dir.0.join("New.rizz"))?;
    let mut ctl = DocumentController::open(&path, true)?;
    let empty = ctl.project().clone();
    let id = ctl.add_manifold_track(&empty)?;
    let initial = ctl.project().clone();
    let Source::Native(source) = inspect(&initial, id, true)? else {
        anyhow::bail!("missing source")
    };
    let changed = Values {
        brightness: 0.25,
        ..source.base()
    };
    ctl.apply_manifold_edit(&initial, id, source.instance(), changed, Lanes::default())?;
    let edited = ctl.project().clone();
    assert!(
        ctl.apply_manifold_edit(
            &initial,
            id,
            source.instance(),
            source.base(),
            Lanes::default()
        )
        .is_err()
    );
    assert!(Arc::ptr_eq(&edited, ctl.project()));
    assert!(ctl.undo()?);
    assert_eq!(inspect(ctl.project(), id, true)?, Source::Native(source));
    assert!(ctl.redo()?);
    let copy = dir.0.join("Edited.rizz");
    ctl.save_as(&copy)?;
    drop(ctl);
    let reopened = DocumentController::open(&copy, true)?;
    assert_eq!(
        inspect(reopened.project(), id, true)?,
        inspect(&edited, id, true)?
    );
    drop(reopened);
    let original = DocumentController::open(&path, true)?;
    assert!(original.project().track(id).is_none());
    Ok(())
}

fn part(dir: &Folder) -> Result<(DocumentController, TrackId, DeviceId)> {
    let path = DocumentController::create(&dir.0.join("Native part.rizz"))?;
    let mut ctl = DocumentController::open(&path, true)?;
    let empty = ctl.project().clone();
    let id = ctl.add_manifold_track(&empty)?;
    let snapshot = ctl.project().clone();
    let Source::Native(state) = inspect(&snapshot, id, true)? else {
        anyhow::bail!("missing native source")
    };
    let instance = state.instance();
    ctl.replace_manifold_notes(
        &snapshot,
        id,
        instance,
        vec![score::Note {
            occurrence: -41,
            channel: 0,
            key: 60,
            velocity: 110,
            start: 0,
            duration: 480,
        }],
    )?;
    let snapshot = ctl.project().clone();
    ctl.apply_manifold_edit(
        &snapshot,
        id,
        instance,
        state.base(),
        Lanes {
            brightness: vec![point(0, 0.), point(960, 1.)],
            ..Default::default()
        },
    )?;
    Ok((ctl, id, instance))
}

// A dry injection control only. Does not stand in for an adapter audition.
fn impulse(block: print::Block<'_>) -> Result<()> {
    block.left.fill(0.);
    block.right.fill(0.);
    for edge in block.edges {
        let i = usize::try_from(edge.frame - block.start)?;
        assert_eq!(edge.occurrence, -41);
        if edge.velocity.is_some() {
            assert_eq!(block.controls[i].brightness, 0.);
            block.left[i] = 0.25;
        } else {
            assert!((block.controls[i].brightness - 0.5).abs() < 0.0001);
            block.right[i] = -0.125;
        }
    }
    Ok(())
}

#[test]
fn dry_media_keeps_editable_source_after_reopen() -> Result<()> {
    let dir = folder()?;
    let (mut ctl, id, instance) = part(&dir)?;
    let request = ctl.prepare_manifold_print(id, instance, 960)?;
    let rate = request.rate();
    let ready = std::thread::spawn(move || request.render(impulse))
        .join()
        .unwrap()?;
    let clip_id = ctl.commit_manifold_print(ready)?;
    let path = dir.0.join("Printed.rizz");
    ctl.save_as(&path)?;
    drop(ctl);
    let mut reopened = DocumentController::open(&path, true)?;
    let snapshot = reopened.project().clone();
    let Source::Native(state) = inspect(&snapshot, id, true)? else {
        anyhow::bail!("lost print state")
    };
    assert!(state.backing_current(&snapshot, rate));
    assert!(!state.backing_current(&snapshot, rate + 1));
    let track = snapshot.track(id).unwrap();
    assert_eq!(track.clips().len(), 1);
    let clip = &track.clips()[0];
    assert_eq!(clip.id(), clip_id);
    assert!(!rizz_engine::freeze::has_pattern(clip));
    let media = &snapshot.media()[&clip.media()];
    let samples = hound::WavReader::open(media.path_absolute())?
        .into_samples::<f32>()
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(samples[0], 0.25);
    assert_eq!(samples[(rate / 4) as usize * 2 + 1], -0.125);
    assert_eq!(samples.iter().filter(|v| **v != 0.).count(), 2);
    reopened.restore_manifold_part(&snapshot, id, instance)?;
    assert!(reopened.project().track(id).unwrap().clips().is_empty());
    let Source::Native(restored) = inspect(reopened.project(), id, true)? else {
        anyhow::bail!("lost notes")
    };
    assert_eq!(restored.notes(), state.notes());
    assert_eq!(restored.lanes(), state.lanes());
    assert!(reopened.undo()?);
    assert!(state.backing_current(reopened.project(), rate));
    Ok(())
}

#[test]
fn incomplete_or_stale_worker_never_publishes() -> Result<()> {
    let dir = folder()?;
    let (mut ctl, id, instance) = part(&dir)?;
    assert!(ctl.prepare_manifold_print(id, instance, 480).is_err());
    let request = ctl.prepare_manifold_print(id, instance, 960)?;
    assert!(
        request
            .render(|block| {
                block.left.fill(0.);
                Ok(())
            })
            .is_err()
    );
    let job = ctl
        .prepare_manifold_print(id, instance, 960)?
        .render(impulse)?;
    ctl.rename_track(id, "Rename during worker")?;
    assert!(ctl.undo()?); // Restores the same Arc; revision still changed.
    assert!(ctl.commit_manifold_print(job).is_err());
    assert!(ctl.project().track(id).unwrap().clips().is_empty());
    assert!(ctl.project().media().is_empty());
    for item in std::fs::read_dir(&dir.0)? {
        let path = item?.path();
        assert!(!path.extension().is_some_and(|ext| ext == "wav"));
    }
    Ok(())
}

#[test]
fn granular_region_relocates_with_collected_strings_and_rejects_replaced_bytes() -> Result<()> {
    use granular::GrainSource;
    let dir = folder()?;
    let (mut ctl, id, instance) = part(&dir)?;
    let job = ctl
        .prepare_manifold_print(id, instance, 960)?
        .render_native()?;
    ctl.commit_manifold_print(job)?;
    let doc = ctl.project();
    let media = &doc.media()[&doc.track(id).unwrap().clips()[0].media()];
    assert!(GrainSource::new(media, 1..2).is_err());
    assert!(GrainSource::new(media, 0..media.length_frames() + 1).is_err());
    let source = GrainSource::new(media, 121..1121)?;
    let wire = serde_json::to_string(&source)?;
    assert!(!wire.contains(".wav"));
    let source: GrainSource = serde_json::from_str(&wire)?;
    assert!(source.read_stereo(doc, ctl.source(), 64).is_err());
    let budget = 8 * 1024 * 1024;
    let audio = source.read_stereo(doc, ctl.source(), budget)?;
    assert_eq!(audio.len(), 2000);
    assert!(audio.iter().any(|x| x.abs() > 0.0001));
    let collected = ctl.collect_copy(&dir.0)?;
    let moved = dir.0.join("Relocated");
    std::fs::rename(collected.parent().unwrap(), &moved)?;
    let project = moved.join(collected.file_name().unwrap());
    let reopened = DocumentController::open(&project, true)?;
    assert_eq!(
        source.read_stereo(reopened.project(), &project, budget)?,
        audio
    );
    let copy = &reopened.project().media()[&source.media_id()];
    std::fs::write(
        moved.join(copy.path_relative().unwrap()),
        b"changed test asset",
    )?;
    assert!(
        source
            .read_stereo(reopened.project(), &project, budget)
            .is_err()
    );
    assert_eq!(source.read_stereo(doc, ctl.source(), budget)?, audio);
    Ok(())
}

#[test]
fn real_native_part_prints_and_reopens_bit_identically() -> Result<()> {
    let dir = folder()?;
    let (mut ctl, id, instance) = part(&dir)?;
    let mut previous = None;
    for index in 0..2 {
        let job = ctl
            .prepare_manifold_print(id, instance, 960)?
            .render_native()?;
        ctl.commit_manifold_print(job)?;
        let path = dir.0.join(format!("String-{index}.rizz"));
        ctl.save_as(&path)?;
        drop(ctl);
        ctl = DocumentController::open(&path, true)?;
        let snapshot = ctl.project().clone();
        let media = &snapshot.media()[&snapshot.track(id).unwrap().clips()[0].media()];
        let samples = hound::WavReader::open(media.path_absolute())?
            .into_samples::<f32>()
            .collect::<Result<Vec<_>, _>>()?;
        assert!(samples.iter().all(|x| x.is_finite()));
        assert!(samples.iter().any(|x| x.abs() > 0.001));
        assert!(samples.iter().rev().take(512).all(|x| *x == 0.));
        if let Some(expected) = previous {
            assert_eq!(media.content_hash(), &expected);
        }
        previous = Some(media.content_hash().clone());
        ctl.restore_manifold_part(&snapshot, id, instance)?;
    }
    Ok(())
}

#[test]
fn unprinted_or_tempo_stale_parts_block_delivery_until_reprinted() -> Result<()> {
    use crate::controller::export::{WavDepth, WavRange};
    let dir = folder()?;
    let (mut ctl, id, instance) = part(&dir)?;
    let target = dir.0.join("Wrong.wav");
    let blocked = |ctl: &mut DocumentController, message: &str| {
        assert!(ctl.play().unwrap_err().to_string().contains(message));
        assert!(
            ctl.export_wav_to(&target, WavRange::Song, WavDepth::Float32)
                .unwrap_err()
                .to_string()
                .contains(message)
        );
        assert!(
            ctl.export_wav_async_to(&target, WavRange::Song, WavDepth::Float32)
                .is_err()
        );
        assert!(
            ctl.export_delivery_async_to(&dir.0, WavRange::Song, WavDepth::Float32)
                .is_err()
        );
        assert!(!target.exists());
    };
    blocked(&mut ctl, "Print to track");
    let ready = ctl
        .prepare_manifold_print(id, instance, 960)?
        .render_native()?;
    ctl.commit_manifold_print(ready)?;
    ctl.check_manifold_sources()?;
    ctl.set_tempo(110.)?;
    blocked(&mut ctl, "Tempo");
    let snapshot = ctl.project().clone();
    ctl.restore_manifold_part(&snapshot, id, instance)?;
    let ready = ctl
        .prepare_manifold_print(id, instance, 960)?
        .render_native()?;
    ctl.commit_manifold_print(ready)?;
    ctl.check_manifold_sources()?;
    Ok(())
}

#[test]
fn bowed_print_matches_typing_cue_for_sustained_eight_note_chords() -> Result<()> {
    use crate::controller::monitor::Input;
    let keys = [60, 62, 64, 65, 67, 69, 71, 72];
    for preset in &rizz_manifold_instrument::FACTORY_PRESETS[3..] {
        let dir = folder()?;
        let (mut ctl, id, owner) = part(&dir)?;
        let patch: Patch = serde_json::from_str(preset.state_json)?;
        let doc = ctl.project().clone();
        ctl.apply_manifold_edit(&doc, id, owner, patch.values, Lanes::default())?;
        let doc = ctl.project().clone();
        ctl.apply_string_patch(&doc, id, owner, patch.values, Attack::Bow)?;
        let doc = ctl.project().clone();
        let notes = keys
            .iter()
            .enumerate()
            .map(|(i, &key)| score::Note {
                occurrence: i as i32,
                channel: 0,
                key,
                velocity: 96,
                start: 0,
                duration: 3840,
            })
            .collect();
        ctl.replace_manifold_notes(&doc, id, owner, notes)?;
        let Source::Native(state) = inspect(ctl.project(), id, true)? else {
            anyhow::bail!("missing bow")
        };
        let mut player = voice::Audition::prepare(&state, ctl.render_rate())?;
        let job = ctl
            .prepare_manifold_print(id, owner, 4800)?
            .render_native()?;
        ctl.commit_manifold_print(job)?;
        let doc = ctl.project();
        let media = &doc.media()[&doc.track(id).unwrap().clips()[0].media()];
        let mut wav = hound::WavReader::open(media.path_absolute())?;
        let mut pcm = wav.samples::<f32>();
        let attacks = keys.map(|pitch| Input::NoteOn {
            sample: 0,
            channel: 0,
            pitch,
            note_id: i32::from(pitch),
            velocity: 96. / 127.,
        });
        let mut peak = 0f32;
        for block in 0..150 {
            let (mut l, mut r) = ([0.; 512], [0.; 512]);
            player
                .process(if block == 0 { &attacks } else { &[] }, &mut l, &mut r)
                .unwrap();
            for sample in l.into_iter().zip(r).flat_map(|(a, b)| [a, b]) {
                let printed = pcm.next().context("short bow print")??;
                assert_eq!(
                    printed.to_bits(),
                    (sample * 0.25).to_bits(),
                    "{} block {block}",
                    preset.name
                );
                peak = peak.max(printed.abs());
            }
        }
        eprintln!("{} sustained cue/print peak {peak}", preset.name);
        assert!((0.01..1.).contains(&peak));
    }
    Ok(())
}

#[test]
fn bow_only_with_zero_pressure_never_substitutes_a_pluck() -> Result<()> {
    use crate::controller::monitor::Input;
    let mut part = Instrument::new(TrackId::new());
    assert!(!serde_json::to_string(&part)?.contains("\"attack\""));
    part.attack = Attack::Bow;
    for pressure in [0., 0.75] {
        part.patch.values.bow_pressure = pressure;
        let mut player = voice::Audition::prepare(&part, 48000)?;
        let mut left = [0.; 2048];
        let mut right = [0.; 2048];
        let note = Input::NoteOn {
            sample: 0,
            channel: 0,
            pitch: 57,
            note_id: 7,
            velocity: 1.,
        };
        player.process(&[note], &mut left, &mut right).unwrap();
        assert_eq!(
            left.iter().chain(&right).any(|x| x.abs() > 0.00001),
            pressure > 0.
        );
    }
    Ok(())
}

#[test]
fn live_retrigger_while_pedalled_and_release_with_unsupported_cc() -> Result<()> {
    use crate::controller::monitor::Input;
    let state = Instrument::new(TrackId::new());
    let mut voice = voice::Audition::prepare(&state, 48000)?;
    let mut left = [0.; 2048];
    let mut right = [0.; 2048];
    let on = Input::NoteOn {
        sample: 0,
        channel: 1,
        pitch: 60,
        note_id: 12,
        velocity: 0.75,
    };
    let off = Input::NoteOff {
        sample: 0,
        channel: 1,
        pitch: 60,
        note_id: 12,
    };
    let pedal = |on| Input::Sustain { sample: 0, on };
    voice
        .process(&[on, pedal(true), off, on], &mut left, &mut right)
        .unwrap();
    assert!(left.iter().any(|v| v.abs() > 0.001));
    voice
        .process(
            &[
                Input::Wheel {
                    sample: 0,
                    value: 1.,
                },
                off,
                pedal(false),
            ],
            &mut left,
            &mut right,
        )
        .unwrap();
    voice.process(&[], &mut left, &mut right).unwrap();
    assert!(voice.is_idle());
    voice.process(&[on], &mut left, &mut right).unwrap();
    voice.panic();
    voice.process(&[], &mut left, &mut right).unwrap();
    assert!(left.iter().chain(&right).all(|x| *x == 0.));
    Ok(())
}
