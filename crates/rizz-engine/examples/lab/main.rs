//! Assemble Lantern Sound from finished stereo stems, without rendering.
//!
//! ```text
//! cargo run --offline --locked -p rizz-engine --example lab -- stems 'Lantern Sound.rizz'
//! rizzdaw-cli validate 'Lantern Sound.rizz'
//! rizzdaw-cli info 'Lantern Sound.rizz'
//! lab --verify 'Lantern Sound.rizz'  # after moving the folder
//! lab --bars 23:26 Stems 'Lanterns.rizz'  # inclusive, references original WAVs
//! ```
//!
//! Keep the project and its stem directory together. Every WAV in the flat
//! directory becomes one editable track, in filename order (01-Bass.wav, ...).
//! The CLI recipe `audio` action is limited to 16 MiB per WAV; these are 29 MiB.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rizz_core::time::TICKS_PER_BAR;
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, Db, Document, MediaId, MediaRef, ProjectId, ProjectMeta, Rgb,
    TempoBpm, Ticks, TimeMap, Track, TrackId,
};
use rizz_persist::paths::{self, RelocateCheck};
use rizz_persist::{Extensions, NoCodec, SaveOptions, open_project, save_atomic};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const RATE: u32 = 48_000;
const BODY: Ticks = Ticks(32 * TICKS_PER_BAR);
const LENGTH: Ticks = Ticks(33 * TICKS_PER_BAR);
const COLORS: [Rgb; 6] = [
    Rgb::new(242, 161, 81),
    Rgb::new(233, 105, 127),
    Rgb::new(171, 132, 238),
    Rgb::new(96, 167, 232),
    Rgb::new(70, 196, 178),
    Rgb::new(214, 193, 95),
];

fn stem(path: &Path, frames: u32) -> Result<MediaRef> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > 32 << 20 {
        return Err("expected a regular WAV of at most 32 MiB".into());
    }
    // Validate and hash the same file image, one stem at a time. Hound's
    // duration alone would trust a truncated data chunk or accept NaNs.
    let bytes = fs::read(path)?;
    if hound::read_wave_header(&mut &bytes[..])? != bytes.len() as u64 {
        return Err("inconsistent RIFF length".into());
    }
    let wav = hound::WavReader::new(&bytes[..])?;
    let spec = wav.spec();
    if spec.sample_format != hound::SampleFormat::Float
        || spec.bits_per_sample != 32
        || spec.channels != 2
        || spec.sample_rate != RATE
        || wav.duration() != frames
    {
        return Err(format!("expected 48 kHz stereo float32, {frames} frames").into());
    }
    for sample in wav.into_samples::<f32>() {
        if !sample?.is_finite() {
            return Err("non-finite WAV sample".into());
        }
    }
    Ok(MediaRef::new(
        MediaId::new(),
        path.to_str().ok_or("expected a UTF-8 path")?,
        rizz_media::to_hex(&blake3::hash(&bytes)),
        2,
        RATE,
        frames.into(),
    )?)
}

fn arrange(dir: &Path, project: &Path, range: Option<&Path>) -> Result<Document> {
    let (start, length, loop_end) = match range {
        None => (Ticks::ZERO, LENGTH, BODY),
        Some(bars) => {
            let (first, last) = bars
                .to_str()
                .and_then(|s| s.split_once(':'))
                .ok_or("expected FIRST:LAST")?;
            let (first, last) = (first.parse::<i64>()?, last.parse::<i64>()?);
            if !(1..=32).contains(&first) || !(first..=33).contains(&last) {
                return Err("expected 1 <= FIRST <= 32 and FIRST <= LAST <= 33".into());
            }
            let length = Ticks((last - first + 1) * TICKS_PER_BAR);
            (Ticks((first - 1) * TICKS_PER_BAR), length, length)
        }
    };
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("wav"))
        {
            files.push(path);
        }
    }
    if files.is_empty() {
        return Err("no WAV stems found".into());
    }
    files.sort();

    let now = rizz_persist::autosave::format_utc_compact(SystemTime::now());
    let utc = format!(
        "{}-{}-{}:{}:{}Z",
        &now[..4],
        &now[4..6],
        &now[6..11],
        &now[11..13],
        &now[13..15]
    );
    let mut doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Lantern Sound",
        utc,
        env!("CARGO_PKG_VERSION"),
    ))
    .with_tempo(TempoBpm::new(100.)?)
    .with_sample_rate_hint(RATE)
    .with_loop(Some((Ticks::ZERO, loop_end)), false)?;
    let map = ConstantTempoMap::new(doc.tempo(), RATE)?;
    let frames = u32::try_from(map.ticks_to_samples(LENGTH).get())?;
    // R-ENG-03 attenuates both channels at center even on stereo tracks.
    // Leave the clips and master at unity; compensate on each track fader.
    let trim = Db::new(-20. * rizz_engine::pan_gains(0.).0.log10()).ok_or("invalid pan gain")?;
    for (i, path) in files.iter().enumerate() {
        let media = stem(path, frames).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("invalid stem name")?;
        let clip = Clip::new(ClipId::new(), media.id(), Ticks::ZERO, length)?
            .with_source_offset(map.ticks_to_samples(start))?
            .with_name(name);
        let track = Track::new(TrackId::new(), name, COLORS[i % COLORS.len()])
            .with_volume_db(trim)?
            .with_clip(clip.into());
        doc = doc.with_media(media.into()).with_track(track.into());
    }
    Ok(paths::with_relative_paths(&doc, project))
}

