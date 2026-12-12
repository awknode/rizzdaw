//! R-PERF-01: time the shipped CLI including process startup and both file paths.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use anyhow::{Result, ensure};
use hound::{SampleFormat, WavReader};

use crate::fixture::{self, BLOCK, FRAMES, PROJECT, RATE};

pub fn run(dir: &Path, cli: &Path) -> Result<()> {
    fixture::load(dir)?;
    let dir = dir.canonicalize()?;
    let mut speeds = [0.0; 3];
    let mut reference = None;
    for (run, speed) in speeds.iter_mut().enumerate() {
        let path = dir.join(format!("render-{}.wav", rizz_core::ProjectId::new()));
        let mut cmd = Command::new(cli);
        cmd.arg("render")
            .arg(dir.join(PROJECT))
            .arg(&path)
            .arg("--block")
            .arg(BLOCK.to_string())
            .arg("--rate")
            .arg(RATE.to_string());
        let start = Instant::now();
        let output = cmd.output()?;
        let elapsed = start.elapsed().as_secs_f64();
        ensure!(
            output.status.success() && output.stderr.is_empty(),
            "CLI {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        let hash = verify(&path)?;
        fs::remove_file(path)?;
        ensure!(
            *reference.get_or_insert_with(|| hash.clone()) == hash,
            "render changed"
        );
        *speed = FRAMES as f64 / f64::from(RATE) / elapsed;
        println!(
            "run={} elapsed_s={elapsed:.6} realtime_x={speed:.3} blake3={hash}",
            run + 1
        );
    }
    speeds.sort_by(f64::total_cmp);
    println!(
        "R-PERF-01 frames={FRAMES} median_x={:.3} target_x>=8",
        speeds[1]
    );
    Ok(())
}

fn verify(path: &Path) -> Result<String> {
    let mut wav = WavReader::open(path)?;
    let spec = wav.spec();
    ensure!(
        spec.sample_rate == RATE
            && spec.channels == 2
            && spec.bits_per_sample == 32
            && spec.sample_format == SampleFormat::Float
            && wav.duration() as usize == FRAMES,
        "invalid render: {spec:?}, {} frames",
        wav.duration()
    );
    let mut signal = [false; 2];
    for (i, sample) in wav.samples::<f32>().enumerate() {
        let x = sample?;
        ensure!(x.is_finite(), "non-finite sample {i}");
        signal[i % 2] |= x.abs() > 1e-6;
    }
    ensure!(signal == [true; 2], "silent channel");
    Ok(rizz_media::hash_file(path)?.to_hex().to_string())
}
