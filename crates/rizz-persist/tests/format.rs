//! `.rizz` / `.rizz.json` format tests (R-FILE-01, R-FILE-04, R-PLUG-04, §5.2).

mod common;

use common::{TempDir, TestCodec, sample_document};
use rizz_core::{DeviceKind, Document};
use rizz_persist::container::{self, ContainerError};
use rizz_persist::{
    Extensions, LoadWarning, NoCodec, PersistError, READ_ONLY_BANNER, SaveOptions, decode_any,
    decode_json, decode_rizz, encode_rizz, open_project, save_atomic, to_json_bytes,
};
use serde_json::{Value, json};

fn sample_json() -> Value {
    serde_json::from_slice(
        &to_json_bytes(
            &sample_document(),
            &Extensions::default(),
            &TestCodec,
            false,
        )
        .unwrap(),
    )
    .unwrap()
}

#[test]
fn rizz_round_trip_sample() {
    let doc = sample_document();
    let bytes = encode_rizz(&doc, &Extensions::default(), &TestCodec).unwrap();
    let loaded = decode_rizz(&bytes, &TestCodec).unwrap();
    assert_eq!(*loaded.document, doc);
    assert!(loaded.extensions.is_empty());
    assert!(!loaded.read_only);
    assert_eq!(loaded.source_schema_version, 1);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
}

#[test]
fn json_debug_round_trip_and_open_accepts_both() {
    let dir = TempDir::new("json");
    let doc = sample_document();
    let ext = Extensions::default();
    let json_path = dir.join("song.rizz.json");
    let rizz_path = dir.join("song.rizz");
    save_atomic(&json_path, &doc, &ext, &TestCodec, &SaveOptions::default()).unwrap();
    save_atomic(&rizz_path, &doc, &ext, &TestCodec, &SaveOptions::default()).unwrap();
    // The debug export is plain, pretty UTF-8 JSON.
    let text = std::fs::read_to_string(&json_path).unwrap();
    assert!(text.starts_with("{\n"));
    assert!(text.contains("\"schema_version\": 1"));
    assert!(container::has_magic(&std::fs::read(&rizz_path).unwrap()));
    for p in [&json_path, &rizz_path] {
        let loaded = open_project(p, &TestCodec).unwrap();
        assert_eq!(*loaded.document, doc);
    }
    // Content sniffing, not the extension, decides.
    let renamed = dir.join("actually-json.rizz");
    std::fs::copy(&json_path, &renamed).unwrap();
    assert_eq!(*open_project(&renamed, &TestCodec).unwrap().document, doc);
}

#[test]
fn project_sniff_accepts_one_utf8_marker_before_json_whitespace() {
    let doc = sample_document();
    let json = to_json_bytes(&doc, &Extensions::default(), &TestCodec, true).unwrap();
    let marked = |prefix: &[u8]| decode_any(&[prefix, &json].concat(), &TestCodec);
    for prefix in ["\u{feff}\r\n", "\u{feff}\t ", " \n\u{feff}\r\n"] {
        assert_eq!(*marked(prefix.as_bytes()).unwrap().document, doc);
    }
    for invalid in ["\u{feff}\u{feff}", "\u{feff}\x0c"] {
        assert!(marked(invalid.as_bytes()).is_err());
    }
    assert!(matches!(
        decode_any("\u{feff}\r\n{broken".as_bytes(), &TestCodec),
        Err(PersistError::Json(_))
    ));
    let binary = encode_rizz(&doc, &Extensions::default(), &TestCodec).unwrap();
    for payload in [b"[]".as_slice(), binary.as_slice()] {
        let bytes = ["\u{feff}".as_bytes(), payload].concat();
        assert!(matches!(
            decode_any(&bytes, &TestCodec),
            Err(PersistError::Container(ContainerError::BadMagic))
        ));
    }
}

