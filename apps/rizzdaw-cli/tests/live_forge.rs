//! Black-box recipe replay from a project with no tracks, slots or media.
use rizz_core::{Document, ProjectId, ProjectMeta, TempoBpm};
use rizz_persist::{Extensions, NoCodec, SaveOptions, save_atomic};
use rizzdaw_cli::Staging;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn blank() -> Staging {
    let folder = Staging::new(&std::env::temp_dir()).unwrap();
    let doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Blank",
        "2026-12-22T00:00:00Z",
        "0.9.3",
    ))
    .with_tempo(TempoBpm::new(100.).unwrap())
    .with_sample_rate_hint(48_000);
    save_atomic(
        &folder.path().join("Blank.rizz"),
        &doc,
        &Extensions::default(),
        &NoCodec,
        &SaveOptions::default(),
    )
    .unwrap();
    folder
}

fn run(dir: &Path, args: &[&str], input: &str, success: bool) -> Value {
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
    let result = child.wait_with_output().unwrap();
    assert_eq!(result.status.success(), success, "{args:?} {result:?}");
    let bytes = if success {
        &result.stdout
    } else {
        &result.stderr
    };
    let value: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(value["ok"], success);
    if value["error"]["code"] == "invalid_action" {
        assert_eq!(result.status.code(), Some(64));
    }
    value
}

