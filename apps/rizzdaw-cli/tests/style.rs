use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn cli(root: &Path, args: &[&str], recipe: Option<&Value>, ok: bool) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(root)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(input) = recipe {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.to_string().as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.success(), ok, "{args:?}: {output:?}");
    serde_json::from_slice(if output.stdout.is_empty() {
        &output.stderr
    } else {
        &output.stdout
    })
    .unwrap()
}

#[test]
fn dubstep_plan_is_seeded_and_keeps_real_sources_and_the_drop_grid() {
    let temp = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let root = temp.path();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/styles/dubstep");
    let args = [
        "style",
        "--generate",
        folder.to_str().unwrap(),
        "--seed",
        "7",
    ];
    let plan = cli(root, &args, None, true);
    assert_eq!(plan, cli(root, &args, None, true));
    assert_eq!(plan["bars"], 64);
    let clips = plan["clips"].as_array().unwrap();
    assert_eq!(clips.len(), 47);
    let rolls: Vec<_> = clips.iter().filter(|c| c["track"] == "perc").collect();
    assert_eq!(rolls.len(), 4);
    for (clip, bar) in rolls.iter().zip([16, 20, 48, 52]) {
        assert_eq!(clip["start_ticks"], bar * 3840);
        assert_eq!(clip["length_ticks"], 4 * 3840);
    }
    assert_eq!(rolls[0]["rack"], rolls[2]["rack"]);
    assert_eq!(rolls[1]["rack"], rolls[3]["rack"]);
    let first = &rolls[0]["rack"]["pads"][0];
    let last = &rolls[1]["rack"]["pads"][0];
    assert_eq!(
        first["steps"],
        json!([48, 0, 0, 0, 0, 0, 0, 0, 48, 0, 0, 0, 0, 0, 0, 0])
    );
    assert_eq!(
        last["steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| **v != 0)
            .count(),
        8
    );
    assert_eq!(
        last["extra"][2],
        json!([
            124, 124, 124, 124, 124, 124, 124, 124, 124, 124, 124, 124, 124, 0, 0, 0
        ])
    );
    assert_eq!(
        last["expression"][3]["ratchets"],
        json!([2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1])
    );
    assert_eq!(plan["pack"]["meta"]["bpm"]["default"], 140);
    let sections = plan["pack"]["sections"].as_array().unwrap();
    assert_eq!(
        sections
            .iter()
            .map(|s| s["bars"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [16, 8, 16, 8, 8, 8]
    );
    let actions = plan["recipe"]["actions"].as_array().unwrap();
    assert!(actions.len() <= 128);
    let rises: Vec<_> = actions
        .iter()
        .filter(|a| a["op"] == "automate" && a["track"] == "fx")
        .collect();
    assert_eq!(rises.len(), 1);
    assert_eq!(rises[0]["target"], "forge:filter1.cutoff");
    assert_eq!(
        rises[0]["points"],
        json!([
            {"tick":61440,"value":160.0},{"tick":92159,"value":14000.0},
            {"tick":184320,"value":160.0},{"tick":215039,"value":14000.0}
        ])
    );
    for id in ["sub", "bass", "fx"] {
        assert_eq!(
            actions
                .iter()
                .filter(|a| a["op"] == "forge" && a["track"] == id)
                .count(),
            1
        );
    }
    for id in ["sub", "bass"] {
        let clips: Vec<_> = plan["clips"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["track"] == id)
            .collect();
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0]["start_ticks"], 24 * 3840);
        assert_eq!(clips[1]["start_ticks"], 56 * 3840);
    }
    assert!(
        actions
            .iter()
            .any(|a| a["op"] == "modulate" && a["track"] == "bass")
    );
    let bass = actions
        .iter()
        .find(|a| a["op"] == "forge" && a["track"] == "bass")
        .unwrap();
    let steps = bass["set"]["lfo1.pattern"]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 24);
    assert!(steps.iter().all(|s| s["length"] == "1/4"));
    assert_eq!(
        steps
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bar| serde_json::to_string(bar).unwrap())
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        6
    );
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
}

fn save_blank(root: &Path) -> Vec<u8> {
    use rizz_core::{Document, ProjectId, ProjectMeta};
    let blank = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Drop",
        "2026-12-15T00:00:00Z",
        "0.9.0",
    ))
    .with_sample_rate_hint(48000);
    let bytes =
        rizz_persist::encode_rizz(&blank, &Default::default(), &rizz_persist::NoCodec).unwrap();
    fs::write(root.join("Blank.rizz"), &bytes).unwrap();
    bytes
}

