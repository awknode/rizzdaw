//! Plugin-free, self-contained starter song. Only the CLI control thread writes files.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::project::BuiltinParamCodec;
use crate::style::Arrangement;
use rizz_core::time::TICKS_PER_BAR;
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, Document, MediaId, MediaRef, Passthrough, ProjectId,
    ProjectMeta, Rgb, TempoBpm, Ticks, TimeMap, Track, TrackId,
};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, compile,
    compose::generate,
};
use rizz_persist::{Extensions, encode_rizz, open_project};
use rizzdaw_cli::forge::ProjectForge;
use serde_json::{Value, json};

use crate::{EXIT_IO_ERROR, EXIT_OK, EXIT_USAGE, wav::Wav};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const RATE: u32 = 48_000;
const PARTS: [(&str, &str, &str, Rgb); 3] = [
    ("Chords", "chords", "Silk", Rgb::new(96, 178, 224)),
    ("Bass", "bass", "Hollow", Rgb::new(222, 135, 85)),
    ("Lead", "arp", "Prism", Rgb::new(132, 201, 147)),
];

pub(crate) fn run(args: &[OsString]) -> u8 {
    let (exit, response) = match prepare(args) {
        Err(e) => (EXIT_USAGE, json!({"code":"usage", "message":e.to_string()})),
        Ok((folder, draft)) => match create(&folder, draft) {
            Err(e) => (EXIT_IO_ERROR, json!({"code":"io", "message":e.to_string()})),
            Ok(response) => (EXIT_OK, response),
        },
    };
    let message = if exit == EXIT_OK {
        response
    } else {
        json!({"version":1,"ok":false,"error":response})
    };
    if writeln!(io::stdout().lock(), "{message}").is_err() {
        return EXIT_IO_ERROR;
    }
    exit
}

fn prepare(args: &[OsString]) -> Result<(PathBuf, Arrangement)> {
    let mut options = Vec::new();
    let (folder, flags) = if args.first().is_some_and(|s| s == "--style") {
        let mut out = None;
        for pair in args.chunks(2) {
            let [key, value] = pair else {
                return Err("Missing option value".into());
            };
            if key == "--out" {
                if out.replace(value).is_some() {
                    return Err("Duplicate --out".into());
                }
            } else {
                options.extend_from_slice(pair);
            }
        }
        (
            out.ok_or("Expected --out <new folder>")?,
            options.as_slice(),
        )
    } else {
        args.split_first().ok_or("Expected a new folder")?
    };
    let folder = folder.to_str().ok_or("Expected a UTF-8 folder")?;
    if folder.starts_with('-')
        || Path::new(folder).file_name().is_none()
        || Path::new(folder)
            .components()
            .any(|c| c == Component::ParentDir)
    {
        return Err("Use a new folder without parent traversal".into());
    }
    let folder = std::path::absolute(folder)?;
    folder.to_str().ok_or("Expected a UTF-8 path")?;
    let title = folder
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Invalid folder")?;
    let mut spec = json!({});
    let mut tempo = None;
    for pair in flags.chunks(2) {
        let [key, value] = pair else {
            return Err("Missing option value".into());
        };
        let key = key
            .to_str()
            .and_then(|s| s.strip_prefix("--"))
            .ok_or("Expected --option")?;
        let value = value.to_str().ok_or("Expected UTF-8 option value")?;
        if spec.get(key).is_some() || (key == "bpm" && tempo.is_some()) {
            return Err(format!("Duplicate --{key}").into());
        }
        match key {
            "bpm" => tempo = Some(TempoBpm::new(value.parse()?)?),
            "bars" | "root" | "swing" => spec[key] = json!(value.parse::<u32>()?),
            "scale" => spec[key] = json!(value),
            "style" | "key" => spec[key] = json!(value),
            "seed" => spec[key] = json!(value.parse::<u64>()?),
            _ => return Err(format!("Unknown option --{key}").into()),
        }
    }

    let now = rizz_persist::autosave::format_utc_compact(SystemTime::now());
    let utc = format!(
        "{}-{}-{}:{}:{}Z",
        &now[..4],
        &now[4..6],
        &now[6..11],
        &now[11..13],
        &now[13..15]
    );
    let meta = ProjectMeta::new(ProjectId::new(), title, utc, env!("CARGO_PKG_VERSION"));
    let mut doc = Document::new(meta)
        .with_tempo(tempo.unwrap_or_default())
        .with_sample_rate_hint(RATE);
    if spec.get("style").is_some() {
        if tempo.is_some()
            || ["root", "swing", "scale"]
                .iter()
                .any(|k| spec.get(*k).is_some())
        {
            return Err("Style songs use pack tempo and feel; specify --key".into());
        }
        return Ok((folder, crate::style::arrange(doc, &spec)?));
    }
    if spec.get("key").is_some() || spec.get("seed").is_some() {
        return Err("--key and --seed require --style".into());
    }
    for (name, style, tone, color) in PARTS {
        spec["style"] = json!(style);
        spec["tone"] = json!(tone);
        let midi = generate(&spec)?;
        let length = Ticks(midi["bars"].as_i64().ok_or("Missing bars")? * TICKS_PER_BAR);
        let mut data =
            json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":midi}});
        data.sort_all_objects();
        let clip = Clip::new(ClipId::new(), MediaId::new(), Ticks::ZERO, length)?
            .with_name(name)
            .with_passthrough(Passthrough::from_json(data.to_string()));
        let track = Track::new(TrackId::new(), name, color).with_clip(Arc::new(clip));
        doc = doc.with_track(Arc::new(track));
    }
    Ok((
        folder,
        Arrangement {
            doc,
            instruments: Vec::new(),
        },
    ))
}

