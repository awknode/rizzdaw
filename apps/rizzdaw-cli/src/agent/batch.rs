//! Sequential edits on a private snapshot. Publication is one no-replace
//! operation, after the regular project writer has verified the result.

mod action;
mod forge;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rizz_core::{Document, ProjectId, validate, validate::Severity};
use rizz_persist::{Extensions, FileFormat, LoadWarning, SaveOptions, save_atomic};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    ACTION_LIMIT, BuiltinParamCodec, Failure, RECIPE_LIMIT, Result, bounded, edit, load, rack,
    read_file, state,
};
use crate::{EXIT_INVALID_PROJECT, EXIT_IO_ERROR, EXIT_USAGE};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    version: u32,
    #[serde(default, deserialize_with = "revision")]
    revision: Option<String>,
    actions: Vec<action::Action>,
}

fn revision<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

fn invalid(message: impl ToString) -> Failure {
    Failure::new("invalid_recipe", message, EXIT_USAGE)
}

fn invalid_action(index: usize, message: String) -> Failure {
    Failure {
        code: "invalid_action",
        index: Some(index),
        message,
        exit: EXIT_USAGE,
    }
}

fn recipe(path: &Path) -> Result<Recipe> {
    let bytes = if path == Path::new("-") {
        bounded(io::stdin().lock(), RECIPE_LIMIT)?
    } else {
        read_file(path, RECIPE_LIMIT)?
    };
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(invalid("expected a JSON recipe object"));
    }
    let recipe: Recipe = serde_json::from_slice(&bytes).map_err(invalid)?;
    if recipe.version != 1 {
        return Err(invalid("expected recipe version 1"));
    }
    if !(1..=ACTION_LIMIT).contains(&recipe.actions.len()) {
        return Err(invalid(format!("expected 1..={ACTION_LIMIT} actions")));
    }
    Ok(recipe)
}

fn step(
    doc: &Arc<Document>,
    action: &action::Action,
    audio: &mut edit::AudioInputs,
    extensions: &mut Extensions,
) -> std::result::Result<Arc<Document>, String> {
    if let Some(key) = &action.duplicate {
        return Err(format!("duplicate field {key:?}"));
    }
    let next = edit::apply(doc, &action.value, audio, extensions)?;
    checked(next)
}

fn checked(next: Arc<Document>) -> std::result::Result<Arc<Document>, String> {
    if let Some(issue) = validate(&next)
        .iter()
        .find(|i| i.severity == Severity::Error)
    {
        return Err(issue.to_string());
    }
    rizz_engine::mix::validate_graph(&next)?;
    Ok(next)
}

/// Check a proposed critique route through the same selector, catalog and
/// graph checks as `plan`. Only `route` is admitted; it never resolves files.
pub(crate) fn route_is_valid(doc: &Arc<Document>, proposal: &Value) -> bool {
    if proposal["op"] != "route" {
        return false;
    }
    let Ok(action) = serde_json::from_value(proposal.clone()) else {
        return false;
    };
    step(
        doc,
        &action,
        &mut edit::AudioInputs::new(Path::new("")),
        &mut Extensions::default(),
    )
    .is_ok()
}