#[test]
fn json_field_names_match_spec() {
    let v = sample_json();
    assert_eq!(v["rizz"], "project");
    assert_eq!(v["schema_version"], 1);
    assert_eq!(v["app_version"], "0.1.0");
    let p = &v["project"];
    assert_eq!(p["id"], "5a5a0000-0000-4000-8000-000000000028");
    assert_eq!(p["title"], "My Song");
    assert_eq!(p["created_utc"], "2026-12-11T10:00:00Z");
    assert_eq!(p["modified_utc"], "2026-12-11T11:30:00Z");
    assert_eq!(p["tempo_bpm"], 128.5);
    assert_eq!(p["ppq"], 960);
    assert_eq!(p["sample_rate_hint"], 44_100);
    assert_eq!(
        p["loop"],
        json!({"enabled": true, "start_ticks": 0, "end_ticks": 15360})
    );
    let m = &p["media"][0];
    assert_eq!(m["rel_path"], "kick.wav");
    assert_eq!(m["abs_path"], "C:\\audio\\kick.wav");
    assert_eq!(m["blake3"].as_str().unwrap().len(), 64);
    assert_eq!(
        (
            m["channels"].clone(),
            m["rate"].clone(),
            m["frames"].clone()
        ),
        (json!(2), json!(48000), json!(96000))
    );
    assert!(p["media"][1].get("rel_path").is_none());
    let t = &p["tracks"][0];
    assert_eq!(t["name"], "Drums");
    assert_eq!(t["color"], "#FF4D8D");
    assert_eq!(t["kind"], "audio");
    assert_eq!(t["volume_db"], -1.25);
    assert_eq!(t["pan"], -0.5);
    assert_eq!(
        (t["mute"].clone(), t["solo"].clone()),
        (json!(false), json!(true))
    );
    let c = &t["clips"][0];
    assert_eq!(c["media"], m["id"]);
    assert_eq!(c["start_ticks"], 0);
    assert_eq!(c["length_ticks"], 3840);
    assert_eq!(c["source_offset_frames"], 100);
    assert_eq!(c["gain_db"], -3.5);
    assert_eq!(c["fade_in_ticks"], 120);
    assert_eq!(c["fade_out_ticks"], 240);
    assert_eq!(c["fade_shape"], "linear");
    assert_eq!(c["name"], "Kick 1");
    assert_eq!(c["color"], "#010203");
    // -inf dB as the string "-inf".
    assert_eq!(p["tracks"][1]["volume_db"], "-inf");
    assert_eq!(p["tracks"][1]["clips"][0]["gain_db"], "-inf");
    assert_eq!(p["tracks"][1]["clips"][0]["fade_shape"], "equal_power");
    let f = &t["devices"][0];
    assert_eq!(f["type"], "builtin.filter");
    assert_eq!(f["enabled"], true);
    // Enumerated param written as its token via the codec (decision T-12/3).
    assert_eq!(f["params"]["mode"], "band_pass");
    assert_eq!(f["params"]["freq_hz"], 1000.0);
    assert_eq!(f["params"]["q"], 0.75);
    let clap = &t["devices"][1];
    assert_eq!(clap["type"], "clap");
    assert_eq!(clap["enabled"], false);
    assert_eq!(clap["plugin_id"], "com.example.gain");
    assert_eq!(clap["plugin_name"], "Example Gain");
    assert_eq!(clap["instance"], "5a5a0000-0000-4000-8000-000000000016");
    assert_eq!(clap["state_b64"], "AAEC//4q");
    assert!(clap.get("params").is_none());
    assert_eq!(p["master"]["volume_db"], 2.0);
    assert_eq!(p["master"]["devices"][0]["type"], "builtin.compressor");
    assert_eq!(p["extensions"], json!({}));
}

#[test]
fn enum_params_without_codec_are_numbers() {
    let bytes = to_json_bytes(&sample_document(), &Extensions::default(), &NoCodec, false).unwrap();
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        v["project"]["tracks"][0]["devices"][0]["params"]["mode"],
        2.0
    );
    let loaded = decode_json(&bytes, &NoCodec).unwrap();
    assert_eq!(*loaded.document, sample_document());
}