fn create(folder: &Path, draft: Arrangement) -> Result<Value> {
    for parent in folder.ancestors().skip(1) {
        if fs::symlink_metadata(parent)?.is_symlink() {
            return Err("Choose a folder without symlink ancestors".into());
        }
    }
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
    dir.create(folder)?;
    let mut created = Vec::new();
    let result = write_song(folder, draft, &mut created);
    if result.is_err() {
        for file in created.iter().rev() {
            let _ = fs::remove_file(file);
        }
        let _ = fs::remove_dir(folder);
    }
    result
}

fn new_file(path: &Path, created: &mut Vec<PathBuf>) -> io::Result<File> {
    let file = File::create_new(path)?;
    created.push(path.to_owned());
    Ok(file)
}

fn write_song(
    folder: &Path,
    arrangement: Arrangement,
    created: &mut Vec<PathBuf>,
) -> Result<Value> {
    let Arrangement {
        doc: draft,
        instruments,
    } = arrangement;
    let map = ConstantTempoMap::new(draft.tempo(), RATE)?;
    let mut doc = draft.clone();
    let mut end = 0;
    for (index, track) in draft.tracks().iter().enumerate() {
        for (part, clip) in track.clips().iter().enumerate() {
            end = end.max(clip.start().get() + clip.length().get());
            if doc.media().contains_key(&clip.media()) {
                continue; // Repeated drum placement, already printed and hashed.
            }
            let frames = map.ticks_to_samples(clip.length()).get() as usize;
            let name = if PARTS.iter().any(|p| p.0 == track.name()) && track.clips().len() == 1 {
                format!("{}.wav", track.name())
            } else {
                format!("part-{}-{}.wav", index + 1, part + 1)
            };
            let path = folder.join(&name);
            let media = |hash| {
                MediaRef::new(
                    clip.media(),
                    path.to_string_lossy(),
                    hash,
                    2,
                    RATE,
                    frames as u64,
                )
            };
            // A live source needs the native rate to interpret its offset, but no
            // decoded samples. Never publish this provisional media identity.
            let source = media(rizz_media::to_hex(&blake3::hash(&[])))?;
            // Hard left yields the mono synth at unity. Duplicate it before the
            // actual song's pan law, so fallback playback applies pan exactly once.
            // Print just the live voice at unity. Track gain, inserts, sends,
            // master effects and section energy belong to the editable project.
            let dry = (**clip)
                .clone()
                .with_start(Ticks::ZERO)?
                .with_gain_db(rizz_core::Db::UNITY)?;
            let voice = Track::new(track.id(), "Backing", Rgb::new(96, 178, 224))
                .with_pan(-1.)?
                .with_clip(Arc::new(dry));
            let solo = Document::new(draft.meta().clone())
                .with_tempo(draft.tempo())
                .with_sample_rate_hint(RATE)
                .with_track(Arc::new(voice))
                .with_media(Arc::new(source));
            let input: Value = serde_json::from_str(clip.passthrough().as_json().unwrap_or("{}"))?;
            if let Some(rack) = input.get("org.rizzdaw.rack") {
                let rack: rizz_engine::rack::Rack = serde_json::from_value(rack.clone())?;
                let samples = rack.render(draft.tempo().get(), RATE, None)?;
                let rendered = samples.get(..frames).ok_or("Rack shorter than placement")?;
                let (left, right): (Vec<_>, Vec<_>) = rendered.iter().map(|s| (s[0], s[1])).unzip();
                let mut file = new_file(&path, created)?;
                let mut wav = Wav::new(&mut file, RATE, false)?;
                wav.write(&left, &right)?;
                wav.finish()?;
                file.sync_all()?;
            } else {
                backing(&solo, frames, new_file(&path, created)?)?;
            }
            let hash = rizz_media::to_hex(&rizz_media::hash_file(&path)?);
            doc = doc.with_media(Arc::new(media(hash)?.with_path_relative(Some(name))));
        }
    }
    let project = folder.join("Song.rizz");
    let dsp = DspProcessorFactory::new();
    let host = ProjectForge::new(&project, &BuiltinParamCodec, &dsp);
    for (id, slot) in instruments {
        doc = host.convert(&doc, id, slot, RATE)?;
        let track = doc.track(id).ok_or("Missing Forge track")?;
        let wrapper = track.clips().first().ok_or("Missing printed score")?;
        let audio = doc
            .media()
            .get(&wrapper.media())
            .ok_or("Missing printed media")?;
        created.push(PathBuf::from(audio.path_absolute()));
    }
    let bytes = encode_rizz(&doc, &Extensions::default(), &host)?;
    let mut file = new_file(&project, created)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    let loaded = open_project(&project, &host)?;
    if !loaded.warnings.is_empty() || *loaded.document != doc {
        return Err("Project verification failed".into());
    }
    Ok(json!({
        "version": 1, "ok": true, "project": project,
        "revision": blake3::hash(&bytes).to_string(),
        "tracks": doc.tracks().iter().map(|t|t.name()).collect::<Vec<_>>(), "bpm": doc.tempo().get(),
        "bars": end / TICKS_PER_BAR
    }))
}

