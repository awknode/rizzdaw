//! One phrase, one validated patch. Build the portable action from the same
//! points and route IDs as the native edit, never from interpolated names.
use rizz_core::{Document, PPQ, Track, TrackId};
use rizz_engine::mix::{Patch, Point, Role, validate_graph};
use serde_json::{Value, json};

pub(super) struct Plan {
    pub patch: Patch,
    pub summary: String,
    pub recipe: String,
}

pub(super) fn suggestions(doc: &Document, selected: TrackId) -> Vec<String> {
    let others = doc.tracks().iter().filter(|t| t.id() != selected);
    let drums = others
        .clone()
        .find(|t| t.name().eq_ignore_ascii_case("Drums"))
        .or_else(|| others.clone().next());
    let bus = others
        .clone()
        .find(|t| Patch::read(t).is_ok_and(|p| p.role != Role::Track));
    let mut chips = vec![
        "Fade in".into(),
        "Move left to right".into(),
        "Open filter".into(),
        "Quieter".into(),
    ];
    for (prefix, target) in [("Make space for", drums), ("Send to", bus)] {
        if let Some(t) = target.filter(|t| t.name().chars().count() <= 24) {
            chips.push(format!("{prefix} {}", t.name()));
        }
    }
    chips
}

fn selector(doc: &Document, track: &Track) -> Result<String, String> {
    let id = track.id().to_string();
    if doc
        .tracks()
        .iter()
        .any(|t| t.id() != track.id() && t.name() == id)
    {
        return Err(
            "Another track is named after this track ID. Rename it in Mix Map first.".into(),
        );
    }
    Ok(id)
}

fn target<'a>(doc: &'a Document, selected: TrackId, name: &str) -> Result<&'a Track, String> {
    let mut matches = doc
        .tracks()
        .iter()
        .filter(|t| t.name().trim().eq_ignore_ascii_case(name));
    let t = matches
        .next()
        .ok_or("Use the full name of an existing track or bus. Add buses in Mix Map.")?;
    if matches.next().is_some() {
        return Err("More than one track has that name. Rename one in Mix Map first.".into());
    }
    if t.id() == selected {
        return Err("Choose a different track for this connection.".into());
    }
    Ok(t)
}

fn curve(
    lane: &str,
    points: &mut Vec<Point>,
    start: f32,
    end: Option<f32>,
) -> Result<Value, String> {
    if !points.is_empty() {
        return Err(format!(
            "This track already has {lane} automation. Edit it in Mix Map to keep your work."
        ));
    }
    points.push(Point {
        tick: 0,
        value: start,
    });
    if let Some(value) = end {
        points.push(Point {
            tick: 4 * PPQ,
            value,
        });
    }
    Ok(json!({"op":"automate", "lane":lane, "points":points}))
}

pub(super) fn preview(doc: &Document, selected: TrackId, request: &str) -> Result<Plan, String> {
    let index = doc
        .tracks()
        .iter()
        .position(|t| t.id() == selected)
        .ok_or("Select a track first.")?;
    let track = &doc.tracks()[index];
    let mut patch = Patch::read(track)?;
    let phrase = request.trim().to_ascii_lowercase();
    let (summary, mut action) = match phrase.as_str() {
        "fade in" => (
            "Fade up over bar 1, starting 60 dB below the current fader level and ending at it."
                .into(),
            curve("volume", &mut patch.volume, -60., Some(0.))?,
        ),
        "move left to right" => (
            "Sweep the pan offset from 75% left to 75% right over bar 1, then hold.".into(),
            curve("pan", &mut patch.pan, -0.75, Some(0.75))?,
        ),
        "open filter" => (
            "Open a low-pass filter from 300 Hz to 16 kHz over bar 1, then hold.".into(),
            curve("cutoff", &mut patch.cutoff, 300., Some(16000.))?,
        ),
        "quieter" => (
            "Add a steady −3 dB volume offset for the whole song. The fader stays put.".into(),
            curve("volume", &mut patch.volume, -3., None)?,
        ),
        _ if let Some(name) = phrase.strip_prefix("make space for ") => {
            let source = target(doc, selected, name.trim())?;
            if patch.duck_from.is_some() {
                return Err("This track already ducks. Edit its source in Mix Map.".into());
            }
            patch.duck_from = Some(source.id());
            patch.duck_db = 6.;
            (
                format!(
                    "Dip this track by up to 6 dB when “{}” plays.",
                    source.name()
                ),
                json!({"op":"route", "duck_from":selector(doc, source)?, "duck_db":patch.duck_db}),
            )
        }
        _ if let Some(name) = phrase.strip_prefix("send to ") => {
            let bus = target(doc, selected, name.trim())?;
            if Patch::read(bus)?.role == Role::Track {
                return Err("Send to a group, echo or room bus. Add one in Mix Map.".into());
            }
            if patch.send.is_some() {
                return Err("This track already has a send. Edit it in Mix Map.".into());
            }
            patch.send = Some(bus.id());
            patch.send_db = -12.;
            (
                format!(
                    "Send a post-fader copy to “{}” at −12 dB. Keep the main output.",
                    bus.name()
                ),
                json!({"op":"route", "send":selector(doc, bus)?, "send_db":patch.send_db}),
            )
        }
        _ => {
            return Err("Choose one of the phrases above, or use a full track or bus name.".into());
        }
    };
    // Catch cycles and invalid destinations before offering Copy or Apply.
    let mut tracks = doc.tracks().to_vec();
    tracks[index] = patch.apply(track)?.into();
    validate_graph(&doc.clone().with_tracks(tracks))?;
    action["track"] = selector(doc, track)?.into();
    let recipe = json!({"version":1, "actions":[action]}).to_string();
    Ok(Plan {
        patch,
        summary,
        recipe,
    })
}
