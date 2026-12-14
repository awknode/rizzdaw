//! T-190: exercise the installed command against disposable native songs.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::Arc;

use rizz_core::{
    BuiltinKind, DeviceId, DeviceKind, DeviceSlot, PluginInstanceId, ProjectId, Ticks, TrackId,
};
use rizz_persist::{NoCodec, encode_rizz, open_project};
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

    fn refuses(&self, revision: &str, extra: &[&str], code: &str) {
        let mut args = vec![
            "review",
            "Song.rizz",
            "--revision",
            revision,
            "--start",
            "961",
            "--end",
            "1920",
        ];
        args.extend_from_slice(extra);
        let out = self.cli(&args);
        assert!(out.stdout.is_empty() && !out.status.success(), "{out:?}");
        let error: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(error["error"]["code"], code, "{error}");
        assert!(!error.to_string().contains("Song.rizz"));
    }
}

#[test]
fn external_slots_even_when_disabled_are_rejected_before_missing_media() {
    let song = Song::new();
    let path = song.0.join("Song.rizz");
    let loaded = open_project(&path, &NoCodec).unwrap();
    fs::remove_file(song.0.join("Bass.wav")).unwrap();
    for (master, first, enabled) in [
        (false, true, true),
        (false, false, true),
        (false, false, false),
        (true, true, true),
        (true, true, false),
    ] {
        let slot = DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Clap {
                instance: PluginInstanceId::new(),
                plugin_id: if master { "vst3:test" } else { "external-test" }.into(),
                plugin_name: "private".into(),
                state: None,
            },
        )
        .with_enabled(enabled);
        let mut slots = Vec::new();
        if !first {
            slots.push(Arc::new(DeviceSlot::new(
                DeviceId::new(),
                DeviceKind::Builtin(BuiltinKind::Filter),
            )));
        }
        slots.push(Arc::new(slot));
        let mut doc = (*loaded.document).clone();
        if master {
            let bus = (**doc.master()).clone().with_devices(slots);
            doc = doc.with_master(Arc::new(bus));
        } else {
            let mut tracks = doc.tracks().to_vec();
            tracks[2] = Arc::new((*tracks[2]).clone().with_devices(slots).with_mute(true));
            doc = doc.with_tracks(tracks);
        }
        let bytes = encode_rizz(&doc, &loaded.extensions, &NoCodec).unwrap();
        fs::write(&path, &bytes).unwrap();
        song.refuses(&blake3::hash(&bytes).to_string(), &[], "external_plugin");
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn stale_duplicate_bad_options_cancel_and_media_substitution() {
    let song = Song::new();
    let state = song.success(&["inspect", "Song.rizz"]);
    let rev = state["revision"].as_str().unwrap();
    let id = state["tracks"][0]["id"].as_str().unwrap();
    song.refuses(&"0".repeat(64), &[], "stale_revision");
    song.refuses(rev, &["--track", id, "--track", id], "limit");
    song.refuses(
        rev,
        &["--track", &TrackId::new().to_string()],
        "unknown_track",
    );
    song.refuses(rev, &["--start", "1"], "usage");
    song.refuses(rev, &["--trust-instruments"], "usage");
    song.refuses(rev, &["--plugin-cache", "file"], "usage");
    song.refuses(rev, &["--cancel-file", "Song.rizz"], "cancelled");
    let path = song.0.join("Bass.wav");
    let mut bytes = fs::read(&path).unwrap();
    bytes[100] ^= 1;
    fs::write(&path, &bytes).unwrap();
    song.refuses(rev, &[], "media_changed");
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::remove_file(path).unwrap();
    song.refuses(rev, &[], "missing_media");
}

#[test]
fn saved_loop_is_ignored_on_private_copy_only() {
    let song = Song::new();
    let path = song.0.join("Song.rizz");
    let loaded = open_project(&path, &NoCodec).unwrap();
    let review = |bytes: &[u8]| {
        song.success(&[
            "review",
            "Song.rizz",
            "--revision",
            &blake3::hash(bytes).to_string(),
            "--start",
            "960",
            "--end",
            "1920",
        ])
    };
    let before = review(&fs::read(&path).unwrap());
    let looping = (*loaded.document)
        .clone()
        .with_loop(Some((Ticks(0), Ticks(240))), true)
        .unwrap();
    let bytes = encode_rizz(&looping, &loaded.extensions, &NoCodec).unwrap();
    fs::write(&path, &bytes).unwrap();
    let after = review(&bytes);
    assert_eq!(before["report"]["audio"], after["report"]["audio"]);
    assert_ne!(
        before["report"]["snapshot_id"],
        after["report"]["snapshot_id"]
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn saved_revision_non_aligned_half_open_range_and_independent_taps() {
    let song = Song::new();
    let state = song.success(&["inspect", "Song.rizz"]);
    let id = state["tracks"][0]["id"].as_str().unwrap();
    let result = song.success(&[
        "review",
        "Song.rizz",
        "--revision",
        state["revision"].as_str().unwrap(),
        "--start",
        "961",
        "--end",
        "1920",
        "--track",
        id,
    ]);
    assert_eq!(result["ok"], true);
    assert_eq!(result["revision"], state["revision"]);
    let report = &result["report"];
    assert_eq!(report["frames"], json!({"start":24025,"end":48000}));
    assert_eq!(report["audio"][0]["tap"]["source"], "master");
    assert_eq!(
        report["audio"][1]["tap"],
        json!({"source":"independent_dry","track_id":id})
    );
    assert_eq!(report["audio"][1]["valid_frames"], 23975);
    assert!(report["audio"][1]["sample_peak"].as_f64().unwrap() > 0.01);
    assert_eq!(song.success(&["inspect", "Song.rizz"]), state);
}
