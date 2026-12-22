//! Direct Forge Matrix depth, from a blank project through the shipped CLI.
use rizzdaw_cli::Staging;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn cli(dir: &Path, args: &[&str], actions: &[Value], success: bool) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !actions.is_empty() {
        let recipe = json!({"version":1,"actions":actions});
        child
            .stdin
            .take()
            .unwrap()
            .write_all(recipe.to_string().as_bytes())
            .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.success(),
        success,
        "{args:?} {actions:?} {out:?}"
    );
    let bytes = if success { &out.stdout } else { &out.stderr };
    let reply: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(reply["ok"], success, "{reply}");
    reply
}

fn blank() -> Staging {
    let folder = Staging::new(&std::env::temp_dir()).unwrap();
    let state = cli(folder.path(), &["blank", "Blank.rizz"], &[], true);
    assert_eq!(state["track_count"], 0);
    folder
}

fn live(routes: Value) -> Value {
    json!({"op":"live_forge","name":"Lead","bars":1,"patch":{
        "version":1,"set":{"osc1.level":0.5,"osc2.level":0.0},"route":routes
    }})
}

fn routes() -> Value {
    json!([{"slot":1,"source":"constant","dest":"osc1.level","depth":0.25}])
}

fn replace(routes: Value) -> Value {
    json!({"op":"forge","track":"Lead","route":routes})
}

fn automate(points: Value) -> Value {
    json!({"op":"automate","track":"Lead","target":"forge:matrix.1.depth","points":points})
}

fn apply(dir: &Path, input: &str, output: &str, actions: &[Value]) -> Value {
    let result = cli(dir, &["apply", input, "-", output], actions, true);
    let mut reopened = cli(dir, &["inspect", output], &[], true);
    assert_eq!(reopened["revision"], result["revision"]);
    assert_eq!(reopened["tracks"], result["state"]["tracks"]);
    reopened["tracks"][0].take()
}

fn reject(dir: &Path, input: &str, actions: &[Value], index: usize) {
    for args in [
        &["plan", input, "-"][..],
        &["apply", input, "-", "Bad.rizz"][..],
    ] {
        let reply = cli(dir, args, actions, false);
        assert_eq!(reply["error"]["code"], "invalid_action", "{reply}");
        assert_eq!(reply["error"]["index"], index, "{reply}");
    }
    assert!(!dir.join("Bad.rizz").exists());
}

fn peak_on_beat(samples: &[f32], beat: usize) -> f32 {
    // 48 kHz at 120 BPM: 24,000 stereo frames per beat. Measure only
    // settled plateaus, clear of the ramps and the note's release.
    let start = beat * 48_000 + 20_000;
    samples[start..start + 12_000]
        .iter()
        .map(|s| s.abs())
        .fold(0.0, f32::max)
}

