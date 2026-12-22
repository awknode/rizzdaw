//! Multiple independently editable MIDI sections on one direct Forge slot.
use rizzdaw_cli::Staging;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn run(dir: &Path, args: &[&str], input: &str, exit: i32) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{args:?} {input} {output:?}"
    );
    let bytes = if exit == 0 {
        output.stdout
    } else {
        output.stderr
    };
    serde_json::from_slice(&bytes).unwrap()
}

fn blank() -> Staging {
    let folder = Staging::new(&std::env::temp_dir()).unwrap();
    run(folder.path(), &["blank", "Blank.rizz"], "", 0);
    folder
}

#[test]
fn editable_hook_variation_is_reversible_and_never_changes_the_intro() {
    let folder = blank();
    let dir = folder.path();
    let notes = json!([{"start":0,"duration":480,"key":52,"velocity":95},{"start":960,"duration":240,"key":55,"velocity":85}]);
    let recipe = json!({"version":1,"actions":[
        {"op":"live_forge","name":"Lead","bars":1,"preset":"Gold Finch"},
        {"op":"notes","track":"Lead","notes":notes},
        {"op":"midi_clip","track":"Lead","name":"Hook","at_bar":2,"bars":1},
        {"op":"notes","track":"Lead","clip":"Hook","notes":notes}
    ]});
    run(
        dir,
        &["apply", "Blank.rizz", "-", "Base.rizz"],
        &recipe.to_string(),
        0,
    );
    let base = run(dir, &["inspect", "Base.rizz"], "", 0);
    let hook = &base["tracks"][0]["clips"][1];
    let change = |delta: i32| {
        json!({"version":1,"actions":[{"op":"note_edit","track":"Lead","clip":hook["id"],"edit":{"from_tick":960,"to_tick":1920,"transpose":delta,"velocity_delta":delta}}]}).to_string()
    };
    let edited = run(dir, &["apply", "Base.rizz", "-", "Var.rizz"], &change(7), 0);
    let clips = &edited["state"]["tracks"][0]["clips"];
    assert_eq!(clips[0], base["tracks"][0]["clips"][0]);
    assert_eq!(clips[1]["midi"]["notes"][0], notes[0]);
    assert_eq!(
        clips[1]["midi"]["notes"][1],
        json!({"start":960,"duration":240,"key":62,"velocity":92})
    );
    run(
        dir,
        &["apply", "Var.rizz", "-", "Restore.rizz"],
        &change(-7),
        0,
    );
    assert_eq!(
        fs::read(dir.join("Base.rizz")).unwrap(),
        fs::read(dir.join("Restore.rizz")).unwrap()
    );
    let failed = run(
        dir,
        &["apply", "Var.rizz", "-", "Bad.rizz"],
        &change(80),
        64,
    );
    assert_eq!(failed["error"]["index"], 0);
    assert!(!dir.join("Bad.rizz").exists());
}

