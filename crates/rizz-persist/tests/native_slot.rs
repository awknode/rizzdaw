//! CR-014 wire compatibility, independent of the host's Forge registry.
mod common;
use rizz_core::{
    DeviceId, Document, NativeInstrumentSlot, ProjectId, ProjectMeta, Rgb, Track, TrackId,
};
use rizz_persist::{Extensions, NoCodec, ParamCodec, decode_rizz, encode_rizz, to_json_bytes};
use serde_json::{Value, json};
use std::sync::Arc;

const KEY: &str = "org.rizzdaw.forge";

// Recognize one minimal patch. Real hosts also verify the backing print.
struct Known;
impl ParamCodec for Known {
    fn choices(&self, _: &str, _: &str) -> Option<&'static [&'static str]> {
        None
    }
    fn accepts_forge(&self, _: &Document, _: &Track, slot: &NativeInstrumentSlot) -> bool {
        serde_json::from_str::<Value>(&slot.patch_json)
            .is_ok_and(|p| p == json!({"version":1,"set":{}}))
    }
}

fn project() -> Document {
    Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Source",
        "2026-01-01T00:00:00Z",
        "0.9.0",
    ))
    .with_tracks(vec![Arc::new(Track::new(
        TrackId::new(),
        "Sub",
        Rgb::new(11, 22, 33),
    ))])
}

fn envelope() -> Value {
    json!({"id":DeviceId::new(),"enabled":true,"version":1,"patch":{"version":1,"set":{}}})
}

fn print_project() -> (String, Extensions, TrackId) {
    use rizz_core::{Clip, ClipId, MediaId, MediaRef, Passthrough, Ticks, document::Blake3Hex};
    let media = MediaId::new();
    let wav = MediaRef::new(
        media,
        "/print.wav",
        Blake3Hex::new("ab".repeat(32)).unwrap(),
        2,
        48000,
        96000,
    )
    .unwrap();
    let mut doc = project().with_media(Arc::new(wav));
    let other = Track::new(TrackId::new(), "Other", Rgb::new(3, 4, 5));
    let mut extra = Extensions::default();
    let first = doc.tracks()[0].id();
    for id in [first, other.id()] {
        extra
            .tracks
            .entry(id)
            .or_default()
            .insert(KEY.into(), envelope());
    }
    let score = json!({"org.rizzdaw.forge-score":{"version":1,"clips":[{"name":"source"}]}});
    let print = Clip::new(ClipId::new(), media, Ticks(0), Ticks(3840))
        .unwrap()
        .with_passthrough(Passthrough::from_json(score.to_string()));
    let t = (*doc.tracks()[0]).clone().with_clip(Arc::new(print));
    doc = doc.with_tracks(vec![Arc::new(t), Arc::new(other)]);
    let json = String::from_utf8(to_json_bytes(&doc, &extra, &NoCodec, false).unwrap()).unwrap();
    (json, extra, first)
}

#[test]
fn raw_entry_and_score_limits_apply_before_compaction_to_the_affected_track_only() {
    use rizz_persist::decode_json;
    let (json, extra, first) = print_project();
    let loaded = decode_json(json.as_bytes(), &Known).unwrap();
    assert!(loaded.document.tracks()[0].native_instrument().is_some());
    for (prefix, padding) in [
        ("{\"name\":\"source\"", 128 * 1024),
        ("\"org.rizzdaw.forge-score\":{", 1024 * 1024),
    ] {
        let padded = json.replacen(prefix, &format!("{prefix}{}", " ".repeat(padding)), 1);
        assert_eq!(padded.len(), json.len() + padding);
        let loaded = decode_json(padded.as_bytes(), &Known).unwrap();
        assert!(loaded.document.tracks()[0].native_instrument().is_none());
        assert_eq!(
            loaded.extensions.tracks[&first][KEY],
            extra.tracks[&first][KEY]
        );
        assert!(loaded.document.tracks()[1].native_instrument().is_some());
        let mut meta = loaded.document.meta().clone();
        meta.title = "Unrelated edit".into();
        let edited = (*loaded.document).clone().with_meta(meta);
        let dir = common::TempDir::new("over-budget");
        for filename in ["saved.rizz", "saved.rizz.json"] {
            let path = dir.join(filename);
            rizz_persist::save_atomic(
                &path,
                &edited,
                &loaded.extensions,
                &Known,
                &Default::default(),
            )
            .unwrap();
            let reopened = rizz_persist::open_project(&path, &Known).unwrap();
            assert_eq!(*reopened.document, edited);
            assert!(reopened.document.tracks()[0].native_instrument().is_none());
        }
    }
}

