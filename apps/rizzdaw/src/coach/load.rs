//! Recognize one exported Idea. Only the locally rebuilt plan reaches Apply.
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use rizz_core::{Document, TrackId};
use serde::Deserialize;
use serde_json::Value;

use super::plan::{Proposals, preview};

const LIMIT: u64 = 4096;
const UNSUPPORTED: &str =
    "Choose a version 1 JSON recipe with one variation from Ideas → Save recipe.";

pub(super) fn load(
    path: &Path,
    doc: &Document,
    selected: TrackId,
) -> Result<(String, Proposals), String> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        || !fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
    {
        return Err("Choose a regular .json recipe file.".into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("Could not read recipe · {e}"))?;
    if bytes.len() as u64 > LIMIT {
        return Err("Ideas recipes must be 4 KiB or smaller.".into());
    }
    recognize(&bytes, doc, selected)
}

// Deserialize directly from bytes so duplicate fields (including point
// coordinates) cannot silently overwrite one another in a JSON Value.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    version: u8,
    actions: [Action; 1],
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Action {
    Automate {
        track: String,
        lane: String,
        points: Vec<Point>,
    },
    Route {
        track: String,
        send: Option<String>,
        send_db: Option<f64>,
        duck_from: Option<String>,
        duck_db: Option<f64>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    tick: i64,
    value: f64,
}

fn recognize(
    bytes: &[u8],
    doc: &Document,
    selected: TrackId,
) -> Result<(String, Proposals), String> {
    let Recipe {
        version: 1,
        actions: [action],
    } = serde_json::from_slice(bytes).map_err(|_| UNSUPPORTED)?
    else {
        return Err(UNSUPPORTED.into());
    };
    let track = match &action {
        Action::Automate { track, .. } | Action::Route { track, .. } => track,
    };
    if track != &selected.to_string() {
        return Err("Select the track this recipe was saved for, then reopen Ideas.".into());
    }
    let request = match action {
        Action::Automate { lane, points, .. } => match (lane.as_str(), points.as_slice()) {
            ("volume", [Point { tick: 0, .. }]) => "Quieter",
            ("volume", [_, _]) => "Fade in",
            ("pan", [start, end]) if start.value < end.value => "Move left to right",
            ("pan", [_, _]) => "Move right to left",
            ("cutoff", [start, end]) if start.value < end.value => "Open filter",
            ("cutoff", [_, _]) => "Close filter",
            _ => return Err(UNSUPPORTED.into()),
        }
        .to_owned(),
        Action::Route {
            send,
            send_db,
            duck_from,
            duck_db,
            ..
        } => {
            let (prefix, target) = match (send, send_db, duck_from, duck_db) {
                (Some(id), Some(_), None, None) => ("Send to", id),
                (None, None, Some(id), Some(_)) => ("Make space for", id),
                _ => return Err(UNSUPPORTED.into()),
            };
            let destination = doc
                .tracks()
                .iter()
                .find(|t| t.id().to_string() == target)
                .ok_or("The recipe's other track or bus is missing from this song.")?;
            format!("{prefix} {}", destination.name())
        }
    };
    // The phrase only narrows the search. Compare the entire JSON tree with
    // the export, including object shapes, optional fields and both UUIDs.
    let mut plans = preview(doc, selected, &request)?;
    let input: Value = serde_json::from_slice(bytes).map_err(|_| UNSUPPORTED)?;
    plans.active = plans
        .choices
        .iter()
        .position(|p| {
            serde_json::from_str::<Value>(&p.recipe).is_ok_and(|candidate| candidate == input)
        })
        .ok_or(UNSUPPORTED)?;
    Ok((request, plans))
}
