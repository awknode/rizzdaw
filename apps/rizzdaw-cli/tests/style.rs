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