#[test]
fn empty_song_to_live_patterns_edits_reopen_and_replay() {
    let folder = blank();
    let dir = folder.path();
    let original = fs::read(dir.join("Blank.rizz")).unwrap();
    let initial = run(dir, &["inspect", "Blank.rizz"], "", true);
    assert_eq!(initial["tracks"], json!([]));
    assert_eq!(initial["media"], json!([]));
    let discovery = run(dir, &["actions"], "", true);
    let spec = discovery["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["op"] == "live_forge")
        .unwrap();
    let bass = json!({"op":"live_forge","name":"Bass","preset":"Deep Diction"});
    assert_eq!(spec["example"], bass);
    // FW93's empty seed plus factory and labeled originals. Tempo follows
    // creation to exercise final-clock staging rather than an initial estimate.
    let recipe = json!({"version":1,"revision":initial["revision"],"actions":[
        bass,
        {"op":"live_forge","name":"Chords","patch":{"version":1,"set":{},"route":[]}},
        {"op":"live_forge","name":"Lead","patch":{"version":1,"preset":"FW93 Glass","set":{"osc1.table":"Gold Keys","osc1.level":0.46}}},
        {"op":"tempo","bpm":120},
        {"op":"notes","track":"Bass","notes":[{"start":0,"duration":432,"key":33,"velocity":96}]},
        {"op":"notes","track":"Chords","notes":[{"start":0,"duration":3744,"key":57,"velocity":58}]},
        {"op":"notes","track":"Lead","notes":[{"start":29760,"duration":720,"key":72,"velocity":86}]},
        {"op":"forge","track":"Bass","set":{"osc1.pos":0.25}},
        {"op":"forge","track":"Chords","set":{"osc1.table":"Underpass Choir","osc1.level":0.38}},
        {"op":"forge","track":"Lead","set":{"osc2.level":0.12}},
        {"op":"automate","track":"Chords","target":"forge:filter1.cutoff","points":[
            {"tick":0,"value":650.0},{"tick":15360,"value":1400.0},{"tick":26880,"value":900.0}]}
    ]}).to_string();
    let plan = run(dir, &["plan", "Blank.rizz", "-"], &recipe, true);
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    assert_eq!(plan["state"]["track_count"], 3);
    let apply = run(
        dir,
        &["apply", "Blank.rizz", "-", "Song.rizz.json"],
        &recipe,
        true,
    );
    let song = run(dir, &["inspect", "Song.rizz.json"], "", true);
    assert_eq!(song["revision"], apply["revision"]);
    assert_eq!(song["tracks"], apply["state"]["tracks"]);
    assert_eq!(song["media_count"], 3);
    let raw: Value =
        serde_json::from_slice(&fs::read(dir.join("Song.rizz.json")).unwrap()).unwrap();
    for (i, track) in song["tracks"].as_array().unwrap().iter().enumerate() {
        let saved = &raw["project"]["tracks"][i];
        assert_eq!(saved["org.rizzdaw.live-midi"], 1);
        assert_eq!(saved["org.rizzdaw.forge"]["id"], track["forge"]["id"]);
        assert_eq!(track["forge"]["enabled"], true);
        assert_eq!(
            track["forge"]["patch"],
            plan["state"]["tracks"][i]["forge"]["patch"]
        );
        assert_eq!(
            saved["clips"][0]["org.rizzdaw.pattern"]["midi"],
            track["clips"][0]["midi"]
        );
        let clip = &track["clips"][0];
        assert_eq!(clip["end_ticks"], 30720);
        assert_eq!(clip["midi"]["bars"], 8);
        assert_eq!(clip["midi"]["notes"].as_array().unwrap().len(), 1);
        let media = song["media"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == clip["media"])
            .unwrap();
        let path = dir.join(media["path_relative"].as_str().unwrap());
        assert_eq!(
            path.canonicalize().unwrap(),
            Path::new(media["path_absolute"].as_str().unwrap())
        );
        assert_eq!(media["length_frames"], 768000);
        assert_eq!(
            media["content_hash"],
            blake3::hash(&fs::read(&path).unwrap()).to_string()
        );
        let mut wav = hound::WavReader::open(path).unwrap();
        assert_eq!(wav.duration(), 768000);
        assert_eq!((wav.spec().sample_rate, wav.spec().channels), (48000, 2));
        assert!(wav.samples::<f32>().all(|s| s.unwrap() == 0.));
    }
    let tracks = &song["tracks"];
    assert_eq!(tracks[0]["forge"]["patch"]["preset"], "Deep Diction");
    assert_eq!(tracks[0]["forge"]["patch"]["set"]["osc1.pos"], 0.25);
    assert!(tracks[1]["forge"]["patch"].get("preset").is_none());
    assert!(tracks[1].get("forge_lanes").is_some());
    assert_eq!(tracks[2]["forge"]["patch"]["preset"], "FW93 Glass");
    assert_eq!(
        tracks[2]["forge"]["patch"]["set"]["osc1.table"],
        "Gold Keys"
    );
    // Replay by name on the same genuine empty input. IDs are provisional;
    // music and control values must not depend on freshly allocated UUIDs.
    let replay = run(
        dir,
        &["apply", "Blank.rizz", "-", "Replay.rizz"],
        &recipe,
        true,
    );
    for (i, track) in tracks.as_array().unwrap().iter().enumerate() {
        let other = &replay["state"]["tracks"][i];
        assert_eq!(track["forge"]["patch"], other["forge"]["patch"]);
        assert_eq!(track["clips"][0]["midi"], other["clips"][0]["midi"]);
    }
    let edits = json!({"version":1,"actions":[
        {"op":"notes","track":"Lead","notes":[]},
        {"op":"forge","track":"Lead","set":{"filter1.cutoff":0.5}}
    ]});
    run(
        dir,
        &["apply", "Song.rizz.json", "-", "Edit.rizz"],
        &edits.to_string(),
        true,
    );
    let edited = run(dir, &["inspect", "Edit.rizz"], "", true);
    let lead = &edited["tracks"][2];
    assert_eq!(lead["id"], tracks[2]["id"]);
    assert_eq!(lead["forge"]["id"], tracks[2]["forge"]["id"]);
    assert_eq!(lead["clips"][0]["id"], tracks[2]["clips"][0]["id"]);
    assert_eq!(lead["clips"][0]["midi"]["notes"], json!([]));
    assert_eq!(lead["forge"]["patch"]["preset"], "FW93 Glass");
    assert_eq!(lead["forge"]["patch"]["set"]["filter1.cutoff"], 0.5);
    assert_eq!(edited["media"], song["media"]);
    assert_eq!(fs::read(dir.join("Blank.rizz")).unwrap(), original);
    let render = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(dir)
        .args(["render", "--range", "1", "Edit.rizz", "Live.wav"])
        .output()
        .unwrap();
    assert!(render.status.success(), "{render:?}");
    let mut audio = hound::WavReader::open(dir.join("Live.wav")).unwrap();
    assert!(audio.samples::<f32>().any(|s| s.unwrap().abs() > 0.0001));
}

#[test]
fn invalid_live_recipes_leave_no_project_or_generated_media() {
    let folder = blank();
    let dir = folder.path();
    let original = fs::read(dir.join("Blank.rizz")).unwrap();
    let seed = json!({"op":"live_forge","name":"Bass","preset":"Deep Diction","bars":1});
    for bad in [
        seed.clone(),
        json!({"op":"live_forge","name":"Keys","preset":"Glass Velocity Keys"}),
        json!({"op":"live_forge","name":"Keys"}),
        json!({"op":"live_forge","name":"Keys","preset":"Gold Finch","patch":{"version":1,"set":{}}}),
        json!({"op":"live_forge","name":"Keys","patch":{"version":1,"preset":"Missing","set":{}}}),
        json!({"op":"live_forge","name":"Keys","patch":{"version":1,"preset":"Gold Finch","set":{"osc1.pos":0.2}}}),
        json!({"op":"live_forge","name":"Keys","patch":{"version":1,"preset":"   ","set":{"osc1.pos":0.2}}}),
        json!({"op":"live_forge","name":"Keys","patch":{"version":1,"set":{"osc1.pos":2}}}),
        json!({"op":"live_forge","name":"Keys","preset":"Gold Finch","bars":65}),
        json!({"op":"live_forge","name":"Keys","preset":"Gold Finch","path":"user.wav"}),
        json!({"op":"notes","track":"Bass","notes":[{"start":3840,"duration":1,"key":48,"velocity":80}]}),
        json!({"op":"forge","track":"Bass","preset":"Missing"}),
    ] {
        let recipe = json!({"version":1,"actions":[seed,bad]}).to_string();
        for args in [
            &["plan", "Blank.rizz", "-"][..],
            &["apply", "Blank.rizz", "-", "Bad.rizz"][..],
        ] {
            let err = run(dir, args, &recipe, false);
            assert_eq!(err["error"]["code"], "invalid_action");
            assert_eq!(err["error"]["index"], 1, "{err}");
        }
    }
    let duplicate = r#"{"version":1,"actions":[{"op":"live_forge","name":"Bass","patch":{"version":1,"set":{"osc1.pos":0.1,"osc1.pos":0.2}}}]}"#;
    let err = run(
        dir,
        &["apply", "Blank.rizz", "-", "Bad.rizz"],
        duplicate,
        false,
    );
    assert_eq!(err["error"]["index"], 0);
    let oversized = json!({"version":1,"actions":[
        {"op":"live_forge","name":"Bass","preset":"Deep Diction","bars":64},
        {"op":"live_forge","name":"Lead","preset":"Gold Finch","bars":64}
    ]})
    .to_string();
    let err = run(
        dir,
        &["apply", "Blank.rizz", "-", "Bad.rizz"],
        &oversized,
        false,
    );
    assert_eq!(err["error"]["index"], 1);
    assert!(err["error"]["message"].as_str().unwrap().contains("64 MiB"));
    let recipe = json!({"version":1,"actions":[seed]}).to_string();
    let err = run(
        dir,
        &["apply", "Blank.rizz", "-", "Blank.rizz"],
        &recipe,
        false,
    );
    assert_eq!(err["error"]["code"], "output_exists");
    // A dangling destination only collides at no-replace publication, after
    // staging the WAV. The current transaction must remove its own directory.
    #[cfg(unix)]
    {
        let link = dir.join("Late.rizz");
        std::os::unix::fs::symlink("absent", &link).unwrap();
        let err = run(
            dir,
            &["apply", "Blank.rizz", "-", "Late.rizz"],
            &recipe,
            false,
        );
        assert_eq!(err["error"]["code"], "output_exists");
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("absent"));
        fs::remove_file(link).unwrap();
    }
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    assert_eq!(fs::read(dir.join("Blank.rizz")).unwrap(), original);
}
