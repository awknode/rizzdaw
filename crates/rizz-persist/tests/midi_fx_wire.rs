//! MIDI FX admission must see the received token, not its last-key-wins map.
mod common;

use common::{TempDir, TestCodec, sample_document};
use rizz_core::{Document, Passthrough};
use rizz_persist::{
    Extensions, PersistError, SaveOptions, SaveStep, container, decode_any, open_project,
    project::{decode_json_value, to_json_value},
    save_atomic, to_json_bytes,
};
use serde_json::{Value, json};

const KEY: &str = "org.rizzdaw.midi-fx";
const LIMIT: usize = 16_384;
const EMPTY: &str = r#"{"version":1,"effects":[]}"#;

fn project(fields: &str) -> String {
    let mut root = to_json_value(&sample_document(), &Extensions::default(), &TestCodec).unwrap();
    root["project"]["tracks"][1]["placeholder"] = json!(true);
    let text = root.to_string().replace(r#""placeholder":true"#, fields);
    assert!(text.contains(fields));
    text
}

fn padded(bytes: usize) -> String {
    EMPTY.replacen('{', &format!("{{{}", " ".repeat(bytes - EMPTY.len())), 1)
}

fn rejected(fields: &str) {
    let text = project(fields);
    // The examples become admissible after map conversion. Both real file
    // formats must refuse them before that information can disappear.
    let collapsed: Value = serde_json::from_str(&text).unwrap();
    decode_json_value(collapsed, &TestCodec).unwrap();
    let compressed = container::encode(text.as_bytes()).unwrap();
    for bytes in [text.as_bytes(), compressed.as_slice()] {
        assert!(matches!(decode_any(bytes, &TestCodec),
            Err(PersistError::InvalidValue(message)) if message.contains("MIDI FX")));
    }
}

#[test]
fn unrelated_newer_track_shape_keeps_its_schema_diagnostic() {
    let text = br#"{"rizz":"project","schema_version":99,"project":{"name":"\u0041","tracks":{}}}"#;
    assert!(matches!(
        decode_any(text, &TestCodec),
        Err(PersistError::UnsupportedNewerSchema { found: 99, .. })
    ));
}

#[test]
fn duplicate_track_keys_and_nested_names_are_checked_after_unescaping() {
    let id = sample_document().tracks()[1].id();
    rejected(&format!(r#""\u0069d":"{id}","{KEY}":{EMPTY}"#));
    rejected(&format!(r#""{KEY}":null,"{KEY}":{EMPTY}"#));
    rejected(&format!(
        r#""org.rizzdaw.midi\u002dfx":null,"{KEY}":{EMPTY}"#
    ));
    rejected(r#""org.rizzdaw.midi-fx":{"version":2,"version":1,"effects":[]}"#);
    rejected(r#""org.\u0072izzdaw.midi-fx":{"version":1,"effects":null,"eff\u0065cts":[]}"#);
    rejected(
        r#""org.rizzdaw.midi-fx":{"version":1,"effects":[{"type":"chord","intervals":[0],"\u0069ntervals":[7]}]}"#,
    );
}

#[test]
fn limit_counts_the_received_token_including_internal_whitespace() {
    rejected(&format!(
        r#""org.rizzdaw.midi\u002dfx":{}"#,
        padded(LIMIT + 1)
    ));
    let text = project(&format!(
        r#""org.rizzdaw.midi\u002dfx":  {} "#,
        padded(LIMIT)
    ));
    let loaded = decode_any(text.as_bytes(), &TestCodec).unwrap();
    let data = to_json_value(&loaded.document, &loaded.extensions, &TestCodec).unwrap();
    assert_eq!(
        data["project"]["tracks"][1][KEY],
        json!({"version":1,"effects":[]})
    );
}

fn rename_first(doc: &Document) -> Document {
    let mut tracks = doc.tracks().to_vec();
    tracks[0] = (*tracks[0]).clone().with_name("Unrelated edit").into();
    doc.clone().with_tracks(tracks)
}

#[test]
fn unrelated_verified_save_preserves_boundary_record_and_vendor_namespace() {
    let dir = TempDir::new("midi-fx-roundtrip");
    let mut future = json!({"version":2,"payload":""});
    let room = LIMIT - future.to_string().len();
    future["payload"] = json!("x".repeat(room));
    assert_eq!(future.to_string().len(), LIMIT);
    let vendor = json!({(KEY): {"opaque":"v".repeat(LIMIT + 1)}});
    let valid = json!({"version":1,"effects":[{"type":"chord","intervals":[7]}]});
    for record in [valid, future] {
        let text = project(&format!(r#""vendor":{vendor},"{KEY}":{record}"#));
        let loaded = decode_any(text.as_bytes(), &TestCodec).unwrap();
        let edited = rename_first(&loaded.document);
        for filename in ["test.rizz.json", "test.rizz"] {
            let path = dir.join(filename);
            save_atomic(
                &path,
                &edited,
                &loaded.extensions,
                &TestCodec,
                &SaveOptions::default(),
            )
            .unwrap();
            let reopened = open_project(&path, &TestCodec).unwrap();
            let saved =
                to_json_value(&reopened.document, &reopened.extensions, &TestCodec).unwrap();
            let tracks = &saved["project"]["tracks"];
            assert_eq!(tracks[0]["name"], "Unrelated edit");
            assert_eq!(tracks[1][KEY], record);
            assert_eq!(tracks[1]["vendor"], vendor);
        }
    }
}

#[test]
fn raw_passthrough_cannot_be_laundered_by_a_save() {
    let dir = TempDir::new("midi-fx-refusal");
    let path = dir.join("previous.rizz");
    std::fs::write(&path, b"previous").unwrap();
    let ext = Extensions::default();
    for fields in [
        format!(r#"{{"{KEY}":{}}}"#, padded(LIMIT + 1)),
        format!(r#"{{"{KEY}":null,"org.rizzdaw.midi\u002dfx":{EMPTY}}}"#),
        r#"{"org.rizzdaw.midi-fx":{"version":2,"\u0076ersion":1,"effects":[]}}"#.into(),
    ] {
        let doc = sample_document();
        let mut tracks = doc.tracks().to_vec();
        tracks[1] = (*tracks[1])
            .clone()
            .with_passthrough(Passthrough::from_json(fields))
            .into();
        let edited = rename_first(&doc.with_tracks(tracks));
        assert!(to_json_value(&edited, &ext, &TestCodec).is_err());
        for pretty in [false, true] {
            assert!(to_json_bytes(&edited, &ext, &TestCodec, pretty).is_err());
        }
        let error =
            save_atomic(&path, &edited, &ext, &TestCodec, &SaveOptions::default()).unwrap_err();
        assert_eq!(error.step, SaveStep::Serialize);
        assert_eq!(std::fs::read(&path).unwrap(), b"previous");
    }
}

#[test]
fn parsed_inputs_and_legacy_supplements_still_have_a_compact_limit() {
    let doc = sample_document();
    let mut ext = Extensions::default();
    let large = json!({"version":2,"data":"x".repeat(LIMIT)});
    let mut root = to_json_value(&doc, &ext, &TestCodec).unwrap();
    root["project"]["tracks"][0][KEY] = large.clone();
    assert!(decode_json_value(root, &TestCodec).is_err());
    ext.tracks
        .entry(doc.tracks()[0].id())
        .or_default()
        .insert(KEY.into(), large);
    assert!(to_json_value(&doc, &ext, &TestCodec).is_err());
}
