//! Exercise project and per-clip rack recipes at the saved-project boundary.

use std::{fs, path::PathBuf, process::Command};

use rizz_core::{Document, ProjectId, ProjectMeta};
use rizz_engine::rack::Rack;
use rizz_persist::{Extensions, NoCodec, project::to_json_value};
use serde_json::{Value, json};

const STUDIO: &str = "org.rizzdaw.studio";
const INPUT: &str = "in.rizz.json";
const OUTPUT: &str = "out.rizz";
const RECIPE: &str = "recipe.json";

struct Song(PathBuf);

impl Drop for Song {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Song {
    fn new() -> Self {
        let song = Self(std::env::temp_dir().join(format!("rizz-agent-rack-{}", ProjectId::new())));
        fs::create_dir(&song.0).unwrap();
        let doc = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Drums",
            "2026-12-12T00:00:00Z",
            "0.1.0",
        ));
        let mut data = to_json_value(&doc, &Extensions::default(), &NoCodec).unwrap();
        data["project"]["extensions"]["other"] = json!([1, 2, 3]);
        data["future"] = json!({"value":true});
        song.write(INPUT, &data);
        song
    }

    fn data(&self, file: &str) -> Value {
        serde_json::from_slice(&fs::read(self.0.join(file)).unwrap()).unwrap()
    }

    fn write(&self, file: &str, data: &Value) {
        fs::write(self.0.join(file), data.to_string()).unwrap();
    }

    fn call(&self, args: &[&str], ok: bool) -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), ok, "{args:?}: {output:?}");
        let bytes = if ok { output.stdout } else { output.stderr };
        serde_json::from_slice(&bytes).unwrap()
    }

    fn recipe(&self, actions: Value) {
        self.write(RECIPE, &json!({"version":1,"actions":actions}));
    }

    fn seeded(&self) -> Value {
        self.recipe(json!([{"op":"rack","rack":"house"}]));
        self.call(&["apply", INPUT, RECIPE, "seed.rizz.json"], true);
        self.data("seed.rizz.json")
    }

    fn reject(&self, action: Value) {
        let before = self.data(INPUT);
        self.recipe(json!([{"op":"tempo","bpm":135}, action]));
        let result = self.call(&["apply", INPUT, RECIPE, OUTPUT], false);
        assert_eq!(result["error"]["code"], "invalid_action", "{result}");
        assert_eq!(result["error"]["index"], 1);
        assert_eq!(self.data(INPUT), before);
        assert!(!self.0.join(OUTPUT).exists());
    }
}

