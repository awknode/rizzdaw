//! Dry-run wire contract: only the original fixture is ever present. No
//! output path, companion WAV, plugin or caller-provided recipe is needed.
use std::{fs, process::Command};

use rizz_core::{
    Clip, ClipId, Document, MediaId, MediaRef, ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId,
    document::Blake3Hex,
};
use rizz_engine::rack::Rack;
use rizz_persist::{Extensions, NoCodec, project::to_json_value};
use rizzdaw_cli::Staging;
use serde_json::{Value, json};

struct Song {
    root: Staging,
    doc: Document,
    bytes: Vec<u8>,
}

impl Song {
    fn new(satisfied: bool) -> Self {
        let root = Staging::new(&std::env::temp_dir()).unwrap();
        let media = MediaId::new();
        let source = MediaRef::new(
            media,
            "unopened.wav",
            Blake3Hex::new("00".repeat(32)).unwrap(),
            2,
            48000,
            192000,
        )
        .unwrap();
        let mut doc = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Intent study",
            "2026-12-12T00:00:00Z",
            "0.9.0",
        ))
        .with_media(source.into());
        let kick = TrackId::new();
        for (name, length) in [
            ("Kick", 3840),
            ("Bass", 3840),
            ("Chorus", 3840),
            ("Fill", 960),
        ] {
            let at = match name {
                "Fill" if satisfied => 121920,
                "Fill" => 0,
                _ => 92160,
            };
            let mut clip = Clip::new(ClipId::new(), media, Ticks(at), Ticks(length)).unwrap();
            if satisfied && name == "Kick" {
                clip = clip.with_gain_db(rizz_core::Db::new(3.).unwrap()).unwrap();
            }
            let id = if name == "Kick" { kick } else { TrackId::new() };
            let mut track = Track::new(id, name, Rgb::new(10, 20, 30)).with_clip(clip.into());
            if satisfied && name == "Bass" {
                let duck = rizz_engine::mix::Patch {
                    duck_from: Some(kick),
                    duck_db: 8.,
                    ..Default::default()
                };
                track = duck.apply(&track).unwrap();
            }
            doc = doc.with_track(track.into());
        }
        let mut data = to_json_value(&doc, &Extensions::default(), &NoCodec).unwrap();
        data["project"]["extensions"]["org.rizzdaw.studio"] = json!({
            "version":1,"instrument":"synth","rack":if satisfied {half_time()} else {Rack::default()},
            "midi":{"version":1,"bars":2,"step":240,"root":0,"scale":"Chromatic","tone":"Silk","notes":[]},
            "sampler":{"version":1,"source":"Demo","edges":[0,12000,24000,36000,48000,60000,72000,84000,96000],
                "selected":0,"pitched":false,"root":60,"pitch":0.0,"reverse":false,"gain_db":0.0,
                "attack_ms":0.0,"release_ms":4.0,"sustain":false,"beat":true,
                "steps":[0,null,1,null,2,null,3,null,4,null,5,null,6,null,7,null]}
        });
        let bytes = serde_json::to_vec(&data).unwrap();
        fs::write(root.path().join("source.rizz.json"), &bytes).unwrap();
        Self { root, doc, bytes }
    }

    fn request(&self, id: &str, params: &[&str], success: bool) -> Value {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"));
        cmd.current_dir(self.root.path())
            .args(["intents", "apply", id, "source.rizz.json"]);
        for arg in params {
            cmd.args(["--param", *arg]);
        }
        let out = cmd.output().unwrap();
        assert_eq!(
            fs::read(self.root.path().join("source.rizz.json")).unwrap(),
            self.bytes
        );
        assert_eq!(fs::read_dir(self.root.path()).unwrap().count(), 1);
        assert_eq!(out.status.success(), success, "{id}: {out:?}");
        if !success {
            return Value::Null;
        }
        let value: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(value["ok"], true);
        assert_eq!(value["dry_run"], true);
        assert_eq!(
            value["source_revision"],
            blake3::hash(&self.bytes).to_string()
        );
        assert!(value.get("output").is_none());
        value
    }
}

