//! B5 primitives shared by the agent and the desktop recipe transaction.
//! Selectors, v1 preservation, device parameters and v2 bounds have one owner.

use rizz_core::{Document, Rgb, Track, TrackId};
use rizz_engine::mix::{Patch, Role};
use serde_json::Value;

#[path = "device.rs"]
pub mod device;
#[path = "route.rs"]
pub mod route;
#[path = "routing_recipe.rs"]
pub mod routing_recipe;

pub fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value[key]
        .as_str()
        .ok_or_else(|| format!("{key}: expected a string"))
}

fn unique<T>(
    mut matches: impl Iterator<Item = T>,
    kind: &str,
    selector: &str,
) -> Result<T, String> {
    let index = matches
        .next()
        .ok_or_else(|| format!("{kind} {selector:?} not found"))?;
    if matches.next().is_some() {
        return Err(format!(
            "ambiguous {kind} {selector:?}; use a UUID from inspect"
        ));
    }
    Ok(index)
}

// A UUID must resolve by identity, never just by a coincidentally equal name.
// Still include exact names in the ambiguity check, including on older projects.
fn named_index<'a, Id: std::str::FromStr + Eq>(
    items: impl Iterator<Item = (Id, &'a str)>,
    kind: &str,
    selector: &str,
) -> Result<usize, String> {
    if selector.trim().is_empty() {
        return Err(format!("{kind} must be a UUID or name"));
    }
    let id = selector.parse::<Id>().ok();
    let (index, (candidate, _)) = unique(
        items
            .enumerate()
            .filter(|(_, (candidate, name))| Some(candidate) == id.as_ref() || *name == selector),
        kind,
        selector,
    )?;
    if id.is_some_and(|id| candidate != id) {
        return Err(format!("{kind} UUID {selector:?} not found"));
    }
    Ok(index)
}

pub fn track_index(doc: &Document, selector: &str) -> Result<usize, String> {
    named_index(
        doc.tracks().iter().map(|t| (t.id(), t.name())),
        "track",
        selector,
    )
}

pub fn clip_index(track: &Track, selector: &str) -> Result<usize, String> {
    named_index(
        track.clips().iter().map(|c| (c.id(), c.name())),
        "clip",
        selector,
    )
}

pub fn name(value: &str) -> Result<&str, String> {
    if value.trim().is_empty() || value.chars().count() > 128 || value.chars().any(char::is_control)
    {
        return Err("name: expected 1–128 characters without control codes or blank names".into());
    }
    Ok(value)
}

pub fn track_name<'a>(
    doc: &Document,
    value: &'a str,
    current: Option<TrackId>,
) -> Result<&'a str, String> {
    let value = name(value)?;
    if doc
        .tracks()
        .iter()
        .any(|t| t.name() == value && Some(t.id()) != current)
        || value.parse::<TrackId>().is_ok()
    {
        return Err("name: choose a unique name distinct from a UUID".into());
    }
    Ok(value)
}

pub fn bus(doc: &Document, a: &Value) -> Result<Document, String> {
    let role = match text(a, "role")? {
        "group" => Role::Group,
        "room" => Role::Room,
        "echo" => Role::Echo,
        _ => return Err("expected group, room or echo".into()),
    };
    let track = Track::new(
        TrackId::new(),
        track_name(doc, text(a, "name")?, None)?,
        Rgb::new(97, 183, 205),
    );
    let patch = Patch {
        role,
        ..Patch::default()
    };
    Ok(doc.clone().with_track(patch.apply(&track)?.into()))
}

fn legacy_route(doc: &Document, a: &Value, p: &mut Patch) -> Result<(), String> {
    for (key, field) in [
        ("output", &mut p.output),
        ("send", &mut p.send),
        ("duck_from", &mut p.duck_from),
    ] {
        if let Some(v) = a.get(key) {
            *field = if v.is_null() {
                None
            } else {
                Some(doc.tracks()[track_index(doc, text(a, key)?)?].id())
            };
        }
    }
    if let Some(n) = a["send_db"].as_f64() {
        p.send_db = n as f32;
    }
    if let Some(n) = a["duck_db"].as_f64() {
        p.duck_db = n as f32;
    }
    Ok(())
}
