//! T-190: exercise the installed command against disposable native songs.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use rizz_core::ProjectId;
use serde_json::{Value, json};

struct Song(PathBuf);

impl Drop for Song {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Song {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("review-{}", ProjectId::new()));
        let out = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .arg("new-song")
            .arg(&path)
            .args(["--bars", "1", "--bpm", "120"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        Self(path)
    }

    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }

    fn success(&self, args: &[&str]) -> Value {
        let out = self.cli(args);
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

#[test]
fn saved_revision_non_aligned_half_open_range_and_independent_taps() {
    let song = Song::new();
    let state = song.success(&["inspect", "Song.rizz"]);
    let id = state["tracks"][0]["id"].as_str().unwrap();
    let result = song.success(&[
        "review", "Song.rizz", "--revision", state["revision"].as_str().unwrap(),
        "--start", "961", "--end", "1920", "--track", id,
    ]);
    assert_eq!(result["ok"], true);
    assert_eq!(result["revision"], state["revision"]);
    let report = &result["report"];
    assert_eq!(report["frames"], json!({"start":24025,"end":48000}));
    assert_eq!(report["audio"][0]["tap"]["source"], "master");
    assert_eq!(report["audio"][1]["tap"], json!({"source":"independent_dry","track_id":id}));
    assert_eq!(report["audio"][1]["valid_frames"], 23975);
    assert!(report["audio"][1]["sample_peak"].as_f64().unwrap() > 0.01);
    assert_eq!(song.success(&["inspect", "Song.rizz"]), state);
}