#[test]
fn ambiguous_or_over_limit_patch_stays_opaque_across_an_unrelated_save() {
    let (source, _, _) = print_project();
    let patch = r#"{"set":{},"version":1}"#;
    let pad = |n| {
        format!(
            r#"{{{}"set":{{}},"version":1}}"#,
            " ".repeat(n - patch.len())
        )
    };
    let at_limit = source.replacen(patch, &pad(131072), 1);
    assert_ne!(at_limit, source);
    let loaded = rizz_persist::decode_json(at_limit.as_bytes(), &Known).unwrap();
    assert!(loaded.document.tracks()[0].native_instrument().is_some());
    for bad in [
        pad(131073),
        r#"{"set":{"bad":1},"s\u0065t":{},"version":1}"#.to_string(),
    ] {
        let text = source.replacen(patch, &bad, 1);
        let mut old = rizz_persist::decode_json(text.as_bytes(), &NoCodec).unwrap();
        old.extensions
            .extensions
            .insert("org.rizzdaw.studio".into(), json!(1));
        let dir = common::TempDir::new("patch-wire");
        for name in ["old.rizz", "old.rizz.json"] {
            let path = dir.join(name);
            rizz_persist::save_atomic(
                &path,
                &old.document,
                &old.extensions,
                &NoCodec,
                &Default::default(),
            )
            .unwrap();
            let reopened = rizz_persist::open_project(&path, &Known).unwrap();
            let track = &reopened.document.tracks()[0];
            assert!(track.native_instrument().is_none());
            assert!(track.passthrough().as_json().unwrap().contains(&bad));
            assert!(reopened.document.tracks()[1].native_instrument().is_some());
            assert_eq!(reopened.extensions.extensions["org.rizzdaw.studio"], 1);
        }
    }
}

#[test]
fn studio_supplement_and_rejected_score_survive_verified_save_together() {
    let (json, _, _) = print_project();
    let padding = " ".repeat(128 * 1024);
    let padded = json.replace("\"source\"", &format!("\"source\"{padding}"));
    let mut old = rizz_persist::decode_json(padded.as_bytes(), &NoCodec).unwrap();
    old.extensions
        .extensions
        .insert("org.rizzdaw.studio".into(), json!(1));
    let dir = common::TempDir::new("studio-side-map");
    for name in ["saved.rizz", "saved.rizz.json"] {
        let path = dir.join(name);
        rizz_persist::save_atomic(
            &path,
            &old.document,
            &old.extensions,
            &NoCodec,
            &Default::default(),
        )
        .unwrap();
        let new = rizz_persist::open_project(&path, &Known).unwrap();
        assert_eq!(new.extensions.extensions["org.rizzdaw.studio"], 1);
        let track = &new.document.tracks()[0];
        assert!(track.native_instrument().is_none());
        assert!(
            track.clips()[0]
                .passthrough()
                .as_json()
                .unwrap()
                .contains(&padding)
        );
        assert!(new.document.tracks()[1].native_instrument().is_some());
    }
}

