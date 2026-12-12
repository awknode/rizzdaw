//! Project loading, validation, information, importing, and offline rendering
//! for the CLI (T-24; R-ENG-06).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rizz_core::document::DeviceSlot;
use rizz_core::time::{ConstantTempoMap, TICKS_PER_BAR, TimeMap};
use rizz_core::validate::{Severity, validate};
use rizz_core::{BuiltinKind, DeviceKind, Document};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, compile,
};
use rizz_media::{ImportOptions, MediaCache, import_blocking};
use rizz_persist::paths::{MediaLocation, resolve_media};
use rizz_persist::{LoadWarning, LoadedProject, ParamCodec, open_project};
use serde_json::json;

use crate::args::RenderArgs;
use crate::wav::write_wav;
use crate::{EXIT_INVALID_PROJECT, EXIT_IO_ERROR, EXIT_MISSING_MEDIA, EXIT_OK};

/// Parameter codec backed by the real `rizz-dsp` descriptor tables. This is
/// needed for enum-valued parameters such as `filter.mode`, whose persisted
/// representation is a snake-case token (§5.2).
#[derive(Debug, Clone, Copy, Default)]
pub struct BuiltinParamCodec;

impl ParamCodec for BuiltinParamCodec {
    fn choices(&self, device_type: &str, key: &str) -> Option<&'static [&'static str]> {
        let kind = BuiltinKind::from_type_str(device_type)?;
        let desc = rizz_dsp::builtin_params(kind)
            .iter()
            .find(|desc| desc.key == key)?;
        desc.is_discrete().then_some(desc.choices)
    }
}

fn load_project(project: &Path) -> Result<LoadedProject, u8> {
    match open_project(project, &BuiltinParamCodec) {
        Ok(loaded) => Ok(loaded),
        Err(error) => {
            eprintln!("invalid project {}: {error}", project.display());
            Err(EXIT_INVALID_PROJECT)
        }
    }
}

fn describe_load_warning(warning: &LoadWarning) -> String {
    match warning {
        LoadWarning::NonFiniteParam { device, key } => {
            format!("non-finite parameter {key:?} on device {device} was ignored")
        }
        LoadWarning::UninterpretedParam { device, key } => format!(
            "parameter {key:?} on device {device} could not be interpreted and was preserved"
        ),
        LoadWarning::MissingPluginInstance { device } => {
            format!("CLAP device {device} had no instance id; a fresh one was assigned")
        }
        LoadWarning::Validation(issue) => issue.to_string(),
    }
}

fn print_load_warnings(loaded: &LoadedProject) {
    for warning in &loaded.warnings {
        eprintln!("warning: {}", describe_load_warning(warning));
    }
}

/// Implements `validate <project>`: exit 0 for usable projects and exit 2
/// for invalid projects, with findings on stderr.
pub fn validate_command(project: &Path) -> u8 {
    let loaded = match load_project(project) {
        Ok(loaded) => loaded,
        Err(code) => return code,
    };
    print_load_warnings(&loaded);
    let issues = validate(&loaded.document);
    for issue in &issues {
        eprintln!("{issue}");
    }
    if issues.iter().any(|i| i.severity == Severity::Error) {
        EXIT_INVALID_PROJECT
    } else {
        println!("valid");
        EXIT_OK
    }
}

fn device_type(slot: &DeviceSlot) -> &'static str {
    match slot.kind() {
        DeviceKind::Builtin(kind) => kind.type_str(),
        DeviceKind::Clap { .. } => "clap",
    }
}

fn device_json(slot: &DeviceSlot) -> serde_json::Value {
    let params = slot
        .params()
        .iter()
        .map(|(key, value)| (key.to_owned(), serde_json::Value::from(value)))
        .collect::<serde_json::Map<_, _>>();
    let mut value = json!({
        "id": slot.id().to_string(),
        "enabled": slot.enabled(),
        "type": device_type(slot),
        "params": params,
    });
    if let DeviceKind::Clap {
        plugin_id,
        plugin_name,
        instance,
        state,
    } = slot.kind()
    {
        value["plugin_id"] = json!(plugin_id);
        value["plugin_name"] = json!(plugin_name);
        value["instance"] = json!(instance.to_string());
        value["state_bytes"] = json!(state.as_ref().map_or(0, |blob| blob.as_bytes().len()));
    }
    value
}

