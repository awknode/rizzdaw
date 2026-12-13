//! Real CLI creation, relocation, MIDI editing and WAV fallback.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use rizz_core::{Passthrough, ProjectId, Ticks};
use rizz_persist::{NoCodec, encode_rizz, open_project};
use serde_json::Value;

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("rizz-song-{}", ProjectId::new()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn cli(dir: &Path, args: &[&str], success: bool) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(out.status.success(), success, "{out:?}");
    out
}

#[test]
fn portable_song_matches_its_backings_and_responds_to_note_edits() {
    let temp = Temp::new();
    let out = cli(
        &temp.0,
        &[
            "new-song", "Draft", "--bars", "1", "--bpm", "144", "--root", "57", "--scale", "minor",
            "--swing", "25",
        ],
        true,
    );
    let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(reply["ok"], true);
    let original = fs::read(reply["project"].as_str().unwrap()).unwrap();
    assert_eq!(reply["revision"], blake3::hash(&original).to_string());

    let dir = temp.0.join("Moved song");
    fs::rename(temp.0.join("Draft"), &dir).unwrap();
    cli(&dir, &["validate", "Song.rizz"], true);
    let loaded = open_project(&dir.join("Song.rizz"), &NoCodec).unwrap();
    assert!(loaded.warnings.is_empty());
    let doc = &loaded.document;
    assert_eq!(doc.tempo().get(), 144.);
    assert_eq!(doc.media().len(), 3);
    assert_eq!(doc.tracks().len(), 3);
    let mut audio = Vec::new();
    let mut edited = Vec::new();
    for (track, (name, count)) in doc
        .tracks()
        .iter()
        .zip([("Chords", 3), ("Bass", 4), ("Lead", 8)])
    {
        assert_eq!(track.name(), name);
        assert_eq!(track.clips().len(), 1);
        let clip = &track.clips()[0];
        assert_eq!(clip.length(), Ticks(3840));
        let mut data: Value = serde_json::from_str(clip.passthrough().as_json().unwrap()).unwrap();
        let midi = &mut data["org.rizzdaw.pattern"]["midi"];
        assert_eq!(midi["scale"], "Minor");
        assert_eq!(midi["root"], 9);
        assert_eq!(midi["notes"].as_array().unwrap().len(), count);
        if name == "Lead" {
            assert_eq!(midi["notes"][1]["start"], 600);
            assert_eq!(midi["notes"][0]["key"], 57);
            midi["notes"][0]["key"] = 69.into();
        }
        let with_data = |extra| {
            Arc::new(
                (**track)
                    .clone()
                    .with_clips(vec![Arc::new((**clip).clone().with_passthrough(extra))]),
            )
        };
        audio.push(with_data(Passthrough::default()));
        edited.push(with_data(Passthrough::from_json(data.to_string())));

        let media = &doc.media()[&clip.media()];
        let path = dir.join(media.path_relative().unwrap());
        assert_eq!(path, dir.join(format!("{name}.wav")));
        assert_eq!(
            media.content_hash(),
            &rizz_media::to_hex(&rizz_media::hash_file(&path).unwrap())
        );
        assert_eq!(media.length_frames(), 80_000);
        let mut wav = hound::WavReader::open(path).unwrap();
        assert_eq!(wav.duration(), 80_000);
        assert_eq!(wav.spec().sample_rate, 48_000);
        assert_eq!(wav.spec().channels, 2);
        assert!(wav.samples::<f32>().any(|s| s.unwrap().abs() > 0.01));
    }

    cli(
        &dir,
        &["render", "Song.rizz", "live.wav", "--block", "127"],
        true,
    );
    let live = fs::read(dir.join("live.wav")).unwrap();
    for (tracks, output, same) in [(audio, "audio.wav", true), (edited, "edited.wav", false)] {
        let copy = (**doc).clone().with_tracks(tracks);
        let bytes = encode_rizz(&copy, &loaded.extensions, &NoCodec).unwrap();
        fs::write(dir.join("Copy.rizz"), bytes).unwrap();
        let response = cli(&dir, &["render", "Copy.rizz", output], true);
        assert_eq!(
            String::from_utf8_lossy(&response.stderr).contains("compatibility WAV is stale"),
            !same
        );
        assert_eq!(
            live == fs::read(dir.join(output)).unwrap(),
            same,
            "{output}"
        );
    }
    assert_eq!(original, fs::read(dir.join("Song.rizz")).unwrap());
}

#[test]
fn instrument_tempo_and_provenance_are_checked_without_restamping_on_save() {
    use rizz_persist::{LoadWarning, decode_json, decode_rizz, project::to_json_value};
    let temp = Temp::new();
    cli(&temp.0, &["new-song", "Song", "--bars", "1"], true);
    let loaded = open_project(&temp.0.join("Song/Song.rizz"), &NoCodec).unwrap();
    let original = to_json_value(&loaded.document, &loaded.extensions, &NoCodec).unwrap();
    let key = "org.rizzdaw.render-key.v1";
    for (change, expected, missing) in [
        ("tone", 1, false),
        ("tempo", 3, false),
        ("malformed", 1, false),
        ("missing", 1, true),
        ("gain", 0, false),
    ] {
        let mut data = original.clone();
        let project = &mut data["project"];
        let media = &mut project["media"][0];
        assert_eq!(media[key].as_str().unwrap().len(), 64);
        match change {
            "tone" => {
                project["tracks"][0]["clips"][0]["org.rizzdaw.pattern"]["midi"]["tone"] =
                    "Hollow".into()
            }
            "tempo" => project["tempo_bpm"] = 137.into(),
            "malformed" => media[key] = false.into(),
            "missing" => {
                media.as_object_mut().unwrap().remove(key);
            }
            _ => project["tracks"][0]["clips"][0]["gain_db"] = (-3).into(),
        }
        let edited = decode_json(&serde_json::to_vec(&data).unwrap(), &NoCodec).unwrap();
        assert_eq!(edited.warnings.len(), expected, "{change}");
        assert!(edited.warnings.iter().all(
            |w| matches!(w, LoadWarning::Backing { unverified, .. } if *unverified == missing)
        ));
        let bytes = encode_rizz(&edited.document, &edited.extensions, &NoCodec).unwrap();
        assert_eq!(
            decode_rizz(&bytes, &NoCodec).unwrap().warnings,
            edited.warnings
        );
    }
}

#[test]
fn refuses_overwrites_traversal_and_bad_options_without_output() {
    let temp = Temp::new();
    let old = temp.0.join("Old");
    fs::create_dir(&old).unwrap();
    fs::write(old.join("Song.rizz"), b"keep").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&old, temp.0.join("Link")).unwrap();
    for args in [
        &[][..],
        &["Old"],
        &["Old/../New"],
        &["Link/New"],
        &["New", "--bars", "0"],
        &["New", "--bars", "17"],
        &["New", "--scale", "m"],
        &["New", "--root", "23"],
        &["New", "--bpm", "NaN"],
        &["New", "--swing", "61"],
        &["New", "--bpm"],
        &["New", "--bars", "1", "--bars", "2"],
        &["New", "--style", "arp"],
    ] {
        let out = cli(&temp.0, &[&["new-song"][..], args].concat(), false);
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(reply["ok"], false);
        assert!(reply["error"]["message"].is_string());
    }
    assert!(!temp.0.join("New").exists());
    assert_eq!(fs::read_dir(&old).unwrap().count(), 1);
    assert_eq!(fs::read(old.join("Song.rizz")).unwrap(), b"keep");
}
