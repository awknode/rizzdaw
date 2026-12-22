//! Headless access to Studio's native master + source-stem transaction.
//! The exact project generation is checked before any audio is installed.
use anyhow::{Context, Result, ensure};
use rizz_core::{ConstantTempoMap, TimeMap, TrackId};
use rizzdaw_rune::controller::{
    Controller,
    export::{ExportProgress, StereoLevels, WavDepth, WavRange, delivery_sources},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    io::{BufReader, Read},
    path::{Path, PathBuf},
};

const USAGE: &str = "rune_delivery PROJECT EXISTING_PARENT [END_TICK]";

struct Expected {
    rate: u32,
    frames: u32,
    sources: Vec<(TrackId, String)>,
}

impl Expected {
    fn new(ctl: &Controller, range: WavRange) -> Result<Self> {
        let doc = ctl.project();
        let rate = ctl.render_rate();
        let map = ConstantTempoMap::new(doc.tempo(), rate)?;
        let (start, end) = range.bounds(doc)?;
        let frames =
            u32::try_from(map.ticks_to_samples(end).get() - map.ticks_to_samples(start).get())?;
        ensure!(frames > 0, "empty requested delivery");
        Ok(Self {
            rate,
            frames,
            sources: delivery_sources(doc)?,
        })
    }

    fn inventory(&self, dir: &Path) -> Result<()> {
        ensure!(
            fs::symlink_metadata(dir)?.is_dir(),
            "delivery directory replaced"
        );
        let mut pending = BTreeSet::from(["Master.wav"]);
        for (_, name) in &self.sources {
            ensure!(
                pending.insert(name.as_str()),
                "duplicate expected filename {name}"
            );
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("invalid output name"))?;
            ensure!(
                pending.remove(name.as_str()) && entry.file_type()?.is_file(),
                "unexpected delivery entry: {name}"
            );
        }
        ensure!(pending.is_empty(), "missing delivery files: {pending:?}");
        Ok(())
    }
}

// Hash the same stream we decode, not a second open of a mutable path.
struct CheckedReader {
    file: fs::File,
    hash: blake3::Hasher,
}

impl Read for CheckedReader {
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(bytes)?;
        self.hash.update(&bytes[..n]);
        Ok(n)
    }
}

fn measure(
    path: &Path,
    expected: &Expected,
    accepted: StereoLevels,
    digest: blake3::Hash,
) -> Result<Value> {
    let frames = expected.frames;
    ensure!(
        accepted.frames == u64::from(frames),
        "encoder frame count differs from requested range"
    );
    let file = fs::File::open(path)?;
    // Studio emits a 58-byte IEEE float header (fmt + fact + data).
    ensure!(
        file.metadata()?.len() == 58 + 8 * u64::from(frames),
        "unexpected WAV byte length"
    );
    let input = CheckedReader {
        file,
        hash: blake3::Hasher::new(),
    };
    let mut wav = hound::WavReader::new(BufReader::new(input))?;
    let spec = wav.spec();
    ensure!(
        spec.channels == 2
            && spec.sample_rate == expected.rate
            && spec.bits_per_sample == 32
            && spec.sample_format == hound::SampleFormat::Float,
        "unexpected stereo delivery format"
    );
    ensure!(
        wav.duration() == frames,
        "WAV duration differs from requested range"
    );
    let mut peak = [0f64; 2];
    let mut energy = [0f64; 2];
    let mut first = [None; 2];
    let mut last = [None; 2];
    let mut clipped = [0u64; 2];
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
            clipped[ch] += u64::from(v.abs() > 1.);
        }
    }
    ensure!(samples.next().is_none(), "unaligned stereo data");
    let mut reader = wav.into_inner();
    ensure!(reader.read(&mut [0])? == 0, "trailing WAV data");
    let actual = reader.get_ref().hash.finalize();
    let rms = energy.map(|e| (e / f64::from(frames)).sqrt());
    ensure!(
        peak == accepted.peak.map(f64::from) && rms == accepted.rms && clipped == accepted.clipped,
        "published levels differ from accepted encoder levels"
    );
    ensure!(
        actual == digest,
        "published WAV digest differs from encoder"
    );
    Ok(json!({
        "name":path.file_name().and_then(|s| s.to_str()).context("invalid output name")?,
        "blake3":actual.to_hex().to_string(), "peak":peak, "rms":rms,
        "first_nonzero":first, "last_nonzero":last, "above_full_scale_samples":clipped
    }))
}

