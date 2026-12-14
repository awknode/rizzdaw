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

#[test]
fn raw_entry_and_score_limits_apply_before_compaction_to_the_affected_track_only() {
    use rizz_core::{Clip, ClipId, MediaId, MediaRef, Passthrough, Ticks, document::Blake3Hex};
    use rizz_persist::decode_json;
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
