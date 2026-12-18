//! Render the full pattern or an individual pad from Studio's rack JSON.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

use rizz_core::TempoBpm;
use rizz_engine::rack::{Rack, load_sample};
use rizzdaw_cli::{Failure, Staging};
use serde_json::{Value, json};

use crate::{EXIT_IO_ERROR, EXIT_OK, EXIT_USAGE, wav::Wav};

#[path = "../../rizzdaw/src/studio/drums/generate.rs"]
mod generate;
pub(crate) use generate::{apply_build, half_time};

enum Operation {
    Euclidean {
        pad: usize,
        k: u8,
        n: u8,
        rotation: i32,
        velocity: u8,
    },
    Fill {
        kind: generate::FillKind,
        beats: u8,
    },
    Build(u8),
    HalfTime,
}

const RATE: u32 = 48_000;
const MAX_JSON: u64 = 64 * 1024;

pub(crate) fn run(args: &[OsString]) -> u8 {
    let (status, response) = match beat(args) {
        Ok(response) => (EXIT_OK, response),
        Err(Failure { code, message }) => {
            let kind = if code == EXIT_USAGE { "usage" } else { "io" };
            (
                code,
                json!({"version":1,"ok":false,"error":{"code":kind,"message":message}}),
            )
        }
    };
    if writeln!(io::stdout().lock(), "{response}").is_err() {
        return EXIT_IO_ERROR;
    }
    status
}

fn usage(message: impl ToString) -> Failure {
    Failure {
        code: EXIT_USAGE,
        message: message.to_string(),
    }
}