fn verify(dir: &Path, expected: &Expected, progress: &ExportProgress) -> Result<Value> {
    expected.inventory(dir)?;
    let stems = progress
        .completed_stems()
        .context("missing encoder stem report")?;
    let hashes = progress
        .completed_delivery_hashes()
        .context("missing encoder digests")?;
    ensure!(
        stems.len() == expected.sources.len() && hashes.len() == stems.len() + 1,
        "incomplete or extra encoder results"
    );
    let mut tracks = Vec::with_capacity(stems.len());
    let mut silent = Vec::new();
    for ((stem, (id, name)), (owner, hash)) in stems.iter().zip(&expected.sources).zip(hashes) {
        ensure!(
            stem.track == *id && stem.name == *name && *owner == Some(*id),
            "source identity or filename mismatch: {name}"
        );
        let mut stats =
            measure(&dir.join(name), expected, stem.levels, *hash).with_context(|| name.clone())?;
        stats["track_id"] = json!(id.as_uuid().to_string());
        if stem.levels.silent() {
            silent.push(name.clone());
        }
        tracks.push(stats);
    }
    ensure!(
        progress.completed_silent_stems() == Some(silent.as_slice()),
        "silent source list mismatch"
    );
    let (owner, hash) = hashes[stems.len()];
    ensure!(owner.is_none(), "unexpected master identity");
    let accepted = progress
        .completed_master_stereo()
        .context("missing delivered master levels")?;
    let master =
        measure(&dir.join("Master.wav"), expected, accepted, hash).context("Master.wav")?;
    let engine = progress
        .completed_master()
        .context("missing pre-clamp master levels")?;
    expected.inventory(dir)?;
    Ok(
        json!({"version":1,"directory":dir,"rate":expected.rate,"frames":expected.frames,
        "master":master,"post_fader_sources":tracks,"silent_stems":silent,
        "master_pre_clamp":{"peak":engine.peak,"above_full_scale_samples":engine.clipped},
        "format":"stereo_float32_le","verified_against_encoder":true}),
    )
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
    let expected = Expected::new(&ctl, range)?;
    let progress = ExportProgress::default();
    let dir = ctl
        .export_delivery_tracked_to(&parent, range, WavDepth::Float32, progress.clone())?
        .join()
        .map_err(|_| anyhow::anyhow!("delivery worker panicked"))??;
    let mut report = verify(&dir, &expected, &progress).with_context(|| {
        format!(
            "delivery published at {}; verification failed",
            dir.display()
        )
    })?;
    report["end_tick"] = json!(end.get());
    report["project_blake3"] = json!(digest);
    Ok(report)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_delivery_rejects_missing_extra_swapped_and_level_preserving_replacements() -> Result<()>
    {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let project = Controller::create(&folder.path().join("Check.rizz"))?;
        let mut ctl = Controller::open(project, true)?;
        ctl.set_tempo(120.)?;
        let lead = ctl.project().tracks()[0].id();
        ctl.append_midi(lead)?;
        let clip = ctl.project().track(lead).unwrap().clips()[0].clone();
        ctl.insert_note(&clip, 0, 64, 480, 100)?;
        ctl.add_track("Empty")?;
        let rest = ctl.add_track("Rest")?;
        ctl.append_midi(rest)?;
        let range = WavRange::Ticks(0, 240);
        let mut expected = Expected::new(&ctl, range)?;
        assert_eq!(expected.frames, 6_000);
        assert_eq!(
            expected.sources,
            [
                (lead, "01 - Audio 1.wav".to_owned()),
                (rest, "03 - Rest.wav".to_owned())
            ]
        );
        let progress = ExportProgress::default();
        let dir = ctl
            .export_delivery_tracked_to(folder.path(), range, WavDepth::Float32, progress.clone())?
            .join()
            .expect("delivery worker")?;
        let report = verify(&dir, &expected, &progress)?;
        assert_eq!(report["silent_stems"], json!(["03 - Rest.wav"]));
        assert_eq!(
            report["post_fader_sources"][0]["track_id"],
            lead.as_uuid().to_string()
        );
        let a = dir.join("01 - Audio 1.wav");
        let b = dir.join("03 - Rest.wav");
        let saved = folder.path().join("saved.wav");
        let extra = dir.join("Extra.wav");
        fs::rename(&b, &saved)?;
        assert!(verify(&dir, &expected, &progress).is_err());
        assert!(a.is_file() && dir.join("Master.wav").is_file());
        fs::rename(&saved, &b)?;
        fs::copy(&a, &extra)?;
        assert!(verify(&dir, &expected, &progress).is_err());
        fs::remove_file(extra)?;
        expected.sources[0].0 = rest;
        assert!(verify(&dir, &expected, &progress).is_err());
        expected.sources[0].0 = lead;
        let original = fs::read(&a)?;
        let quiet = fs::read(&b)?;
        fs::write(&a, &quiet)?;
        fs::write(&b, &original)?;
        assert!(verify(&dir, &expected, &progress).is_err());
        fs::write(&b, &quiet)?;
        // Sign inversion preserves all magnitude statistics, including RMS.
        let mut inverted = original.clone();
        for sample in inverted[58..].chunks_exact_mut(4) {
            sample[3] ^= 0x80;
        }
        fs::write(&a, &inverted)?;
        let error = verify(&dir, &expected, &progress).unwrap_err();
        assert!(format!("{error:#}").contains("digest differs"));
        assert_eq!(
            fs::read(&a)?,
            inverted,
            "verification must not repair or delete files"
        );
        fs::write(&a, &original)?;
        let mut wrong_format = original.clone();
        wrong_format[24..28].copy_from_slice(&44_100u32.to_le_bytes());
        fs::write(&a, wrong_format)?;
        assert!(verify(&dir, &expected, &progress).is_err());
        fs::write(&a, &original)?;
        let master = dir.join("Master.wav");
        let mix = fs::read(&master)?;
        fs::write(&master, &quiet)?;
        assert!(verify(&dir, &expected, &progress).is_err());
        fs::write(&master, &mix)?;
        assert_eq!(verify(&dir, &expected, &progress)?, report);
        // A valid, internally consistent shorter transaction cannot establish
        // its own expected frame count, even with its own matching receipts.
        let other = ExportProgress::default();
        let shorter = ctl
            .export_delivery_tracked_to(
                folder.path(),
                WavRange::Ticks(0, 120),
                WavDepth::Float32,
                other.clone(),
            )?
            .join()
            .expect("short worker")?;
        assert!(verify(&shorter, &expected, &other).is_err());
        assert!(verify(&shorter, &expected, &progress).is_err());
        assert!(shorter.join("Master.wav").is_file());
        Ok(())
    }
}
