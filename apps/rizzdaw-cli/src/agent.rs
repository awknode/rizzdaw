//! Versioned JSON interface. Only document data crosses this boundary; no
//! media resolution or plugin loading. Synth checks compile with no media or plugins.

mod batch;
mod catalog;
mod edit;
mod intent;
mod overview;
mod rack;

pub(crate) use batch::route_is_valid;
pub(crate) use edit::{clip_index, style_cutoff, track_index};

/// Pack validation and arrangement share the recipe decoder, slot limits
/// and registry checks. No insert or external track inputs are accepted.
pub(crate) fn style_motion(
    doc: &rizz_core::Document,
    track: &rizz_core::Track,
    action: &serde_json::Value,
) -> std::result::Result<rizz_core::Track, String> {
    catalog::check("modulate", action)?;
    edit::style_motion(doc, track, action)
}

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

use rizz_core::{Document, PPQ};
use rizz_engine::mix::{Patch, v2, validate_graph};
use rizz_persist::{Extensions, LoadedProject, container};
use serde_json::{Value, json};

use crate::project::{BuiltinParamCodec, describe_load_warning, summary};
use crate::{EXIT_INVALID_PROJECT, EXIT_IO_ERROR, EXIT_OK, EXIT_USAGE};

const PROJECT_LIMIT: u64 = 32 << 20;
const RECIPE_LIMIT: u64 = 1 << 20;
const ACTION_LIMIT: usize = 128;

struct Failure {
    code: &'static str,
    message: String,
    index: Option<usize>,
    exit: u8,
}

impl Failure {
    fn new(code: &'static str, message: impl ToString, exit: u8) -> Self {
        Self {
            code,
            message: message.to_string(),
            index: None,
            exit,
        }
    }

    fn project(message: impl ToString) -> Self {
        Self::new("invalid_project", message, EXIT_INVALID_PROJECT)
    }

    fn io(message: impl ToString) -> Self {
        Self::new("io", message, EXIT_IO_ERROR)
    }
}

type Result<T> = std::result::Result<T, Failure>;

fn bounded(input: impl Read, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(Failure::io)?;
    if bytes.len() as u64 > limit {
        return Err(Failure::new(
            "too_large",
            format!("input exceeds {limit} bytes"),
            EXIT_USAGE,
        ));
    }
    Ok(bytes)
}

fn read_file(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let file = File::open(path).map_err(|e| Failure::io(format!("{}: {e}", path.display())))?;
    bounded(file, limit)
}

fn load(path: &Path) -> Result<(String, LoadedProject)> {
    load_with(path, &BuiltinParamCodec)
}

fn load_with(path: &Path, codec: &dyn rizz_persist::ParamCodec) -> Result<(String, LoadedProject)> {
    let bytes = read_file(path, PROJECT_LIMIT)?;
    if container::has_magic(&bytes)
        && container::read_header(&bytes)
            .map_err(Failure::project)?
            .uncompressed_len
            > PROJECT_LIMIT
    {
        return Err(Failure::project("expanded project exceeds 32 MiB"));
    }
    let loaded = rizz_persist::decode_any(&bytes, codec).map_err(Failure::project)?;
    validate_graph(&loaded.document).map_err(Failure::project)?;
    Ok((blake3::hash(&bytes).to_string(), loaded))
}