/// Implements `info <project>` and writes a JSON summary to stdout.
pub fn info_command(project: &Path) -> u8 {
    let loaded = match load_project(project) {
        Ok(loaded) => loaded,
        Err(code) => return code,
    };
    print_load_warnings(&loaded);
    let doc = &*loaded.document;
    let tracks: Vec<_> = doc
        .tracks()
        .iter()
        .map(|track| {
            json!({
                "id": track.id().to_string(),
                "name": track.name(),
                "kind": "audio",
                "color": track.color().to_string(),
                "volume_db": track.volume_db(),
                "pan": track.pan(),
                "mute": track.mute(),
                "solo": track.solo(),
                "clips": track.clips().iter().map(|clip| json!({
                    "id": clip.id().to_string(),
                    "media": clip.media().to_string(),
                    "start_ticks": clip.start().get(),
                    "length_ticks": clip.length().get(),
                    "source_offset_frames": clip.source_offset().get(),
                    "gain_db": clip.gain_db(),
                })).collect::<Vec<_>>(),
                "devices": track.devices().iter().map(|slot| device_json(slot)).collect::<Vec<_>>(),
            })
        })
        .collect();
    let media: Vec<_> = doc
        .media()
        .values()
        .map(|media| {
            json!({
                "id": media.id().to_string(),
                "path_relative": media.path_relative(),
                "path_absolute": media.path_absolute(),
                "content_hash": media.content_hash().as_str(),
                "channels": media.channels(),
                "native_rate": media.native_rate(),
                "length_frames": media.length_frames(),
            })
        })
        .collect();
    let clip_count = doc.tracks().iter().map(|t| t.clips().len()).sum::<usize>();
    let device_count = doc
        .tracks()
        .iter()
        .map(|t| t.devices().len())
        .sum::<usize>()
        + doc.master().devices().len();
    let summary = json!({
        "title": doc.meta().title,
        "project_id": doc.meta().id.to_string(),
        "tempo_bpm": doc.tempo().get(),
        "sample_rate_hint": doc.sample_rate_hint(),
        "track_count": doc.tracks().len(),
        "clip_count": clip_count,
        "device_count": device_count,
        "media_count": doc.media().len(),
        "tracks": tracks,
        "master": {
            "volume_db": doc.master().volume_db(),
            "devices": doc.master().devices().iter().map(|slot| device_json(slot)).collect::<Vec<_>>(),
        },
        "media": media,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&summary).expect("a JSON object literal always serializes")
    );
    EXIT_OK
}

fn has_clap_devices(doc: &Document) -> bool {
    doc.tracks()
        .iter()
        .flat_map(|track| track.devices().iter())
        .chain(doc.master().devices().iter())
        .any(|slot| matches!(slot.kind(), DeviceKind::Clap { .. }))
}

fn arrangement_end_ticks(doc: &Document) -> i64 {
    doc.tracks()
        .iter()
        .flat_map(|track| track.clips().iter())
        .map(|clip| clip.end().get())
        .max()
        .unwrap_or(0)
}

fn render_frames(doc: &Document, rate: u32, range_bars: Option<f64>) -> Result<usize, String> {
    let ticks = match range_bars {
        Some(bars) => {
            let max_bars = (i64::MAX / TICKS_PER_BAR) as f64;
            if bars > max_bars {
                return Err(format!("--range {bars} bars is too large"));
            }
            (bars * f64::from(TICKS_PER_BAR as i32)).round() as i64
        }
        None => arrangement_end_ticks(doc),
    };
    let map = ConstantTempoMap::new(doc.tempo(), rate)
        .map_err(|error| format!("cannot build the tempo map: {error}"))?;
    let samples = map.ticks_to_samples(rizz_core::Ticks(ticks)).get();
    usize::try_from(samples.max(0)).map_err(|_| "render length does not fit in memory".to_owned())
}

