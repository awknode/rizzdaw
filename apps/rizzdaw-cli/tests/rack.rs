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

#[test]
fn new_generator_flags_order_and_pad_work_through_the_executable() {
    let dir = Temp::new();
    let reply = dir.beat(&["empty", "euclid.wav", "--euclid", "1:3/8/0:100"], b"", 0);
    assert_eq!(reply["frames"].as_u64(), Some(96_000));
    let rack: Rack = serde_json::from_value(reply["rack"].clone()).unwrap();
    rack.validate().unwrap();
    assert_eq!(
        rack.pads[0].steps,
        [100, 0, 0, 100, 0, 0, 100, 0, 100, 0, 0, 100, 0, 0, 100, 0]
    );
    assert_eq!((rack.version, rack.length), (2, 16));

    let reply = dir.beat(&["empty", "fill-snare.wav", "--fill", "snare:1"], b"", 0);
    assert_eq!(reply["frames"].as_u64(), Some(96_000));
    let rack: Rack = serde_json::from_value(reply["rack"].clone()).unwrap();
    rack.validate().unwrap();
    assert!(rack.pads[1].steps[..12].iter().all(|&v| v == 0));
    assert!(rack.pads[1].steps[12..].iter().all(|&v| v > 0));
    assert_eq!(&rack.pads[1].expression[0].ratchets[12..], &[1, 1, 2, 2]);

    let reply = dir.beat(&["pulse", "fill-tom.wav", "--fill", "tom:2"], b"", 0);
    let rack: Rack = serde_json::from_value(reply["rack"].clone()).unwrap();
    rack.validate().unwrap();
    assert!(rack.pads[3].steps[8..].iter().all(|&v| v > 0));
    assert_eq!(rack.pads[3].expression[0].pitch[8], 5);
    assert_eq!(rack.pads[3].expression[0].pitch[15], -5);

    let reply = dir.beat(&["breaks", "fill-kick.wav", "--fill", "kick:1"], b"", 0);
    let rack: Rack = serde_json::from_value(reply["rack"].clone()).unwrap();
    assert!(rack.pads[0].steps[12..].iter().all(|&v| v == 0));

    let reply = dir.beat(&["pulse", "build4.wav", "--build", "4"], b"", 0);
    assert_eq!(reply["frames"].as_u64(), Some(384_000));
    assert!(reply.get("racks").is_none());
    let rack: Rack = serde_json::from_value(reply["rack"].clone()).unwrap();
    rack.validate().unwrap();
    assert_eq!((rack.version, rack.length), (2, 64));
    let counts: Vec<usize> = (0..4)
        .map(|page| rack.pads[1].page(page).iter().filter(|&&v| v > 0).count())
        .collect();
    assert_eq!(counts, vec![2, 4, 8, 16]);
    assert_eq!(rack.pads[1].expression[3].ratchets[0], 2);

    let reply = dir.beat(&["pulse", "half.wav", "--half-time"], b"", 0);
    let rack: Rack = serde_json::from_value(reply["rack"].clone()).unwrap();
    rack.validate().unwrap();
    assert_eq!(rack.pads[1].steps[8], 118);
    assert_eq!(rack.pads[1].steps.iter().filter(|&&v| v > 0).count(), 1);
    assert!(
        rack.pads[0]
            .steps
            .iter()
            .enumerate()
            .all(|(step, &v)| step == 0 || step == 8 || v == 0)
    );
    assert_eq!(rack.pads[0].steps[0], 121);
    assert_eq!(rack.pads[0].steps[8], 114);

    let reply = dir.beat(
        &["pulse", "stem.wav", "--pad", "2", "--fill", "snare:2"],
        b"",
        0,
    );
    assert_eq!(reply["frames"].as_u64(), Some(96_000));
    let rack: Rack = serde_json::from_value(reply["rack"].clone()).unwrap();
    rack.validate().unwrap();
    for index in [0, 2, 3] {
        assert!(rack.pads[index].steps.iter().all(|&v| v == 0));
    }
    assert!(rack.pads[1].steps[8..].iter().all(|&v| v > 0));

    let reply = dir.beat(
        &["pulse", "stem8.wav", "--build", "8", "--pad", "2"],
        b"",
        0,
    );
    assert_eq!(reply["frames"].as_u64(), Some(768_000));
    let pair = reply["racks"].as_array().unwrap();
    assert_eq!(pair.len(), 2);
    for item in pair {
        let rack: Rack = serde_json::from_value(item.clone()).unwrap();
        rack.validate().unwrap();
        for index in [0, 2, 3] {
            for page in 0..4 {
                assert!(rack.pads[index].page(page).iter().all(|&v| v == 0));
            }
        }
    }

    let first = dir.beat(
        &[
            "empty",
            "euclid-fill.wav",
            "--euclid",
            "1:3/8/0:100",
            "--fill",
            "kick:1",
        ],
        b"",
        0,
    );
    let second = dir.beat(
        &[
            "empty",
            "fill-euclid.wav",
            "--fill",
            "kick:1",
            "--euclid",
            "1:3/8/0:100",
        ],
        b"",
        0,
    );
    let first_rack: Rack = serde_json::from_value(first["rack"].clone()).unwrap();
    let second_rack: Rack = serde_json::from_value(second["rack"].clone()).unwrap();
    assert_eq!(first_rack.pads[0].steps[14], 0);
    assert_eq!(second_rack.pads[0].steps[14], 100);
    assert_ne!(first_rack, second_rack);
    assert_ne!(
        fs::read(dir.0.join("euclid-fill.wav")).unwrap(),
        fs::read(dir.0.join("fill-euclid.wav")).unwrap()
    );
}