fn beat(args: &[OsString]) -> Result<Value, Failure> {
    let [source, destination, options @ ..] = args else {
        return Err(usage(
            "Expected beat <preset|rack.json|-> <new.wav> [--bpm N] [--sample path] [--pad N] [--euclid PAD:K/N/ROT:VEL] [--fill snare|tom|kick:1|2] [--build 4|8] [--half-time]",
        ));
    };
    let output = Path::new(destination);
    if !output
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("wav"))
        || output.to_str().is_none()
    {
        return Err(usage("Choose a new UTF-8 .wav filename"));
    }
    let mut tempo = None;
    let mut sample_path = None;
    let mut pad = None;
    let mut operations = Vec::new();
    let mut seen = [false; 4];
    let mut index = 0;
    while index < options.len() {
        let key = &options[index];
        if key == "--half-time" {
            if seen[3] {
                return Err(usage("Duplicate --half-time option"));
            }
            seen[3] = true;
            operations.push(Operation::HalfTime);
            index += 1;
            continue;
        }
        let Some(value) = options.get(index + 1) else {
            return Err(usage("Missing option value"));
        };
        match key.to_str() {
            Some("--bpm") if tempo.is_none() => {
                let bpm = value
                    .to_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| usage("Expected --bpm 20–999"))?;
                tempo = Some(TempoBpm::new(bpm).map_err(usage)?);
            }
            Some("--sample") if sample_path.is_none() => sample_path = Some(Path::new(value)),
            Some("--pad") if pad.is_none() => {
                pad = Some(
                    value
                        .to_str()
                        .and_then(|v| v.parse::<usize>().ok())
                        .and_then(|v| v.checked_sub(1))
                        .filter(|i| *i < 16)
                        .ok_or_else(|| usage("Choose a pad from 1 to 16"))?,
                );
            }
            Some("--euclid") if !seen[0] => {
                seen[0] = true;
                operations.push(parse_euclidean(value)?);
            }
            Some("--fill") if !seen[1] => {
                seen[1] = true;
                operations.push(parse_fill(value)?);
            }
            Some("--build") if !seen[2] => {
                seen[2] = true;
                let bars = value
                    .to_str()
                    .and_then(|s| s.parse::<u8>().ok())
                    .filter(|b| matches!(b, 4 | 8))
                    .ok_or_else(|| usage("Expected --build 4 or 8"))?;
                operations.push(Operation::Build(bars));
            }
            _ => {
                return Err(usage(
                    "Unknown or duplicate option; expected --bpm N, --sample path, --pad N, --euclid PAD:K/N/ROT:VEL, --fill snare|tom|kick:1|2, --build 4|8 or --half-time",
                ));
            }
        }
        index += 2;
    }
    let build = operations
        .iter()
        .any(|operation| matches!(operation, Operation::Build(_)));
    if build && operations.len() != 1 {
        return Err(usage(
            "A build cannot be combined with other beat generators",
        ));
    }
    let bpm = tempo.unwrap_or_default().get();
    let mut rack = read_rack(source)?;
    rack.validate().map_err(usage)?;
    let mut pair = None;
    for operation in operations {
        match operation {
            Operation::Euclidean {
                pad,
                k,
                n,
                rotation,
                velocity,
            } => generate::apply_euclidean(&mut rack, pad, k, n, rotation, velocity),
            Operation::Fill { kind, beats } => generate::fill(&mut rack, beats, kind),
            Operation::Build(bars) => {
                let snapshots = generate::apply_build(&mut rack, bars).map_err(usage)?;
                if snapshots.len() > 1 {
                    pair = Some(snapshots);
                }
                Ok(())
            }
            Operation::HalfTime => generate::half_time(&mut rack),
        }
        .map_err(usage)?;
    }
    let mut racks = pair.unwrap_or_else(|| vec![rack]);
    if let Some(i) = pad {
        for snapshot in &mut racks {
            *snapshot = snapshot.stem(i).map_err(usage)?;
        }
    }
    for snapshot in &racks {
        snapshot.validate().map_err(usage)?;
    }
    let sample = sample_path
        .map(|path| load_sample(path, RATE))
        .transpose()
        .map_err(io::Error::other)?;
    let (pcm, response) = if racks.len() == 1 {
        let rack = racks.remove(0);
        let pcm = rack.render(bpm, RATE, sample.as_deref()).map_err(usage)?;
        let response = json!({
            "version": 1, "ok": true, "rack": rack, "bpm": bpm, "output": output,
            "sample_rate": RATE, "frames": pcm.len(), "duration_seconds": pcm.len() as f64 / f64::from(RATE)
        });
        (pcm, response)
    } else {
        // The eight-bar print is two independent four-bar rack renders joined
        // at the four-bar seam. Each half keeps Rack::render's own boundary
        // release, so tails do not cross the seam. Round the full absolute
        // length once and absorb any one-frame half-rounding difference at the
        // end rather than moving the seam.
        let total_steps: usize = racks.iter().map(Rack::steps).sum();
        let step_frames = 15.0 * f64::from(RATE) / bpm;
        let total_frames = (total_steps as f64 * step_frames).round() as usize;
        let mut pcm = Vec::with_capacity(total_frames);
        for snapshot in &racks {
            let part = snapshot
                .render(bpm, RATE, sample.as_deref())
                .map_err(usage)?;
            pcm.extend_from_slice(&part);
        }
        if pcm.len() < total_frames {
            pcm.resize(total_frames, [0.0; 2]);
        } else {
            pcm.truncate(total_frames);
        }
        let response = json!({
            "version": 1, "ok": true, "racks": &racks, "bpm": bpm,
            "output": output, "sample_rate": RATE, "frames": pcm.len(),
            "duration_seconds": pcm.len() as f64 / f64::from(RATE)
        });
        (pcm, response)
    };
    publish(output, &pcm)?;
    Ok(response)
}

fn parse_euclidean(value: &OsStr) -> Result<Operation, Failure> {
    const MESSAGE: &str =
        "Expected --euclid PAD:K/N/ROT:VEL with pad 1–16, k 0–n≤64, rotation and velocity 1–127";
    let text = value.to_str().ok_or_else(|| usage(MESSAGE))?;
    let mut fields = text.split(':');
    let (Some(pad), Some(rhythm), Some(velocity), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return Err(usage(MESSAGE));
    };
    let pad = pad
        .parse::<usize>()
        .ok()
        .and_then(|value| value.checked_sub(1))
        .filter(|pad| *pad < 16)
        .ok_or_else(|| usage(MESSAGE))?;
    let rhythm: Vec<&str> = rhythm.split('/').collect();
    if rhythm.len() != 3 {
        return Err(usage(MESSAGE));
    }
    let k = rhythm[0].parse::<u8>().map_err(|_| usage(MESSAGE))?;
    let n = rhythm[1].parse::<u8>().map_err(|_| usage(MESSAGE))?;
    if !(1..=64).contains(&n) || k > n {
        return Err(usage(MESSAGE));
    }
    let rotation = rhythm[2].parse::<i32>().map_err(|_| usage(MESSAGE))?;
    let velocity = velocity
        .parse::<u8>()
        .ok()
        .filter(|v| (1..=127).contains(v))
        .ok_or_else(|| usage(MESSAGE))?;
    Ok(Operation::Euclidean {
        pad,
        k,
        n,
        rotation,
        velocity,
    })
}

