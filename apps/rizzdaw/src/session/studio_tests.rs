use super::*;
use rizz_persist::project::to_json_value;
use rizzdaw_cli::Staging;
use serde_json::{Value, json};

fn session(root: &Path) -> Session {
    Session::new(&AppOptions {
        null_audio: true,
        paths: Some(AppPaths::under(root)),
        ..AppOptions::default()
    })
    .unwrap()
}

fn seed(path: &Path, schema: u32) {
    let mut file = to_json_value(
        &project::untitled(),
        &Extensions::default(),
        &project::DspCodec,
    )
    .unwrap();
    file["schema_version"] = json!(schema);
    file["future_root"] = json!(u64::MAX);
    file["project"]["master"]["future_master"] = json!(42);
    file["project"]["extensions"] = json!({
        "org.rizzdaw.studio": {"draft": "old"},
        "future": [u64::MAX, f64::from_bits(1.0f64.to_bits() + 1)]
    });
    std::fs::write(path, serde_json::to_vec(&file).unwrap()).unwrap();
}

fn check(path: &Path, expected: &Value) {
    let loaded = project::load(path).unwrap();
    // Verify the written file's embedded copy independently of its side map.
    let data = to_json_value(&loaded.document, &Extensions::default(), &project::DspCodec).unwrap();
    assert_eq!(data["project"]["extensions"][STUDIO], *expected);
    assert_eq!(data["future_root"], u64::MAX);
    assert_eq!(data["project"]["master"]["future_master"], 42);
    assert_eq!(
        data["project"]["extensions"]["future"],
        json!([18446744073709551615u64, 1.0000000000000002])
    );
}

#[test]
fn overlapping_save_keeps_newer_edits_and_epoch_until_reset() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let path = root.path().join("save-as.rizz");
    let mut s = session(root.path());
    let epoch = s.studio_epoch();
    assert_eq!(s.studio_data(), None);
    s.set_studio_data(json!(1)).unwrap();
    assert!(s.is_dirty());
    assert_eq!(s.undo_len(), 0);
    s.save_as(&path).unwrap();
    assert!(s.is_saving());
    s.set_studio_data(json!(2)).unwrap();
    s.finish_save().unwrap();
    assert_eq!(s.studio_epoch(), epoch);
    assert_eq!(
        project::load(&path).unwrap().extensions.extensions[STUDIO],
        1
    );
    assert_eq!(s.studio_data(), Some(&json!(2)));
    assert!(s.is_dirty());
    assert!(s.open(&path).is_err());
    s.set_studio_data(json!(1)).unwrap();
    assert!(!s.is_dirty());
    s.set_studio_data(Value::Null).unwrap();
    s.save_as(&path).unwrap();
    s.set_studio_data(json!(3)).unwrap();
    s.set_studio_data(Value::Null).unwrap();
    s.finish_save().unwrap();
    assert!(!s.is_dirty());
    s.open(&path).unwrap();
    assert_eq!(s.studio_epoch(), epoch + 1);
    assert_eq!(s.studio_data(), Some(&Value::Null));
    s.new_confirmed().unwrap();
    assert_eq!(s.studio_epoch(), epoch + 2);
    assert_eq!(s.studio_data(), None);
    assert!(!s.is_dirty());
}

#[test]
fn draft_survives_undo_recovery_export_and_collect() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let original = root.path().join("original.rizz.json");
    seed(&original, 1);
    let draft = json!({"draft": "new", "future": [u64::MAX]});
    let mut s = session(root.path());
    s.open(&original).unwrap();
    s.set_studio_data(json!({"draft": "old"})).unwrap();
    assert!(!s.is_dirty());
    s.apply(ModelAction::SetTempo(132.)).unwrap();
    s.set_studio_data(draft.clone()).unwrap();
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(s.undo_len(), 0);
    assert!(s.is_dirty());
    assert_eq!(s.studio_data(), Some(&draft));
    s.autosave().unwrap();
    s.finish_save().unwrap();
    assert!(s.is_dirty());
    drop(s);

    let mut s = session(root.path());
    let before = s.studio_epoch();
    check(s.recovery_path().unwrap(), &draft);
    s.restore_recovery().unwrap();
    assert_eq!(s.studio_epoch(), before + 1);
    assert_eq!(s.studio_data(), Some(&draft));
    let export = root.path().join("private.rizz");
    let snapshot = s.export_snapshot().unwrap();
    let next = json!(["edited after recovery"]);
    s.set_studio_data(next.clone()).unwrap();
    snapshot.write_export(&export).unwrap();
    check(&export, &draft);

    for (kind, name) in [
        (SaveKind::Json, "check.rizz.json"),
        (SaveKind::Collect, "collect.rizz"),
    ] {
        let path = root.path().join(name);
        s.save(kind, &path).unwrap();
        s.finish_save().unwrap();
        check(&path, &next);
        assert_eq!(s.studio_epoch(), before + 1);
        assert_eq!(s.is_dirty(), kind == SaveKind::Json);
    }
    drop(s);
    assert!(session(root.path()).recovery_path().is_none());
}

#[test]
fn sections_round_trip_through_history_recovery_and_deletion() {
    use rizz_ui::model::sections::{Cue, CueEdit};
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let original = root.path().join("original.rizz.json");
    let path = root.path().join("sections.rizz");
    seed(&original, 1);
    let mut s = session(root.path());
    s.open(&original).unwrap();
    let marker = Cue {
        label: "Pickup".into(),
        start_ticks: 960,
        end_ticks: None,
        color: 4,
    };
    let section = Cue {
        label: "Opening".into(),
        start_ticks: 0,
        end_ticks: Some(15360),
        color: 2,
    };
    for cue in [&marker, &section] {
        s.apply(ModelAction::Cue(CueEdit::Add(cue.clone())))
            .unwrap();
    }
    assert!(s.is_dirty());
    s.autosave().unwrap();
    s.finish_save().unwrap();
    drop(s);
    let mut s = session(root.path());
    s.restore_recovery().unwrap();
    let expected = Ok(vec![section.clone(), marker.clone()]);
    assert_eq!(s.doc().cues, expected);
    s.save_as(&path).unwrap();
    s.finish_save().unwrap();
    s.open(&path).unwrap();
    check(&path, &json!({"draft":"old"}));
    assert_eq!(s.doc().cues, expected);
    s.apply(ModelAction::Cue(CueEdit::Delete(marker))).unwrap();
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(s.doc().cues, expected);
    assert!(!s.is_dirty());
    s.apply(ModelAction::Redo).unwrap();
    s.apply(ModelAction::Cue(CueEdit::Delete(section))).unwrap();
    s.save_as(&path).unwrap();
    s.finish_save().unwrap();
    s.open(&path).unwrap();
    assert_eq!(s.doc().cues, Ok(vec![]));
    check(&path, &json!({"draft":"old"}));
}

#[test]
fn newer_schema_stays_protected() {
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let path = root.path().join("future.rizz.json");
    seed(&path, rizz_persist::SCHEMA_VERSION + 1);
    let mut s = session(root.path());
    s.open(&path).unwrap();
    assert!(s.read_only());
    assert!(s.set_studio_data(json!("changed")).is_err());
    assert_eq!(s.studio_data(), Some(&json!({"draft": "old"})));
    assert!(!s.is_dirty());
    assert!(s.autosave().is_err());
    assert!(to_json_value(s.document(), &Extensions::default(), &project::DspCodec).is_err());
}
