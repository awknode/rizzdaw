//! Rack presets are an independent insertion path, even with default parameters.
use rizz_core::{BuiltinKind, Passthrough, Rgb, Track, TrackId};
use rizz_engine::mix::MusicRack;
use serde_json::json;

#[test]
fn a_parameterless_preset_cannot_admit_a_reserved_stage() {
    let mut rack = json!({
        "version":1,"name":"Lead","bypass":false,"instrument":false,
        "labels":["1","2","3","4","5","6","7","8"],"macros":[0,0,0,0,0,0,0,0],
        "chains":[{"name":"Wet","mute":false,"gain_db":0,"pan":0,"tone":"Silk",
            "keys":[0,127],"velocities":[1,127],"transpose":0,"swing":0,"beats":1,
            "stages":[{"kind":"filter","enabled":true,"params":{}}]}]
    });
    let track = |rack: &serde_json::Value| {
        let data = json!({(MusicRack::KEY):rack,"vendor":{"preserve":true}});
        Track::new(TrackId::new(), "Lead", Rgb::new(1, 2, 3))
            .with_passthrough(Passthrough::from_json(data.to_string()))
    };
    assert!(MusicRack::read(&track(&rack)).unwrap().is_some());
    for kind in BuiltinKind::ALL {
        if rizz_dsp::builtin_params(kind).is_empty() {
            rack["chains"][0]["stages"][0]["kind"] = json!(kind);
            let unsupported = track(&rack);
            let error = MusicRack::read(&unsupported).unwrap_err();
            assert!(error.contains(kind.label()), "{error}");
        }
    }
}
