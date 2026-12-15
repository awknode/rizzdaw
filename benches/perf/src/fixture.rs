//! One bar of deterministic, independent stereo media per lane. Reuse each
//! source in eight contiguous clips; loop the arrangement, not a silent tail.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use rizz_core::BuiltinKind::{Compressor, Filter, GainPan, Multiband, Reverb};
use rizz_core::time::TICKS_PER_BAR;
use rizz_core::{
    BuiltinKind, Clip, ClipId, Db, DeviceId, DeviceKind, DeviceSlot, Document, FadeShape,
    MasterBus, MediaId, MediaRef, ParamValues, ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId,
};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, RenderPlan, compile,
};
use rizz_fixtures::{WavFormat, noise, write_wav};
use rizz_media::{ImportOptions, MediaCache, hash_file, import_blocking, to_hex};
use rizz_persist::{Extensions, NoCodec, SaveOptions, open_project, save_atomic};

pub const PROJECT: &str = "perf.rizz";
pub const RATE: u32 = 48_000;
pub const BLOCK: usize = 256;
pub const CONFIG: EngineConfig = EngineConfig::new(RATE, BLOCK);
pub const FRAMES: usize = CLIPS as usize * FRAMES_PER_BAR;
const TRACKS: usize = 32;
const CLIPS: i64 = 8;
const FRAMES_PER_BAR: usize = 2 * RATE as usize; // 120 BPM, 4/4
const END: Ticks = Ticks(CLIPS * TICKS_PER_BAR);

// Stable UUIDs reserved for this generated fixture only.
const BASE: u128 = 0xe4227c95_f49e_49f2_8131_000000000000;

fn channel(seed: usize) -> Vec<f32> {
    let mut samples = noise(seed as u64, 0.12, FRAMES_PER_BAR);
    // Pitched triangle + noise; pulse on each beat. Integer phase keeps the
    // source independent of the platform math library.
    let period = 120 + seed * 5;
    let beat = FRAMES_PER_BAR / 4;
    for (i, x) in samples.iter_mut().enumerate() {
        let phase = (i % period) as f32 / period as f32;
        let triangle = (phase - 0.5).abs() * 4.0 - 1.0;
        let envelope = 1.0 - 0.8 * (i % beat) as f32 / beat as f32;
        *x = (*x + 0.6 * triangle) * envelope;
    }
    samples
}

fn compressor() -> ParamValues {
    ParamValues::new()
        .with("threshold_db", -24.0)
        .with("ratio", 4.0)
}

fn slot(id: u128, kind: BuiltinKind, params: ParamValues) -> Arc<DeviceSlot> {
    Arc::new(
        DeviceSlot::new(DeviceId::from_u128(id), DeviceKind::Builtin(kind)).with_params(params),
    )
}

fn label(lane: usize) -> String {
    format!("Pulse {:02}", lane + 1)
}

const CLASSIC: &str = "RizzDAW performance v1";
const INSPIRE: &str = "RizzDAW performance Inspire v1";

fn document(dir: &Path, inspire: bool) -> Result<Document> {
    let mut master = vec![slot(BASE + 1, Compressor, compressor())];
    if inspire {
        master.push(slot(BASE + 2, Reverb, ParamValues::new().with("mix", 15.0)));
        master.push(slot(
            BASE + 3,
            Multiband,
            ParamValues::new().with("low_ratio", 3.0),
        ));
    }
    let mut doc = Document::new(ProjectMeta::new(
        ProjectId::from_u128(BASE),
        if inspire { INSPIRE } else { CLASSIC },
        "2026-01-01T00:00:00Z",
        env!("CARGO_PKG_VERSION"),
    ))
    .with_sample_rate_hint(RATE)
    .with_loop(Some((Ticks(0), END)), true)?
    .with_master(Arc::new(MasterBus::new().with_devices(master)));
    for lane in 0..TRACKS {
        let id = BASE + 100 * (lane + 1) as u128;
        let name = label(lane);
        let filename = format!("{name}.wav");
        let path = dir.join(&filename);
        let media_id = MediaId::from_u128(id);
        let media = MediaRef::new(
            media_id,
            path.to_string_lossy(),
            to_hex(&hash_file(&path)?),
            2,
            RATE,
            FRAMES_PER_BAR as u64,
        )?
        .with_path_relative(Some(filename));
        let mut track = Track::new(TrackId::from_u128(id + 1), name, Rgb::new(38, 160, 210))
            .with_volume_db(Db::new(-12.0).context("track volume")?)?
            .with_devices(vec![
                slot(
                    id + 2,
                    Filter,
                    ParamValues::new().with("freq_hz", 4_000.0).with("q", 0.9),
                ),
                slot(id + 3, Compressor, compressor()),
                slot(
                    id + 4,
                    GainPan,
                    ParamValues::new().with("gain_db", -1.0).with("pan", 0.1),
                ),
            ]);
        for bar in 0..CLIPS {
            let clip = Clip::new(
                ClipId::from_u128(id + 10 + bar as u128),
                media_id,
                Ticks(bar * TICKS_PER_BAR),
                Ticks(TICKS_PER_BAR),
            )?
            .with_fades(Ticks(10), Ticks(10), FadeShape::Linear)?;
            track = track.with_clip(Arc::new(clip));
        }
        doc = doc.with_media(Arc::new(media)).with_track(Arc::new(track));
    }
    ensure!(rizz_core::validate(&doc).is_empty(), "invalid fixture");
    Ok(doc)
}

