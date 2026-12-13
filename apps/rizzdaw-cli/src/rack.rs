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
            "Expected beat <preset|rack.json|-> <new.wav> [--bpm N] [--sample path] [--pad N]",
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
    for option in options.chunks(2) {
        let [key, value] = option else {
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
            _ => {
                return Err(usage(
                    "Unknown or duplicate option; expected --bpm N, --sample path or --pad N",
                ));
            }
        }
    }
    let bpm = tempo.unwrap_or_default().get();
    let rack = read_rack(source)?;
    rack.validate().map_err(usage)?;
    let rack = if let Some(i) = pad {
        rack.stem(i).map_err(usage)?
    } else {
        rack
    };
    let sample = sample_path
        .map(|path| load_sample(path, RATE))
        .transpose()
        .map_err(io::Error::other)?;
    let pcm = rack.render(bpm, RATE, sample.as_deref()).map_err(usage)?;
    publish(output, &pcm)?;
    Ok(json!({
        "version": 1, "ok": true, "rack": rack, "bpm": bpm, "output": output,
        "sample_rate": RATE, "frames": pcm.len(), "duration_seconds": pcm.len() as f64 / f64::from(RATE)
    }))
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
