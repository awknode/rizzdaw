//! Project loading, validation, information, importing, and offline rendering
//! for the CLI (T-24; R-ENG-06).

mod fallback;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rizz_core::document::DeviceSlot;
use rizz_core::time::{ConstantTempoMap, TICKS_PER_BAR, TimeMap};
use rizz_core::validate::{Severity, validate};
use rizz_core::{
    BuiltinKind, DeviceKind, Document, MediaId, MediaRef, NativeInstrumentSlot, Track,
};
use rizz_engine::forge_score::{checked_live_slot, live_midi};
use rizz_engine::{EngineConfig, MediaBuffer, MediaCacheProvider, MediaProvider};
use rizz_media::stream::{Fallback, Selection, Source, scan};
use rizz_media::{ImportOptions, MediaCache, import_blocking};
use rizz_persist::paths::{MediaLocation, resolve_media};
use rizz_persist::{LoadWarning, LoadedProject, ParamCodec, open_project};
use serde_json::json;

use crate::args::RenderArgs;
use crate::{EXIT_INVALID_PROJECT, EXIT_IO_ERROR, EXIT_MISSING_MEDIA, EXIT_OK};

/// Parameter codec backed by the real `rizz-dsp` descriptor tables. This is
/// needed for enum-valued parameters such as `filter.mode`, whose persisted
/// representation is a snake-case token (§5.2).
#[derive(Debug, Clone, Copy, Default)]
pub struct BuiltinParamCodec;

impl ParamCodec for BuiltinParamCodec {
    fn models_number(&self, ty: &str, key: &str) -> bool {
        BuiltinKind::from_type_str(ty)
            .is_some_and(|kind| rizz_dsp::builtin_params(kind).iter().any(|d| d.key == key))
    }
    fn choices(&self, device_type: &str, key: &str) -> Option<&'static [&'static str]> {
        let kind = BuiltinKind::from_type_str(device_type)?;
        let desc = rizz_dsp::builtin_params(kind)
            .iter()
            .find(|desc| desc.key == key)?;
        desc.is_discrete().then_some(desc.choices)
    }

    // Inspection has no trusted project folder. Admit only self-contained
    // MIDI through the same verifier as render, never compatibility prints.
    fn accepts_forge(&self, doc: &Document, track: &Track, slot: &NativeInstrumentSlot) -> bool {
        if !live_midi(track) {
            return false;
        }
        let dsp = rizz_engine::DspProcessorFactory::new();
        let forge = rizzdaw_cli::forge::ProjectForge::new(Path::new(""), self, &dsp);
        forge.accepts_forge(doc, track, slot)
    }
}

fn load_project(project: &Path) -> Result<LoadedProject, u8> {
    // Validate/info need the same direct-MIDI classification as playback.
    // Otherwise these clips consume the ordinary synth lane budget and can
    // produce spurious fallback-range warnings on unrelated tracks. Do not
    // resolve or authorize legacy print files for a metadata-only command.
    let dsp = rizz_engine::DspProcessorFactory::new();
    let forge = rizzdaw_cli::forge::ProjectForge::new(project, &BuiltinParamCodec, &dsp);
    load_with_codec(project, &LiveMidiCodec(&forge))
}

fn load_with_codec(project: &Path, codec: &dyn ParamCodec) -> Result<LoadedProject, u8> {
    match open_project(project, codec) {
        Ok(loaded) => {
            for track in loaded.document.tracks() {
                if let Err(error) = checked_live_slot(track) {
                    eprintln!("invalid project {}: {error}", project.display());
                    return Err(EXIT_INVALID_PROJECT);
                }
            }
            Ok(loaded)
        }
        Err(error) => {
            eprintln!("invalid project {}: {error}", project.display());
            Err(EXIT_INVALID_PROJECT)
        }
    }
}

pub(crate) fn describe_load_warning(warning: &LoadWarning) -> String {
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

/// Classify after native slot lifting, using the same generated-source budget
/// and playable span as Studio. A shared WAV can still back a fixed clip.
pub(crate) fn load_warnings(loaded: &LoadedProject) -> impl Iterator<Item = String> + '_ {
    let mut fallback_range = rizz_engine::freeze::fallback_range_warning(&loaded.document);
    loaded.warnings.iter().filter(move |warning| {
        !matches!(warning, LoadWarning::Validation(issue) if fallback_range(issue))
    }).map(describe_load_warning)
}