#[test]
fn audio_associates_only_explicit_validated_recipes_with_each_repeat() {
    let song = Song::new();
    let mut wav = hound::WavWriter::create(
        song.0.join("beat.wav"),
        hound::WavSpec {
            sample_rate: 48000,
            channels: 1,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    wav.write_sample(1_i16).unwrap();
    wav.finalize().unwrap();
    let mut custom = json!(Rack::default());
    custom["pads"][0]["sound"] = json!("slice:16");
    song.recipe(json!([
        {"op":"rack","rack":"house"},
        {"op":"audio","file":"beat.wav","name":"Beat"},
        {"op":"audio","file":"beat.wav","name":"Pattern","repeat":2,"rack":"breaks"},
        {"op":"audio","file":"beat.wav","name":"Slices","rack":custom}
    ]));
    let plan = song.call(&["plan", INPUT, RECIPE], true);
    let saved = song.call(&["apply", INPUT, RECIPE, "beat.rizz.json"], true);
    let view = song.call(&["inspect", "beat.rizz.json"], true);
    assert_eq!(view["tracks"], saved["state"]["tracks"]);
    assert_eq!(view["overview"], plan["state"]["overview"]);
    assert_eq!(view["rack_summary"]["hit_count"], 15);
    assert_eq!(plan["state"]["tracks"][1]["overview"]["rack_clips"], 2);
    assert_eq!(view["rack"], json!(Rack::preset("house").unwrap()));
    let tracks = &view["tracks"];
    assert!(tracks[0]["clips"][0].get("rack").is_none());
    for i in 0..2 {
        assert_eq!(
            tracks[1]["clips"][i]["rack"],
            json!(Rack::preset("breaks").unwrap())
        );
    }
    assert_eq!(tracks[2]["clips"][0]["rack"], custom);
    let mut bad = song.data("beat.rizz.json");
    let saved = &mut bad["project"]["tracks"][2]["clips"][0]["org.rizzdaw.rack"];
    assert_eq!(*saved, custom);
    saved["pads"][0]["path"] = json!("private.wav");
    song.write("bad.rizz.json", &bad);
    let view = song.call(&["inspect", "bad.rizz.json"], true);
    assert!(view["tracks"][2]["clips"][0]["rack_error"].is_string());
    assert_eq!(view["tracks"][2]["overview"]["rack_clips"], 0);
    assert!(!view.to_string().contains("private.wav"));
    custom["version"] = json!(2);
    for rack in [Value::Null, json!("private.wav"), custom] {
        song.reject(json!({"op":"audio","file":"beat.wav","name":"Beat","rack":rack}));
    }
}

#[test]
fn multi_bar_rack_and_pad_output_preserve_page_two() {
    let song = Song::new();
    let mut rack = Rack::preset("empty").unwrap();
    rack.resize(7, 32).unwrap();
    rack.pads[6].page_mut(1)[8] = 103;
    let data = json!(rack);
    song.write("rhythm.json", &data);
    let render = song.call(
        &[
            "beat",
            "rhythm.json",
            "pad.wav",
            "--pad",
            "7",
            "--bpm",
            "120",
        ],
        true,
    );
    assert_eq!(render["frames"], 192_000);
    let mut wav = hound::WavReader::open(song.0.join("pad.wav")).unwrap();
    assert!(
        wav.samples::<f32>()
            .skip(192_000)
            .any(|v| v.unwrap().abs() > 0.001)
    );
    song.recipe(json!([{"op":"rack","rack":data}]));
    song.call(&["apply", INPUT, RECIPE, OUTPUT], true);
    let saved = song.call(&["inspect", OUTPUT], true);
    assert_eq!(saved["rack"], data);
    assert_eq!(saved["rack_summary"]["hit_count"], 1);
    let invalid = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(&song.0)
        .args(["beat", "rhythm.json", "invalid.wav", "--pad", "8"])
        .output()
        .unwrap();
    assert!(!invalid.status.success());
    assert!(!song.0.join("invalid.wav").exists());
}

#[test]
fn catalog_example_creates_native_studio_and_roundtrips_without_audio() {
    let song = Song::new();
    let before = song.data(INPUT);
    let inspect = song.call(&["inspect", INPUT], true);
    assert_eq!(inspect.get("rack"), Some(&Value::Null));
    let catalog = song.call(&["actions"], true);
    let spec = catalog["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["op"] == "rack")
        .unwrap();
    assert_eq!(spec["required"], json!(["rack"]));
    assert_eq!(
        spec["fields"]["rack"]["oneOf"][1]["properties"]["pads"]["maxItems"],
        4
    );
    song.recipe(json!([spec["example"]]));
    let plan = song.call(&["plan", INPUT, RECIPE], true);
    assert_eq!(plan["changed"], true);
    assert_eq!(
        plan["state"]["rack"],
        json!(Rack::preset("breaks").unwrap())
    );
    assert_eq!(plan["state"]["rack"]["swing"], 25);
    assert_eq!(fs::read_dir(&song.0).unwrap().count(), 2);
    let applied = song.call(&["apply", INPUT, RECIPE, OUTPUT], true);
    assert_eq!(applied["state"], plan["state"]);
    let reopened = song.call(&["inspect", OUTPUT], true);
    assert_eq!(reopened["rack"], plan["state"]["rack"]);
    assert_eq!(reopened["tracks"], json!([]));
    assert_eq!(song.data(INPUT), before);
    assert_eq!(fs::read_dir(&song.0).unwrap().count(), 3);
    assert_eq!(song.call(&["plan", OUTPUT, RECIPE], true)["changed"], false);

    let bytes = fs::read(song.0.join(OUTPUT)).unwrap();
    let loaded = rizz_persist::decode_any(&bytes, &NoCodec).unwrap();
    let studio = &loaded.extensions.extensions[STUDIO];
    assert_eq!(studio["version"], 1);
    assert_eq!(studio["instrument"], "synth");
    assert_eq!(
        studio["midi"],
        json!({"version":1,"bars":2,"step":240,"root":0,"scale":"Chromatic","tone":"Silk","notes":[]})
    );
    assert_eq!(studio["sampler"]["source"], "Demo");
    assert_eq!(
        studio["sampler"]["edges"],
        json!([0, 12000, 24000, 36000, 48000, 60000, 72000, 84000, 96000])
    );
    assert_eq!(
        studio["sampler"]["steps"],
        json!([
            0, null, 1, null, 2, null, 3, null, 4, null, 5, null, 6, null, 7, null
        ])
    );
    assert_eq!(studio["rack"], reopened["rack"]);
    assert!(loaded.document.media().is_empty());
}

#[test]
fn custom_recipe_replaces_only_rack_preserving_offline_sampler_and_opaque_data() {
    let song = Song::new();
    let mut data = song.seeded();
    let studio = &mut data["project"]["extensions"][STUDIO];
    studio["instrument"] = json!("sampler");
    studio["midi"]["notes"] = json!([{"key":60,"velocity":127,"start":120,"duration":240}]);
    studio["sampler"]["source"] = json!({"File":{"path":"missing-private.wav","hash":"a".repeat(64),"rate":44100,"frames":96000}});
    studio["sampler"]["fit_steps"] = json!(16);
    studio["sampler"]["source_bpm"] = json!(115.0);
    studio["unknown"] = json!({"nested":[null,4]});
    let mut custom = studio["rack"].clone();
    custom["swing"] = json!(60);
    custom["pads"][0]["steps"][7] = json!(127);
    custom["pads"][0]["gain_db"] = json!(-12.5);
    custom["pads"][1]["sound"] = json!("slice:16");
    song.write(INPUT, &data);
    song.recipe(json!([{"op":"rack","rack":"empty"},{"op":"rack","rack":custom}]));
    let applied = song.call(&["apply", INPUT, RECIPE, "edited.rizz.json"], true);
    assert_eq!(applied["changed"], true);
    assert_eq!(applied["state"]["rack"], custom);
    let view = song.call(&["inspect", "edited.rizz.json"], true);
    assert_eq!(view["rack"], custom);
    assert!(!view.to_string().contains("missing-private"));
    data["project"]["extensions"][STUDIO]["rack"] = custom;
    assert_eq!(song.data("edited.rizz.json"), data);
}

#[test]
fn protected_studio_and_rack_survive_unrelated_edits_and_block_replacement() {
    let song = Song::new();
    let seed = song.seeded();
    for (pointer, value) in [
        ("", Value::Null),
        ("/version", json!(2)),
        ("/instrument", json!("future")),
        ("/midi/version", json!(2)),
        ("/sampler/edges", json!([0, 0])),
        ("/rack", Value::Null),
        ("/rack/version", json!(2)),
        ("/rack/swing", json!(61)),
        ("/rack/pads/0/sound", json!("private.wav")),
    ] {
        let mut data = seed.clone();
        *data["project"]["extensions"][STUDIO]
            .pointer_mut(pointer)
            .unwrap() = value;
        song.write(INPUT, &data);
        let view = song.call(&["inspect", INPUT], true);
        assert!(
            view["rack"].is_null() && view["rack_error"].is_string(),
            "{pointer}"
        );
        assert!(!view.to_string().contains("private.wav"));
        song.reject(json!({"op":"rack","rack":"pulse"}));
    }
    song.recipe(json!([{"op":"tempo","bpm":125}]));
    song.call(&["apply", INPUT, RECIPE, "other.rizz.json"], true);
    assert_eq!(
        song.data(INPUT)["project"]["extensions"],
        song.data("other.rizz.json")["project"]["extensions"]
    );
}

#[test]
fn rejects_bad_types_unknown_fields_invalid_ranges_and_file_inputs_atomically() {
    let song = Song::new();
    for action in [
        json!({"op":"rack"}),
        json!({"op":"rack","rack":null}),
        json!({"op":"rack","rack":"../beat.wav"}),
        json!({"op":"rack","rack":"pulse","sample":"beat.wav"}),
    ] {
        song.reject(action);
    }
    for (pointer, value) in [
        ("/version", json!(2)),
        ("/swing", json!(61)),
        ("/pads", json!([])),
        ("/pads/0", json!(["kick", 0, vec![0; 16]])),
        ("/pads/0/steps/1", json!(128)),
        ("/pads/1/steps", json!([0])),
        ("/pads/2/sound", json!("slice:17")),
        ("/pads/3/gain_db", json!(6.0000001)),
    ] {
        let mut rack = json!(Rack::default());
        *rack.pointer_mut(pointer).unwrap() = value;
        song.reject(json!({"op":"rack","rack":rack}));
    }
    let mut rack = json!(Rack::default());
    rack["pads"][0]["path"] = json!("beat.wav");
    song.reject(json!({"op":"rack","rack":rack}));
}
