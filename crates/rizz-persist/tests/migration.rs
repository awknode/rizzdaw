//! Migration pipeline fixtures (R-FILE-04): synthetic v0 → v1.
//!
//! Fixtures under `tests/fixtures/projects/` (repository root) are generated
//! by this test code: a missing file is written, an existing one is compared
//! (as parsed JSON) with the generated value. Set `RIZZ_REGEN_FIXTURES=1`
//! to rewrite them.

mod common;

use std::path::PathBuf;

use common::{TestCodec, sample_document};
use rizz_core::{BuiltinKind, DeviceKind, FadeShape};
use rizz_persist::migrate::{STEPS, v0_to_v1};
use rizz_persist::{Extensions, NoCodec, decode_json, decode_rizz, migrate, to_json_bytes};
use serde_json::{Value, json};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("projects")
}

/// Writes the fixture if missing (or when regenerating), else compares.
fn json_fixture(name: &str, value: &Value) {
    let path = fixtures_dir().join(name);
    let regen = std::env::var_os("RIZZ_REGEN_FIXTURES").is_some();
    if regen || !path.exists() {
        std::fs::create_dir_all(fixtures_dir()).unwrap();
        let mut text = serde_json::to_string_pretty(value).unwrap();
        text.push('\n');
        std::fs::write(&path, text).unwrap();
    }
    let on_disk: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        &on_disk, value,
        "fixture {name} is stale; set RIZZ_REGEN_FIXTURES=1"
    );
}

const H1: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
const H2: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0";

fn v0_input() -> Value {
    json!({
        "format": "rizzdaw-project",
        "version": 0,
        "writer": "0.0.1",
        "song": {
            "uuid": "00000000-0000-4000-8000-0000000000a0",
            "name": "Old Song",
            "created": "2025-01-02T03:04:05Z",
            "modified": "2025-06-07T08:09:10Z",
            "bpm": 128.0,
            "loop_beats": [4.0, 20.0],
            "looping": true,
            "pool": {
                "00000000-0000-4000-8000-0000000000b1": {
                    "file": "C:\\old\\kick.wav", "relative": "kick.wav", "digest": H1,
                    "ch": 2, "hz": 44100, "length": 88200
                },
                "00000000-0000-4000-8000-0000000000b2": {
                    "file": "C:\\old\\pad.wav", "relative": null, "digest": H2,
                    "ch": 1, "hz": 48000, "length": 480000
                }
            },
            "lanes": [
                {
                    "uuid": "00000000-0000-4000-8000-0000000000c1",
                    "title": "Beat",
                    "rgb": [255, 77, 141],
                    "fader_db": -3.0,
                    "balance": 0.25,
                    "muted": false,
                    "soloed": true,
                    "regions": [
                        {
                            "uuid": "00000000-0000-4000-8000-0000000000d1",
                            "source": "00000000-0000-4000-8000-0000000000b1",
                            "at_beats": 4.0, "beats": 8.0, "offset": 100, "gain": -1.5,
                            "fades": { "in": 0.5, "out": 1.0, "curve": "lin" }
                        }
                    ],
                    "fx": [
                        { "uuid": "00000000-0000-4000-8000-0000000000e1", "on": true, "kind": "filter",
                          "settings": { "mode": 1, "freq_hz": 250.0 } },
                        { "uuid": "00000000-0000-4000-8000-0000000000e2", "on": false, "kind": "gainpan",
                          "settings": {} }
                    ]
                },
                {
                    "uuid": "00000000-0000-4000-8000-0000000000c2",
                    "title": "Pad",
                    "rgb": [0, 128, 255],
                    "fader_db": null,
                    "regions": [
                        {
                            "uuid": "00000000-0000-4000-8000-0000000000d2",
                            "source": "00000000-0000-4000-8000-0000000000b2",
                            "at_beats": 0.0, "beats": 16.0, "offset": 0, "gain": 0.0,
                            "fades": { "in": 0.0, "out": 0.25, "curve": "eqp" }
                        }
                    ]
                }
            ],
            "main_out": {
                "fader_db": 1.5,
                "fx": [ { "uuid": "00000000-0000-4000-8000-0000000000e3", "kind": "comp",
                          "settings": { "ratio": 4.0 } } ]
            }
        }
    })
}