struct ImportFailure {
    message: String,
    missing: bool,
}

fn import_all_media(
    doc: &Document,
    project_file: &Path,
    rate: u32,
    cache: &Arc<MediaCache>,
) -> Result<(), Vec<ImportFailure>> {
    let mut failures = Vec::new();
    for media in doc.media().values() {
        let location = resolve_media(media, Some(project_file));
        let path: PathBuf = match location {
            MediaLocation::Relative(path) | MediaLocation::Absolute(path) => path,
            MediaLocation::Missing => {
                failures.push(ImportFailure {
                    message: format!(
                        "missing media {}: {} is not present (relative or absolute path)",
                        media.id(),
                        media.path_absolute()
                    ),
                    missing: true,
                });
                continue;
            }
        };
        let options = ImportOptions {
            media_id: Some(media.id()),
            engine_rate: Some(rate),
            peaks: None,
            cache: Some(Arc::clone(cache)),
        };
        match import_blocking(&path, &options) {
            Ok(output) => {
                for warning in &output.warnings {
                    eprintln!("warning: {}: {warning}", path.display());
                }
                if output.content_hash != *media.content_hash() {
                    eprintln!(
                        "warning: media {} content hash differs from the project reference",
                        media.id()
                    );
                }
            }
            Err(error) => failures.push(ImportFailure {
                message: format!(
                    "could not import media {} from {}: {error}",
                    media.id(),
                    path.display()
                ),
                missing: false,
            }),
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures)
    }
}

fn print_compile_report(report: &rizz_engine::CompileReport) {
    for error in &report.errors {
        eprintln!("compile error: {}", error.message);
    }
    for warning in &report.warnings {
        eprintln!("compile warning: {}", warning.message);
    }
}

/// Implements `render <project> <out.wav>` through the same engine
/// `process_block` path as live playback (R-ENG-06).
pub fn render_command(args: &RenderArgs) -> u8 {
    let loaded = match load_project(&args.project) {
        Ok(loaded) => loaded,
        Err(code) => return code,
    };
    print_load_warnings(&loaded);
    let doc = loaded.document.clone();
    let rate = args
        .rate
        .or_else(|| (doc.sample_rate_hint() > 0).then_some(doc.sample_rate_hint()))
        .unwrap_or(48_000);

    let cache = Arc::new(MediaCache::new());
    if let Err(failures) = import_all_media(&doc, &args.project, rate, &cache) {
        let mut any_missing = false;
        for failure in &failures {
            any_missing |= failure.missing;
            eprintln!("{}", failure.message);
        }
        return if any_missing {
            EXIT_MISSING_MEDIA
        } else {
            EXIT_IO_ERROR
        };
    }

    if has_clap_devices(&doc) {
        eprintln!("warning: plugins not rendered in CLI yet");
    }
    let provider = MediaCacheProvider::new(Arc::clone(&cache));
    let config = EngineConfig::new(rate, args.block);
    let plan = match compile(
        &doc,
        &provider,
        &DspProcessorFactory::new(),
        &NoPlugins,
        config,
    ) {
        Ok(plan) => {
            print_compile_report(plan.report());
            plan
        }
        Err(report) => {
            print_compile_report(&report);
            return EXIT_INVALID_PROJECT;
        }
    };

    let frames = match render_frames(&doc, rate, args.range_bars) {
        Ok(frames) => frames,
        Err(message) => {
            eprintln!("render error: {message}");
            return EXIT_IO_ERROR;
        }
    };
    let mut renderer = match OfflineRenderer::new(Arc::new(plan), args.block) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("render error: {error}");
            return EXIT_IO_ERROR;
        }
    };
    let (left, right) = renderer.render(frames);
    if let Err(message) = write_wav(&args.output, &left, &right, rate, args.pcm24) {
        eprintln!("could not write {}: {message}", args.output.display());
        return EXIT_IO_ERROR;
    }
    println!(
        "rendered {} frames at {} Hz to {}",
        frames,
        rate,
        args.output.display()
    );
    EXIT_OK
}
