//! Beat command end-to-end, including actual WAV publication and decoding.

use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

use rizz_engine::rack::{Rack, load_sample};
use serde_json::{Value, json};

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("rizz-rack-{}", rizz_core::ProjectId::new()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn beat(&self, args: &[&str], input: &[u8], exit: i32) -> Value {
        let mut child = Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .current_dir(&self.0)
            .arg("beat")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(reply["ok"], exit == 0);
        if exit != 0 {
            assert!(reply["error"]["message"].is_string());
        }
        reply
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn preset_json_and_stdin_publish_identical_float_wavs() {
    let dir = Temp::new();
    let reply = dir.beat(&["breaks", "one.wav", "--bpm", "150"], b"", 0);
    assert_eq!(reply["bpm"], 150.0);
    assert_eq!(reply["frames"], 76800);
    assert_eq!(reply["duration_seconds"], 1.6);
    assert_eq!(reply["rack"], json!(Rack::preset("breaks").unwrap()));
    let draft = serde_json::to_vec(&reply["rack"]).unwrap();
    fs::write(dir.0.join("draft.json"), &draft).unwrap();
    dir.beat(&["draft.json", "two.wav", "--bpm", "150"], b"", 0);
    dir.beat(&["-", "three.wav", "--bpm", "150"], &draft, 0);
    let bytes = fs::read(dir.0.join("one.wav")).unwrap();
    for file in ["two.wav", "three.wav"] {
        assert!(fs::read(dir.0.join(file)).unwrap() == bytes);
    }
    let mut wav = hound::WavReader::open(dir.0.join("one.wav")).unwrap();
    let spec = wav.spec();
    assert_eq!(spec.sample_format, hound::SampleFormat::Float);
    assert_eq!(
        (spec.sample_rate, spec.channels, spec.bits_per_sample),
        (48000, 2, 32)
    );
    assert_eq!(wav.duration(), 76800);
    let expected = Rack::preset("breaks")
        .unwrap()
        .render(150., 48000, None)
        .unwrap();
    assert!(
        wav.samples::<f32>()
            .map(Result::unwrap)
            .eq(expected.into_iter().flatten())
    );
    dir.beat(&["pulse", "one.wav"], b"", 4);
    assert!(fs::read(dir.0.join("one.wav")).unwrap() == bytes);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 4);
}

#[test]
fn selected_mono_sample_resamples_before_slicing() {
    let dir = Temp::new();
    let sample = dir.0.join("source.wav");
    let mut writer = hound::WavWriter::create(
        &sample,
        hound::WavSpec {
            channels: 1,
            sample_rate: 24000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    // Sixteenth and last slice is the only one with audio.
    for i in 0..16_000 {
        writer
            .write_sample(if i >= 15_000 { 8192i16 } else { 0i16 })
            .unwrap();
    }
    writer.finalize().unwrap();
    let audio = load_sample(&sample, 48000).unwrap();
    assert_eq!(audio.len(), 32_000);
    let mut rack = Rack::preset("empty").unwrap();
    rack.pads[2].sound = "slice:16".into();
    rack.pads[2].steps[0] = 127;
    let draft = serde_json::to_vec(&rack).unwrap();
    dir.beat(&["-", "slice.wav"], &draft, 64);
    dir.beat(&["-", "slice.wav", "--sample", "missing.wav"], &draft, 4);
    let reply = dir.beat(&["-", "slice.wav", "--sample", "source.wav"], &draft, 0);
    assert_eq!(reply["rack"], json!(rack));
    assert_eq!(reply["bpm"], 120.0);
    let output = load_sample(&dir.0.join("slice.wav"), 48000).unwrap();
    assert_eq!(output.len(), 96000);
    assert_eq!(output[1000][0], output[1000][1]);
    assert!((output[1000][0] - 0.25).abs() < 0.001);
    assert!(output[2000..].iter().all(|x| *x == [0.; 2]));
}

#[test]
fn truncated_sample_never_redefines_slice_boundaries() {
    let dir = Temp::new();
    let mut rack = Rack::preset("empty").unwrap();
    rack.pads[0].sound = "slice:16".into();
    rack.pads[0].steps[0] = 127;
    let draft = serde_json::to_vec(&rack).unwrap();
    dir.beat(&["pulse", "source.wav"], b"", 0);
    let mut bytes = fs::read(dir.0.join("source.wav")).unwrap();
    bytes.truncate(bytes.len() - 48_000 * 8); // Remove half the stereo float frames.
    for repair_riff_size in [false, true] {
        if repair_riff_size {
            // The outer length can agree with disk even when `data` is short.
            let size = bytes.len() as u32 - 8;
            bytes[4..8].copy_from_slice(&size.to_le_bytes());
        }
        fs::write(dir.0.join("cut.wav"), &bytes).unwrap();
        let reply = dir.beat(&["-", "slice.wav", "--sample", "cut.wav"], &draft, 4);
        assert_eq!(reply["error"]["code"], "io");
        assert!(!dir.0.join("slice.wav").exists());
    }
    // Even matching byte lengths must describe whole stereo frames.
    let data = bytes.windows(4).position(|b| b == b"data").unwrap();
    bytes.truncate(bytes.len() - 4);
    let size = bytes.len() as u32 - 8;
    bytes[4..8].copy_from_slice(&size.to_le_bytes());
    bytes[data + 4..data + 8].copy_from_slice(&(size - data as u32).to_le_bytes());
    fs::write(dir.0.join("cut.wav"), &bytes).unwrap();
    dir.beat(&["-", "slice.wav", "--sample", "cut.wav"], &draft, 4);
    assert!(!dir.0.join("slice.wav").exists());
}

#[test]
fn malformed_or_excessive_input_never_publishes_a_file() {
    let dir = Temp::new();
    for args in [
        &["other", "out.wav"][..],
        &["pulse", "out.txt"],
        &["pulse", "out.wav", "--bpm", "NaN"],
        &["pulse", "out.wav", "--bpm", "120", "--bpm", "90"],
        &["empty", "out.wav", "--sample"],
        &["house", "out.wav", "--other", "test"],
    ] {
        dir.beat(args, b"", 64);
    }
    let mut invalid = json!(Rack::default());
    invalid["path"] = json!("file.wav");
    dir.beat(&["-", "out.wav"], invalid.to_string().as_bytes(), 64);
    let mut large = serde_json::to_vec(&Rack::default()).unwrap();
    large.resize(65537, b' ');
    dir.beat(&["-", "out.wav"], &large, 64);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
    let path = dir.0.join("huge.wav");
    fs::File::create_new(&path)
        .unwrap()
        .set_len(16 * 1024 * 1024 + 1)
        .unwrap();
    assert!(load_sample(&path, 48000).unwrap_err().contains("16 MiB"));
}