#[test]
fn build_combinations_with_other_generators_are_rejected_and_single_rack_is_preserved() {
    let dir = Temp::new();
    for args in [
        &["pulse", "reject.wav", "--build", "4", "--fill", "snare:2"][..],
        &["pulse", "reject.wav", "--fill", "snare:2", "--build", "4"][..],
        &[
            "pulse",
            "reject.wav",
            "--build",
            "4",
            "--euclid",
            "1:3/8/0:100",
        ][..],
        &[
            "pulse",
            "reject.wav",
            "--euclid",
            "1:3/8/0:100",
            "--build",
            "4",
        ][..],
        &["pulse", "reject.wav", "--build", "4", "--half-time"][..],
        &["pulse", "reject.wav", "--half-time", "--build", "4"][..],
        &["pulse", "reject.wav", "--build", "8", "--fill", "snare:2"][..],
        &["pulse", "reject.wav", "--fill", "snare:2", "--build", "8"][..],
        &[
            "pulse",
            "reject.wav",
            "--build",
            "8",
            "--euclid",
            "1:3/8/0:100",
        ][..],
        &[
            "pulse",
            "reject.wav",
            "--euclid",
            "1:3/8/0:100",
            "--build",
            "8",
        ][..],
        &["pulse", "reject.wav", "--build", "8", "--half-time"][..],
        &["pulse", "reject.wav", "--half-time", "--build", "8"][..],
    ] {
        let reply = dir.beat(args, b"", 64);
        assert_eq!(reply["error"]["code"], "usage");
        assert!(!dir.0.join("reject.wav").exists());
    }
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
    let reply = dir.beat(&["pulse", "single.wav"], b"", 0);
    assert_eq!(reply["rack"], json!(Rack::preset("pulse").unwrap()));
    assert!(reply.get("racks").is_none());
}

#[test]
fn eight_bar_build_lengths_pair_only_and_deterministic_bytes() {
    for (bpm_text, expected) in [("120", 768_000_u32), ("137", 672_701), ("140", 658_286)] {
        let dir = Temp::new();
        let first = format!("first-{bpm_text}.wav");
        let second = format!("second-{bpm_text}.wav");
        let reply = dir.beat(
            &["pulse", first.as_str(), "--bpm", bpm_text, "--build", "8"],
            b"",
            0,
        );
        assert_eq!(reply["version"], 1);
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["bpm"], bpm_text.parse::<f64>().unwrap());
        assert_eq!(reply["sample_rate"], 48_000);
        assert_eq!(reply["frames"].as_u64(), Some(u64::from(expected)));
        assert_eq!(
            reply["duration_seconds"].as_f64(),
            Some(f64::from(expected) / 48_000.0)
        );
        assert!(reply.get("rack").is_none());
        let pair = reply["racks"].as_array().unwrap();
        assert_eq!(pair.len(), 2);
        let pulse = Rack::preset("pulse").unwrap();
        let racks: Vec<Rack> = pair
            .iter()
            .map(|item| serde_json::from_value(item.clone()).unwrap())
            .collect();
        for (half, rack) in racks.iter().enumerate() {
            rack.validate().unwrap();
            assert_eq!((rack.version, rack.length, rack.steps()), (2, 64, 64));
            let counts: Vec<usize> = (0..4)
                .map(|page| rack.pads[1].page(page).iter().filter(|&&v| v > 0).count())
                .collect();
            assert_eq!(
                counts,
                if half == 0 {
                    vec![2, 2, 4, 4]
                } else {
                    vec![8, 8, 16, 16]
                }
            );
            for page in 0..4 {
                for col in 0..16 {
                    let expected_ratchet =
                        if half == 1 && page == 3 && rack.pads[1].page(page)[col] > 0 {
                            2
                        } else {
                            1
                        };
                    assert_eq!(
                        rack.pads[1].expression[page].ratchets[col],
                        expected_ratchet
                    );
                }
            }
            for index in [0, 2, 3] {
                assert_eq!(rack.pads[index], pulse.pads[index]);
            }
        }
        let repeated = dir.beat(
            &["pulse", second.as_str(), "--bpm", bpm_text, "--build", "8"],
            b"",
            0,
        );
        assert_eq!(repeated["racks"], reply["racks"]);
        let first_bytes = fs::read(dir.0.join(&first)).unwrap();
        let second_bytes = fs::read(dir.0.join(&second)).unwrap();
        assert_eq!(first_bytes, second_bytes);
        let mut wav = hound::WavReader::open(dir.0.join(&first)).unwrap();
        let spec = wav.spec();
        assert_eq!(
            (
                spec.sample_rate,
                spec.channels,
                spec.bits_per_sample,
                spec.sample_format
            ),
            (48_000, 2, 32, hound::SampleFormat::Float)
        );
        assert_eq!(wav.duration(), expected);
        // Independent four-bar prints joined at the four-bar seam; the full
        // length is rounded once and the 137 BPM seam gets its one pad frame.
        let bpm: f64 = bpm_text.parse().unwrap();
        let mut rendered = Vec::new();
        for rack in &racks {
            rendered.extend(rack.render(bpm, 48_000, None).unwrap());
        }
        if bpm_text == "137" {
            assert_eq!(rendered.len(), expected as usize - 1);
        }
        if rendered.len() < expected as usize {
            rendered.resize(expected as usize, [0.0; 2]);
        } else {
            rendered.truncate(expected as usize);
        }
        let actual: Vec<f32> = wav.samples::<f32>().map(Result::unwrap).collect();
        assert!(actual.into_iter().eq(rendered.into_iter().flatten()));
    }
}