fn parse_fill(value: &OsStr) -> Result<Operation, Failure> {
    const MESSAGE: &str = "Expected --fill snare|tom|kick:1|2";
    let text = value.to_str().ok_or_else(|| usage(MESSAGE))?;
    let (name, beats) = text.split_once(':').ok_or_else(|| usage(MESSAGE))?;
    let kind = match name {
        "snare" => generate::FillKind::SnareRoll,
        "tom" => generate::FillKind::TomRun,
        "kick" => generate::FillKind::KickDrop,
        _ => return Err(usage(MESSAGE)),
    };
    let beats = beats
        .parse::<u8>()
        .ok()
        .filter(|beats| matches!(beats, 1 | 2))
        .ok_or_else(|| usage(MESSAGE))?;
    Ok(Operation::Fill { kind, beats })
}

fn read_rack(source: &OsStr) -> Result<Rack, Failure> {
    let path = Path::new(source);
    let input: Box<dyn Read> = if source == "-" {
        Box::new(io::stdin().lock())
    } else if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        if !path.metadata()?.is_file() {
            return Err(usage("Expected a regular rack JSON file"));
        }
        Box::new(File::open(path)?)
    } else {
        return Rack::preset(source.to_str().unwrap_or_default()).map_err(usage);
    };
    let mut bytes = Vec::new();
    input.take(MAX_JSON + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_JSON {
        return Err(usage("Rack JSON exceeds 64 KiB"));
    }
    serde_json::from_slice(&bytes).map_err(usage)
}