fn half_time() -> Rack {
    let mut rack = Rack {
        version: 2,
        length: 16,
        ..Default::default()
    };
    rack.pads[0].steps = [121, 0, 0, 0, 0, 0, 0, 0, 114, 0, 0, 0, 0, 0, 0, 0];
    rack.pads[1].steps = [0, 0, 0, 0, 0, 0, 0, 0, 118, 0, 0, 0, 0, 0, 0, 0];
    rack
}

#[test]
fn eight_planned_recipes_match_the_saved_fixture_without_publication() {
    let song = Song::new(false);
    let [kick, bass, chorus, fill] = song.doc.tracks() else {
        unreachable!()
    };
    for (id, action) in [
        (
            "harder-drop",
            json!({"op":"clip","track":kick.id(),"clip":kick.clips()[0].id(),"gain_db":2}),
        ),
        (
            "add-fill",
            json!({"op":"clip","track":fill.id(),"clip":fill.clips()[0].id(),"start_ticks":121920}),
        ),
        (
            "sidechain-bass",
            json!({"op":"route","track":bass.id(),"duck_from":kick.id(),"duck_db":6}),
        ),
        (
            "talking-bass",
            json!({"op":"wobble","track":bass.id(),"pattern":["1/8","1/8T","1/16","1/8T"],"step":"1/4","depth":0.6,"vowel":true}),
        ),
        (
            "clear-mud",
            json!({"op":"insert","track":bass.id(),"type":"builtin.equalizer","params":{"band3_enabled":1,"band3_mode":0,"band3_freq_hz":280,"band3_gain_db":-3,"band3_q":1}}),
        ),
        (
            "widen-chorus",
            json!({"op":"insert","track":chorus.id(),"type":"builtin.imager","params":{"width":120,"mono_bass_hz":120}}),
        ),
        ("half-time", json!({"op":"rack","rack":half_time()})),
        (
            "add-build",
            json!({"op":"riser","at_bar":17,"bars":8,"style":"noise","snare_roll":true,"to":"drop"}),
        ),
    ] {
        let result = song.request(id, &[], true);
        assert_eq!(result["changed"], true, "{id}");
        assert_eq!(result["actions"], 1);
        assert_eq!(
            result["recipe"],
            json!({"version":1,"revision":blake3::hash(&song.bytes).to_string(),"actions":[action]}),
            "{id}"
        );
        let state = &result["state"];
        match id {
            "harder-drop" => {
                assert_eq!(state["tracks"][0]["clips"][0]["gain_db"].as_f64(), Some(2.))
            }
            "add-fill" => assert_eq!(state["tracks"][3]["clips"][0]["end_ticks"], 122880),
            "sidechain-bass" => assert_eq!(
                state["tracks"][1]["mix"]["duck_from"],
                kick.id().to_string()
            ),
            "talking-bass" => assert_eq!(
                state["tracks"][1]["devices"][0]["type"],
                "builtin.auto_filter"
            ),
            "clear-mud" => assert_eq!(
                state["tracks"][1]["devices"][0]["params"]["band3_gain_db"].as_f64(),
                Some(-3.)
            ),
            "widen-chorus" => assert_eq!(
                state["tracks"][2]["devices"][0]["params"]["width"].as_f64(),
                Some(120.)
            ),
            "half-time" => assert_eq!(state["rack"], json!(half_time())),
            "add-build" => assert_eq!(state["tracks"][5]["name"], "Snare Build 17"),
            _ => unreachable!(),
        }
    }
}

#[test]
fn satisfied_and_refused_have_distinct_outcomes() {
    let song = Song::new(true);
    for id in ["harder-drop", "sidechain-bass", "half-time", "add-fill"] {
        let result = song.request(id, &[], true);
        assert_eq!(result["changed"], false);
        assert_eq!(result["actions"], 0);
        assert!(result["recipe"].is_null());
    }
    for (id, params) in [
        ("sidechain-bass", vec!["key=Bass"]),
        ("clear-mud", vec!["hz=300", "hz=301"]),
        ("clear-mud", vec!["hz=NaN"]),
        ("harder-drop", vec!["first=260416", "bars=2"]),
        ("add-build", vec!["bars=5"]),
        ("widen-chorus", vec!["track=Missing"]),
        ("add-fill", vec!["before=1"]),
        ("half-time", vec!["file=external.wav"]),
    ] {
        song.request(id, &params, false);
    }
    let a = song.request("clear-mud", &["hz=310", "cut_db=-2"], true);
    let b = song.request("clear-mud", &["cut_db=-2", "hz=310"], true);
    assert_eq!(a["recipe"], b["recipe"]);
    assert_eq!(a["recipe"]["actions"][0]["params"]["band3_freq_hz"], 310);
}

