//! Copy a live MIDI section without sharing its editable pattern or backing.
use rizzdaw_cli::Staging;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn cli(dir: &Path, args: &[&str], actions: &[Value], exit: i32) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !actions.is_empty() {
        let input = json!({"version":1,"actions":actions});
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.to_string().as_bytes())
            .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(exit),
        "{args:?} {actions:?} {out:?}"
    );
    serde_json::from_slice(if exit == 0 { &out.stdout } else { &out.stderr }).unwrap()
}

fn blank() -> Staging {
    let folder = Staging::new(&std::env::temp_dir()).unwrap();
    cli(folder.path(), &["blank", "Blank.rizz"], &[], 0);
    folder
}

fn bass(bars: u32) -> Value {
    json!({"op":"live_forge","name":"Bass","preset":"Deep Diction","bars":bars})
}

fn reject(dir: &Path, source: &str, actions: &[Value], reason: &str) {
    let original = fs::read(dir.join(source)).unwrap();
    let count = fs::read_dir(dir).unwrap().count();
    for args in [
        &["plan", source, "-"][..],
        &["apply", source, "-", "Bad.rizz"][..],
    ] {
        let err = cli(dir, args, actions, 64);
        assert_eq!(err["error"]["code"], "invalid_action", "{err}");
        assert_eq!(err["error"]["index"], actions.len() - 1, "{err}");
        assert!(
            err["error"]["message"].as_str().unwrap().contains(reason),
            "{err}"
        );
        assert_eq!(fs::read_dir(dir).unwrap().count(), count);
        assert_eq!(fs::read(dir.join(source)).unwrap(), original);
    }
}

