//! Black-box coverage for the WAV recipe boundary, including portable playback.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use rizz_core::{Document, ProjectId, ProjectMeta};
use rizz_persist::{Extensions, NoCodec, encode_rizz};
use serde_json::{Value, json};

struct Workshop(PathBuf);

impl Drop for Workshop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Workshop {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("rizz-attach-{}", ProjectId::new()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("song")).unwrap();
        let doc = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Test",
            "2026-12-12T00:00:00Z",
            "0.1.0",
        ));
        fs::write(
            root.join("song/in.rizz"),
            encode_rizz(&doc, &Extensions::default(), &NoCodec).unwrap(),
        )
        .unwrap();
        Self(root)
    }

    fn call(&self, args: &[&str], ok: bool) -> Value {
        let result = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(result.status.success(), ok, "{args:?}: {result:?}");
        if args[0] == "render" {
            return Value::Null;
        }
        let bytes = if ok { result.stdout } else { result.stderr };
        serde_json::from_slice(&bytes).unwrap()
    }

    fn recipe(&self, actions: Value) {
        fs::write(
            self.0.join("recipe.json"),
            json!({"version":1,"actions":actions}).to_string(),
        )
        .unwrap();
    }

    fn reject(&self, action: Value) -> Value {
        self.recipe(json!([{"op":"tempo","bpm":120},action]));
        let result = self.call(
            &["apply", "song/in.rizz", "recipe.json", "song/out.rizz"],
            false,
        );
        assert_eq!(result["error"]["code"], "invalid_action", "{result}");
        assert_eq!(result["error"]["index"], 1);
        assert!(!self.0.join("song/out.rizz").exists());
        result["error"]["message"].clone()
    }
}

fn wave(path: &Path, frames: usize, channels: u16, sample_rate: u32) {
    let mut writer = WavWriter::create(
        path,
        WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        },
    )
    .unwrap();
    for i in 0..frames {
        for _ in 0..channels {
            writer
                .write_sample(if i < 100 { 8192i16 } else { 0 })
                .unwrap();
        }
    }
    writer.finalize().unwrap();
}

