//! Test-only guard for an unrelated save of a synth fixture (CR-draft-T-295).
//! Bind raw tokens before deserializing the project. No catalog here: v2 is
//! opaque. A score with an opaque source is one indivisible, keyed record.
use super::k4;
use rizz_score_wire::{Invalid, KEY, MAX_BYTES, elements, entries, field};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub const LIVE: &str = "org.rizzdaw.pattern";
pub const FROZEN: &str = "org.rizzdaw.freeze";

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Live,
    Frozen,
    Score(Uuid),
}

type Tokens<'a> = BTreeMap<(Uuid, Uuid, Uuid, Kind), &'a str>;

fn required<'a>(object: &'a str, name: &str) -> Result<&'a str, Invalid> {
    field(object, name)?.ok_or(Invalid)
}

fn id(object: &str, name: &str) -> Result<Uuid, Invalid> {
    serde_json::from_str(required(object, name)?).map_err(|_| Invalid)
}

fn opaque(raw: &str) -> Result<bool, Invalid> {
    if required(raw, "version")? == "1" {
        // Leave v1 bodies to the existing reader. Do not impose K4 budgets.
        if let Some(midi) = field(raw, "midi")?
            && required(midi, "version")? != "1"
        {
            return Err(Invalid);
        }
        return Ok(false);
    }
    let status = k4::outer(raw.as_bytes(), |_| Ok(k4::Tone::Unknown))?;
    Ok(matches!(status, k4::Status::Opaque(_)))
}

// CR-002 flattens ClipV1.extra on disk. Exclude only the DTO's modeled
// members. The full encoded key (including escapes) belongs to the budget.
fn flattened(clip: &str) -> Result<(), Invalid> {
    let mut remaining = MAX_BYTES - 2; // braces
    let mut comma = 0;
    k4::raw::members(clip, |name, member, value| {
        if matches!(
            name.as_str(),
            "id" | "media"
                | "name"
                | "color"
                | "start_ticks"
                | "length_ticks"
                | "source_offset_frames"
                | "gain_db"
                | "fade_in_ticks"
                | "fade_out_ticks"
                | "fade_shape"
        ) {
            return Ok(());
        }
        remaining = remaining.checked_sub(comma + member.len()).ok_or(Invalid)?;
        comma = 1;
        k4::raw::layout(value, 31)?; // extra fields object is level one
        Ok(())
    })
}

// In-memory and nested passthrough already have their own braces. Their
// padding counts too; no parse and reserialization before this check.
pub fn passthrough(text: &str) -> Result<(), Invalid> {
    if text.len() > MAX_BYTES {
        return Err(Invalid);
    }
    k4::raw::layout(text, 32)?;
    Ok(())
}

fn score_owner(score: &str) -> Result<Option<Kind>, Invalid> {
    let device = id(score, "device")?;
    let _: rizz_core::document::Blake3Hex =
        serde_json::from_str(required(score, "renderKey")?).map_err(|_| Invalid)?;
    if required(score, "version")? != "1" {
        return Err(Invalid);
    }
    let mut sources = BTreeSet::new();
    let mut retain = false;
    let clips = entries(score)?;
    for entry in &clips {
        let fields = required(entry, "passthrough")?;
        if !sources.insert(id(entry, "id")?)
            || field(fields, KEY)?.is_some()
            || field(fields, FROZEN)?.is_some()
        {
            return Err(Invalid);
        }
        // Keep checking later entries even after the first opaque source.
        if opaque(required(fields, LIVE)?)? {
            passthrough(fields)?;
            retain = true;
        }
    }
    if !retain {
        return Ok(None);
    }
    // A single Forge score can contain both legacy and expressive sources.
    // Charge the wire notes before any trimming. Future bodies are opaque:
    // never assume that a key named "midi" there has today's meaning.
    let mut remaining = 4096_usize;
    for entry in clips {
        let recipe = required(required(entry, "passthrough")?, LIVE)?;
        if matches!(required(recipe, "version")?, "1" | "2") {
            let notes = required(required(recipe, "midi")?, "notes")?;
            elements(notes, |_| {
                remaining = remaining.checked_sub(1).ok_or(Invalid)?;
                Ok(())
            })?;
        }
    }
    Ok(Some(Kind::Score(device)))
}

pub fn tokens(text: &str) -> Result<Tokens<'_>, Invalid> {
    // Determine the envelope bound without allocating. Enforce it only
    // when dispatch actually finds a K4 owner, never on v1-only data.
    let project_layout = k4::raw::layout(text, 64);
    let project = required(text, "project")?;
    let project_id = id(project, "id")?;
    let mut tracks = BTreeSet::new();
    let mut clips = BTreeSet::new();
    let mut found = Tokens::new();
    elements(required(project, "tracks")?, |track| {
        let track_id = id(track, "id")?;
        if !tracks.insert(track_id) {
            return Err(Invalid);
        }
        elements(required(track, "clips")?, |clip| {
            let clip_id = id(clip, "id")?;
            if !clips.insert(clip_id) {
                return Err(Invalid);
            }
            let (kind, raw) = match (field(clip, LIVE)?, field(clip, FROZEN)?, field(clip, KEY)?) {
                (None, None, None) => return Ok(()),
                (Some(raw), None, None) => (opaque(raw)?.then_some(Kind::Live), raw),
                (None, Some(raw), None) => (opaque(raw)?.then_some(Kind::Frozen), raw),
                (None, None, Some(raw)) => (score_owner(raw)?, raw),
                _ => return Err(Invalid),
            };
            if let Some(kind) = kind {
                project_layout?;
                if matches!(kind, Kind::Live | Kind::Frozen) {
                    flattened(clip)?;
                }
                found.insert((project_id, track_id, clip_id, kind), raw);
            }
            Ok(())
        })
    })?;
    Ok(found)
}

// Restore only semantically untouched data and verify the actual output.
// Never use byte offsets from the source or match repeated values by text.
pub fn restore(source: &str, candidate: &str) -> Result<String, Invalid> {
    let originals = tokens(source)?;
    let current = tokens(candidate)?;
    if !originals.keys().eq(current.keys()) {
        return Err(Invalid);
    }
    let mut spans = Vec::new();
    for (owner, span) in current {
        let raw = originals[&owner];
        let value = |s: &str| serde_json::from_str::<serde_json::Value>(s).map_err(|_| Invalid);
        if value(raw)? != value(span)? {
            return Err(Invalid);
        }
        let start = span.as_ptr().addr() - candidate.as_ptr().addr();
        spans.push((start, span.len(), raw));
    }
    spans.sort_unstable_by_key(|&(start, _, _)| start);
    let mut result = String::with_capacity(candidate.len());
    let mut cursor = 0;
    for (start, len, raw) in spans {
        result.push_str(candidate.get(cursor..start).ok_or(Invalid)?);
        result.push_str(raw);
        cursor = start + len;
    }
    result.push_str(&candidate[cursor..]);
    if tokens(&result)? != originals {
        return Err(Invalid);
    }
    Ok(result)
}
