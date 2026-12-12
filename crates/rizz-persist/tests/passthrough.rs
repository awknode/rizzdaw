//! R-FILE-04 / CR-002: edits and verified saves using only an immutable snapshot.

mod common;

use std::sync::Arc;

use common::{TempDir, TestCodec, sample_document};
use rizz_core::edit::{EditCommand, apply, copy};
use rizz_core::undo::UndoStack;
use rizz_core::{Document, Passthrough, Ticks};
use rizz_persist::project::{decode_json_value, to_json_value};
use rizz_persist::{
    Extensions, PersistError, SaveErrorKind, SaveOptions, SaveStep, open_project, save_atomic,
};
use serde_json::{Value, json};

fn json(doc: &Document) -> Value {
    to_json_value(doc, &Extensions::default(), &TestCodec).unwrap()
}

fn save(doc: &Document, ext: &Extensions) -> Arc<Document> {
    let dir = TempDir::new("passthrough");
    let path = dir.join("project.rizz");
    save_atomic(&path, doc, ext, &TestCodec, &SaveOptions::default()).unwrap();
    open_project(&path, &TestCodec).unwrap().document
}

#[test]
fn unknowns_follow_edits_and_undo_into_verified_files_without_side_data() {
    let mut input = json(&sample_document());
    let unknown = json!({"markers": [1, {"id": "future", "tags": [null, true]}]});
    input["project"]["tracks"][0]["clips"][0]["future_clip"] = unknown.clone();
    input["project"]["tracks"][1]["future_track"] = json!("other");
    let initial = decode_json_value(input.clone(), &TestCodec)
        .unwrap()
        .document;
    let clip = initial.tracks()[0].clips()[0].id();
    let dest = initial.tracks()[1].id();
    let mut undo = UndoStack::new(initial.clone());
    let mut doc = initial.clone();
    for cmd in [
        EditCommand::duplicate(vec![clip]),
        EditCommand::paste(dest, Ticks(12_000), copy(&initial, &[clip]).unwrap()),
        EditCommand::split(clip, Ticks(1920)),
    ] {
        doc = apply(&doc, &cmd).unwrap();
        undo.push(cmd.label(), doc.clone());
    }
    let reloaded = save(&doc, &Extensions::default());
    assert_eq!(reloaded, doc);
    let result = json(&reloaded);
    let tracks = &result["project"]["tracks"];
    let pieces = tracks[0]["clips"].as_array().unwrap();
    assert_eq!(pieces.len(), 3); // both split halves and the duplicate
    for c in pieces {
        assert_eq!(c["future_clip"], unknown);
    }
    assert_eq!(tracks[1]["future_track"], "other");
    assert_eq!(tracks[1]["clips"][1]["future_clip"], unknown);
    assert!(tracks[1]["clips"][0].get("future_clip").is_none());

    for _ in 0..3 {
        doc = undo.undo().unwrap();
    }
    assert!(Arc::ptr_eq(&doc, &initial));
    assert_eq!(json(&save(&doc, &Extensions::default())), input);
    for _ in 0..3 {
        doc = undo.redo().unwrap();
    }
    assert_eq!(json(&doc), result);
}

#[test]
fn edited_parameter_wins_and_undo_restores_raw_value() {
    let mut input = json(&sample_document());
    let device = &mut input["project"]["tracks"][0]["devices"][0];
    device["params"]["mode"] = json!("future_mode");
    device["params"]["shape"] = json!({"slope": [1, 1.25]});
    device["extra"] = json!("future device field");
    let loaded = decode_json_value(input.clone(), &TestCodec).unwrap();
    let original = loaded.document;
    let mut undo = UndoStack::new(original.clone());
    let edited = apply(
        &original,
        &EditCommand::SetParam {
            device: original.tracks()[0].devices()[0].id(),
            key: "mode".into(),
            value: 1.0,
        },
    )
    .unwrap();
    undo.push("Mode", edited.clone());
    let mut expected = input.clone();
    expected["project"]["tracks"][0]["devices"][0]["params"]["mode"] = json!("high_pass");
    for ext in [loaded.extensions, Extensions::default()] {
        assert_eq!(json(&save(&edited, &ext)), expected);
    }
    let restored = undo.undo().unwrap();
    assert_eq!(json(&save(&restored, &Extensions::default())), input);
}

