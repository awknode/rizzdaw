//! Headless access to Studio's native master + source-stem transaction.
//! The exact project generation is checked before any audio is installed.
use anyhow::{Context, Result, ensure};
use rizzdaw_rune::controller::{
    Controller,
    export::{ExportProgress, WavDepth, WavRange},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

const USAGE: &str = "rune_delivery PROJECT EXISTING_PARENT [END_TICK]";

fn measure(path: &Path, rate: u32) -> Result<(u32, Value)> {
    let mut wav = hound::WavReader::open(path)?;
    let spec = wav.spec();
    ensure!(
        spec.channels == 2
            && spec.sample_rate == rate
            && spec.bits_per_sample == 32
            && spec.sample_format == hound::SampleFormat::Float,
        "unexpected stereo delivery format"
    );
    let frames = wav.duration();
    ensure!(frames > 0, "empty delivery");
    let mut peak = [0f64; 2];
    let mut energy = [0f64; 2];
    let mut first = [None; 2];
    let mut last = [None; 2];
    let mut clipped = [0u32; 2];
    let mut samples = wav.samples::<f32>();
    for frame in 0..frames {
        for ch in 0..2 {
            let v = f64::from(samples.next().context("truncated WAV")??);
            ensure!(v.is_finite(), "non-finite sample at {frame}:{ch}");
            peak[ch] = peak[ch].max(v.abs());
            energy[ch] += v * v;
            if v != 0. {
                first[ch].get_or_insert(frame);
                last[ch] = Some(frame);
            }
            clipped[ch] += u32::from(v.abs() > 1.);
        }
    }
    ensure!(samples.next().is_none(), "unaligned stereo data");
    Ok((
        frames,
        json!({
            "name":path.file_name().and_then(|s| s.to_str()).context("invalid output name")?,
            "blake3":rizz_persist::paths::hash_file(path)?, "peak":peak,
            "rms":energy.map(|e| (e / f64::from(frames)).sqrt()),
            "first_nonzero":first, "last_nonzero":last, "above_full_scale_samples":clipped
        }),
    ))
}

fn run() -> Result<Value> {
    let mut args = std::env::args_os().skip(1);
    let project = PathBuf::from(args.next().context(USAGE)?);
    let parent = std::path::absolute(PathBuf::from(args.next().context(USAGE)?))?;
    let range = match args.next() {
        Some(end) => WavRange::Ticks(0, end.to_str().context(USAGE)?.parse().context(USAGE)?),
        None => WavRange::Song,
    };
    ensure!(
        args.next().is_none() && parent.is_dir() && project.is_file(),
        USAGE
    );
    let digest = rizz_persist::paths::hash_file(&project)?;
    let ctl = Controller::open_reviewed(&project, true, blake3::Hash::from_hex(&digest)?)?;
    ensure!(
        ctl.warnings().is_empty(),
        "resolve project warnings before delivery: {:?}",
        ctl.warnings()
    );
    let (_, end) = range.bounds(ctl.project())?;
    let progress = ExportProgress::default();
    let dir = ctl
        .export_delivery_tracked_to(&parent, range, WavDepth::Float32, progress.clone())?
        .join()
        .map_err(|_| anyhow::anyhow!("delivery worker panicked"))??;
    let verify = || -> Result<Value> {
        let mut tracks = Vec::new();
        let mut files = fs::read_dir(&dir)?
            .map(|e| e.map(|e| e.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        files.sort();
        let rate = ctl.render_rate();
        let (frames, master) = measure(&dir.join("Master.wav"), rate)?;
        for path in files {
            if path == dir.join("Master.wav") {
                continue;
            }
            ensure!(
                fs::symlink_metadata(&path)?.is_file(),
                "unexpected directory entry"
            );
            let (n, stats) = measure(&path, rate)?;
            ensure!(n == frames, "stem length differs from master");
            tracks.push(stats);
        }
        ensure!(!tracks.is_empty(), "missing stems");
        Ok(
            json!({"version":1,"project_blake3":digest,"directory":dir,"rate":rate,"frames":frames,
            "end_tick":end.get(),"master":master,"post_fader_sources":tracks,
            "silent_stems":progress.completed_silent_stems().context("missing stem report")?}),
        )
    };
    verify().with_context(|| {
        format!(
            "delivery published at {}; verification failed",
            dir.display()
        )
    })
}

fn main() {
    match run() {
        Ok(report) => println!("{report}"),
        Err(e) => {
            eprintln!("{}", json!({"error":format!("{e:#}")}));
            std::process::exit(1);
        }
    }
}
