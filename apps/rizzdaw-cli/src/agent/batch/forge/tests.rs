use super::*;
use crate::agent::batch::execute;
use rizz_core::{
    Clip, ClipId, MediaId, MediaRef, Passthrough, ProjectMeta, Rgb, Ticks, document::Blake3Hex,
};
use rizz_engine::forge_score::{KEY, LIVE_MIDI_KEY};
use rizzdaw_cli::Staging;

fn project() -> Value {
    let id = MediaId::new();
    let media = MediaRef::new(
        id,
        "missing.wav",
        Blake3Hex::new("00".repeat(32)).unwrap(),
        2,
        48_000,
        96_000,
    )
    .unwrap();
    let mut track = Track::new(TrackId::new(), "Lead", Rgb::new(10, 20, 30));
    for (start, key) in [(0, 60), (120, 67)] {
        let fields = json!({"future":key,"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
            "version":1,"bars":1,"step":240,"root":0,"scale":"Major","tone":"Silk",
            "notes":[{"key":key,"start":0,"duration":480,"velocity":90}]}}});
        let clip = Clip::new(ClipId::new(), id, Ticks(start), Ticks(3840))
            .unwrap()
            .with_passthrough(Passthrough::from_json(fields.to_string()));
        track = track.with_clip(clip.into());
    }
    let doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Editable MIDI",
        "2026-12-19T00:00:00Z",
        "1.0.0",
    ))
    .with_media(media.into())
    .with_track(track.into());
    let mut data =
        rizz_persist::project::to_json_value(&doc, &Default::default(), &BuiltinParamCodec)
            .unwrap();
    let lead = &mut data["project"]["tracks"][0];
    lead[LIVE_MIDI_KEY] = json!(1);
    lead[SLOT] = json!({"version":1,"enabled":true,"id":DeviceId::new(),
        "patch":{"version":1,"set":{"filter1.cutoff":0.4}}});
    lead["future"] = json!({"keep":true});
    data
}

#[test]
fn missing_factory_selection_cannot_replace_an_embedded_custom_sound() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let source = dir.path().join("source.rizz.json");
    let recipe = dir.path().join("recipe.json");
    let output = dir.path().join("out.rizz");
    let mut data = project();
    let name = "User / Midnight Reed";
    // Start from an existing factory identity and replace exactly that field.
    // An absent key or a no-op mutation must fail before exercising the loader.
    let patch = &mut data["project"]["tracks"][0][SLOT]["patch"];
    patch["preset"] = json!("Ballast");
    let original = data.clone();
    let preset = data["project"]["tracks"][0][SLOT]["patch"]
        .get_mut("preset")
        .unwrap();
    assert_eq!(preset.as_str(), Some("Ballast"));
    *preset = json!(name);
    assert_ne!(original, data);
    fs::write(&source, data.to_string()).unwrap();
    let mutated: Value = serde_json::from_slice(&fs::read(&source).unwrap()).unwrap();
    assert_eq!(
        mutated["project"]["tracks"][0][SLOT]["patch"]["preset"],
        name
    );
    let actions = json!({"version":1,"actions":[
        {"op":"forge","track":"Lead","preset":name,"set":{"osc1.pos":0.25}}
    ]});
    fs::write(&recipe, actions.to_string()).unwrap();
    for target in [None, Some(output.as_path())] {
        let err = execute(&source, &recipe, target).unwrap_err();
        assert!(err.message.contains(name), "{}", err.message);
        assert!(err.message.contains("forge_presets"), "{}", err.message);
        assert!(err.message.contains("User presets"), "{}", err.message);
        assert!(!output.exists());
    }
    assert_eq!(fs::read_to_string(&source).unwrap(), data.to_string());

    // The same ID is provenance in a saved patch, not a dependency.
    let mut edit = actions;
    assert_eq!(
        edit["actions"][0].as_object_mut().unwrap().remove("preset"),
        Some(json!(name))
    );
    fs::write(&recipe, edit.to_string()).unwrap();
    let result =
        execute(&source, &recipe, Some(&output)).unwrap_or_else(|e| panic!("{}", e.message));
    let slot = &result["state"]["tracks"][0]["forge"];
    assert_eq!(slot["id"], data["project"]["tracks"][0][SLOT]["id"]);
    assert_eq!(slot["patch"]["preset"], name);
    assert_eq!(
        slot["patch"]["set"],
        json!({"filter1.cutoff":0.4,"osc1.pos":0.25})
    );
    let factory = DspProcessorFactory::new();
    let host = ProjectForge::new(&output, &BuiltinParamCodec, &factory);
    let reopened = rizz_persist::open_project(&output, &host).unwrap().document;
    let instrument = reopened.tracks()[0].native_instrument().unwrap();
    assert_eq!(json!(instrument.id), slot["id"]);
    assert_eq!(
        serde_json::from_str::<Value>(&instrument.patch_json).unwrap(),
        slot["patch"]
    );
}