/// The §5.2 example (placeholders replaced by concrete values).
#[test]
#[allow(clippy::approx_constant)] // 0.7071 is the literal from the spec example
fn spec_example_loads() {
    let text = r##"{
      "rizz": "project", "schema_version": 1, "app_version": "0.1.0",
      "project": {
        "id": "11111111-1111-4111-8111-111111111111", "title": "My Song",
        "created_utc": "2026-12-11T10:00:00Z", "modified_utc": "2026-12-11T10:05:00Z",
        "tempo_bpm": 120.0, "ppq": 960,
        "loop": { "enabled": false, "start_ticks": 0, "end_ticks": 15360 },
        "media": [ { "id": "22222222-2222-4222-8222-222222222222", "rel_path": "kick.wav",
                     "abs_path": "C:\\music\\kick.wav",
                     "blake3": "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
                     "channels": 2, "rate": 48000, "frames": 123456 } ],
        "tracks": [ { "id": "33333333-3333-4333-8333-333333333333", "name": "Drums", "color": "#FF4D8D",
                      "kind": "audio", "volume_db": 0.0, "pan": 0.0, "mute": false, "solo": false,
                      "clips": [ { "id": "44444444-4444-4444-8444-444444444444",
                                   "media": "22222222-2222-4222-8222-222222222222",
                                   "start_ticks": 0, "length_ticks": 3840,
                                   "source_offset_frames": 0, "gain_db": 0.0,
                                   "fade_in_ticks": 0, "fade_out_ticks": 0, "fade_shape": "equal_power" } ],
                      "devices": [ { "id": "55555555-5555-4555-8555-555555555555", "enabled": true,
                                     "type": "builtin.filter",
                                     "params": { "mode": "low_pass", "freq_hz": 1000.0, "q": 0.7071 } },
                                   { "id": "66666666-6666-4666-8666-666666666666", "enabled": true,
                                     "type": "clap", "plugin_id": "com.example.gain",
                                     "plugin_name": "Example Gain", "state_b64": "AQID" } ] } ],
        "master": { "volume_db": 0.0, "devices": [] },
        "extensions": {}
      }
    }"##;
    let loaded = decode_json(text.as_bytes(), &TestCodec).unwrap();
    let doc = &loaded.document;
    assert_eq!(doc.meta().title, "My Song");
    assert_eq!(doc.tempo().get(), 120.0);
    assert_eq!(doc.sample_rate_hint(), 48_000, "default when absent");
    assert!(!doc.loop_enabled());
    assert_eq!(doc.loop_range().unwrap().1.get(), 15_360);
    let t = &doc.tracks()[0];
    assert_eq!(t.clips()[0].length().get(), 3840);
    let f = t.devices()[0].params();
    assert_eq!(f.get("mode"), Some(0.0));
    assert_eq!(f.get("freq_hz"), Some(1000.0));
    assert_eq!(f.get("q"), Some(0.7071));
    match t.devices()[1].kind() {
        DeviceKind::Clap {
            plugin_id,
            plugin_name,
            state,
            ..
        } => {
            assert_eq!(plugin_id, "com.example.gain");
            assert_eq!(plugin_name, "Example Gain");
            assert_eq!(state.as_ref().unwrap().as_bytes(), &[1, 2, 3]);
        }
        DeviceKind::Builtin(_) => panic!("expected clap"),
    }
    // The example omits `instance`; a fresh one is assigned with a warning.
    assert!(
        loaded
            .warnings
            .iter()
            .any(|w| matches!(w, LoadWarning::MissingPluginInstance { .. }))
    );
}

/// R-PLUG-04: the state blob survives load → re-save → load untouched, even
/// though no plugin is available here ("missing plugin" passthrough).
#[test]
fn plugin_state_blob_survives_resave() {
    let doc = sample_document();
    let b1 = encode_rizz(&doc, &Extensions::default(), &TestCodec).unwrap();
    let l1 = decode_rizz(&b1, &TestCodec).unwrap();
    let b2 = encode_rizz(&l1.document, &l1.extensions, &TestCodec).unwrap();
    assert_eq!(b1, b2, "re-save is byte-identical");
    let l2 = decode_rizz(&b2, &TestCodec).unwrap();
    let DeviceKind::Clap { state, .. } = l2.document.tracks()[0].devices()[1].kind() else {
        panic!()
    };
    assert_eq!(state.as_ref().unwrap().as_bytes(), &[0, 1, 2, 255, 254, 42]);
}