#[test]
fn pretty_export_keeps_an_exact_limit_print_eligible() {
    let (json, _, _) = print_project();
    let entry = format!(r#"{{"name":"{}"}}"#, "x".repeat(131_061));
    assert_eq!(entry.len(), 128 * 1024);
    let input = json.replace(r#"{"name":"source"}"#, &entry);
    let dir = common::TempDir::new("exact-score");
    for codec in [&NoCodec as &dyn ParamCodec, &Known] {
        let loaded = rizz_persist::decode_json(input.as_bytes(), codec).unwrap();
        let bytes = to_json_bytes(&loaded.document, &loaded.extensions, codec, true).unwrap();
        assert!(std::str::from_utf8(&bytes).unwrap().contains(&entry));
        let path = dir.join("pretty.rizz.json");
        rizz_persist::save_atomic(
            &path,
            &loaded.document,
            &loaded.extensions,
            codec,
            &Default::default(),
        )
        .unwrap();
        let new = rizz_persist::open_project(&path, &Known).unwrap();
        assert!(new.document.tracks()[0].native_instrument().is_some());
    }
}

#[test]
fn ambiguous_print_identity_is_rejected_before_canonicalization() {
    let (json, _, _) = print_project();
    let value: Value = serde_json::from_str(&json).unwrap();
    let id = format!("\"id\":{}", value["project"]["tracks"][0]["clips"][0]["id"]);
    let repeated = json.replacen(&id, &format!("{id},{id}"), 1);
    assert_ne!(json, repeated);
    for n in [0, 128 * 1024] {
        let padded = repeated.replace("\"source\"", &format!("\"source\"{}", " ".repeat(n)));
        for codec in [&Known as &dyn ParamCodec, &NoCodec] {
            assert!(matches!(
                rizz_persist::decode_json(padded.as_bytes(), codec),
                Err(rizz_persist::PersistError::InvalidValue(_))
            ));
        }
    }
}

#[test]
fn ordinary_vendor_fields_remain_literal_objects_in_both_formats() {
    let doc = common::sample_document();
    let clip = doc.tracks()[0].clips()[0].id();
    for value in ["42", "not-json"] {
        let mut extra = Extensions::default();
        let vendor = json!({"$serde_json::private::RawValue":value});
        extra
            .clips
            .entry(clip)
            .or_default()
            .insert("vendor".into(), vendor.clone());
        let compact = encode_rizz(&doc, &extra, &NoCodec).unwrap();
        let pretty = to_json_bytes(&doc, &extra, &NoCodec, true).unwrap();
        for bytes in [compact, pretty] {
            let loaded = rizz_persist::decode_any(&bytes, &NoCodec).unwrap();
            assert_eq!(loaded.extensions.clips[&clip]["vendor"], vendor);
        }
    }
}

#[test]
fn structural_pattern_survives_native_and_opaque_saves() {
    struct Exact(Value);
    impl ParamCodec for Exact {
        fn choices(&self, _: &str, _: &str) -> Option<&'static [&'static str]> {
            None
        }
        fn accepts_forge(&self, _: &Document, _: &Track, s: &NativeInstrumentSlot) -> bool {
            serde_json::from_str::<Value>(&s.patch_json).is_ok_and(|v| v == self.0)
        }
    }
    let doc = project().with_tempo(rizz_core::TempoBpm::new(140.).unwrap());
    let mut wire = envelope();
    let steps = ["1/4", "1/8", "1/8T", "1/16"].map(|rate| json!({"length":"1/4","rate":rate}));
    wire["patch"]["set"] = json!({"lfo1.phase":0.25,"lfo1.fine":0.5,"lfo1.pattern":{"mode":"continuous","steps":steps}});
    let codec = Exact(wire["patch"].clone());
    let mut extra = Extensions::default();
    extra
        .tracks
        .entry(doc.tracks()[0].id())
        .or_default()
        .insert(KEY.into(), wire);
    let bytes = encode_rizz(&doc, &extra, &NoCodec).unwrap();
    let new = decode_rizz(&bytes, &codec).unwrap();
    assert!(new.document.tracks()[0].native_instrument().is_some());
    let bytes = encode_rizz(&new.document, &new.extensions, &codec).unwrap();
    assert_eq!(decode_rizz(&bytes, &NoCodec).unwrap().extensions, extra);
}

#[test]
fn old_reader_round_trip_consumes_only_the_recognized_source() {
    let doc = project();
    let id = doc.tracks()[0].id();
    let mut extra = Extensions::default();
    let fields = extra.tracks.entry(id).or_default();
    fields.insert(KEY.into(), envelope());
    fields.insert("future".into(), json!({"keep":42}));
    let bytes = encode_rizz(&doc, &extra, &NoCodec).unwrap();
    let old = decode_rizz(&bytes, &NoCodec).unwrap();
    assert!(old.document.tracks()[0].native_instrument().is_none());
    let resaved = encode_rizz(&old.document, &Extensions::default(), &NoCodec).unwrap();
    let new = decode_rizz(&resaved, &Known).unwrap();
    let slot = new.document.tracks()[0].native_instrument().unwrap();
    assert_eq!(json!(slot.id), extra.tracks[&id][KEY]["id"]);
    assert!(slot.enabled);
    assert_eq!(new.extensions.tracks[&id].len(), 1);
    assert_eq!(new.extensions.tracks[&id]["future"]["keep"], 42);
    let bytes = encode_rizz(&new.document, &new.extensions, &Known).unwrap();
    let old_again = decode_rizz(&bytes, &NoCodec).unwrap();
    assert_eq!(old_again.extensions, extra);
    assert!(encode_rizz(&new.document, &extra, &Known).is_err());
    assert!(encode_rizz(&new.document, &new.extensions, &NoCodec).is_err());

    let track = (**new.document.track(id).unwrap())
        .clone()
        .with_native_instrument(None);
    let cleared = (*new.document).clone().with_tracks(vec![Arc::new(track)]);
    let bytes = to_json_bytes(&cleared, &new.extensions, &Known, false).unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(value["project"]["tracks"][0].get(KEY).is_none());
    assert_eq!(value["project"]["tracks"][0]["future"]["keep"], 42);
}

#[test]
fn unknown_malformed_and_conflicting_id_stay_opaque() {
    let doc = project();
    let id = doc.tracks()[0].id();
    for (field, value) in [
        ("id", json!(id)),
        ("version", json!(2)),
        ("patch", json!(false)),
        ("extra", json!(1)),
        ("enabled", json!(0)),
        ("patch", json!({"version":1,"set":{"unknown":0.4}})),
    ] {
        let mut raw = envelope();
        raw[field] = value;
        let mut extra = Extensions::default();
        extra.tracks.entry(id).or_default().insert(KEY.into(), raw);
        let bytes = encode_rizz(&doc, &extra, &NoCodec).unwrap();
        let read = decode_rizz(&bytes, &Known).unwrap();
        assert!(read.document.tracks()[0].native_instrument().is_none());
        assert_eq!(read.extensions, extra);
        let again = encode_rizz(&read.document, &Extensions::default(), &Known).unwrap();
        assert_eq!(decode_rizz(&again, &NoCodec).unwrap().extensions, extra);
    }
}