#[test]
fn plan_apply_render_then_insert_between_saved_clips_and_edit_by_id() {
    let folder = blank();
    let dir = folder.path();
    let catalog = run(dir, &["actions"], "", 0);
    let spec = catalog["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["op"] == "midi_clip")
        .unwrap();
    assert_eq!(spec["required"], json!(["track", "name", "at_bar", "bars"]));
    assert_eq!(spec["fields"]["bars"]["maximum"], 64);
    let note = json!({"start":960,"duration":960,"key":60,"velocity":96});
    let recipe = json!({"version":1,"actions":[
        {"op":"live_forge","name":"Bass","bars":1,"preset":"Gold Finch"},
        {"op":"midi_clip","track":"Bass","name":"Hook","at_bar":3,"bars":2},
        {"op":"notes","track":"Bass","clip":"Hook","notes":[note]},
        {"op":"tempo","bpm":120}
    ]})
    .to_string();
    let plan = run(dir, &["plan", "Blank.rizz", "-"], &recipe, 0);
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    assert_eq!(
        plan["state"]["tracks"][0]["clips"][1]["midi"]["notes"],
        json!([note])
    );
    let applied = run(dir, &["apply", "Blank.rizz", "-", "Song.rizz"], &recipe, 0);
    let song = run(dir, &["inspect", "Song.rizz"], "", 0);
    assert_eq!(song["tracks"], applied["state"]["tracks"]);
    assert_eq!(song["track_count"], 1);
    assert_eq!(song["media_count"], 2);
    let bass = &song["tracks"][0];
    let intro = &bass["clips"][0];
    let hook = &bass["clips"][1];
    assert_eq!(intro["name"], "Bass");
    assert_eq!(intro["midi"]["notes"], json!([]));
    assert_ne!(intro["id"], hook["id"]);
    assert_ne!(intro["media"], hook["media"]);
    assert_eq!(hook["name"], "Hook");
    assert_eq!(hook["start_ticks"], 7680);
    assert_eq!(hook["end_ticks"], 15360);
    assert_eq!(hook["midi"]["bars"], 2);
    assert_eq!(hook["midi"]["notes"], json!([note]));
    let media = song["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == hook["media"])
        .unwrap();
    let path = dir.join(media["path_relative"].as_str().unwrap());
    assert_eq!(
        media["content_hash"],
        blake3::hash(&fs::read(&path).unwrap()).to_string()
    );
    let mut wav = hound::WavReader::open(path).unwrap();
    assert_eq!(
        (wav.duration(), wav.spec().channels, wav.spec().sample_rate),
        (192000, 2, 48000)
    );
    assert!(wav.samples::<f32>().all(|s| s.unwrap() == 0.));

    // Only the second pattern has notes. Its local beat two is project
    // beat ten, even though there is no clip at all in bar two.
    let render = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(dir)
        .args([
            "render",
            "--rate",
            "48000",
            "--range",
            "3",
            "Song.rizz",
            "Song.wav",
        ])
        .output()
        .unwrap();
    assert!(render.status.success(), "{render:?}");
    let mut wav = hound::WavReader::open(dir.join("Song.wav")).unwrap();
    let onset = wav
        .samples::<f32>()
        .position(|x| x.unwrap().abs() > 1e-5)
        .unwrap()
        / 2;
    assert!((216000..216480).contains(&onset), "onset frame {onset}");

    // Create a new clip in a gap while a sound edit is pending. The old
    // Hook moves to index 2; its UUID still selects just that clip.
    let edits = json!({"version":1,"revision":song["revision"],"actions":[
        {"op":"forge","track":"Bass","set":{"osc1.pos":0.25}},
        {"op":"midi_clip","track":bass["id"],"name":"Build","at_bar":2,"bars":1},
        {"op":"compose","track":"Bass","clip":"Build","spec":{"style":"arp"}},
        {"op":"notes","track":"Bass","clip":hook["id"],"notes":[]},
        {"op":"notes","track":"Bass","clip":"Bass","notes":[note]}
    ]});
    run(
        dir,
        &["apply", "Song.rizz", "-", "Edited.rizz"],
        &edits.to_string(),
        0,
    );
    let edited = run(dir, &["inspect", "Edited.rizz"], "", 0);
    assert_eq!(edited["track_count"], 1);
    assert_eq!(edited["clip_count"], 3);
    assert_eq!(edited["media_count"], 3);
    let track = &edited["tracks"][0];
    assert_eq!(track["id"], bass["id"]);
    assert_eq!(track["forge"]["id"], bass["forge"]["id"]);
    assert_eq!(track["forge"]["patch"]["set"]["osc1.pos"], 0.25);
    let clips = &track["clips"];
    assert_eq!(clips[0]["id"], intro["id"]);
    assert_eq!(clips[0]["midi"]["notes"], json!([note]));
    assert_eq!(clips[1]["name"], "Build");
    assert_eq!(clips[1]["start_ticks"], intro["end_ticks"]);
    assert_eq!(clips[1]["end_ticks"], hook["start_ticks"]);
    assert!(!clips[1]["midi"]["notes"].as_array().unwrap().is_empty());
    assert_eq!(clips[2]["id"], hook["id"]);
    assert_eq!(clips[2]["media"], hook["media"]);
    assert_eq!(clips[2]["midi"]["notes"], json!([]));
    for old in song["media"].as_array().unwrap() {
        assert!(edited["media"].as_array().unwrap().contains(old));
    }
    assert_eq!(
        run(dir, &["inspect", "Song.rizz"], "", 0)["revision"],
        song["revision"]
    );
}

#[test]
fn catalog_example_adds_to_a_saved_live_slot_only() {
    let folder = blank();
    let dir = folder.path();
    let catalog = run(dir, &["actions"], "", 0);
    let recipe = |op: &str| {
        let spec = catalog["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["op"] == op)
            .unwrap();
        json!({"version":1,"actions":[spec["example"]]}).to_string()
    };
    let saved = run(
        dir,
        &["apply", "Blank.rizz", "-", "Bass.rizz.json"],
        &recipe("live_forge"),
        0,
    );
    let input = recipe("midi_clip");
    let added = run(
        dir,
        &["apply", "Bass.rizz.json", "-", "Sections.rizz"],
        &input,
        0,
    );
    let before = &saved["state"]["tracks"][0];
    let after = &added["state"]["tracks"][0];
    assert_eq!(before["forge"], after["forge"]);
    assert_eq!(before["clips"][0], after["clips"][0]);
    assert_eq!(after["clips"][1]["name"], "Chorus");
    assert_eq!(after["clips"][1]["start_ticks"], 30720);
    assert_eq!(after["clips"][1]["midi"]["notes"], json!([]));

    let raw = fs::read(dir.join("Bass.rizz.json")).unwrap();
    for variant in ["disabled", "unmarked", "future"] {
        let mut project: Value = serde_json::from_slice(&raw).unwrap();
        let track = &mut project["project"]["tracks"][0];
        match variant {
            "disabled" => track["org.rizzdaw.forge"]["enabled"] = json!(false),
            "unmarked" => {
                track
                    .as_object_mut()
                    .unwrap()
                    .remove("org.rizzdaw.live-midi");
            }
            _ => track["org.rizzdaw.forge"]["version"] = json!(2),
        }
        let path = dir.join("Unsupported.rizz.json");
        let bytes = serde_json::to_vec(&project).unwrap();
        fs::write(&path, &bytes).unwrap();
        let count = fs::read_dir(dir).unwrap().count();
        let failure = run(
            dir,
            &["apply", "Unsupported.rizz.json", "-", "Bad.rizz"],
            &input,
            64,
        );
        assert_eq!(failure["error"]["code"], "invalid_action", "{variant}");
        assert_eq!(failure["error"]["index"], 0);
        assert_eq!(fs::read(path).unwrap(), bytes);
        assert_eq!(fs::read_dir(dir).unwrap().count(), count);
    }
}

#[test]
fn off_grid_midi_reordering_preserves_source_and_reopens_at_exact_sample() {
    let folder = blank();
    let dir = folder.path();
    let actions = json!({"version":1,"actions":[
        {"op":"live_forge","name":"Lead","bars":1,"preset":"Gold Finch"},
        {"op":"notes","track":"Lead","notes":[{"start":0,"duration":480,"key":64,"velocity":100}]},
        {"op":"clip","track":"Lead","clip":"Lead","name":"Opening","start_ticks":4201},
        {"op":"midi_clip","track":"Lead","name":"Echo","at_tick":8041,"copy_from":"Opening"},
        {"op":"midi_clip","track":"Lead","name":"Rest","at_tick":361,"bars":1},
        {"op":"tempo","bpm":120}
    ]})
    .to_string();
    run(dir, &["plan", "Blank.rizz", "-"], &actions, 0);
    run(
        dir,
        &["apply", "Blank.rizz", "-", "Placed.rizz"],
        &actions,
        0,
    );
    let before = run(dir, &["inspect", "Placed.rizz"], "", 0);
    let clips = &before["tracks"][0]["clips"];
    assert_eq!(clips[0]["name"], "Rest");
    assert_eq!(clips[1]["name"], "Opening");
    assert_eq!(clips[1]["midi"], clips[2]["midi"]);
    let moved = json!({"version":1,"actions":[{"op":"clip","track":"Lead","clip":clips[1]["id"],"name":"Answer","start_ticks":11881}]}).to_string();
    run(dir, &["apply", "Placed.rizz", "-", "Moved.rizz"], &moved, 0);
    let after = run(dir, &["inspect", "Moved.rizz"], "", 0);
    let result = &after["tracks"][0]["clips"];
    assert_eq!(before["media"], after["media"]);
    assert_eq!(result[0], clips[0]);
    assert_eq!(result[1], clips[2]);
    assert_eq!(result[2]["id"], clips[1]["id"]);
    assert_eq!(result[2]["name"], "Answer");
    assert_eq!(result[2]["start_ticks"], 11881);
    let export = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(dir)
        .args([
            "render",
            "--rate",
            "48000",
            "--range",
            "4",
            "Moved.rizz",
            "Moved.wav",
        ])
        .output()
        .unwrap();
    assert!(export.status.success(), "{export:?}");
    let mut wav = hound::WavReader::open(dir.join("Moved.wav")).unwrap();
    let onset = wav.samples::<f32>().position(|s| s.unwrap() != 0.).unwrap() / 2;
    // Zero-based frame at 48 kHz / 120 BPM / 960 PPQ. Do not add a
    // one-frame synth attack: this patch produces signal on the onset.
    assert_eq!(onset, 8041 * 25);
}

#[test]
fn overlap_selector_and_budget_errors_refuse_the_whole_recipe() {
    let folder = blank();
    let dir = folder.path();
    let original = fs::read(dir.join("Blank.rizz")).unwrap();
    let section = |name: &str, at: i64, bars: i64| json!({"op":"midi_clip","track":"Bass","name":name,"at_bar":at,"bars":bars});
    for (bad, reason) in [
        (section("Verse", 1, 1), "overlap"),
        (section("Verse", 3, 2), "overlap"),
        (section("Verse", 5, 2), "overlap"),
        (section("Verse", 2, 5), "overlap"),
        (section("Chorus", 2, 1), "unique"),
        (section("Bass", 2, 1), "unique"),
        (
            section("00000000-0000-4000-8000-000000000001", 2, 1),
            "UUID",
        ),
        (section("  ", 2, 1), "name"),
        (section("Verse", 0, 1), "at_bar"),
        (
            json!({"op":"midi_clip","track":"Bass","name":"Verse","at_tick":4000,"at_bar":2,"bars":1}),
            "at_tick",
        ),
        (
            json!({"op":"midi_clip","track":"Bass","name":"Verse","at_tick":-1,"bars":1}),
            "at_tick",
        ),
        (
            json!({"op":"midi_clip","track":"Bass","name":"Verse","at_tick":3839,"copy_from":"Bass"}),
            "overlap",
        ),
        (
            json!({"op":"clip","track":"Bass","clip":"Chorus","name":"Bass"}),
            "unique",
        ),
        (
            json!({"op":"clip","track":"Bass","clip":"Chorus","start_ticks":3840,"source_offset_frames":1}),
            "direct Forge",
        ),
        (
            json!({"op":"clip","track":"Bass","clip":"Chorus","name":"Alt","length_ticks":100}),
            "direct Forge",
        ),
        (section("Verse", 6, 65), "bars"),
        (section("Verse", 260416, 2), "timeline"),
        (
            json!({"op":"midi_clip","track":"Bass","name":"Verse","bars":1}),
            "at_bar",
        ),
        (
            json!({"op":"midi_clip","track":"Bass","name":"Verse","at_bar":2,"bars":1,"notes":[]}),
            "unknown",
        ),
        (json!({"op":"notes","track":"Bass","notes":[]}), "ambiguous"),
        (
            json!({"op":"notes","track":"Bass","clip":"Chorus","notes":[{"start":7680,"duration":1,"key":60,"velocity":96}]}),
            "duration",
        ),
        (
            json!({"op":"clip","track":"Bass","clip":"Chorus","start_ticks":0}),
            "direct Forge",
        ),
    ] {
        let input = json!({"version":1,"actions":[
            {"op":"live_forge","name":"Bass","bars":1,"preset":"Gold Finch"},
            section("Chorus",4,2),bad
        ]})
        .to_string();
        for args in [
            &["plan", "Blank.rizz", "-"][..],
            &["apply", "Blank.rizz", "-", "Bad.rizz"][..],
        ] {
            let failure = run(dir, args, &input, 64);
            assert_eq!(failure["error"]["code"], "invalid_action");
            assert_eq!(failure["error"]["index"], 2, "{failure}");
            assert!(
                failure["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains(reason),
                "{failure}"
            );
        }
    }
    let oversized = json!({"version":1,"actions":[
        {"op":"tempo","bpm":120},
        {"op":"live_forge","name":"Bass","bars":64,"preset":"Gold Finch"},
        section("Chorus",65,64)
    ]});
    let failure = run(
        dir,
        &["apply", "Blank.rizz", "-", "Bad.rizz"],
        &oversized.to_string(),
        64,
    );
    assert_eq!(failure["error"]["index"], 2);
    assert!(
        failure["error"]["message"]
            .as_str()
            .unwrap()
            .contains("64 MiB")
    );
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    assert_eq!(fs::read(dir.join("Blank.rizz")).unwrap(), original);
}