#[test]
fn damaged_files_rejected_with_specific_error() {
    let good = encode_rizz(&sample_document(), &Extensions::default(), &TestCodec).unwrap();
    let check = |mutate: &dyn Fn(&mut Vec<u8>), expected: &dyn Fn(&PersistError) -> bool| {
        let mut b = good.clone();
        mutate(&mut b);
        let e = decode_rizz(&b, &TestCodec).unwrap_err();
        assert!(expected(&e), "unexpected error {e:?}");
        assert!(
            e.to_string().starts_with("Invalid or damaged project"),
            "{e}"
        );
    };
    check(&|b| b[3] = b'!', &|e| {
        *e == PersistError::Container(ContainerError::BadMagic)
    });
    check(&|b| b[30] ^= 1, &|e| {
        *e == PersistError::Container(ContainerError::HashMismatch)
    });
    check(&|b| b[49] ^= 1, &|e| {
        matches!(
            e,
            PersistError::Container(ContainerError::LengthMismatch { .. })
        )
    });
    check(&|b| b[8] = 9, &|e| {
        *e == PersistError::Container(ContainerError::UnsupportedVersion(9))
    });
    check(&|b| b.truncate(40), &|e| {
        *e == PersistError::Container(ContainerError::Truncated(40))
    });
    // decode_any also routes container damage to the container error.
    let mut b = good.clone();
    b[30] ^= 1;
    assert_eq!(
        decode_any(&b, &TestCodec).unwrap_err(),
        PersistError::Container(ContainerError::HashMismatch)
    );
    assert_eq!(
        decode_any(b"garbage!garbage!", &TestCodec).unwrap_err(),
        PersistError::Container(ContainerError::BadMagic)
    );
}