fn print_load_warnings(loaded: &LoadedProject) {
    for warning in load_warnings(loaded) {
        eprintln!("warning: {warning}");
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
    // Persistence already returned the core warnings. Check the lifted
    // document for errors without printing the same PCM diagnostics again.
    let issues = validate(&loaded.document);
    for issue in issues.iter().filter(|i| i.severity == Severity::Error) {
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
    let summary = summary(&loaded.document);
    println!(
        "{}",
        serde_json::to_string_pretty(&summary).expect("a JSON object literal always serializes")
    );
    EXIT_OK
}

pub(crate) fn summary(doc: &Document) -> serde_json::Value {
    let tracks: Vec<_> = doc
        .tracks()
        .iter()
        .map(|track| {
            let mut row = json!({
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
            });
            // Inspect/overview share this projection. A lifted direct slot
            // no longer appears in passthrough; retain its saved wire shape.
            match checked_live_slot(track) {
                Err(error) => row["forge_error"] = json!(error),
                Ok(true) => {
                    if let Some(slot) = track.native_instrument()
                        && let Ok(patch) =
                            serde_json::from_str::<serde_json::Value>(&slot.patch_json)
                    {
                        row["forge"] =
                            json!({"version":1,"id":slot.id,"enabled":slot.enabled,"patch":patch});
                    }
                }
                Ok(false) => {}
            }
            row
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
    json!({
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
    })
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

struct ExportMedia {
    resident: MediaCacheProvider,
    sources: BTreeMap<MediaId, Source>,
}

impl MediaProvider for ExportMedia {
    fn paged(&self, media: &MediaRef, rate: u32) -> Option<Source> {
        self.sources
            .get(&media.id())
            .filter(|s| s.rate() == rate)
            .cloned()
    }

    fn decoded(&self, media: &MediaRef, rate: u32) -> Option<Arc<dyn MediaBuffer>> {
        self.resident.decoded(media, rate)
    }
}

fn import_export_media(
    doc: &Document,
    project_file: &Path,
    rate: u32,
    paged: bool,
) -> Result<ExportMedia, Vec<ImportFailure>> {
    let cache = Arc::new(MediaCache::new());
    let mut sources = BTreeMap::new();
    let mut budget = fallback::Budget::new();
    let mut short = 0;
    let mut resampled = 0;
    let mut failures = Vec::new();
    // Direct Forge clips use only the media's timing metadata. Collect from
    // the other tracks so a shared reference still requires a verified WAV.
    let required: BTreeSet<_> = doc
        .tracks()
        .iter()
        .filter(|track| track.native_instrument().is_none() || !live_midi(track))
        .flat_map(|track| track.clips())
        .map(|clip| clip.media())
        .collect();
    for media in doc.media().values() {
        if !required.contains(&media.id()) {
            continue;
        }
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
        if paged {
            let Ok(hash) = blake3::Hash::from_hex(media.content_hash().as_str()) else {
                failures.push(ImportFailure {
                    message: "Invalid media digest".into(),
                    missing: false,
                });
                continue;
            };
            match scan(&path, rate, Some(hash), |_| true) {
                Ok(Selection::Paged { source, .. }) => {
                    if source.rate() != media.native_rate()
                        || source.channels() != usize::from(media.channels())
                        || source.frames() != media.length_frames()
                    {
                        failures.push(ImportFailure {
                            message: format!(
                                "Paged export: {} WAV metadata differs from project",
                                media.id()
                            ),
                            missing: false,
                        });
                    } else {
                        sources.insert(media.id(), source);
                    }
                }
                Ok(Selection::Resident(reason)) => {
                    let decoded = match reason {
                        Fallback::Short | Fallback::Resample => {
                            budget.decode(&path, media, hash, rate)
                        }
                        _ => Err("unsupported source; cannot verify complete bounded decode"),
                    };
                    match decoded {
                        Ok(audio) => {
                            cache.insert(media.id(), Arc::new(audio));
                            if reason == Fallback::Short {
                                short += 1;
                            } else {
                                resampled += 1;
                            }
                        }
                        Err(error) => failures.push(ImportFailure {
                            message: format!("paged export: resident fallback ({reason:?}) refused for {}: {error}", media.id()),
                            missing: false,
                        }),
                    }
                }
                Err(error) => {
                    failures.push(ImportFailure {
                        message: format!("Paged export source verification failed: {error}"),
                        missing: false,
                    });
                }
            }
            continue;
        }
        let options = ImportOptions {
            media_id: Some(media.id()),
            engine_rate: Some(rate),
            peaks: None,
            cache: Some(Arc::clone(&cache)),
        };
        match import_blocking(&path, &options) {
            Ok(output) => {
                for warning in &output.warnings {
                    eprintln!("warning: {}: {warning}", path.display());
                }
                if output.content_hash != *media.content_hash() {
                    failures.push(ImportFailure {
                        message: format!(
                            "{} content hash differs from the project. Locate the original file.",
                            path.display()
                        ),
                        missing: false,
                    });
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
    // Worker stderr is the supervisor's bounded log. Keep this one line
    // ahead of load warnings and any plugin initialization diagnostics.
    if short + resampled != 0 {
        eprintln!("paged export: resident fallback (Short: {short}, Resample: {resampled})");
    }
    if failures.is_empty() {
        Ok(ExportMedia {
            resident: MediaCacheProvider::new(cache),
            sources,
        })
    } else {
        Err(failures)
    }
}

/// Use Studio's slot and score verifier for self-contained MIDI without
/// authorizing the local compatibility-print resolver for other tracks.
struct LiveMidiCodec<'a>(&'a dyn ParamCodec);

impl ParamCodec for LiveMidiCodec<'_> {
    fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
        self.0.choices(ty, key)
    }

    fn models_number(&self, ty: &str, key: &str) -> bool {
        self.0.models_number(ty, key)
    }

    fn accepts_forge(&self, doc: &Document, track: &Track, slot: &NativeInstrumentSlot) -> bool {
        live_midi(track) && self.0.accepts_forge(doc, track, slot)
    }
}

/// Implements `render <project> <out.wav>` through the same engine
/// `process_block` path as live playback (R-ENG-06).
pub fn render_command(args: &RenderArgs) -> u8 {
    // Resolve media only in the isolated export worker. No project field
    // or recipe can enable the trusted local resolver. Use the same banks
    // for lifting and each compilation (including plugin restart retries).
    let dsp = rizz_engine::DspProcessorFactory::new();
    let forge = rizzdaw_cli::forge::ProjectForge::new(&args.project, &BuiltinParamCodec, &dsp);
    let midi = LiveMidiCodec(&forge);
    let (codec, processors): (&dyn ParamCodec, &dyn rizz_engine::ProcessorFactory) =
        if std::env::var_os("RIZZ_FORGE_EXPORT").as_deref() == Some(std::ffi::OsStr::new("1")) {
            (&forge, &forge)
        } else {
            (&midi, &dsp)
        };
    let loaded = match load_with_codec(&args.project, codec) {
        Ok(loaded) => loaded,
        Err(code) => return code,
    };
    let paged = std::env::var_os("RIZZ_PAGED_EXPORT").as_deref() == Some(std::ffi::OsStr::new("1"));
    if !paged {
        print_load_warnings(&loaded);
    }
    let doc = loaded.document.clone();
    let rate = args
        .rate
        .or_else(|| (doc.sample_rate_hint() > 0).then_some(doc.sample_rate_hint()))
        .unwrap_or(48_000);

    // Bound per-track scratch space and RIFF's 32-bit byte counts before
    // resampling, allocating buffers or activating third-party processors.
    if rate > 384_000 || args.block > 65_536 {
        eprintln!("render error: maximum rate is 384000 Hz and maximum block is 65536");
        return EXIT_IO_ERROR;
    }
    let frames = match render_frames(&doc, rate, args.range_bars) {
        Ok(frames) => frames,
        Err(message) => {
            eprintln!("render error: {message}");
            return EXIT_IO_ERROR;
        }
    };
    let frame_bytes = if args.pcm24 { 6 } else { 8 };
    if frames == 0 || frames > (u32::MAX as usize - 68) / frame_bytes {
        eprintln!("render error: empty arrangement or render too long for WAV");
        return EXIT_IO_ERROR;
    }

    let media = import_export_media(&doc, &args.project, rate, paged);
    if paged && media.is_ok() {
        print_load_warnings(&loaded);
    }
    let provider = match media {
        Ok(media) => media,
        Err(failures) => {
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
    };
    let config = EngineConfig::new(rate, args.block);
    match crate::render::run(args, &doc, &provider, processors, config, frames) {
        Ok(()) => EXIT_OK,
        Err(e) => {
            eprintln!("render error: {e}");
            EXIT_IO_ERROR
        }
    }
}