#[test]
#[ignore = "release CLI: apply real A7 prints, reload compressed projects and rebind every intent"]
fn published_copies_rebind_as_no_ops_without_creating_more_files() {
    for id in [
        "harder-drop",
        "add-fill",
        "sidechain-bass",
        "talking-bass",
        "clear-mud",
        "widen-chorus",
        "half-time",
        "add-build",
    ] {
        let song = Song::new(false);
        let dir = song.root.path();
        let proposal = song.request(id, &[], true);
        let run = |args: &[&str]| {
            let result = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
                .current_dir(dir)
                .args(args)
                .output()
                .unwrap();
            assert!(result.status.success(), "{id}: {args:?}: {result:?}");
            serde_json::from_slice::<Value>(&result.stdout).unwrap()
        };
        // Only the ordinary apply command gets the recipe and a destination.
        fs::write(dir.join("plan.json"), proposal["recipe"].to_string()).unwrap();
        let applied = run(&["apply", "source.rizz.json", "plan.json", "copy.rizz"]);
        assert_eq!(applied["dry_run"], false);
        assert_eq!(applied["source_revision"], proposal["source_revision"]);
        let saved = fs::read(dir.join("copy.rizz")).unwrap();
        let pin = blake3::hash(&saved).to_string();
        let entries = fs::read_dir(dir).unwrap().count();
        let again = run(&["intents", "apply", id, "copy.rizz", "--revision", &pin]);
        assert_eq!(again["source_revision"], pin);
        assert_eq!(again["dry_run"], true);
        assert_eq!(again["changed"], false, "{id}");
        assert_eq!(again["actions"], 0);
        assert_eq!(again.get("recipe"), Some(&Value::Null));
        assert_eq!(fs::read_dir(dir).unwrap().count(), entries);
        assert_eq!(fs::read(dir.join("copy.rizz")).unwrap(), saved);
        assert_eq!(fs::read(dir.join("source.rizz.json")).unwrap(), song.bytes);
    }
}

#[test]
fn catalog_and_revision_checks_apply_to_changes_and_no_ops() {
    let song = Song::new(true);
    let invoke = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .current_dir(song.root.path())
            .arg("intents")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(fs::read_dir(song.root.path()).unwrap().count(), 1);
        assert_eq!(
            fs::read(song.root.path().join("source.rizz.json")).unwrap(),
            song.bytes
        );
        result
    };
    let list = invoke(&[]);
    assert!(list.status.success());
    let catalog: Value = serde_json::from_slice(&list.stdout).unwrap();
    let rows = catalog["intents"].as_array().unwrap();
    assert_eq!(rows.len(), 8);
    assert!(
        rows.iter()
            .all(|r| r["phrase"].is_string() && r["params"].is_object())
    );

    let pin = blake3::hash(&song.bytes).to_string();
    let stale = blake3::hash(b"older snapshot").to_string();
    for (id, changed) in [("clear-mud", true), ("sidechain-bass", false)] {
        let request = |options: &[&str]| {
            let mut args = vec!["apply", id, "source.rizz.json"];
            args.extend_from_slice(options);
            invoke(&args)
        };
        let output = request(&["--revision", &pin]);
        assert!(output.status.success(), "{output:?}");
        let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(plan["changed"], changed);
        assert_eq!(plan["dry_run"], true);
        assert_eq!(plan["source_revision"], pin);
        assert_eq!(plan["recipe"].is_object(), changed);
        for (args, expected) in [
            (vec!["--revision", stale.as_str()], "stale_revision"),
            (vec!["--revision", &pin, "--revision", &pin], "usage"),
            (vec!["--out", "unrequested.rizz"], "usage"),
            (vec!["unrequested.rizz"], "usage"),
            (vec!["--param"], "usage"),
        ] {
            let output = request(&args);
            assert!(!output.status.success());
            assert!(output.stdout.is_empty());
            let failure: Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(failure["error"]["code"], expected);
        }
    }
}