pub(crate) fn backing(solo: &Document, frames: usize, mut file: File) -> Result<()> {
    let mut wav = Wav::new(&mut file, RATE, false)?;
    synth_blocks(solo, frames, |block| wav.write(block, block))?;
    wav.finish()?;
    file.sync_all()?;
    Ok(())
}

/// The dry synth's two backing channels are identical. Section recipes can
/// keep the original mono signal losslessly alongside the stereo Forge print.
pub(crate) fn mono_backing(solo: &Document, frames: usize, file: File) -> Result<()> {
    let mut wav = hound::WavWriter::new(
        io::BufWriter::new(&file),
        hound::WavSpec {
            channels: 1,
            sample_rate: RATE,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )?;
    synth_blocks(solo, frames, |block| {
        block.iter().try_for_each(|v| wav.write_sample(*v))
    })?;
    wav.finalize()?;
    file.sync_all()?;
    Ok(())
}

fn synth_blocks(
    solo: &Document,
    frames: usize,
    mut write: impl FnMut(&[f32]) -> hound::Result<()>,
) -> Result<()> {
    const BLOCK: usize = 1024;
    let media = MediaCacheProvider::from(rizz_media::MediaCache::new());
    let plan = compile(
        solo,
        &media,
        &DspProcessorFactory,
        &NoPlugins,
        EngineConfig::new(RATE, BLOCK),
    )?;
    if let Some(warning) = plan.report().warnings.first() {
        return Err(warning.message.clone().into());
    }
    let mut renderer = OfflineRenderer::new(Arc::new(plan), BLOCK)?;
    let (mut l, mut r) = ([0.; BLOCK], [0.; BLOCK]);
    for start in (0..frames).step_by(BLOCK) {
        let n = BLOCK.min(frames - start);
        renderer.render_into(&mut l[..n], &mut r[..n]);
        if renderer.engine_mut().is_faulted() || !l[..n].iter().all(|x| x.is_finite()) {
            return Err("Incomplete synth backing".into());
        }
        write(&l[..n])?;
    }
    Ok(())
}