#[test]
fn plan_apply_and_reopen_edit_direct_patch_without_printing_or_replacing_clips() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let source = dir.path().join("source.rizz.json");
    let recipe = dir.path().join("recipe.json");
    let output = dir.path().join("out.rizz");
    let mut data = project();
    // A second direct slot is not part of the recipe. Admission and save
    // verification must still agree on its identity and disabled state.
    let untouched = json!({"version":1,"enabled":false,"id":DeviceId::new(),
        "patch":{"version":1,"set":{}}});
    let tracks = data["project"]["tracks"].as_array_mut().unwrap();
    let mut other = tracks[0].clone();
    other["id"] = json!(TrackId::new());
    other["name"] = json!("Other");
    other["clips"] = json!([]);
    other[SLOT] = untouched.clone();
    tracks.push(other);
    fs::write(&source, data.to_string()).unwrap();
    let actions = json!({"version":1,"actions":[
        {"op":"forge","track":"Lead","set":{"osc1.pos":0.25}},
        {"op":"tempo","bpm":157},
        {"op":"forge","track":"Lead","set":{"osc1.level":0.5}}
    ]});
    fs::write(&recipe, actions.to_string()).unwrap();
    let run =
        |target| execute(&source, &recipe, target).unwrap_or_else(|e| panic!("{}", e.message));
    let plan = run(None);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    let result = run(Some(&output));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
    assert_eq!(fs::read_to_string(&source).unwrap(), data.to_string());
    let row = &result["state"]["tracks"][0];
    assert_eq!(result["state"]["tracks"][1]["forge"], untouched);
    assert_eq!(row, &plan["state"]["tracks"][0]);
    assert_eq!(row["clips"].as_array().unwrap().len(), 2);
    assert_eq!(row["forge"]["id"], data["project"]["tracks"][0][SLOT]["id"]);
    assert_eq!(
        row["forge"]["patch"]["set"],
        json!({"filter1.cutoff":0.4,"osc1.pos":0.25,"osc1.level":0.5})
    );

    let factory = DspProcessorFactory::new();
    let host = ProjectForge::new(&output, &BuiltinParamCodec, &factory);
    let before = rizz_persist::open_project(&source, &host).unwrap().document;
    let after = rizz_persist::open_project(&output, &host).unwrap().document;
    assert_eq!(after.tempo().get(), 157.);
    assert_eq!(after.media(), before.media());
    assert_eq!(after.tracks()[1], before.tracks()[1]);
    assert!(!after.tracks()[1].native_instrument().unwrap().enabled);
    let track = &after.tracks()[0];
    assert_eq!(track.clips(), before.tracks()[0].clips());
    assert_eq!(track.passthrough(), before.tracks()[0].passthrough());
    let slot = track.native_instrument().unwrap();
    assert_eq!(slot.id, before.tracks()[0].native_instrument().unwrap().id);
    assert_eq!(
        serde_json::from_str::<Value>(&slot.patch_json).unwrap(),
        row["forge"]["patch"]
    );
    let error = execute(&source, &recipe, Some(&output)).unwrap_err();
    assert_eq!(error.code, "output_exists");
}

#[test]
fn direct_edit_rejects_unsupported_slots_markers_and_mixed_sources_before_publication() {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let source = dir.path().join("source.rizz.json");
    let recipe = dir.path().join("recipe.json");
    let output = dir.path().join("out.rizz");
    let actions =
        json!({"version":1,"actions":[{"op":"forge","track":"Lead","preset":"Wobble 1/8T"}]});
    fs::write(&recipe, actions.to_string()).unwrap();
    for case in [
        "disabled",
        "unknown",
        "bad_patch",
        "empty_unknown",
        "future_marker",
        "float_marker",
        "unmarked",
        "wrapper",
        "audio",
        "frozen",
    ] {
        let mut data = project();
        let track = &mut data["project"]["tracks"][0];
        match case {
            "disabled" => track[SLOT]["enabled"] = json!(false),
            "unknown" => track[SLOT]["version"] = json!(2),
            "bad_patch" => track[SLOT]["patch"]["set"]["unknown"] = json!(1),
            "empty_unknown" => {
                let patch = &mut track[SLOT]["patch"];
                assert_eq!(patch["set"], json!({"filter1.cutoff":0.4}));
                *patch = json!({"version":1,"preset":"Missing Reed","set":{},"route":[]});
            }
            "future_marker" => track[LIVE_MIDI_KEY] = json!(2),
            "float_marker" => track[LIVE_MIDI_KEY] = json!(1.0),
            "unmarked" => {
                track.as_object_mut().unwrap().remove(LIVE_MIDI_KEY);
            }
            "wrapper" => track["clips"][1][KEY] = json!({}),
            "audio" => {
                track["clips"][1]
                    .as_object_mut()
                    .unwrap()
                    .remove("org.rizzdaw.pattern");
            }
            _ => track["clips"][1]["org.rizzdaw.freeze"] = json!({}),
        }
        fs::write(&source, data.to_string()).unwrap();
        for target in [None, Some(output.as_path())] {
            let error = execute(&source, &recipe, target).unwrap_err();
            assert_eq!(error.code, "invalid_action", "{case}: {}", error.message);
            assert_eq!(error.index, Some(0), "{case}");
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2, "{case}");
    }
}