pub(super) fn execute(source: &Path, input: &Path, output: Option<&Path>) -> Result<Value> {
    // Read stdin first so a slow producer cannot hold a stale source snapshot.
    let recipe = recipe(input)?;
    let saved = forge::Saved::default();
    let (revision, loaded) = super::load_with(source, &saved)?;
    if loaded.read_only {
        return Err(Failure::project(rizz_persist::READ_ONLY_BANNER));
    }
    if loaded
        .warnings
        .iter()
        .any(|w| matches!(w, LoadWarning::NonFiniteParam { .. }))
    {
        return Err(Failure::project(
            "cannot preserve non-finite device parameters; inspect the source",
        ));
    }
    if recipe.revision.is_some_and(|expected| expected != revision) {
        return Err(Failure::new(
            "stale_revision",
            "source revision differs; inspect again",
            EXIT_INVALID_PROJECT,
        ));
    }
    // As in the desktop session, detach only Studio: embedded values take
    // precedence over side-map edits on save. Other passthrough stays in place.
    let mut extensions = Extensions::default();
    let original = extensions
        .detach_project_extension(loaded.document, rack::STUDIO)
        .map_err(Failure::project)?;
    let mut doc = original.clone();
    let mut audio = edit::AudioInputs::new(source);
    let mut forge = forge::Drafts::new(saved, &original);
    let mut timing_change = None;
    let mut tempo_change = None;
    let mut remaining = ACTION_LIMIT;
    for (index, action) in recipe.actions.iter().enumerate() {
        let cost = if action.value["op"] == "routing_recipe" {
            rizzdaw_cli::patch::routing_recipe::cost(&action.value)
                .map_err(|message| invalid_action(index, message))?
        } else if action.value["op"] == "riser" {
            // Track, patch, three curves, and any four-bar rack prints.
            5 + if action.value["snare_roll"] == true {
                if action.value["bars"] == 8 { 2 } else { 1 }
            } else {
                0
            }
        } else {
            1
        };
        remaining = remaining.checked_sub(cost).ok_or_else(|| {
            invalid_action(
                index,
                format!("Expanded recipe exceeds {ACTION_LIMIT} actions"),
            )
        })?;
        if action.value["op"] == "style" {
            if let Some(key) = &action.duplicate {
                return Err(invalid_action(index, format!("duplicate field {key:?}")));
            }
            doc = super::catalog::check("style", &action.value)
                .and_then(|()| forge.section(&doc, index, &action.value, &mut remaining))
                .and_then(|next| checked(Arc::new(next)))
                .map_err(|message| invalid_action(index, message))?;
            timing_change = Some(index);
            continue;
        }
        if let Some(op @ ("live_forge" | "midi_clip")) = action.value["op"].as_str() {
            if let Some(key) = &action.duplicate {
                return Err(invalid_action(index, format!("duplicate field {key:?}")));
            }
            doc = super::catalog::check(op, &action.value)
                .and_then(|()| match op {
                    "midi_clip" => forge.midi_clip(&doc, index, &action.value),
                    _ => forge.live_track(&doc, index, &action.value),
                })
                .and_then(|next| checked(Arc::new(next)))
                .map_err(|message| invalid_action(index, message))?;
            timing_change = Some(index);
            continue;
        }
        if action.value["op"] == "riser" {
            if let Some(key) = &action.duplicate {
                return Err(invalid_action(index, format!("duplicate field {key:?}")));
            }
            doc = super::catalog::check("riser", &action.value)
                .and_then(|()| edit::riser::prepare(&doc, &action.value))
                .and_then(|rise| forge.rise(index, rise))
                .and_then(|next| checked(Arc::new(next)))
                .map_err(|message| invalid_action(index, message))?;
            timing_change = Some(index);
            continue;
        }
        if action.value["op"] == "wobble" {
            if let Some(key) = &action.duplicate {
                return Err(invalid_action(index, format!("duplicate field {key:?}")));
            }
            doc = super::catalog::check("wobble", &action.value)
                .and_then(|()| forge.instrument(&doc, index, &action.value))
                .and_then(|instrument| {
                    edit::wobble(&doc, &action.value, instrument, &mut remaining)
                })
                .and_then(checked)
                .map_err(|message| invalid_action(index, message))?;
            continue;
        }
        if action.value["op"] == "forge" {
            if let Some(key) = &action.duplicate {
                return Err(invalid_action(index, format!("duplicate field {key:?}")));
            }
            super::catalog::check("forge", &action.value)
                .and_then(|()| forge.edit(&doc, index, &action.value))
                .map_err(|message| invalid_action(index, message))?;
            if let Some(grit) = action.value["macros"]["M3"].as_f64() {
                let owner =
                    edit::track_index(&doc, action.value["track"].as_str().unwrap_or_default())
                        .map_err(|why| invalid_action(index, why))?;
                if let Some(track) =
                    rizzdaw_cli::forge_edit::shaper_grit(&doc.tracks()[owner], grit)
                        .map_err(|why| invalid_action(index, why))?
                {
                    let mut tracks = doc.tracks().to_vec();
                    tracks[owner] = track.into();
                    doc = Arc::new((*doc).clone().with_tracks(tracks));
                }
            }
            continue;
        }
        let forge_lane = action.value["op"] == "automate"
            && action.value["target"]
                .as_str()
                .is_some_and(|key| key.starts_with("forge:"));
        let forge_motion = action.value["op"] == "modulate"
            && action.value["targets"].as_array().is_some_and(|targets| {
                targets.iter().any(|t| {
                    t["param"]
                        .as_str()
                        .is_some_and(|key| key.starts_with("forge:"))
                })
            });
        let mapped_rack = if action.value["op"] == "automate"
            && action.value["target"]
                .as_str()
                .is_some_and(|key| key.starts_with("rack:"))
        {
            let track = action.value["track"]
                .as_str()
                .and_then(|s| edit::track_index(&doc, s).ok());
            track.is_some_and(|i| {
                rizz_engine::forge_node::lanes::Mappings::read(&doc.tracks()[i])
                    .is_ok_and(|m| m.is_some())
            })
        } else {
            false
        };
        if forge_lane || forge_motion || mapped_rack || action.value["op"] == "forge_rack" {
            forge
                .require_owner(&doc, index, &action.value)
                .map_err(|e| invalid_action(index, e))?;
        }
        if forge_lane
            && let Some(suffix) = action.value["target"]
                .as_str()
                .and_then(|key| key.strip_prefix("forge:"))
                .filter(|key| key.starts_with("matrix."))
        {
            if let Some(key) = &action.duplicate {
                return Err(invalid_action(index, format!("duplicate field {key:?}")));
            }
            doc = super::catalog::check("automate", &action.value)
                .and_then(|()| forge.depth(&doc, &action.value, suffix))
                .and_then(checked)
                .map_err(|message| invalid_action(index, message))?;
            continue;
        }
        if action.value["op"] == "clip" {
            if let Some(key) = &action.duplicate {
                return Err(invalid_action(index, format!("duplicate field {key:?}")));
            }
            if let Some(next) = super::catalog::check("clip", &action.value)
                .and_then(|()| forge.arrange_direct(&doc, index, &action.value))
                .map_err(|why| invalid_action(index, why))?
            {
                doc = checked(next).map_err(|why| invalid_action(index, why))?;
                if action.value.get("start_ticks").is_some() {
                    timing_change = Some(index);
                }
                continue;
            }
        }
        match action.value["op"].as_str() {
            Some("tempo") => tempo_change = Some(index),
            Some("clip" | "trim" | "crossfade" | "uncrossfade" | "modulate") if !forge_motion => {
                forge.protect_backing(&doc, index, &action.value)?
            }
            _ => {}
        }
        doc = step(&doc, action, &mut audio, &mut extensions)
            .map_err(|message| invalid_action(index, message))?;
        // MIDI edits already validate the whole arrangement. Later moves,
        // trims and tempo changes can change overlapping voice reservations.
        match action.value["op"].as_str() {
            Some("compose" | "notes" | "tone") => timing_change = None,
            Some("tempo" | "trim") => timing_change = Some(index),
            Some("crossfade") if action.value.get("length_ticks").is_some() => {
                timing_change = Some(index)
            }
            Some("clip")
                if action.value.get("start_ticks").is_some()
                    || action.value.get("source_offset_frames").is_some()
                    || action.value.get("length_ticks").is_some() =>
            {
                timing_change = Some(index)
            }
            _ => {}
        }
    }
    if let Some(index) = timing_change {
        crate::studio::validate_budget(&doc).map_err(|message| invalid_action(index, message))?;
    }
    let mut prints = None;
    if let Some(index) = tempo_change {
        forge.retime(&mut doc, index)?;
    }
    if forge.changed() {
        forge.preflight(&mut doc, audio.remaining())?;
        if let Some(path) = output {
            let target = destination(source, path)?;
            if target.try_exists().map_err(Failure::io)? {
                return Err(Failure::new(
                    "output_exists",
                    "choose an unused output path",
                    EXIT_IO_ERROR,
                ));
            }
            let (rendered, bundle) = forge.render(&doc, &parent(source)?)?;
            doc = Arc::new(rendered);
            prints = Some(bundle);
        }
    }
    // The actions may have changed the tempo, recipe or source offset.
    // Resolve against the resulting document, not the original load.
    let mut fallback_range = rizz_engine::freeze::fallback_range_warning(&doc);
    let warnings: Vec<_> = loaded
        .warnings
        .iter()
        .filter(|w| !matches!(w, LoadWarning::Validation(_)))
        .map(crate::project::describe_load_warning)
        .chain(
            validate(&doc)
                .iter()
                .filter(move |issue| !fallback_range(issue))
                .map(ToString::to_string),
        )
        .collect();
    let changed = forge.changed()
        || doc != original
        || extensions.extensions.get(rack::STUDIO)
            != loaded.extensions.extensions.get(rack::STUDIO);
    let mut result = json!({
        "dry_run":output.is_none(), "source_revision":revision,
        "actions":recipe.actions.len(), "changed":changed,
        "warnings":warnings
    });
    result["state"] = state(&doc, &extensions)?;
    forge.project(&doc, &mut result["state"])?;
    if let Some(path) = output {
        let codec: &dyn rizz_persist::ParamCodec = match &prints {
            Some(bundle) => bundle,
            None => &BuiltinParamCodec,
        };
        let new_revision = publish(Some((source, &revision)), path, &doc, &extensions, codec)?;
        if let Some(bundle) = prints.as_mut() {
            bundle.published = true;
        }
        result["revision"] = json!(new_revision);
        result["output"] = json!(path.to_string_lossy());
    }
    Ok(result)
}