fn state(doc: &Document, extensions: &Extensions) -> Result<Value> {
    let mut view = summary(doc);
    rack::inspect(extensions, &mut view);
    view["ppq"] = json!(PPQ);
    let range = doc.loop_range();
    view["loop"] = json!({
        "enabled":doc.loop_enabled(), "start_ticks":range.map(|r|r.0.get()),
        "end_ticks":range.map(|r|r.1.get())
    });
    for (i, track) in doc.tracks().iter().enumerate() {
        let row = &mut view["tracks"][i];
        // Inspection describes saved settings only. It neither promotes the
        // native slot nor opens the project's media to verify live playback.
        if let Some(raw) = track.passthrough().as_json()
            && let Ok(mut fields) = serde_json::from_str::<Value>(raw)
        {
            if let Some(saved) = fields.get_mut("org.rizzdaw.forge")
                && saved["version"] == 1
                && saved["patch"]["version"] == 1
                && saved["patch"]["set"].is_object()
            {
                row["forge"] = saved.take();
            }
            if let Some(lanes) = fields.get_mut(rizz_engine::forge_node::lanes::KEY) {
                row["forge_lanes"] = lanes.take();
            }
            if fields
                .get(rizz_engine::forge_node::lanes::RACK_KEY)
                .is_some()
                && let Ok(Some(rack)) = rizz_engine::forge_node::lanes::RackInputs::read(track)
            {
                row["forge_rack"] = json!(rack);
            }
        }
        // Keep the legacy state shape for v1 consumers. A v2 track exposes
        // every send, detector and insert key without projecting to slot zero.
        row["mix"] = match Patch::read(track) {
            Ok(patch) => json!(patch),
            Err(_) => json!(v2::Patch::read(track).map_err(Failure::project)?),
        };
        // Bypass is an explicit empty curve even on projects predating cutoff.
        if row["mix"].get("cutoff").is_none() {
            row["mix"]["cutoff"] = json!([]);
        }
        for (j, clip) in track.clips().iter().enumerate() {
            let item = &mut row["clips"][j];
            item["name"] = json!(clip.name());
            item["color"] = json!(clip.color());
            item["end_ticks"] = json!(
                clip.start()
                    .get()
                    .checked_add(clip.length().get())
                    .ok_or_else(|| Failure::project("clip end overflow"))?
            );
            item["fade_in_ticks"] = json!(clip.fade_in().get());
            item["fade_out_ticks"] = json!(clip.fade_out().get());
            item["fade_shape"] = json!(clip.fade_shape());
            if let Some(raw) = clip.passthrough().as_json() {
                let mut extra: Value = serde_json::from_str(raw).map_err(Failure::project)?;
                edit::inspect_crossfade(&extra, item);
                // The snapshot, unlike the loader's side map, includes clips
                // attached or edited earlier in this same recipe.
                if let Some(value) = extra.get(rack::CLIP) {
                    rack::inspect_clip(value, item);
                }
                if let Some(pattern) = extra.get_mut("org.rizzdaw.pattern") {
                    if pattern.as_object().is_some_and(|p| p.len() == 3)
                        && pattern["version"] == 1
                        && pattern["instrument"] == "synth"
                        && rack::studio::midi(&pattern["midi"])
                    {
                        item["midi_summary"] = overview::midi(&pattern["midi"]);
                    } else {
                        item["midi_error"] = json!("Invalid or unsupported synth pattern");
                    }
                    if let Some(fields) = pattern.as_object_mut() {
                        item["instrument"] = fields.remove("instrument").unwrap_or_default();
                        item["midi"] = fields.remove("midi").unwrap_or_default();
                    }
                }
            }
        }
    }
    overview::summarize(&mut view);
    Ok(view)
}

fn inspect(path: &Path) -> Result<Value> {
    let (revision, loaded) = load(path)?;
    let mut view = state(&loaded.document, &loaded.extensions)?;
    view["revision"] = json!(revision);
    view["read_only"] = json!(loaded.read_only);
    view["warnings"] = json!(
        loaded
            .warnings
            .iter()
            .map(describe_load_warning)
            .collect::<Vec<_>>()
    );
    Ok(view)
}

pub(super) fn run(args: &[OsString]) -> Option<u8> {
    let (command, rest) = args.split_first()?;
    let response = match (command.to_str()?, rest) {
        ("inspect", [source]) => inspect(Path::new(source)),
        ("overview", [source]) => inspect(Path::new(source)).map(overview::compact),
        ("actions", []) => Ok(catalog::describe()),
        ("intents", []) => Ok(crate::intents::catalog()),
        ("intents", args) => intent::plan(args),
        ("plan", [source, recipe]) => batch::execute(Path::new(source), Path::new(recipe), None),
        ("apply", [source, recipe, target]) => batch::execute(
            Path::new(source),
            Path::new(recipe),
            Some(Path::new(target)),
        ),
        ("actions" | "inspect" | "overview" | "plan" | "apply", _) => Err(Failure::new(
            "usage",
            "expected actions | inspect <project> | overview <project> | plan <project> <recipe|-> | apply <project> <recipe|-> <new-project>",
            EXIT_USAGE,
        )),
        _ => return None,
    };
    Some(match response {
        Ok(mut value) => {
            value["ok"] = json!(true);
            value["version"] = json!(1);
            if writeln!(io::stdout().lock(), "{value}").is_ok() {
                EXIT_OK
            } else {
                EXIT_IO_ERROR
            }
        }
        Err(mut e) => {
            // A selector, parameter key or decoder error can include user data.
            if e.message.len() > 1024 {
                e.message.truncate(e.message.floor_char_boundary(1024));
                e.message.push('…');
            }
            let error = json!({"version":1,"ok":false,"error":{
                "code":e.code,"message":e.message,"index":e.index
            }});
            let _ = writeln!(io::stderr().lock(), "{error}");
            e.exit
        }
    })
}