fn render(dir: &Path, project: &str, block: &str) -> Vec<f32> {
    let file = format!("{project}-{block}.wav");
    let out = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(dir)
        .args([
            "render", project, &file, "--range", "1", "--rate", "48000", "--block", block,
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let mut wav = hound::WavReader::open(dir.join(file)).unwrap();
    assert_eq!((wav.spec().channels, wav.duration()), (2, 96_000));
    let audio: Vec<_> = wav.samples::<f32>().map(Result::unwrap).collect();
    assert!(audio.iter().all(|s| s.is_finite()));
    audio
}

#[test]
fn signed_depth_moves_a_held_note_at_the_saved_ticks_across_block_sizes() {
    let folder = blank();
    let dir = folder.path();
    let base = apply(
        dir,
        "Blank.rizz",
        "Static.rizz",
        &[
            json!({"op":"tempo","bpm":120}),
            live(routes()),
            json!({"op":"notes","track":"Lead","notes":[{"start":0,"duration":3720,"key":60,"velocity":100}]}),
        ],
    );
    assert_eq!(base["forge"]["patch"], live(routes())["patch"]);
    let reference = render(dir, "Static.rizz", "512");
    for (project, first) in [("Rise.rizz", -1.0), ("Fall.rizz", 1.0)] {
        // Both schedules start at the patch depth, swap polarity mid-note,
        // then return to zero depth. No retrigger can hide a stale route.
        let points = json!([
            {"tick":0,"value":0.25},{"tick":960,"value":0.25},
            {"tick":1080,"value":first},{"tick":1920,"value":first},
            {"tick":2040,"value":-first},{"tick":2880,"value":-first},
            {"tick":3000,"value":0.0}
        ]);
        let track = apply(dir, "Static.rizz", project, &[automate(points.clone())]);
        assert_eq!(track["forge"], base["forge"]);
        let lane = &track["forge_lanes"]["lanes"][0];
        assert_eq!(lane["target"], "forge.matrix.1.depth");
        let mut expected = points;
        for point in expected.as_array_mut().unwrap() {
            point["shape"] = json!("linear");
        }
        assert_eq!(lane["points"], expected);

        let audio = render(dir, project, "512");
        let odd = render(dir, project, "127");
        for (index, (a, b)) in audio.iter().zip(odd).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "{project}: sample {index}");
        }
        assert!(
            audio[..48_000] == reference[..48_000],
            "{project}: initial depth differs from static"
        );
        for (beat, depth) in [(1, first), (2, -first), (3, 0.0)] {
            let steady = peak_on_beat(&reference, beat);
            let actual = peak_on_beat(&audio, beat);
            assert!(steady > 0.001);
            // constant -> level: 0.5 + depth, clamped to [0,1]. Plain
            // zero leaves the oscillator audible below the static 0.75.
            let correct = if depth < 0.0 {
                actual < 1e-5
            } else if depth > 0.0 {
                actual > steady * 1.1
            } else {
                actual > 0.001 && actual < steady * 0.9
            };
            assert!(
                correct,
                "{project} beat {beat} depth {depth}: {actual} vs {steady}"
            );
        }
    }
}

#[test]
fn depth_requires_an_occupied_slot_and_signed_plain_bounds() {
    let folder = blank();
    let dir = folder.path();
    for value in [-1.001, 1.001] {
        let lane = automate(json!([{"tick":0,"value":value}]));
        reject(dir, "Blank.rizz", &[live(routes()), lane], 1);
    }
    let lane = automate(json!([{"tick":0,"value":-0.25}]));
    let mut other = routes();
    other[0]["slot"] = json!(2);
    reject(dir, "Blank.rizz", &[live(other), lane.clone()], 1);
    // The original instrument still has slot 1. Its pending patch does not.
    reject(
        dir,
        "Blank.rizz",
        &[live(routes()), replace(json!([])), lane],
        2,
    );
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
}

#[test]
fn pending_route_cannot_be_retargeted_or_deleted_until_lane_is_removed() {
    let folder = blank();
    let dir = folder.path();
    // Slot 1 exists only in the pending patch, not the live_forge seed.
    let setup = [
        live(json!([])),
        replace(routes()),
        automate(json!([{"tick":0,"value":-0.25}])),
    ];
    let remove = automate(json!([]));
    let mut other = routes();
    other[0]["source"] = json!("velocity");
    let mut retarget = routes();
    retarget[0]["dest"] = json!("osc1.pos");
    for route in [other.clone(), retarget, json!([])] {
        // Removing the lane *after* the edit must not rescue the batch.
        let mut actions = setup.to_vec();
        actions.extend([replace(route), remove.clone()]);
        reject(dir, "Blank.rizz", &actions, 3);
    }
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    let active = apply(dir, "Blank.rizz", "Active.rizz", &setup);
    let mut with_notes = setup.to_vec();
    with_notes.push(json!({"op":"notes","track":"Lead","notes":[{"start":240,"duration":480,"key":60,"velocity":100}]}));
    let played = apply(dir, "Blank.rizz", "Played.rizz", &with_notes);
    assert_eq!(played["forge"]["patch"], active["forge"]["patch"]);
    assert_eq!(
        played["forge_lanes"]["lanes"],
        active["forge_lanes"]["lanes"]
    );
    assert_eq!(active["forge"]["patch"]["route"], routes());
    assert_eq!(
        active["forge_lanes"]["lanes"][0]["points"][0]["value"],
        -0.25
    );
    reject(dir, "Active.rizz", &[replace(other.clone())], 0);
    let changed = apply(
        dir,
        "Active.rizz",
        "Changed.rizz",
        &[remove, replace(other.clone())],
    );
    assert_eq!(changed["forge"]["id"], active["forge"]["id"]);
    assert_eq!(changed["forge"]["patch"]["route"], other);
    assert_eq!(changed["forge_lanes"]["lanes"], json!([]));
}
