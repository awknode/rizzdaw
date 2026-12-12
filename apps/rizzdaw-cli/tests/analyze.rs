use std::path::PathBuf;
use std::process::{Command, Output};

use hound::{SampleFormat, WavSpec, WavWriter};
use serde_json::Value;

struct Input(PathBuf);

impl Drop for Input {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Input {
    fn wav<T: hound::Sample>(
        format: SampleFormat,
        bits: u16,
        channels: u16,
        samples: impl IntoIterator<Item = T>,
    ) -> Self {
        let file =
            Self(std::env::temp_dir().join(format!("analyze {}.wav", rizz_core::ProjectId::new())));
        let mut writer = WavWriter::create(
            &file.0,
            WavSpec {
                channels,
                sample_rate: 48000,
                bits_per_sample: bits,
                sample_format: format,
            },
        )
        .unwrap();
        for sample in samples {
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
        file
    }

    fn run(&self) -> Output {
        Command::new(env!("CARGO_BIN_EXE_rizzdaw-cli"))
            .arg("analyze")
            .arg(&self.0)
            .output()
            .unwrap()
    }

    fn report(&self) -> Value {
        let out = self.run();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

#[test]
fn unclamped_peak_inverted_channels_and_first_clip_time() {
    let samples = std::iter::repeat_n(0_f32, 48_000).chain([1., -1., -2., 2.]);
    let file = Input::wav(SampleFormat::Float, 32, 2, samples);
    let original = std::fs::read(&file.0).unwrap();
    let result = file.report();
    assert_eq!(std::fs::read(&file.0).unwrap(), original);
    assert_eq!(result["sample_peak"], 2.);
    assert!((result["sample_peak_dbfs"].as_f64().unwrap() - 6.0206).abs() < 0.0001);
    assert_eq!(result["stereo_correlation"], -1.);
    assert_eq!(result["clipped_samples"], 4);
    assert_eq!(result["first_clip_seconds"], 0.5);
    assert!(result["advice"].to_string().contains("7.0 dB"));
    assert!(result["advice"].to_string().contains("mono"));
}

#[test]
fn pcm_both_rails_and_adjacent_values() {
    for bits in [8, 16, 24, 32] {
        let min = i32::MIN >> (32 - bits);
        let max = !min;
        let result = Input::wav(SampleFormat::Int, bits, 1, [min, min + 1, max - 1, max]).report();
        assert_eq!(result["clipped_samples"], 2);
        assert_eq!(result["sample_peak"], 1.);
        assert_eq!(result["frames"], 4);
    }
}

#[test]
fn silence_is_valid_json_without_db_floors() {
    let result = Input::wav(SampleFormat::Int, 24, 2, std::iter::repeat_n(0, 96000)).report();
    assert_eq!(result["duration_seconds"], 1.);
    assert_eq!(result["sample_peak"], 0.);
    for key in [
        "sample_peak_dbfs",
        "rms_dbfs",
        "integrated_lufs",
        "stereo_correlation",
    ] {
        assert_eq!(result.get(key), Some(&Value::Null));
    }
    assert!(result["advice"].to_string().contains("silent"));
}

#[test]
fn bad_audio_fails_without_partial_json() {
    let truncated = Input::wav(SampleFormat::Int, 16, 2, [0_i16; 200]);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&truncated.0)
        .unwrap()
        .set_len(100)
        .unwrap();
    for file in [
        truncated,
        Input::wav(SampleFormat::Float, 32, 1, [f32::NAN]),
        Input::wav(SampleFormat::Int, 16, 3, [0_i16; 3]),
    ] {
        let out = file.run();
        assert_eq!(out.status.code(), Some(4));
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
    }
}