pub fn generate(dir: &Path) -> Result<()> {
    generate_project(dir, false)
}

pub fn generate_inspire(dir: &Path) -> Result<()> {
    generate_project(dir, true)
}

fn generate_project(dir: &Path, inspire: bool) -> Result<()> {
    // Do not clobber a user project or generated files from an earlier run.
    fs::create_dir(dir).context("fixture requires a new directory")?;
    let dir = dir.canonicalize()?;
    for lane in 0..TRACKS {
        write_wav(
            &dir.join(format!("{}.wav", label(lane))),
            &[channel(lane * 2), channel(lane * 2 + 1)],
            RATE,
            WavFormat::Int16,
        )?;
    }
    let doc = document(&dir, inspire)?;
    let path = dir.join(PROJECT);
    save_atomic(
        &path,
        &doc,
        &Extensions::default(),
        &NoCodec,
        &SaveOptions::default(),
    )?;
    load(&dir)?;
    println!(
        "{}: {TRACKS} tracks × {CLIPS} clips, {RATE} Hz stereo",
        path.display()
    );
    Ok(())
}

/// Reject a changed graph, source hash or stale fixture *before* timing.
pub fn load(dir: &Path) -> Result<Arc<Document>> {
    let loaded = open_project(&dir.join(PROJECT), &NoCodec)?;
    ensure!(
        !loaded.read_only
            && loaded.warnings.is_empty()
            && *loaded.document
                == document(
                    &dir.canonicalize()?,
                    loaded.document.meta().title == INSPIRE
                )?,
        "fixture mismatch; generate into a new directory on this machine"
    );
    Ok(loaded.document)
}

pub fn import(doc: &Document) -> Result<Arc<MediaCache>> {
    let cache = Arc::new(MediaCache::new());
    for media in doc.media().values() {
        let options = ImportOptions {
            media_id: Some(media.id()),
            engine_rate: Some(RATE),
            peaks: None,
            cache: Some(cache.clone()),
        };
        let decoded = import_blocking(Path::new(media.path_absolute()), &options)?;
        ensure!(
            decoded.warnings.is_empty() && decoded.content_hash == *media.content_hash(),
            "unexpected media"
        );
    }
    Ok(cache)
}

pub fn plan(doc: &Document, cache: Arc<MediaCache>) -> Result<Arc<RenderPlan>> {
    let plan = compile(
        doc,
        &MediaCacheProvider::new(cache),
        &DspProcessorFactory::new(),
        &NoPlugins,
        CONFIG,
    )?;
    ensure!(
        plan.report().warnings.is_empty(),
        "compile warnings: {:?}",
        plan.report().warnings
    );
    Ok(Arc::new(plan))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspire_adds_two_master_processors_and_compiles() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("inspire-{}", ProjectId::new()));
        generate_inspire(&dir)?;
        let doc = load(&dir)?;
        assert_eq!(doc.meta().title, INSPIRE);
        let devices = doc.master().devices();
        assert_eq!(devices.len(), 3);
        for (device, kind) in devices.iter().zip([Compressor, Reverb, Multiband]) {
            assert!(device.enabled());
            assert_eq!(device.kind(), &DeviceKind::Builtin(kind));
        }
        plan(&doc, import(&doc)?)?;
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn exact_workload_on_disk() -> Result<()> {
        let dir = std::env::current_dir()?.join("target");
        fs::create_dir_all(&dir)?;
        let dir = dir.join(format!("fixture-{}", ProjectId::new()));
        generate(&dir)?;
        assert!(
            generate(&dir).is_err(),
            "never overwrite an existing directory"
        );
        let doc = load(&dir)?;
        assert_eq!(doc.tracks().len(), 32);
        assert_eq!(doc.loop_range(), Some((Ticks(0), Ticks(30_720))));
        assert!(doc.loop_enabled());
        assert_eq!(doc.master().devices().len(), 1);
        assert_eq!(
            doc.master().devices()[0].kind(),
            &DeviceKind::Builtin(Compressor)
        );
        assert!(doc.master().devices()[0].enabled());
        for track in doc.tracks() {
            assert_eq!(track.clips().len(), 8);
            assert!(!track.mute() && !track.solo());
            assert_eq!(track.devices().len(), 3);
            for (device, kind) in track.devices().iter().zip([Filter, Compressor, GainPan]) {
                assert!(device.enabled());
                assert_eq!(device.kind(), &DeviceKind::Builtin(kind));
            }
            for (bar, clip) in track.clips().iter().enumerate() {
                assert_eq!(clip.start(), Ticks(bar as i64 * 3840));
                assert_eq!(clip.length(), Ticks(3840));
                let source = &doc.media()[&clip.media()];
                assert_eq!(
                    (
                        source.channels(),
                        source.native_rate(),
                        source.length_frames()
                    ),
                    (2, 48000, 96000)
                );
            }
        }
        fs::write(dir.join("Pulse 01.wav"), [])?;
        assert!(load(&dir).is_err());
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