#[test]
fn catalog_example_roundtrips_and_renders_repeated_bars_after_move() {
    let w = Workshop::new();
    let catalog = w.call(&["actions"], true);
    let spec = catalog["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["op"] == "audio")
        .unwrap();
    let input = fs::read(w.0.join("song/in.rizz")).unwrap();
    let file = w.0.join("song/beat.wav");
    // At 141 BPM the nearest frame is slightly short of four beats.
    wave(&file, 81_702, 2, 48_000);
    let bytes = fs::read(&file).unwrap();
    w.recipe(
        json!([{"op":"tempo","bpm":141}, spec["example"], {"op":"mix","track":"Beat","pan":-1}]),
    );
    let plan = w.call(&["plan", "song/in.rizz", "recipe.json"], true);
    assert_eq!(plan["state"]["clip_count"], 4);
    assert_eq!(fs::read_dir(w.0.join("song")).unwrap().count(), 2);
    let args = ["apply", "song/in.rizz", "recipe.json", "song/out.rizz"];
    let result = w.call(&args, true);
    let state = &result["state"];
    let media = &state["media"][0];
    assert_eq!(state["media_count"], 1);
    assert_eq!(media["path_relative"], "beat.wav");
    assert_eq!(media["content_hash"], blake3::hash(&bytes).to_string());
    assert_eq!(media["length_frames"], 81_702);
    assert_eq!(media["channels"], 2);
    assert_eq!(media["native_rate"], 48_000);
    for i in 0..4 {
        let clip = &state["tracks"][0]["clips"][i];
        assert_eq!(clip["media"], media["id"]);
        assert_eq!(clip["start_ticks"], i * 3840);
        assert_eq!(clip["length_ticks"], 3840);
        assert_eq!(clip["source_offset_frames"], 0);
    }
    assert_eq!(w.call(&args, false)["error"]["code"], "output_exists");
    assert_eq!(fs::read(file).unwrap(), bytes);
    assert_eq!(fs::read(w.0.join("song/in.rizz")).unwrap(), input);
    fs::rename(w.0.join("song"), w.0.join("moved")).unwrap();
    let reopened = w.call(&["inspect", "moved/out.rizz"], true);
    assert_eq!(reopened["tracks"], state["tracks"]);
    assert_eq!(reopened["media"], state["media"]);
    w.call(
        &["render", "moved/out.rizz", "mix.wav", "--rate", "48000"],
        true,
    );
    let reader = WavReader::open(w.0.join("mix.wav")).unwrap();
    assert_eq!(reader.duration(), 326_809);
    let left: Vec<_> = reader
        .into_samples::<f32>()
        .step_by(2)
        .map(Result::unwrap)
        .collect();
    for start in [0, 81_702, 163_404, 245_106] {
        assert!(left[start + 20] > 0.1);
        assert_eq!(left[start + 200], 0.0);
    }
}

#[test]
fn defaults_and_bounds_are_typed() {
    let w = Workshop::new();
    wave(&w.0.join("song/A B.WAV"), 44_100, 1, 44_100);
    let a = json!({"op":"audio","name":"First","file":"A B.WAV"});
    w.recipe(json!([{"op":"tempo","bpm":120},a,
        {"op":"audio","name":"Second","file":"A B.WAV","repeat":16,"start_ticks":960}]));
    let plan = w.call(&["plan", "song/in.rizz", "recipe.json"], true);
    assert_eq!(plan["state"]["clip_count"], 17);
    let tracks = &plan["state"]["tracks"];
    assert_eq!(tracks[0]["clips"][0]["start_ticks"], 0);
    assert_eq!(tracks[1]["clips"][15]["start_ticks"], 29_760);
    for (key, value) in [
        ("repeat", json!(0)),
        ("repeat", json!(17)),
        ("repeat", json!(1.5)),
        ("repeat", json!(null)),
        ("start_ticks", json!(-1)),
        ("start_ticks", json!(1_000_000_000)),
        ("name", json!(" ")),
        ("extra", json!(true)),
    ] {
        let mut invalid = a.clone();
        invalid[key] = value;
        w.reject(invalid);
    }
}

fn audio(file: &str) -> Value {
    json!({"op":"audio","name":"Track","file":file})
}

#[test]
fn attached_clip_moves_and_resizes_obey_the_same_end_limit() {
    let w = Workshop::new();
    // At the default 120 BPM, this bar occupies 3,840 ticks.
    wave(&w.0.join("song/bar.wav"), 96_000, 1, 48_000);
    let mut attach = audio("bar.wav");
    attach["start_ticks"] = json!(999_996_160);
    let plan = ["plan", "song/in.rizz", "recipe.json"];
    let apply = ["apply", "song/in.rizz", "recipe.json", "song/out.rizz"];
    for (field, value) in [("start_ticks", 999_996_161), ("length_ticks", 3841)] {
        let mut edit = json!({"op":"clip","track":"Track","clip":"Track"});
        edit[field] = json!(value);
        w.recipe(json!([attach, edit]));
        for args in [&plan[..], &apply[..]] {
            let error = &w.call(args, false)["error"];
            assert_eq!(error["code"], "invalid_action");
            assert_eq!(error["index"], 1);
            assert!(error["message"].as_str().unwrap().contains("1000000000"));
        }
        assert!(!w.0.join("song/out.rizz").exists());
    }
    w.recipe(json!([audio("bar.wav"),
        {"op":"clip","track":"Track","clip":"Track","start_ticks":999_996_160},
        {"op":"clip","track":"Track","clip":"Track","length_ticks":3840}]));
    w.call(&plan, true);
    w.call(&apply, true);
}

#[test]
fn rejects_non_sibling_names_and_links_before_import() {
    let w = Workshop::new();
    let outside = w.0.join("outside.wav");
    wave(&outside, 128, 1, 48_000);
    for name in [
        "../outside.wav",
        "outside/beat.wav",
        "./beat.wav",
        "a..b.wav",
        "beat.wav:more.wav",
        "..\\outside.wav",
        "C:beat.wav",
        "\\\\share\\beat.wav",
        "-hidden.wav",
        ".hidden.wav",
        "a.wav ",
        "AUX.wav",
        "con .x.wav",
        "PRN.wav",
        "CONIN$.wav",
        "conout$.wav",
        "NuL.WAV",
        "COM0.wav",
        "lpt².wav",
        "a\u{0}.wav",
        "a.mp3",
        outside.to_str().unwrap(),
    ] {
        let msg = w.reject(audio(name));
        assert!(msg.as_str().unwrap().contains("bare"), "{name:?}: {msg}");
    }
    w.reject(audio("outside.wav")); // exists only in the recipe directory
    fs::create_dir(w.0.join("song/dir.wav")).unwrap();
    w.reject(audio("dir.wav"));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, w.0.join("song/link.wav")).unwrap();
        w.reject(audio("link.wav"));
    }
    fs::hard_link(&outside, w.0.join("song/hard.wav")).unwrap();
    w.reject(audio("hard.wav"));
}