#[test]
fn catalog_copy_captures_pending_music_and_survives_independent_edits() {
    let folder = blank();
    let dir = folder.path();
    let catalog = cli(dir, &["actions"], &[], 0);
    let spec = catalog["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["op"] == "midi_clip")
        .unwrap();
    assert_eq!(spec["fields"]["copy_from"]["type"], "string");
    let copy = &spec["copy_form"]["example"];
    assert_eq!(copy["copy_from"], "Bass");
    assert!(copy.get("bars").is_none());
    let phrase = json!([{"start":240,"duration":480,"key":40,"velocity":73},
                        {"start":30240,"duration":480,"key":45,"velocity":102}]);
    let actions = [
        bass(8),
        json!({"op":"notes","track":"Bass","notes":phrase}),
        json!({"op":"forge","track":"Bass","set":{"osc1.pos":0.375}}),
        copy.clone(),
        json!({"op":"notes","track":"Bass","clip":"Bass","notes":[]}),
        json!({"op":"tempo","bpm":120}),
    ];
    let plan = cli(dir, &["plan", "Blank.rizz", "-"], &actions, 0);
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    assert_eq!(
        plan["state"]["tracks"][0]["clips"][1]["midi"]["notes"],
        phrase
    );
    let result = cli(dir, &["apply", "Blank.rizz", "-", "Song.rizz"], &actions, 0);
    let saved = cli(dir, &["inspect", "Song.rizz"], &[], 0);
    assert_eq!(saved["tracks"], result["state"]["tracks"]);
    assert_eq!(saved["media_count"], 2);
    let track = &saved["tracks"][0];
    assert_eq!(track["forge"]["patch"]["set"]["osc1.pos"], 0.375);
    let first = &track["clips"][0];
    let second = &track["clips"][1];
    assert_eq!(first["midi"]["notes"], json!([]));
    assert_eq!(second["midi"]["notes"], phrase);
    assert_eq!(second["name"], "Reprise");
    assert_eq!(second["start_ticks"], 30720);
    assert_eq!(second["end_ticks"], 61440);
    assert_ne!(first["id"], second["id"]);
    assert_ne!(first["media"], second["media"]);
    let media = saved["media"].as_array().unwrap();
    assert_ne!(media[0]["path_relative"], media[1]["path_relative"]);
    let backing = media.iter().find(|m| m["id"] == second["media"]).unwrap();
    let path = dir.join(backing["path_relative"].as_str().unwrap());
    assert_eq!(
        backing["content_hash"],
        blake3::hash(&fs::read(&path).unwrap()).to_string()
    );
    let mut wav = hound::WavReader::open(path).unwrap();
    assert_eq!((wav.duration(), wav.spec().channels), (768000, 2));
    assert!(wav.samples::<f32>().all(|s| s.unwrap() == 0.));

    let edits = [
        json!({"op":"midi_clip","track":track["id"],"name":"Outro","at_bar":17,"copy_from":second["id"]}),
        json!({"op":"notes","track":"Bass","clip":"Reprise","notes":[]}),
    ];
    cli(dir, &["apply", "Song.rizz", "-", "Edit.rizz"], &edits, 0);
    let edited = cli(dir, &["inspect", "Edit.rizz"], &[], 0);
    let after = &edited["tracks"][0];
    assert_eq!(after["forge"], track["forge"]);
    assert_eq!(&after["clips"][0], first);
    assert_eq!(after["clips"][1]["id"], second["id"]);
    assert_eq!(after["clips"][1]["midi"]["notes"], json!([]));
    assert_eq!(after["clips"][2]["midi"], second["midi"]);
}

#[test]
fn copied_trim_keeps_pattern_metadata_and_budgets_the_source_offset() {
    let folder = blank();
    let dir = folder.path();
    let actions = [
        json!({"op":"tempo","bpm":120}),
        bass(2),
        json!({"op":"compose","track":"Bass","spec":{"style":"arp","root":50,"scale":"minor"}}),
    ];
    cli(
        dir,
        &["apply", "Blank.rizz", "-", "Seed.rizz.json"],
        &actions,
        0,
    );
    // Model an existing Studio trim; the CLI's generic clip edit is guarded
    // on live tracks. The two-bar pattern still has its original local notes.
    let mut doc: Value =
        serde_json::from_slice(&fs::read(dir.join("Seed.rizz.json")).unwrap()).unwrap();
    // Only the native frame clock is needed; copying never opens the source WAV.
    doc["project"]["media"][0]["rate"] = json!(44100);
    let src = &mut doc["project"]["tracks"][0]["clips"][0];
    src["length_ticks"] = json!(3840);
    src["source_offset_frames"] = json!(22050);
    src["gain_db"] = json!(-3.5);
    src["color"] = json!("#123456");
    src["fade_in_ticks"] = json!(120);
    src["fade_out_ticks"] = json!(240);
    src["fade_shape"] = json!("linear");
    src["future"] = json!({"articulation":"light"});
    fs::write(dir.join("Trim.rizz.json"), doc.to_string()).unwrap();
    let copy =
        json!({"op":"midi_clip","track":"Bass","name":"Answer","at_bar":2,"copy_from":"Bass"});
    let result = cli(
        dir,
        &["apply", "Trim.rizz.json", "-", "Copy.rizz.json"],
        &[copy],
        0,
    );
    let raw: Value =
        serde_json::from_slice(&fs::read(dir.join("Copy.rizz.json")).unwrap()).unwrap();
    let clips = &raw["project"]["tracks"][0]["clips"];
    for field in [
        "org.rizzdaw.pattern",
        "future",
        "length_ticks",
        "source_offset_frames",
        "color",
        "gain_db",
        "fade_in_ticks",
        "fade_out_ticks",
        "fade_shape",
    ] {
        assert_eq!(
            clips[1][field], doc["project"]["tracks"][0]["clips"][0][field],
            "{field}"
        );
    }
    let media = result["state"]["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == clips[1]["media"])
        .unwrap();
    // One beat of prefix, then one bar at 120 BPM, all at 44.1 kHz.
    assert_eq!(media["length_frames"], 110250);
    let path = dir.join(media["path_relative"].as_str().unwrap());
    let wav = hound::WavReader::open(path).unwrap();
    assert_eq!((wav.spec().sample_rate, wav.duration()), (44100, 110250));
}

#[test]
fn copy_refuses_invalid_placement_selectors_and_over_budget_batches() {
    let folder = blank();
    let dir = folder.path();
    let copy =
        json!({"op":"midi_clip","track":"Bass","name":"Again","at_bar":3,"copy_from":"Bass"});
    for (field, value, reason) in [
        ("bars", json!(2), "bars"),
        ("copy_from", json!(null), "copy_from"),
        ("copy_from", json!("Absent"), "copy_from"),
        ("copy_from", json!("Lead"), "copy_from"),
        ("copy_from", json!(""), "copy_from"),
        ("name", json!("Bass"), "unique"),
        ("at_bar", json!(2), "overlap"),
        ("at_bar", json!(260416), "timeline"),
    ] {
        let mut bad = copy.clone();
        bad[field] = value;
        reject(
            dir,
            "Blank.rizz",
            &[
                bass(2),
                json!({"op":"live_forge","name":"Lead","preset":"Gold Finch"}),
                bad,
            ],
            reason,
        );
    }
    let mut neither = copy.clone();
    neither.as_object_mut().unwrap().remove("copy_from");
    reject(dir, "Blank.rizz", &[bass(2), neither], "bars");
    let mut large = copy;
    large["at_bar"] = json!(65);
    reject(
        dir,
        "Blank.rizz",
        &[json!({"op":"tempo","bpm":120}), bass(64), large],
        "64 MiB",
    );
}