#[test]
fn g5_studies_are_listed_once_at_their_authored_tempos() {
    let temp = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let list = cli(temp.path(), &["style", "list"], None, true);
    let styles = list["styles"].as_array().unwrap();
    for (id, name, bpm) in [
        ("lofi", "Receipt Drawer", 80),
        ("synthwave", "Flyover Lights", 100),
        ("ambient", "Tidal Glass", 72),
    ] {
        let mut matches = styles.iter().filter(|s| s["id"] == id);
        let entry = matches.next().unwrap();
        assert_eq!(entry["name"], name);
        assert_eq!(entry["bpm"]["default"], bpm);
        assert!(matches.next().is_none());
    }
}

#[test]
fn g5_sections_plan_on_blank_projects_without_replacing_the_master() {
    let temp = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let root = temp.path();
    let original = save_blank(root);
    for (id, bpm, section, bars, roles) in [
        (
            "lofi",
            80,
            "Pocket",
            4,
            &["chords", "bass", "perc", "fx"][..],
        ),
        (
            "synthwave",
            100,
            "Overpass",
            4,
            &["kick", "snare", "bass", "lead"][..],
        ),
        ("ambient", 72, "Reflection", 2, &["pad", "chords"][..]),
    ] {
        let mut recipe = json!({"version":1,"actions":[
            {"op":"tempo","bpm":bpm},
            {"op":"style","style":id,"section":section,"bars":bars,"at_bar":1,"seed":7}
        ]});
        let preview = cli(root, &["plan", "Blank.rizz", "-"], Some(&recipe), true);
        let state = &preview["state"];
        assert_eq!(state["master"]["devices"], json!([]));
        let tracks = state["tracks"].as_array().unwrap();
        let part = |role: &str| tracks.iter().find(|t| t["name"] == role).unwrap();
        assert_eq!(tracks.len(), roles.len() + usize::from(id == "lofi"));
        for role in roles {
            let clips = part(role)["clips"].as_array().unwrap();
            assert_eq!(clips.first().unwrap()["start_ticks"], 0);
            assert_eq!(clips.last().unwrap()["end_ticks"], bars * 3840);
        }
        if id == "lofi" {
            assert_eq!(part("Keys")["mix"]["role"], "Group");
            assert_eq!(part("Keys")["clips"], json!([]));
            assert_eq!(part("chords")["mix"]["output"], part("Keys")["id"]);
            assert_eq!(part("chords")["devices"], json!([]));
            let chain = &part("Keys")["devices"];
            assert_eq!(chain.as_array().unwrap().len(), 2);
            assert_eq!(chain[0]["enabled"], true);
            assert_eq!(chain[1]["enabled"], true);
            assert_eq!(chain[0]["type"], "builtin.crush");
            assert_eq!(chain[0]["params"]["jitter"].as_f64(), Some(0.));
            assert_eq!(chain[1]["type"], "builtin.saturation");
        } else if id == "synthwave" {
            assert_eq!(part("bass")["mix"]["duck_from"], part("kick")["id"]);
            let chain = &part("snare")["devices"];
            assert_eq!(chain[0]["type"], "builtin.reverb");
            assert_eq!(chain[1]["type"], "builtin.gate");
        }
        // Whole-song presets include mastering. Inserting a section into a
        // session must neither replace the user's chain nor append to it.
        let with_master = json!({"version":1,"actions":[
            recipe["actions"][0],
            {"op":"bus","name":"Existing","role":"group"},
            {"op":"insert","track":"Existing","type":"builtin.filter","params":{"freq_hz":880}},
            {"op":"insert","track":null,"type":"builtin.filter","params":{"freq_hz":440}},
            recipe["actions"][1]
        ]});
        let populated = cli(root, &["plan", "Blank.rizz", "-"], Some(&with_master), true);
        if id == "lofi" {
            let keys = populated["state"]["tracks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["name"] == "Keys")
                .unwrap();
            let kinds: Vec<_> = keys["devices"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| d["type"].as_str().unwrap())
                .collect();
            assert_eq!(kinds, ["builtin.crush", "builtin.saturation"]);
        }
        let existing = populated["state"]["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "Existing")
            .unwrap();
        assert_eq!(existing["devices"].as_array().unwrap().len(), 1);
        assert_eq!(
            existing["devices"][0]["params"]["freq_hz"].as_f64(),
            Some(880.)
        );
        let devices = populated["state"]["master"]["devices"].as_array().unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0]["type"], "builtin.filter");
        assert_eq!(devices[0]["params"]["freq_hz"].as_f64(), Some(440.));
        recipe["actions"][1]["roles"] = json!([roles[0]]);
        let rejected = cli(root, &["plan", "Blank.rizz", "-"], Some(&recipe), false);
        assert!(
            rejected["error"]["message"]
                .as_str()
                .unwrap()
                .contains("dubstep section")
        );
    }
    assert_eq!(fs::read(root.join("Blank.rizz")).unwrap(), original);
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

#[test]
fn dubstep_section_charges_one_cutoff_lane_across_repeated_builds() {
    let temp = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let root = temp.path();
    let original = save_blank(root);
    // One track, one Forge slot, one cutoff lane, plus one clip per build.
    // Fill the rest of the 128-action budget with ordinary single edits.
    for (section, at_bar, bars, padding, points) in
        [("Build", 1, 8, 124, 2), ("Build 2", 5, 16, 123, 4)]
    {
        let plan = |count, ok| {
            let mut actions = vec![json!({"op":"master","volume_db":-3}); count];
            actions.push(json!({"op":"style","style":"dubstep","section":section,
                "roles":["fx"],"at_bar":at_bar,"bars":bars}));
            cli(
                root,
                &["plan", "Blank.rizz", "-"],
                Some(&json!({"version":1,"actions":actions})),
                ok,
            )
        };
        let accepted = plan(padding, true);
        let lanes = accepted["state"]["tracks"][0]["forge_lanes"]["lanes"]
            .as_array()
            .unwrap();
        assert_eq!(lanes.len(), 1);
        assert_eq!(lanes[0]["target"], "forge.filter1.cutoff");
        assert_eq!(lanes[0]["points"].as_array().unwrap().len(), points);
        let rejected = plan(padding + 1, false);
        assert_eq!(
            rejected["error"]["message"],
            "Expanded style exceeds the recipe action limit"
        );
    }
    assert_eq!(fs::read(root.join("Blank.rizz")).unwrap(), original);
}

#[test]
fn dubstep_blank_section_keeps_independent_drums_and_charges_each_print_once() {
    let temp = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let root = temp.path();
    let bytes = save_blank(root);
    let recipe = |bars, roles: Value| {
        json!({"version":1,"actions":[{"op":"tempo","bpm":140},
        {"op":"style","style":"dubstep","section":"Drop","seed":7,"at_bar":1,"bars":bars,"roles":roles}]})
    };
    let run = |r: &Value, ok| cli(root, &["plan", "Blank.rizz", "-"], Some(r), ok);
    let all = json!(["kick", "snare", "hats", "bass", "sub"]);
    let full = run(&recipe(16, all.clone()), true);
    assert_eq!(full["state"]["track_count"], 5);
    let over = run(&recipe(32, all), false);
    assert!(
        over["error"]["message"]
            .as_str()
            .unwrap()
            .contains("64 MiB")
    );
    for roles in [
        json!([]),
        json!(["kick", "kick"]),
        json!(["not-active"]),
        json!(["lead"]),
    ] {
        run(&recipe(4, roles), false);
    }
    let draft = run(&recipe(32, json!(["kick", "snare", "hats", "bass"])), true);
    let parts = &draft["state"]["tracks"];
    assert_eq!(parts[3]["mix"]["duck_from"], parts[0]["id"]);
    assert_eq!(
        parts[3]["forge"]["patch"]["set"]["lfo1.pattern"]["steps"]
            .as_array()
            .unwrap()
            .len(),
        24
    );
    assert_eq!(parts[3]["clips"][1]["end_ticks"], 32 * 3840);
    let drums = recipe(10, json!(["kick"]));
    run(&drums, true);
    let mut reversed = drums.clone();
    reversed["actions"].as_array_mut().unwrap().reverse();
    let retimed = run(&reversed, true);
    let mut planned: Vec<_> = retimed["state"]["media"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["length_frames"].as_u64().unwrap())
        .collect();
    planned.sort_unstable();
    assert_eq!(planned, [164571, 329143]);
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    cli(
        root,
        &["apply", "Blank.rizz", "-", "Drums.rizz"],
        Some(&drums),
        true,
    );
    let song = cli(root, &["inspect", "Drums.rizz"], None, true);
    for name in ["kick", "Kick"] {
        let mut collision = drums.clone();
        collision["actions"][0] = json!({"op":"mix","track":"kick","name":name});
        let error = cli(root, &["plan", "Drums.rizz", "-"], Some(&collision), false);
        assert!(
            error["error"]["message"]
                .as_str()
                .unwrap()
                .contains("track already exists")
        );
    }
    let clips = &song["tracks"][0]["clips"];
    assert_eq!(song["media_count"], 2);
    assert_eq!(clips[0]["media"], clips[1]["media"]);
    assert_ne!(clips[0]["id"], clips[1]["id"]);
    assert_ne!(clips[1]["media"], clips[2]["media"]);
    assert_eq!(clips[2]["length_ticks"], 7680);
    let mut lengths = Vec::new();
    for row in song["media"].as_array().unwrap() {
        let wav = hound::WavReader::open(row["path_absolute"].as_str().unwrap()).unwrap();
        assert_eq!(wav.spec().channels, 2);
        lengths.push(wav.duration());
    }
    lengths.sort_unstable();
    assert_eq!(lengths, [164571, 329143]);
    let before = fs::read_dir(root).unwrap().count();
    cli(
        root,
        &["apply", "Blank.rizz", "-", "Drums.rizz"],
        Some(&drums),
        false,
    );
    assert_eq!(fs::read_dir(root).unwrap().count(), before);
    assert_eq!(fs::read(root.join("Blank.rizz")).unwrap(), bytes);
}

#[test]
#[ignore = "release CLI: print two 32-bar scores and measure all six taps"]
fn standalone_drop_from_blank_reopens_with_both_scores_and_all_scheduled_roles() {
    use rizz_core::{Document, ProjectId, ProjectMeta};
    let temp = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let root = temp.path();
    let blank = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Drop",
        "2026-12-15T00:00:00Z",
        "0.9.0",
    ))
    .with_sample_rate_hint(48000);
    let original =
        rizz_persist::encode_rizz(&blank, &Default::default(), &rizz_persist::NoCodec).unwrap();
    fs::write(root.join("Blank.rizz"), &original).unwrap();
    let section = |roles: Value| json!({"op":"style","style":"dubstep","section":"Drop","seed":7,"at_bar":1,"bars":32,"roles":roles});
    let edit = |src: &str, out: &str, revision: &str, actions: Value| {
        let recipe = json!({"version":1,"revision":revision,"actions":actions});
        let plan = cli(root, &["plan", src, "-"], Some(&recipe), true);
        assert_eq!(plan["source_revision"], revision);
        assert!(!root.join(out).exists());
        let applied = cli(root, &["apply", src, "-", out], Some(&recipe), true);
        let inspected = cli(root, &["inspect", out], None, true);
        assert_eq!(applied["revision"], inspected["revision"]);
        assert_eq!(inspected["warnings"], json!([]));
        inspected
    };
    let first = edit(
        "Blank.rizz",
        "Beat.rizz",
        &blake3::hash(&original).to_string(),
        json!([
            {"op":"tempo","bpm":140}, section(json!(["kick","snare","hats","bass"])),
            {"op":"insert","track":null,"type":"builtin.limiter","params":{"drive_db":12.5,"ceiling_db":-1.6}}
        ]),
    );
    let song = edit(
        "Beat.rizz",
        "Drop.rizz",
        first["revision"].as_str().unwrap(),
        json!([
            section(json!(["sub"])),{"op":"route","track":"sub","duck_from":"kick","duck_db":5}
        ]),
    );
    let tracks = &song["tracks"];
    assert_eq!(tracks.as_array().unwrap().len(), 5);
    assert_eq!(tracks[3]["forge"], first["tracks"][3]["forge"]);
    for i in [3, 4] {
        assert_eq!(tracks[i]["forge"]["enabled"], true);
        assert_eq!(tracks[i]["mix"]["duck_from"], tracks[0]["id"]);
    }
    let pack = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/styles/dubstep")
        .canonicalize()
        .unwrap();
    let report = cli(
        root,
        &[
            "critique",
            "Drop.rizz",
            "--style",
            pack.to_str().unwrap(),
            "--range",
            "1:32",
            "--section",
            "Drop",
        ],
        None,
        true,
    );
    assert_eq!(report["revision"], song["revision"]);
    assert_eq!(report["range"], json!({"first_bar":1,"last_bar":32}));
    let findings = report["findings"].as_array().unwrap();
    let activity = findings
        .iter()
        .find(|f| f["id"] == "section_activity.1")
        .unwrap();
    assert_eq!(activity["measured"]["roles"].as_object().unwrap().len(), 5);
    assert_ne!(activity["severity"], "missing", "{activity}");
    assert!(findings.iter().any(|f| f["id"] == "wobble"));
    assert_eq!(fs::read(root.join("Blank.rizz")).unwrap(), original);
}