#[test]
fn rejects_invalid_truncated_or_oversized_data() {
    let w = Workshop::new();
    let path = w.0.join("song/a.wav");
    let a = audio("a.wav");
    for (frames, channels, rate) in [
        (0, 1, 48_000),
        (8, 3, 48_000),
        (8, 1, 7999),
        (8, 1, 192_001),
    ] {
        wave(&path, frames, channels, rate);
        w.reject(a.clone());
    }
    let mut writer = WavWriter::create(
        &path,
        WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        },
    )
    .unwrap();
    writer.write_sample(f32::NAN).unwrap();
    writer.finalize().unwrap();
    w.reject(a.clone());
    wave(&path, 128, 1, 48_000);
    let mut bytes = fs::read(&path).unwrap();
    bytes.pop();
    fs::write(&path, &bytes).unwrap();
    w.reject(a.clone());
    // Even an apparently complete RIFF may have a truncated data chunk.
    let riff_len = bytes.len() as u32 - 8;
    bytes[4..8].copy_from_slice(&riff_len.to_le_bytes());
    fs::write(&path, &bytes).unwrap();
    w.reject(a.clone());
    fs::File::create(&path)
        .unwrap()
        .set_len(16 * 1024 * 1024 + 1)
        .unwrap();
    assert!(w.reject(a).as_str().unwrap().contains("16 MiB"));
}

#[test]
fn charges_whole_files_per_action_but_reads_once_for_repeats() {
    let w = Workshop::new();
    let file = w.0.join("song/pulse.wav");
    let mut writer = WavWriter::create(
        &file,
        WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        },
    )
    .unwrap();
    for _ in 0..128 {
        writer.write_sample(0.2f32).unwrap();
    }
    writer.finalize().unwrap();
    // Include a trailing RIFF padding chunk to reach exactly 16 MiB.
    let mut bytes = fs::read(&file).unwrap();
    let len = 16 * 1024 * 1024u32;
    let padding = len - bytes.len() as u32 - 8;
    bytes[4..8].copy_from_slice(&(len - 8).to_le_bytes());
    bytes.extend_from_slice(b"JUNK");
    bytes.extend_from_slice(&padding.to_le_bytes());
    bytes.resize(len as usize, 0);
    fs::write(file, bytes).unwrap();
    let actions: Vec<_> = (1..=5)
        .map(|n| {
            json!({
                "op":"audio", "name":format!("Track {n}"), "file":"pulse.wav", "repeat":16
            })
        })
        .collect();
    w.recipe(Value::Array(actions));
    let reply = w.call(
        &["apply", "song/in.rizz", "recipe.json", "song/out.rizz"],
        false,
    );
    assert_eq!(reply["error"]["index"], 4, "{reply}");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("64 MiB")
    );
    assert!(!w.0.join("song/out.rizz").exists());
}
