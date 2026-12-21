//! B7 through actual plan/apply, native reopen and the A2 renderer.
use rizz_core::{BuiltinKind, DeviceKind, Document, ProjectId, ProjectMeta};
use rizz_engine::mix::v2::{Patch, Role, Tap};
use rizz_persist::{Extensions, NoCodec};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn call(root: &Path, args: &[&str], success: bool) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        out.status.success(),
        success,
        "{args:?}: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if success {
        serde_json::from_slice(&out.stdout).unwrap()
    } else {
        Value::Null
    }
}

fn fixture(root: &Path) {
    let blank = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Routing",
        "2026-12-15T00:00:00Z",
        "0.9.0",
    ));
    let bytes =
        rizz_persist::project::to_json_bytes(&blank, &Extensions::default(), &NoCodec, false)
            .unwrap();
    fs::write(root.join("empty.rizz.json"), bytes).unwrap();
    let mut actions = vec![json!({"op":"tempo","bpm":140})];
    // Half-time pulse every 37800 samples at 44.1 kHz; keep an audible
    // marker for the listener even when the dedicated trigger is muted.
    for name in ["Kick", "Ghost", "Bass", "Pad"] {
        let file = format!("{name}.wav");
        let mut wav = hound::WavWriter::create(
            root.join(&file),
            hound::WavSpec {
                channels: 1,
                sample_rate: 44100,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for i in 0..226800 {
            let age = f64::from((i + 28350) % 37800) / 44100.;
            let t = f64::from(i) / 44100.;
            let sine = |f: f64, t: f64| (std::f64::consts::TAU * f * t).sin();
            let x = match name {
                "Kick" if age < 0.05 => 0.48 * sine(62., age) * sine(10., age).powi(2),
                "Ghost" if age < 0.11 => 0.8 * sine(100., age),
                "Bass" => 0.26 * sine(320., t),
                "Pad" => 0.15 * sine(400., t),
                _ => 0.,
            };
            wav.write_sample((x * 32767.) as i16).unwrap();
        }
        wav.finalize().unwrap();
        actions.push(json!({"op":"audio","file":file,"name":name,"start_ticks":0}));
    }
    actions.push(json!({"op":"mix","track":"Ghost","mute":true}));
    fs::write(
        root.join("setup.json"),
        json!({"version":1,"actions":actions}).to_string(),
    )
    .unwrap();
    call(
        root,
        &["apply", "empty.rizz.json", "setup.json", "base.rizz"],
        true,
    );
}

#[test]
fn all_five_recipes_render_and_both_ducks_measure_at_least_three_db() {
    let scratch = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path();
    fixture(root);
    let original = fs::read(root.join("base.rizz")).unwrap();
    for (name, targets) in [
        ("drum_bus", json!(["Kick"])),
        ("parallel_crush", json!(["Bass", "Pad"])),
        ("reverb_return", json!(["Pad"])),
        ("ghost_kick_pump", json!(["Ghost", "Bass", "Pad"])),
        ("kick_bass_duck", json!(["Kick", "Bass", "Pad"])),
    ] {
        let mut actions = vec![];
        if name == "ghost_kick_pump" {
            actions.push(json!({"op":"mix","track":"Ghost","mute":false}));
        }
        actions.push(json!({"op":"routing_recipe","name":name,"tracks":targets}));
        fs::write(
            root.join("recipe.json"),
            json!({"version":1,"actions":actions}).to_string(),
        )
        .unwrap();
        let file = format!("{name}.rizz");
        call(root, &["plan", "base.rizz", "recipe.json"], true);
        assert!(!root.join(&file).exists());
        call(root, &["apply", "base.rizz", "recipe.json", &file], true);
        let loaded = rizz_persist::open_project(&root.join(&file), &NoCodec).unwrap();
        let doc = &loaded.document;
        rizz_engine::mix::validate_graph(doc).unwrap();
        let track = |n: &str| doc.tracks().iter().find(|t| t.name() == n).unwrap();
        let patch = |n| Patch::read(track(n)).unwrap();
        let report = call(root, &["listen", &file], true);
        let s = &report["summary"];
        assert!(
            s["sample_peak_dbfs"].as_f64().is_some_and(|v| v > -45.),
            "{name}: {s}"
        );
        let last = doc.tracks().last().unwrap();
        let chain = last
            .devices()
            .iter()
            .map(|d| match d.kind() {
                DeviceKind::Builtin(k) => *k,
                _ => panic!(),
            })
            .collect::<Vec<_>>();
        match name {
            "drum_bus" => {
                assert_eq!(chain, [BuiltinKind::Compressor]);
                assert_eq!(patch("Kick").output, Some(last.id()));
                assert_eq!(Patch::read(last).unwrap().role, Role::Group);
            }
            "parallel_crush" => {
                assert_eq!(chain, [BuiltinKind::Saturation, BuiltinKind::Squash]);
                for n in ["Bass", "Pad"] {
                    let send = patch(n).sends[0];
                    assert_eq!(
                        (send.target, send.tap, send.db),
                        (last.id(), Tap::PreFader, -12.)
                    );
                }
            }
            "reverb_return" => {
                assert_eq!(chain, [BuiltinKind::Reverb, BuiltinKind::Equalizer]);
                assert_eq!(last.devices()[0].params().get("mix"), Some(100.));
                let params = last.devices()[1].params();
                assert_eq!(params.get("band1_freq_hz"), Some(250.));
                let desc = rizz_dsp::builtin_params(BuiltinKind::Equalizer)
                    .iter()
                    .find(|p| p.key == "band1_mode")
                    .unwrap();
                // NoCodec leaves discrete tokens opaque. Reopen through the
                // production CLI codec and check the exact EQ on this Return.
                let inspect = call(root, &["inspect", &file], true);
                let bus = inspect["tracks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|t| t["id"] == json!(last.id()))
                    .unwrap();
                let eq = &bus["devices"][1];
                assert_eq!(eq["id"], json!(last.devices()[1].id()));
                assert_eq!(
                    eq["params"]["band1_mode"].as_f64(),
                    Some(desc.choice_index("high_pass").unwrap() as f64)
                );
                assert_eq!(patch("Pad").sends[0].tap, Tap::PostFader);
            }
            _ => {
                let ghost = name == "ghost_kick_pump";
                let kick = track(if ghost { "Ghost" } else { "Kick" });
                assert_eq!(kick.mute(), ghost);
                for n in ["Bass", "Pad"] {
                    assert_eq!(patch(n).duck_from, Some(kick.id()));
                    assert_eq!(
                        patch(n).duck.key_tap,
                        if ghost { Tap::PreFader } else { Tap::PostFader }
                    );
                }
                assert!(
                    s["sidechain_dip_db"].as_f64().is_some_and(|x| x >= 3.),
                    "{name}: {s}"
                );
            }
        }
    }
    assert_eq!(fs::read(root.join("base.rizz")).unwrap(), original);
}

#[test]
fn duplicate_ids_exhausted_sends_and_expanded_action_limits_are_atomic() {
    let scratch = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path();
    fixture(root);
    let original = fs::read(root.join("base.rizz")).unwrap();
    let doc = rizz_persist::open_project(&root.join("base.rizz"), &NoCodec)
        .unwrap()
        .document;
    let id = doc
        .tracks()
        .iter()
        .find(|t| t.name() == "Bass")
        .unwrap()
        .id();
    let make =
        |name: &str, tracks: Value| json!({"op":"routing_recipe","name":name,"tracks":tracks});
    let mut over = vec![json!({"op":"tempo","bpm":140}); 125];
    over.push(make("parallel_crush", json!(["Bass"])));
    let mut full = vec![make("reverb_return", json!(["Bass"])); 8];
    full.push(make("parallel_crush", json!(["Pad", "Bass"])));
    for actions in [
        vec![make("drum_bus", json!(["Bass", id]))],
        vec![make("kick_bass_duck", json!(["Kick"]))],
        vec![make("ghost_kick_pump", json!(["Ghost", "Bass", "Missing"]))],
        vec![make("drum_bus", json!(["Kick"])); 2],
        vec![make("parallel_crush", json!(vec!["Kick"; 33]))],
        over,
        full,
    ] {
        fs::write(
            root.join("bad.json"),
            json!({"version":1,"actions":actions}).to_string(),
        )
        .unwrap();
        call(root, &["apply", "base.rizz", "bad.json", "bad.rizz"], false);
        assert!(!root.join("bad.rizz").exists());
        assert_eq!(fs::read(root.join("base.rizz")).unwrap(), original);
    }
}