fn v1_expected() -> Value {
    json!({
        "rizz": "project",
        "schema_version": 1,
        "app_version": "0.0.1",
        "project": {
            "id": "00000000-0000-4000-8000-0000000000a0",
            "title": "Old Song",
            "created_utc": "2025-01-02T03:04:05Z",
            "modified_utc": "2025-06-07T08:09:10Z",
            "tempo_bpm": 128.0,
            "ppq": 960,
            "sample_rate_hint": 48000,
            "loop": { "enabled": true, "start_ticks": 3840, "end_ticks": 19200 },
            "media": [
                { "id": "00000000-0000-4000-8000-0000000000b1", "rel_path": "kick.wav",
                  "abs_path": "C:\\old\\kick.wav", "blake3": H1,
                  "channels": 2, "rate": 44100, "frames": 88200 },
                { "id": "00000000-0000-4000-8000-0000000000b2",
                  "abs_path": "C:\\old\\pad.wav", "blake3": H2,
                  "channels": 1, "rate": 48000, "frames": 480000 }
            ],
            "tracks": [
                {
                    "id": "00000000-0000-4000-8000-0000000000c1", "name": "Beat", "color": "#FF4D8D",
                    "kind": "audio", "volume_db": -3.0, "pan": 0.25, "mute": false, "solo": true,
                    "clips": [
                        { "id": "00000000-0000-4000-8000-0000000000d1",
                          "media": "00000000-0000-4000-8000-0000000000b1",
                          "start_ticks": 3840, "length_ticks": 7680, "source_offset_frames": 100,
                          "gain_db": -1.5, "fade_in_ticks": 480, "fade_out_ticks": 960,
                          "fade_shape": "linear" }
                    ],
                    "devices": [
                        { "id": "00000000-0000-4000-8000-0000000000e1", "enabled": true,
                          "type": "builtin.filter", "params": { "mode": 1, "freq_hz": 250.0 } },
                        { "id": "00000000-0000-4000-8000-0000000000e2", "enabled": false,
                          "type": "builtin.gain_pan", "params": {} }
                    ]
                },
                {
                    "id": "00000000-0000-4000-8000-0000000000c2", "name": "Pad", "color": "#0080FF",
                    "kind": "audio", "volume_db": "-inf", "pan": 0.0, "mute": false, "solo": false,
                    "clips": [
                        { "id": "00000000-0000-4000-8000-0000000000d2",
                          "media": "00000000-0000-4000-8000-0000000000b2",
                          "start_ticks": 0, "length_ticks": 15360, "source_offset_frames": 0,
                          "gain_db": 0.0, "fade_in_ticks": 0, "fade_out_ticks": 240,
                          "fade_shape": "equal_power" }
                    ],
                    "devices": []
                }
            ],
            "master": {
                "volume_db": 1.5,
                "devices": [
                    { "id": "00000000-0000-4000-8000-0000000000e3", "enabled": true,
                      "type": "builtin.compressor", "params": { "ratio": 4.0 } }
                ]
            },
            "extensions": {}
        }
    })
}

#[test]
fn pipeline_has_ordered_steps() {
    assert_eq!(STEPS.len(), 2);
    assert_eq!(STEPS[0].0, 0);
    assert_eq!(STEPS[1].0, 1);
}

#[test]
fn v0_fixture_migrates_to_expected_v1() {
    let input = v0_input();
    let expected = v1_expected();
    json_fixture("v0-synthetic.json", &input);
    json_fixture("v0-synthetic.expected-v1.json", &expected);
    assert_eq!(v0_to_v1(input.clone()).unwrap(), expected);
    assert_eq!(migrate(input, 0, 1).unwrap(), expected);
}

#[test]
fn legacy_steps_are_lossless_and_do_not_claim_backing_provenance() {
    let mut expected = v1_expected();
    expected["schema_version"] = json!(2);
    assert_eq!(migrate(v0_input(), 0, 2).unwrap(), expected);
    let mut v1 = v1_expected();
    let track = &mut v1["project"]["tracks"][0];
    track["org.rizzdaw.mix"] = json!({"version": 7, "unknown": [null, 3]});
    track["clips"][0]["org.rizzdaw.pattern"] = json!({"version": 9, "nested": {"a": true}});
    track["clips"][0]["org.rizzdaw.comp.v1"] = json!(["unknown", "pass"]);
    let migrated = migrate(v1.clone(), 1, 2).unwrap();
    v1["schema_version"] = json!(2);
    assert_eq!(migrated, v1);
    let loaded = decode_json(&serde_json::to_vec(&migrated).unwrap(), &TestCodec).unwrap();
    let out =
        rizz_persist::project::to_json_value(&loaded.document, &Extensions::default(), &TestCodec)
            .unwrap();
    for field in ["org.rizzdaw.mix", "clips"] {
        assert_eq!(
            out["project"]["tracks"][0][field],
            v1["project"]["tracks"][0][field]
        );
    }
    assert_eq!(out["project"]["media"], v1["project"]["media"]);
    assert!(migrate(json!({}), 1, 2).is_err());
}