fn verify_media(doc: &Document, project: &Path) -> Result<()> {
    // Check only the delivered files, never a still-present absolute fallback.
    let root = paths::canonical_path(&paths::project_dir(project))?;
    for media in doc.media().values() {
        let rel = Path::new(media.path_relative().ok_or("missing relative path")?);
        if !rel.is_relative() {
            return Err(format!("not a relative path: {}", rel.display()).into());
        }
        let path = paths::canonical_path(&root.join(rel))?;
        if !path.starts_with(&root)
            || !path.is_file()
            || paths::check_relocated(media, &path)? != RelocateCheck::Match
        {
            return Err(format!("invalid or changed relative WAV: {}", rel.display()).into());
        }
    }
    Ok(())
}

fn publish(doc: &Document, project: &Path) -> Result<()> {
    // Like CLI apply: verify in a fresh directory, then link without replacement.
    let dir = paths::project_dir(project).join(format!(".lantern-{}", ProjectId::new()));
    fs::create_dir(&dir)?;
    let stage = dir.join("snapshot.rizz");
    let result = (|| -> Result<()> {
        save_atomic(
            &stage,
            doc,
            &Extensions::default(),
            &NoCodec,
            &SaveOptions::default(),
        )?;
        let loaded = open_project(&stage, &NoCodec)?;
        if !loaded.warnings.is_empty() || *loaded.document != *doc {
            return Err(format!("project round trip failed: {:?}", loaded.warnings).into());
        }
        verify_media(&loaded.document, project)?;
        fs::hard_link(&stage, project)?;
        Ok(())
    })();
    let _ = fs::remove_file(&stage);
    let _ = fs::remove_dir(&dir);
    result
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let (source, output, range) = match args.as_slice() {
        [dir, output] => (dir, output, None),
        [flag, bars, dir, output] if flag == Path::new("--bars") => {
            (dir, output, Some(bars.as_path()))
        }
        _ => return Err(
            "usage: lab [--bars FIRST:LAST] <stem-dir> <new.rizz> | lab --verify <project.rizz>"
                .into(),
        ),
    };
    if range.is_none() && source == Path::new("--verify") {
        let loaded = open_project(output, &NoCodec)?;
        verify_media(&loaded.document, output)?;
        println!(
            "Verified {} relative media hashes",
            loaded.document.media().len()
        );
        return Ok(());
    }
    if output.extension().is_none_or(|s| s != "rizz") || output.try_exists()? {
        return Err("choose an unused .rizz filename".into());
    }
    let dir = paths::canonical_path(source)?;
    let root = paths::canonical_path(&paths::project_dir(output))?;
    if !dir.starts_with(&root) {
        return Err("stems must be in or under the project directory".into());
    }
    let project = root.join(output.file_name().ok_or("missing project name")?);
    let doc = arrange(&dir, &project, range)?;
    publish(&doc, &project)?;
    println!(
        "{}: {} audio tracks, bars {}",
        project.display(),
        doc.tracks().len(),
        range.and_then(Path::to_str).unwrap_or("1:32 + tail")
    );
    Ok(())
}
