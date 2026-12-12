//! Reopening a file leaves a compatibility side map alongside the editable track.
//! A user disconnect must survive saving with that original map still present.
use rizz_engine::mix::Patch;
use rizz_persist::{mapping::NoCodec, project};
use serde_json::{Value, json};
use std::sync::Arc;

const SONG: &str = include_str!("../../../examples/afterglow/Afterglow-Mix.rizz.json");

#[test]
fn disconnect_remains_disconnected_with_original_side_map() {
    let mut file: Value = serde_json::from_str(SONG).unwrap();
    let future = json!({"labels": ["blue", "red"], "rate": 123.0000001});
    file["project"]["tracks"][0]["future"] = future.clone();
    let loaded = project::decode_json_value(file, &NoCodec).unwrap();
    let mut tracks = loaded.document.tracks().to_vec();
    assert!(Patch::read(&tracks[0]).unwrap().output.is_some());
    tracks[0] = Arc::new(Patch::default().apply(&tracks[0]).unwrap());
    let changed = (*loaded.document).clone().with_tracks(tracks);
    let bytes = project::encode_rizz(&changed, &loaded.extensions, &NoCodec).unwrap();
    let reopened = project::decode_rizz(&bytes, &NoCodec).unwrap();
    let track = &reopened.document.tracks()[0];
    assert_eq!(Patch::read(track).unwrap(), Patch::default());
    let json: Value = serde_json::from_str(track.passthrough().as_json().unwrap()).unwrap();
    assert_eq!(json["future"], future);
}
