//! Expand one factory setup on a private snapshot. The desktop and CLI both
//! commit only the final validated document, never an intermediate bus.
use super::{bus, device, route, text, track_index};
use rizz_core::{Document, TrackId};
use rizz_engine::mix::{
    recipes::{ALL, MAX_TRACKS, Recipe, Wiring},
    v2::{Patch, Role, Tap},
};
use serde_json::{Value, json};
use std::collections::HashSet;

fn definition(name: &str) -> Result<&'static Recipe, String> {
    ALL.iter()
        .find(|r| r.name == name)
        .ok_or_else(|| format!("Unknown routing recipe {name:?}"))
}

fn selectors(action: &Value) -> Result<&[Value], String> {
    let tracks = action["tracks"]
        .as_array()
        .ok_or("tracks: expected an array")?;
    if !(1..=MAX_TRACKS).contains(&tracks.len()) {
        return Err(format!("Choose 1–{MAX_TRACKS} tracks"));
    }
    Ok(tracks)
}

/// Count expanded edits against the existing bound, including bus creation.
pub fn cost(action: &Value) -> Result<usize, String> {
    let r = definition(text(action, "name")?)?;
    let count = selectors(action)?.len();
    Ok(match r.wiring {
        Wiring::Duck { ghost, .. } => count - 1 + usize::from(ghost),
        _ => count + 1 + r.inserts.len(),
    }
    .max(1))
}

pub fn from_action(doc: &Document, action: &Value) -> Result<Document, String> {
    let ids = selectors(action)?
        .iter()
        .map(|s| {
            let selector = s.as_str().ok_or("tracks: use track names or UUIDs")?;
            Ok(doc.tracks()[track_index(doc, selector)?].id())
        })
        .collect::<Result<Vec<_>, String>>()?;
    apply(doc, text(action, "name")?, &ids)
}

fn destination(doc: &Document, recipe: &Recipe) -> Result<(Document, TrackId), String> {
    let names: HashSet<_> = doc.tracks().iter().map(|t| t.name()).collect();
    let mut name = recipe.label.to_owned();
    let mut n = 1;
    while names.contains(name.as_str()) {
        n += 1;
        name = format!("{} {n}", recipe.label);
    }
    let mut out = match recipe.wiring {
        Wiring::Group => bus(doc, &json!({"name":name,"role":"group"}))?,
        Wiring::Return { reverb, .. } => route::add_return(
            doc,
            &json!({"name":name,"effect":if reverb {"reverb"} else {"none"}}),
        )?,
        Wiring::Duck { .. } => return Err("Duck recipes do not create a bus".into()),
    };
    let id = out.tracks().last().ok_or("Missing new bus")?.id();
    for (kind, settings) in recipe.inserts {
        let mut params = json!({});
        for &(key, value) in *settings {
            params[key] = json!(value);
        }
        out = device::edit(
            &out,
            &json!({"track":id,"type":kind.type_str(),"params":params}),
            "insert",
        )?;
    }
    Ok((out, id))
}

fn tap_name(tap: Tap) -> &'static str {
    match tap {
        Tap::PreFader => "pre",
        Tap::PostFader => "post",
    }
}

/// Duck recipes take a dedicated trigger first. A ghost uses the supplied
/// kick's real arrangement and pre-fader signal, even when already muted.
pub fn apply(doc: &Document, name: &str, ids: &[TrackId]) -> Result<Document, String> {
    let recipe = definition(name)?;
    if !(1..=MAX_TRACKS).contains(&ids.len())
        || ids.iter().collect::<HashSet<_>>().len() != ids.len()
    {
        return Err(format!("Choose 1–{MAX_TRACKS} distinct tracks"));
    }
    let (out, destination) = match recipe.wiring {
        Wiring::Duck { .. } => {
            if ids.len() < 2 {
                return Err("Choose a kick first, then at least one track to duck".into());
            }
            (doc.clone(), ids[0])
        }
        _ => destination(doc, recipe)?,
    };
    let mut tracks = out.tracks().to_vec();
    for (i, id) in ids.iter().enumerate() {
        let entry = tracks
            .iter_mut()
            .find(|t| t.id() == *id)
            .ok_or("A selected track no longer exists")?;
        let t = entry.as_ref();
        let p = Patch::read(t)?;
        if p.role != Role::Track {
            return Err(format!("{}: choose a source track, not a bus", t.name()));
        }
        let action = match recipe.wiring {
            Wiring::Group => {
                if p.output.is_some() {
                    return Err(format!("{}: already routed to a group", t.name()));
                }
                json!({"output":destination})
            }
            Wiring::Return { tap, db, .. } => {
                let mut sends: Vec<_> = p
                    .sends
                    .iter()
                    .map(|s| json!({"to":s.target,"db":s.db,"tap":tap_name(s.tap)}))
                    .collect();
                sends.push(json!({"to":destination,"db":db,"tap":tap_name(tap)}));
                json!({"sends": sends})
            }
            Wiring::Duck { ghost, .. } if i == 0 => {
                if t.clips().is_empty() {
                    return Err("Choose a kick with an arranged part".into());
                }
                if ghost {
                    if p.sends.iter().any(|s| s.tap == Tap::PreFader) {
                        return Err("Remove pre-fader sends from the ghost kick first".into());
                    }
                    *entry = t.clone().with_mute(true).into();
                } else if t.mute() {
                    return Err("Unmute the kick or choose Ghost kick pump".into());
                }
                continue;
            }
            Wiring::Duck { ghost, db } => {
                if p.duck_from.is_some() {
                    return Err(format!("{}: already has a duck source", t.name()));
                }
                json!({"duck":{"from":destination,"db":db,"attack_ms":1,"release_ms":40,"tap":if ghost {"pre"} else {"post"}}})
            }
        };
        *entry = route::patch(&out, t, &action)?.into();
    }
    let result = out.with_tracks(tracks);
    if rizz_core::validate::has_errors(&rizz_core::validate(&result)) {
        return Err("Invalid recipe result. Check the source project.".into());
    }
    rizz_engine::mix::validate_graph(&result)?;
    Ok(result)
}
