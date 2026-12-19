//! Rack presets are an independent insertion path, even with default parameters.
mod common;
use rizz_core::{BuiltinKind, Passthrough, Rgb, Track, TrackId};
use rizz_engine::mix::MusicRack;
use serde_json::json;

#[test]
fn rack_stage_readers_belong_only_to_their_compiled_strip() {
    use common::{Proj, cfg, clip, track};
    use rizz_engine::{DspProcessorFactory, NoPlugins, compile};
    let mut scene = Proj::new();
    let asset = scene.mono(vec![0.; 96000]);
    let pattern = json!({"org.rizzdaw.pattern":{"instrument":"synth","version":1,"midi":{
        "version":1,"root":0,"bars":1,"step":240,"scale":"Major","tone":"Silk",
        "notes":[{"key":60,"velocity":100,"start":0,"duration":480}]
    }}});
    let rack = |bypass, enabled| {
        Passthrough::from_json(
            json!({(MusicRack::KEY):{
                "version":1,"name":"Two strips","bypass":bypass,"instrument":true,
                "labels":["1","2","3","4","5","6","7","8"],"macros":[0,0,0,0,0,0,0,0],
                "chains":[{"name":"Voice","mute":false,"gain_db":0,"pan":0,"tone":"Silk",
                    "keys":[0,127],"velocities":[1,127],"transpose":0,"swing":0,"beats":1,
                    "stages":[{"kind":BuiltinKind::Gate,"enabled":enabled,"params":{}}]}]
            }})
            .to_string(),
        )
    };
    let mut add = || {
        scene.add_track(
            track(vec![clip(asset, 0, 3840).with_passthrough(
                Passthrough::from_json(pattern.to_string()),
            )])
            .with_passthrough(rack(false, true)),
        )
    };
    let (a, b) = (add(), add());
    let read = |s: &Proj| {
        let plan = compile(&s.doc, &s.media, &DspProcessorFactory, &NoPlugins, cfg(512)).unwrap();
        [a, b].map(|id| plan.rack_stage_devices(&s.doc, id).collect::<Vec<_>>())
    };
    let [first, other] = read(&scene);
    assert_eq!((first.len(), other.len()), (1, 1));
    assert_ne!(first[0].0, other[0].0);
    assert_eq!(first[0], (first[0].0, BuiltinKind::Gate, true));
    scene.replace_track(scene.track(a).with_passthrough(rack(false, false)));
    let [disabled, unchanged] = read(&scene);
    assert_eq!(unchanged, other);
    assert!(disabled.iter().all(|entry| !entry.2));
    scene.replace_track(scene.track(a).with_passthrough(rack(true, true)));
    assert_eq!(read(&scene), [vec![], other]);
}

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