fn publish(output: &Path, pcm: &[[f32; 2]]) -> io::Result<()> {
    let folder = output
        .parent()
        .ok_or_else(|| io::Error::other("Invalid WAV path"))?;
    let staging = Staging::new(folder)?;
    let path = staging.path().join("beat.wav");
    let mut file = File::create_new(&path)?;
    let mut wav = Wav::new(&mut file, RATE, false).map_err(io::Error::other)?;
    for block in pcm.chunks(1024) {
        let (mut left, mut right) = ([0.; 1024], [0.; 1024]);
        for (i, &[l, r]) in block.iter().enumerate() {
            left[i] = l;
            right[i] = r;
        }
        wav.write(&left[..block.len()], &right[..block.len()])
            .map_err(io::Error::other)?;
    }
    wav.finish().map_err(io::Error::other)?;
    file.sync_all()?;
    drop(file);
    fs::hard_link(path, output).map_err(|e| {
        io::Error::other(format!(
            "Could not publish WAV; choose a new file on a filesystem with hard links: {e}"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            let path = std::env::temp_dir()
                .join(format!("rizz-beat-test-{}", rizz_core::ProjectId::new()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn beat_at(dir: &Temp, source: &str, output: &str, extra: &[&str]) -> Result<Value, Failure> {
        let mut args = vec![OsString::from(source), dir.0.join(output).into_os_string()];
        args.extend(extra.iter().map(|arg| OsString::from(*arg)));
        beat(&args)
    }

    #[test]
    fn eight_bar_build_publishes_one_wav_and_ordered_four_bar_pair() {
        let plan = generate::build_plan(8).unwrap();
        let source = Rack::preset("pulse").unwrap();
        for (bpm, bpm_text, frames) in [(120.0_f64, "120", 768_000_u32), (140.0, "140", 658_286)] {
            let dir = Temp::new();
            let name = format!("build-{bpm_text}.wav");
            let reply =
                beat_at(&dir, "pulse", &name, &["--bpm", bpm_text, "--build", "8"]).unwrap();
            assert_eq!(reply["version"], 1);
            assert_eq!(reply["ok"], true);
            assert_eq!(reply["bpm"], bpm);
            assert_eq!(reply["sample_rate"], 48_000);
            assert_eq!(reply["frames"], frames);
            assert_eq!(reply["duration_seconds"], f64::from(frames) / 48_000.0);
            assert_eq!(
                reply["output"].as_str().unwrap(),
                dir.0.join(&name).to_str().unwrap()
            );
            assert!(reply.get("rack").is_none());
            let pair = reply["racks"].as_array().unwrap();
            assert_eq!(pair.len(), 2);
            for (half, item) in pair.iter().enumerate() {
                let rack: Rack = serde_json::from_value(item.clone()).unwrap();
                rack.validate().unwrap();
                assert_eq!((rack.version, rack.length, rack.steps()), (2, 64, 64));
                for page in 0..4 {
                    assert_eq!(rack.pads[1].page(page), &plan[half * 4 + page]);
                    for col in 0..16 {
                        let expected = if half == 1 && page == 3 && plan[7][col] > 0 {
                            2
                        } else {
                            1
                        };
                        assert_eq!(rack.pads[1].expression[page].ratchets[col], expected);
                    }
                }
                for i in [0, 2, 3] {
                    assert_eq!(rack.pads[i], source.pads[i]);
                }
            }
            let wav = hound::WavReader::open(dir.0.join(&name)).unwrap();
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
            assert_eq!(wav.duration(), frames);
            assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
        }
    }

    #[test]
    fn eight_bar_build_supports_pad_stems_and_matches_rack_render() {
        let dir = Temp::new();
        let reply = beat_at(&dir, "pulse", "snare.wav", &["--build", "8", "--pad", "2"]).unwrap();
        assert_eq!(reply["frames"], 768_000);
        let pair = reply["racks"].as_array().unwrap();
        let mut expected = Vec::new();
        for item in pair {
            let rack: Rack = serde_json::from_value(item.clone()).unwrap();
            rack.validate().unwrap();
            for index in [0, 2, 3] {
                for page in 0..4 {
                    assert!(rack.pads[index].page(page).iter().all(|&v| v == 0));
                }
            }
            expected.extend(rack.render(120.0, 48_000, None).unwrap());
        }
        assert_eq!(expected.len(), 768_000);
        let mut wav = hound::WavReader::open(dir.0.join("snare.wav")).unwrap();
        let actual: Vec<f32> = wav.samples::<f32>().map(Result::unwrap).collect();
        assert!(
            actual
                .iter()
                .zip(expected.iter().flatten())
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
        assert_eq!(actual.len(), expected.len() * 2);
    }

    #[test]
    fn eight_bar_build_rejects_ambiguous_generator_combinations() {
        let dir = Temp::new();
        for extra in [
            &["--build", "4", "--fill", "snare:1"][..],
            &["--fill", "snare:1", "--build", "4"][..],
            &["--build", "4", "--euclid", "1:3/8/0:100"][..],
            &["--euclid", "1:3/8/0:100", "--build", "4"][..],
            &["--build", "4", "--half-time"][..],
            &["--half-time", "--build", "4"][..],
            &["--build", "8", "--fill", "snare:1"][..],
            &["--fill", "snare:1", "--build", "8"][..],
            &["--build", "8", "--euclid", "1:3/8/0:100"][..],
            &["--euclid", "1:3/8/0:100", "--build", "8"][..],
            &["--build", "8", "--half-time"][..],
            &["--half-time", "--build", "8"][..],
        ] {
            let Some(err) = beat_at(&dir, "pulse", "rejected.wav", extra).err() else {
                panic!("expected {extra:?} to be rejected");
            };
            assert_eq!(err.code, EXIT_USAGE);
            assert!(!dir.0.join("rejected.wav").exists());
        }
        let reply = beat_at(&dir, "pulse", "four.wav", &["--build", "4"]).unwrap();
        assert_eq!(reply["frames"], 384_000);
        let rack: Rack = serde_json::from_value(reply["rack"].clone()).unwrap();
        rack.validate().unwrap();
        assert_eq!((rack.version, rack.length), (2, 64));
        assert!(reply.get("racks").is_none());
    }
}
