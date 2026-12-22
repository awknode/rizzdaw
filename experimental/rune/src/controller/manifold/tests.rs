use super::*;
use rizz_core::{ProjectId, ProjectMeta};
use rizz_engine::automation::Shape;
use rizz_persist::{
    Extensions, NoCodec,
    project::{decode_rizz, encode_rizz},
};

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

#[test]
fn controller_undo_stale_draft_and_save_as() -> Result<()> {
    struct Folder(std::path::PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = std::env::temp_dir().join(format!("rizz-man-{}", ProjectId::new()));
    std::fs::create_dir(&dir)?;
    let dir = Folder(dir);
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