#[test]
fn unknown_numbers_survive_every_writer_edits_undo_and_stale_side_data() {
    use rizz_persist::autosave::RecoverySession;
    use rizz_persist::{AutosavePolicy, NoCodec, collect_and_save, container};
    use std::fs;

    let dir = TempDir::new("future-numbers");
    let mut input = json(&sample_document());
    for (i, (name, bytes)) in [("kick.wav", "kick"), ("pad.flac", "pad")]
        .into_iter()
        .enumerate()
    {
        fs::write(dir.join(name), bytes).unwrap();
        input["project"]["media"][i]["abs_path"] = json!(dir.join(name));
    }
    let fields = json!({
        "future": 16_777_217u64,
        "small_int": 4,
        "large": u64::MAX,
        "negative": i64::MIN,
        "precise": 0.1234567890123456,
        "huge": 1e77,
        "token": "custom",
        "shape": {"x": [true, null, 16_777_217]}
    });
    let params = &mut input["project"]["tracks"][0]["devices"][0]["params"];
    for (key, value) in fields.as_object().unwrap() {
        params[key] = value.clone();
    }
    params["freq_hz"] = json!(1200); // known integers are still modeled
    let loaded = decode_json_value(input, &NoCodec).unwrap();
    let original = loaded.document;
    let device = &original.tracks()[0].devices()[0];
    assert_eq!(device.params().get("freq_hz"), Some(1200.0));
    assert_eq!(device.params().get("future"), None);
    let mut stale = loaded.extensions;
    stale
        .params
        .get_mut(&device.id())
        .unwrap()
        .insert("future".to_owned(), json!(9));
    let mut history = UndoStack::new(original.clone());
    let edited = apply(
        &original,
        &EditCommand::SetParam {
            device: device.id(),
            key: "q".into(),
            value: 0.625,
        },
    )
    .unwrap();
    history.push("Q", edited.clone());
    let restored = history.undo().unwrap();
    let opts = SaveOptions::default();
    let session = RecoverySession::new(dir.path(), original.meta().id);
    for (doc, ext) in [(&edited, &stale), (&restored, &Extensions::default())] {
        let binary = dir.join("project.rizz");
        let debug = dir.join("export.rizz.json");
        let collected = dir.join("copy.rizz");
        for path in [&binary, &debug] {
            save_atomic(path, doc, ext, &NoCodec, &opts).unwrap();
        }
        collect_and_save(doc, ext, &NoCodec, &collected, None, &opts).unwrap();
        let autosave = session
            .write_autosave(
                doc,
                ext,
                &NoCodec,
                &AutosavePolicy::default(),
                std::time::SystemTime::now(),
                None,
            )
            .unwrap();
        for path in [binary, debug, collected, autosave] {
            let bytes = fs::read(&path).unwrap();
            let payload = if path.extension().unwrap() == "json" {
                bytes
            } else {
                container::decode(&bytes).unwrap()
            };
            let persisted: Value = serde_json::from_slice(&payload).unwrap();
            let params = &persisted["project"]["tracks"][0]["devices"][0]["params"];
            for (key, expected) in fields.as_object().unwrap() {
                assert_eq!(&params[key], expected, "{path:?} {key}");
            }
        }
    }
}

#[test]
fn embedded_fields_beat_stale_side_maps_and_accept_legacy_supplements() {
    let mut input = json(&sample_document());
    input["future"] = json!({"version": 4});
    input["project"]["extensions"]["loop"] = json!({"enabled": 2});
    input["project"]["tracks"][0]["clips"][0]["future"] = json!(false);
    input["project"]["master"]["devices"][0]["params"]["future"] = json!([1, 2]);
    let loaded = decode_json_value(input.clone(), &TestCodec).unwrap();
    let doc = loaded.document;
    let clip = doc.tracks()[0].clips()[0].id();
    let device = doc.master().devices()[0].id();
    let mut legacy = loaded.extensions;
    legacy.root.insert("future".into(), json!("stale"));
    legacy.extensions.insert("loop".into(), json!("stale"));
    legacy
        .clips
        .get_mut(&clip)
        .unwrap()
        .insert("future".into(), json!(true));
    legacy
        .params
        .get_mut(&device)
        .unwrap()
        .insert("future".into(), json!(0));
    legacy.project.insert("supplement".into(), json!("legacy"));
    input["project"]["supplement"] = json!("legacy");
    let saved = save(&doc, &legacy);
    assert_eq!(json(&saved), input);
    assert!(json(&doc)["project"].get("supplement").is_none());
}

#[test]
fn invalid_text_and_modeled_field_injection_fail_before_replacing_the_target() {
    let dir = TempDir::new("conflicts");
    let target = dir.join("old.rizz");
    std::fs::write(&target, b"previous file").unwrap();
    for text in ["{", "[]", "null", r#"{"root":{"schema_version":2}}"#] {
        let doc = sample_document().with_passthrough(Passthrough::from_json(text));
        let err = save_atomic(
            &target,
            &doc,
            &Extensions::default(),
            &TestCodec,
            &SaveOptions::default(),
        )
        .unwrap_err();
        assert_eq!(err.step, SaveStep::Serialize, "{text}");
        assert!(
            matches!(
                err.kind,
                SaveErrorKind::Encode(PersistError::InvalidValue(_))
            ),
            "{text}: {err:?}"
        );
    }
    let doc = sample_document();
    let mut ext = Extensions::default();
    // Optional modeled field, absent on this clip. A side map still cannot inject it.
    ext.clips
        .entry(doc.tracks()[1].clips()[0].id())
        .or_default()
        .insert("name".into(), json!("override"));
    assert!(matches!(
        to_json_value(&doc, &ext, &TestCodec),
        Err(PersistError::InvalidValue(_))
    ));
    assert_eq!(std::fs::read(&target).unwrap(), b"previous file");
    assert_eq!(common::dir_entries(dir.path()), vec!["old.rizz"]);
}
