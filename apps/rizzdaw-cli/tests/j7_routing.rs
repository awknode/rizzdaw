//! J7: no hand-authored project edits after creating the empty input.
//! The catalog has no routing_recipe shortcut. Use the individual real ops.
use rizz_core::{Document, ProjectId, ProjectMeta};
use rizz_persist::{Extensions, NoCodec};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn call(root: &Path, args: &[&str], recipe: &Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .args(args)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !recipe.is_null() {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(recipe.to_string().as_bytes())
            .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn empty_to_parallel_returns_muted_ghost_and_key_in_four_calls() {
    let temp = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let root = temp.path();
    let blank = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Journey",
        "2026-12-14T00:00:00Z",
        "0.9.0",
    ));
    let bytes =
        rizz_persist::project::to_json_bytes(&blank, &Extensions::default(), &NoCodec, false)
            .unwrap();
    fs::write(root.join("empty.rizz.json"), &bytes).unwrap();
    let mut actions = vec![json!({"op":"tempo","bpm":140})];
    // Three bars, two kicks per bar. The audible 62 Hz burst marks the
    // onset; only the muted trigger controls the 320/400 Hz sustained parts.
    for name in ["Kick", "Ghost", "Bass", "Pad", "Drums"] {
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
            let age = f64::from((i + 37800 - 9450) % 37800) / 44100.;
            let sine = |hz: f64, t: f64| (std::f64::consts::TAU * hz * t).sin();
            let t = f64::from(i) / 44100.;
            let value = match name {
                "Kick" if age < 0.05 => 0.48 * sine(62., age) * sine(10., age).powi(2),
                "Ghost" if age < 0.11 => 0.8 * sine(100., age),
                "Bass" => 0.26 * sine(320., t),
                "Pad" => 0.15 * sine(400., t),
                "Drums" => 0.05 * sine(3000., t),
                _ => 0.,
            };
            wav.write_sample((value * 32767.) as i16).unwrap();
        }
        wav.finalize().unwrap();
        actions.push(json!({"op":"audio","name":name,"file":file,"start_ticks":0}));
    }
    actions.extend([
        json!({"op":"mix","track":"Ghost","mute":true}),
        json!({"op":"add_return","name":"Space","effect":"reverb"}),
        json!({"op":"insert","track":"Space","type":"builtin.equalizer","params":{"band8_gain_db":-3}}),
        json!({"op":"add_return","name":"Parallel","effect":"none"}),
        json!({"op":"insert","track":"Parallel","type":"builtin.crush"}),
        json!({"op":"bus","name":"Drum bus","role":"group"}),
        json!({"op":"insert","track":"Drum bus","type":"builtin.compressor","params":{"key":"external","threshold_db":-20,"ratio":4}}),
        json!({"op":"route","track":"Drum bus","key":[{"device":"builtin.compressor","from":"Kick","tap":"post"}]}),
        json!({"op":"route","track":"Drums","output":"Drum bus","sends":[{"to":"Parallel","db":-12,"tap":"pre"}]}),
        json!({"op":"mix","track":"Drums","volume_db":-60}),
    ]);
    for (name, db) in [("Bass", -18), ("Pad", -15)] {
        actions.push(json!({"op":"route","track":name,"sends":[{"to":"Space","tap":"post","db":db}],"duck":{"from":"Ghost","db":12,"tap":"pre","attack_ms":1,"release_ms":40}}));
    }
    let recipe = json!({"version":1,"actions":actions});
    call(root, &["plan", "empty.rizz.json", "-"], &recipe);
    assert!(!root.join("mix.rizz.json").exists());
    call(
        root,
        &["apply", "empty.rizz.json", "-", "mix.rizz.json"],
        &recipe,
    );
    assert_eq!(fs::read(root.join("empty.rizz.json")).unwrap(), bytes);
    let mix: Value =
        serde_json::from_slice(&fs::read(root.join("mix.rizz.json")).unwrap()).unwrap();
    let tracks = mix["project"]["tracks"].as_array().unwrap();
    assert_eq!(tracks.len(), 8);
    let track = |name: &str| tracks.iter().find(|t| t["name"] == name).unwrap();
    let route = |name: &str| &track(name)["org.rizzdaw.mix"];
    for name in ["Bass", "Pad"] {
        assert_eq!(route(name)["duck_from"], track("Ghost")["id"]);
        assert_eq!(route(name)["duck"]["key_tap"], "PreFader");
        assert_eq!(route(name)["sends"][0]["target"], track("Space")["id"]);
    }
    assert_eq!(
        route("Drum bus")["device_keys"][0]["source"],
        track("Kick")["id"]
    );
    assert_eq!(route("Drums")["sends"][0]["tap"], "PreFader");
    assert_eq!(track("Space")["devices"].as_array().unwrap().len(), 2);
    call(
        root,
        &["plan", "mix.rizz.json", "-"],
        &json!({"version":1,"actions":[{"op":"master","volume_db":-1}]}),
    );
    let report = call(root, &["listen", "mix.rizz.json"], &Value::Null);
    assert!(
        report["summary"]["sidechain_dip_db"]
            .as_f64()
            .is_some_and(|db| db >= 3.),
        "{}",
        report["summary"]
    );
}