#[test]
fn valid_container_with_bad_json_is_rejected() {
    let c = container::encode(b"{not json").unwrap();
    assert!(matches!(
        decode_rizz(&c, &NoCodec),
        Err(PersistError::Json(_))
    ));
    let c = container::encode(br#"{"rizz":"preset","schema_version":1}"#).unwrap();
    assert_eq!(
        decode_rizz(&c, &NoCodec).unwrap_err(),
        PersistError::NotAProject
    );
    let c = container::encode(br#"{"rizz":"project"}"#).unwrap();
    assert_eq!(
        decode_rizz(&c, &NoCodec).unwrap_err(),
        PersistError::MissingSchemaVersion
    );
}

#[test]
fn invariant_violations_are_refused() {
    // fade_in + fade_out > length.
    let mut v = sample_json();
    v["project"]["tracks"][0]["clips"][0]["fade_in_ticks"] = json!(4000);
    assert!(matches!(
        decode_json(&serde_json::to_vec(&v).unwrap(), &TestCodec),
        Err(PersistError::Document { .. })
    ));
    // Clip referencing unknown media.
    let mut v = sample_json();
    v["project"]["tracks"][0]["clips"][0]["media"] = json!("99999999-9999-4999-8999-999999999999");
    assert!(matches!(
        decode_json(&serde_json::to_vec(&v).unwrap(), &TestCodec),
        Err(PersistError::Invalid(_))
    ));
    // Duplicate ids.
    let mut v = sample_json();
    v["project"]["tracks"][1]["id"] = v["project"]["tracks"][0]["id"].clone();
    assert!(matches!(
        decode_json(&serde_json::to_vec(&v).unwrap(), &TestCodec),
        Err(PersistError::Invalid(_))
    ));
    // Unknown enum strings / types.
    for (path, val) in [("fade_shape", json!("cubic")), ("length_ticks", json!(0))] {
        let mut v = sample_json();
        v["project"]["tracks"][0]["clips"][0][path] = val;
        assert!(decode_json(&serde_json::to_vec(&v).unwrap(), &TestCodec).is_err());
    }
    let mut v = sample_json();
    v["project"]["tracks"][0]["devices"][0]["type"] = json!("builtin.future_effect");
    assert!(matches!(
        decode_json(&serde_json::to_vec(&v).unwrap(), &TestCodec),
        Err(PersistError::InvalidValue(_))
    ));
    let mut v = sample_json();
    v["project"]["tempo_bpm"] = json!(5.0);
    assert!(decode_json(&serde_json::to_vec(&v).unwrap(), &TestCodec).is_err());
    let mut v = sample_json();
    v["project"]["ppq"] = json!(480);
    assert!(decode_json(&serde_json::to_vec(&v).unwrap(), &TestCodec).is_err());
    let mut v = sample_json();
    v["project"]["tracks"][0]["devices"][1]["state_b64"] = json!("@@not base64@@");
    assert!(decode_json(&serde_json::to_vec(&v).unwrap(), &TestCodec).is_err());
}

/// R-FILE-04: unknown fields at a known version survive a re-save.
#[test]
fn unknown_fields_are_preserved() {
    let mut v = sample_json();
    v["future_root"] = json!({"a": 1});
    v["project"]["future_project"] = json!([1, 2, 3]);
    v["project"]["extensions"] = json!({"com.example.ext": {"x": true}});
    v["project"]["loop"]["future_loop"] = json!("l");
    v["project"]["master"]["future_master"] = json!(null);
    v["project"]["media"][0]["future_media"] = json!(7);
    v["project"]["tracks"][0]["future_track"] = json!({"nested": [1, {"b": 2}]});
    v["project"]["tracks"][0]["clips"][0]["future_clip"] = json!(1.5);
    v["project"]["tracks"][0]["devices"][1]["future_device"] = json!("d");
    v["project"]["tracks"][0]["devices"][0]["params"]["future_mode"] = json!("warp");
    v["project"]["tracks"][0]["devices"][0]["params"]["future_obj"] = json!({"k": 1});
    v["project"]["master"]["devices"][0]["future_device"] = json!([false, null]);
    v["project"]["master"]["devices"][0]["params"]["future_obj"] = json!({"k": [1, 2]});

    let loaded = decode_json(&serde_json::to_vec(&v).unwrap(), &TestCodec).unwrap();
    assert_ne!(*loaded.document, sample_document());
    assert!(!loaded.document.passthrough().is_empty());
    assert!(!loaded.document.master().passthrough().is_empty());
    assert!(
        !loaded
            .document
            .media()
            .values()
            .next()
            .unwrap()
            .passthrough()
            .is_empty()
    );
    let track = &loaded.document.tracks()[0];
    assert!(!track.passthrough().is_empty());
    assert!(!track.clips()[0].passthrough().is_empty());
    assert!(!track.devices()[0].passthrough().is_empty());
    assert!(!track.devices()[1].passthrough().is_empty());
    assert!(!loaded.extensions.is_empty());
    assert_eq!(
        loaded
            .warnings
            .iter()
            .filter(|w| matches!(w, LoadWarning::UninterpretedParam { .. }))
            .count(),
        3
    );

    // Re-save via an edited document: the unknown fields are still there.
    let edited: Document = (*loaded.document).clone().with_sample_rate_hint(96_000);
    let bytes = encode_rizz(&edited, &loaded.extensions, &TestCodec).unwrap();
    drop(loaded);
    assert_eq!(
        bytes,
        encode_rizz(&edited, &Extensions::default(), &TestCodec).unwrap()
    );
    assert_eq!(*decode_rizz(&bytes, &TestCodec).unwrap().document, edited);
    let out: Value = serde_json::from_slice(&container::decode(&bytes).unwrap()).unwrap();
    let mut expected = v.clone();
    expected["project"]["sample_rate_hint"] = json!(96_000);
    assert_eq!(out, expected);
}

#[test]
fn unknown_fields_of_deleted_entities_are_dropped() {
    let mut v = sample_json();
    v["project"]["tracks"][1]["future_track"] = json!(1);
    let loaded = decode_json(&serde_json::to_vec(&v).unwrap(), &TestCodec).unwrap();
    let doc = (*loaded.document)
        .clone()
        .with_tracks(vec![loaded.document.tracks()[0].clone()]);
    let out: Value = serde_json::from_slice(
        &to_json_bytes(&doc, &loaded.extensions, &TestCodec, false).unwrap(),
    )
    .unwrap();
    assert_eq!(out["project"]["tracks"].as_array().unwrap().len(), 1);
    assert!(out["project"]["tracks"][0].get("future_track").is_none());
}

/// R-FILE-04: a newer schema opens read-only and refuses to save.
#[test]
fn newer_schema_opens_read_only() {
    let dir = TempDir::new("newer");
    let mut v = sample_json();
    v["schema_version"] = json!(2);
    v["project"]["new_v2_thing"] = json!({"x": 1});
    let bytes = container::encode(&serde_json::to_vec(&v).unwrap()).unwrap();
    let loaded = decode_rizz(&bytes, &TestCodec).unwrap();
    assert!(loaded.read_only);
    assert_eq!(loaded.source_schema_version, 2);
    assert_eq!(loaded.extensions.newer_schema, Some(2));
    assert_eq!(loaded.document.tracks(), sample_document().tracks());
    assert_eq!(
        READ_ONLY_BANNER,
        "Created with a newer RizzDAW; saving is disabled."
    );
    assert_eq!(
        encode_rizz(&loaded.document, &loaded.extensions, &TestCodec).unwrap_err(),
        PersistError::ReadOnly
    );
    assert_eq!(
        encode_rizz(&sample_document(), &loaded.extensions, &TestCodec).unwrap_err(),
        PersistError::ReadOnly
    );
    let edited = (*loaded.document).clone().with_sample_rate_hint(96_000);
    drop(loaded);
    let target = dir.join("newer.rizz");
    std::fs::write(&target, &bytes).unwrap();
    let err = save_atomic(
        &target,
        &edited,
        &Extensions::default(),
        &TestCodec,
        &SaveOptions::default(),
    )
    .unwrap_err();
    assert_eq!(err.step, rizz_persist::SaveStep::Serialize);
    assert_eq!(
        err.kind,
        rizz_persist::SaveErrorKind::Encode(PersistError::ReadOnly)
    );
    assert_eq!(std::fs::read(&target).unwrap(), bytes);
    assert_eq!(common::dir_entries(dir.path()), vec!["newer.rizz"]);

    // A newer file that does not even fit the v1 shape is refused clearly.
    let mut v = sample_json();
    v["schema_version"] = json!(3);
    v["project"]["tracks"] = json!("restructured");
    assert_eq!(
        decode_json(&serde_json::to_vec(&v).unwrap(), &TestCodec).unwrap_err(),
        PersistError::UnsupportedNewerSchema {
            found: 3,
            supported: 1
        }
    );
}

/// Decision T-12/4: non-finite params are dropped on load with a warning
/// and never written.
#[test]
fn non_finite_params() {
    let mut v = sample_json();
    // 1e39 overflows f32 to +inf.
    v["project"]["tracks"][0]["devices"][0]["params"]["freq_hz"] = json!(1e39);
    let loaded = decode_json(&serde_json::to_vec(&v).unwrap(), &TestCodec).unwrap();
    assert_eq!(
        loaded.document.tracks()[0].devices()[0]
            .params()
            .get("freq_hz"),
        None
    );
    assert!(loaded.warnings.contains(&LoadWarning::NonFiniteParam {
        device: "5a5a0000-0000-4000-8000-000000000014".into(),
        key: "freq_hz".into()
    }));

    let doc = sample_document();
    let bad_dev = (*doc.tracks()[0].devices()[0])
        .clone()
        .with_params(rizz_core::ParamValues::new().with("q", f32::NAN));
    let bad_track = (*doc.tracks()[0])
        .clone()
        .with_devices(vec![bad_dev.into()]);
    let bad = doc.with_tracks(vec![bad_track.into()]);
    assert!(matches!(
        encode_rizz(&bad, &Extensions::default(), &TestCodec),
        Err(PersistError::NonFiniteParam { .. })
    ));
}