fn parent(path: &Path) -> Result<PathBuf> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    dir.canonicalize().map_err(Failure::io)
}

fn destination(source: &Path, output: &Path) -> Result<PathBuf> {
    let dir = parent(source)?;
    if parent(output)? != dir {
        return Err(Failure::new(
            "invalid_output",
            "use the same directory to preserve relative media paths",
            EXIT_USAGE,
        ));
    }
    let name = output
        .file_name()
        .ok_or_else(|| invalid("missing file name"))?;
    let lower = name.to_string_lossy().to_ascii_lowercase();
    if !lower.ends_with(".rizz") && !lower.ends_with(".rizz.json") {
        return Err(Failure::new(
            "invalid_output",
            "expected new .rizz or .rizz.json",
            EXIT_USAGE,
        ));
    }
    Ok(dir.join(name))
}

/// An agent starts with an empty document rather than a rendered starter or
/// seed project. The returned revision can immediately guard the first apply.
pub(super) fn blank(output: &Path) -> Result<Value> {
    let target = destination(output, output)?;
    let file = target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| Failure::new("invalid_output", "use a UTF-8 project name", EXIT_USAGE))?;
    let suffix = if file.to_ascii_lowercase().ends_with(".rizz.json") {
        10
    } else {
        5
    };
    let title = file[..file.len() - suffix].trim();
    if title.is_empty() || title.chars().any(char::is_control) {
        return Err(Failure::new(
            "invalid_output",
            "give the project a name before .rizz",
            EXIT_USAGE,
        ));
    }
    let stamp = rizz_persist::autosave::format_utc_compact(std::time::SystemTime::now());
    let date = format!(
        "{}-{}-{}T{}:{}:{}.{}Z",
        &stamp[..4],
        &stamp[4..6],
        &stamp[6..8],
        &stamp[9..11],
        &stamp[11..13],
        &stamp[13..15],
        &stamp[15..18]
    );
    let doc = Document::new(rizz_core::ProjectMeta::new(
        ProjectId::new(),
        title,
        date,
        env!("CARGO_PKG_VERSION"),
    ));
    let extensions = Extensions::default();
    let mut response = state(&doc, &extensions)?;
    response["revision"] = json!(publish(
        None,
        &target,
        &doc,
        &extensions,
        &BuiltinParamCodec
    )?);
    Ok(response)
}