#[test]
fn bundled_style_through_new_song_section_plan_apply_and_reopen() {
    let temp = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let root = temp.path();
    let list = cli(root, &["style", "list"], None, true);
    let minimal = list["styles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|style| style["id"] == "minimal")
        .unwrap();
    assert_eq!(minimal["name"], "Glass Orchard");
    assert_eq!(minimal["bpm"], json!({"min":108,"default":114,"max":120}));
    let new = |folder: &str, ok| {
        cli(
            root,
            &[
                "new-song", "--style", "minimal", "--key", "Am", "--bars", "4", "--seed", "7",
                "--out", folder,
            ],
            None,
            ok,
        )
    };
    let song = new("A", true);
    assert_eq!(song["bars"], 4);
    assert_eq!(song["bpm"], 114.);
    let original = fs::read(root.join("A/Song.rizz")).unwrap();
    new("A", false);
    assert_eq!(fs::read(root.join("A/Song.rizz")).unwrap(), original);
    new("B", true);
    for name in ["part-1-1.wav", "part-1-2.wav", "part-2-1.wav"] {
        let bytes = fs::read(root.join("A").join(name)).unwrap();
        assert!(bytes.len() > 1000 && bytes[100..].iter().any(|&b| b != 0));
        assert_eq!(
            blake3::hash(&bytes),
            blake3::hash(&fs::read(root.join("B").join(name)).unwrap())
        );
    }
    let dir = root.join("A");
    let before = cli(&dir, &["inspect", "Song.rizz"], None, true);
    let tracks = &before["tracks"];
    assert_eq!(tracks[0]["clips"][0]["midi"]["root"], 9);
    assert_eq!(tracks[1]["clips"][0]["start_ticks"], 7680);
    assert_eq!(tracks[0]["mix"]["output"], tracks[2]["id"]);
    let recipe = json!({"version":1,"actions":[{"op":"style","style":"minimal","section":"Answer","at_bar":5,"bars":3,"seed":7}]});
    let preview = cli(&dir, &["plan", "Song.rizz", "-"], Some(&recipe), true);
    assert!(!dir.join("Edited.rizz").exists());
    let applied = cli(
        &dir,
        &["apply", "Song.rizz", "-", "Edited.rizz"],
        Some(&recipe),
        true,
    );
    let reopened = cli(&dir, &["inspect", "Edited.rizz"], None, true);
    assert_eq!(reopened["tracks"], applied["state"]["tracks"]);
    for result in [&preview["state"], &reopened] {
        let edited = &result["tracks"];
        assert_eq!(edited.as_array().unwrap().len(), 6);
        for i in [3, 4] {
            let clips = &edited[i]["clips"];
            assert_eq!(clips[0]["start_ticks"], 15360);
            assert_eq!(clips[1]["end_ticks"], 26880);
            assert_eq!(clips[1]["midi"]["bars"], 1);
        }
    }
    for bad in [
        json!({"section":"Drop"}),
        json!({"style":"../minimal"}),
        json!({"at_bar":0}),
        json!({"bars":65}),
        json!({"seed":-1}),
        json!({"extra":true}),
    ] {
        let mut action = recipe.clone();
        action["actions"][0]
            .as_object_mut()
            .unwrap()
            .extend(bad.as_object().unwrap().clone());
        cli(
            &dir,
            &["apply", "Song.rizz", "-", "Bad.rizz"],
            Some(&action),
            false,
        );
        assert!(!dir.join("Bad.rizz").exists());
    }
    assert_eq!(fs::read(dir.join("Song.rizz")).unwrap(), original);
}

#[test]
fn reject_unsafe_unknown_and_out_of_range_style_inputs_before_publication() {
    let temp = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let root = temp.path();
    for extra in [
        ["--key", "Fm"],
        ["--bars", "65"],
        ["--seed", "-1"],
        ["--style", "minimal"],
        ["--bpm", "120"],
    ] {
        cli(
            root,
            &[
                "new-song", "--style", "minimal", extra[0], extra[1], "--out", "Rejected",
            ],
            None,
            false,
        );
        assert!(!root.join("Rejected").exists());
    }
    for id in ["../minimal", "missing-style", "minimal/style.json"] {
        cli(
            root,
            &["new-song", "--style", id, "--out", "Rejected"],
            None,
            false,
        );
        assert!(!root.join("Rejected").exists());
    }
}