#[test]
fn v0_file_opens_as_document() {
    let bytes = serde_json::to_vec(&v0_input()).unwrap();
    let loaded = decode_json(&bytes, &TestCodec).unwrap();
    assert_eq!(loaded.source_schema_version, 0);
    assert!(!loaded.read_only);
    let doc = &loaded.document;
    assert_eq!(doc.meta().title, "Old Song");
    assert_eq!(doc.meta().app_version, "0.0.1");
    assert_eq!(doc.tempo().get(), 128.0);
    assert_eq!(
        doc.loop_range().map(|(s, e)| (s.get(), e.get())),
        Some((3840, 19_200))
    );
    assert!(doc.loop_enabled());
    assert_eq!(doc.media().len(), 2);
    let beat = &doc.tracks()[0];
    assert_eq!(beat.volume_db().get(), -3.0);
    assert_eq!(beat.pan(), 0.25);
    let clip = &beat.clips()[0];
    assert_eq!((clip.start().get(), clip.length().get()), (3840, 7680));
    assert_eq!((clip.fade_in().get(), clip.fade_out().get()), (480, 960));
    assert_eq!(clip.fade_shape(), FadeShape::Linear);
    assert_eq!(clip.source_offset().get(), 100);
    assert_eq!(
        beat.devices()[0].kind(),
        &DeviceKind::Builtin(BuiltinKind::Filter)
    );
    assert_eq!(beat.devices()[0].params().get("mode"), Some(1.0));
    assert!(!beat.devices()[1].enabled());
    assert_eq!(doc.tracks()[1].volume_db().get(), f32::NEG_INFINITY);
    assert_eq!(doc.master().volume_db().get(), 1.5);

    // Saving a migrated file writes schema v2 with the codec's tokens.
    let out: Value =
        serde_json::from_slice(&to_json_bytes(doc, &loaded.extensions, &TestCodec, false).unwrap())
            .unwrap();
    assert_eq!(out["schema_version"], 2);
    assert_eq!(
        out["project"]["tracks"][0]["devices"][0]["params"]["mode"],
        "high_pass"
    );
    // ...and a v0 file inside a container works the same.
    let c = rizz_persist::container::encode(&bytes).unwrap();
    assert_eq!(*decode_rizz(&c, &NoCodec).unwrap().document, **doc);
}

#[test]
fn bad_v0_is_a_migration_error() {
    let mut v = v0_input();
    v["song"]["lanes"][0]["fx"][0]["kind"] = json!("reverb");
    let err = decode_json(&serde_json::to_vec(&v).unwrap(), &NoCodec).unwrap_err();
    assert!(
        matches!(err, rizz_persist::PersistError::Migration(_)),
        "{err:?}"
    );
}

/// The current-format sample project, as `.rizz.json` and `.rizz`, kept as
/// a regression fixture (future migrations must keep loading it).
#[test]
fn sample_v1_fixture() {
    let doc = sample_document();
    let mut json: Value = serde_json::from_slice(
        &to_json_bytes(&doc, &Extensions::default(), &TestCodec, true).unwrap(),
    )
    .unwrap();
    assert_eq!(json["schema_version"], 2);
    json["schema_version"] = json!(1);
    json_fixture("sample-v1.rizz.json", &json);
    let on_disk = std::fs::read(fixtures_dir().join("sample-v1.rizz.json")).unwrap();
    assert_eq!(*decode_json(&on_disk, &TestCodec).unwrap().document, doc);

    let rizz_path = fixtures_dir().join("sample-v1.rizz");
    if std::env::var_os("RIZZ_REGEN_FIXTURES").is_some() || !rizz_path.exists() {
        std::fs::write(
            &rizz_path,
            rizz_persist::container::encode(&serde_json::to_vec(&json).unwrap()).unwrap(),
        )
        .unwrap();
    }
    let loaded = decode_rizz(&std::fs::read(&rizz_path).unwrap(), &TestCodec).unwrap();
    assert_eq!(*loaded.document, doc);
}