fn publish(
    source: Option<(&Path, &str)>,
    output: &Path,
    doc: &Document,
    extensions: &Extensions,
    codec: &dyn rizz_persist::ParamCodec,
) -> Result<String> {
    let target = destination(source.map_or(output, |(path, _)| path), output)?;
    let dir = target
        .parent()
        .ok_or_else(|| invalid("missing output directory"))?;
    let stage = dir.join(format!(".rizz-recipe-{}", ProjectId::new()));
    fs::create_dir(&stage).map_err(Failure::io)?;
    let file = stage.join("snapshot");
    let result = (|| {
        save_atomic(
            &file,
            doc,
            extensions,
            codec,
            &SaveOptions::with_format(FileFormat::from_path(&target)),
        )
        .map_err(Failure::io)?;
        let (new_revision, _) = load(&file)?;
        if let Some((path, revision)) = source
            && blake3::hash(&read_file(path, super::PROJECT_LIMIT)?).to_string() != revision
        {
            return Err(Failure::new(
                "stale_revision",
                "source changed during apply",
                EXIT_INVALID_PROJECT,
            ));
        }
        fs::hard_link(&file, &target).map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => Failure::new(
                "output_exists",
                "choose an unused output path",
                EXIT_IO_ERROR,
            ),
            _ => Failure::io(format!("cannot publish project (hard links required): {e}")),
        })?;
        Ok(new_revision)
    })();
    let _ = fs::remove_file(file);
    let _ = fs::remove_dir(stage);
    result
}
