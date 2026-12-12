//! One phrase, three alternatives. Build the portable action from the same
//! points and route IDs as the native edit, never from interpolated names.
use rizz_core::{Document, Track, TrackId, time::TICKS_PER_BAR};
use rizz_engine::mix::{Patch, Point, Role, validate_graph};
use serde_json::{Value, json};

pub(super) struct Proposals {
    pub choices: [Plan; 3],
    pub active: usize,
}

impl Proposals {
    pub fn current(&self) -> &Plan {
        &self.choices[self.active]
    }
}

#[derive(Clone, Copy)]
pub(super) enum Shape {
    Fade,
    Pan,
    Filter,
    Quieter,
    Duck,
    Send,
}

pub(super) struct Plan {
    pub patch: Patch,
    pub shape: Shape,
    pub label: String,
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
        "Move right to left".into(),
        "Close filter".into(),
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
    end: Option<(i64, f32)>,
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
    if let Some((bars, value)) = end {
        points.push(Point {
            tick: bars * TICKS_PER_BAR,
            value,
        });
    }
    Ok(json!({"op":"automate", "lane":lane, "points":points}))
}

pub(super) fn preview(
    doc: &Document,
    selected: TrackId,
    request: &str,
) -> Result<Proposals, String> {
    let index = doc
        .tracks()
        .iter()
        .position(|t| t.id() == selected)
        .ok_or("Select a track first.")?;
    let track = &doc.tracks()[index];
    let patch = Patch::read(track)?;
    let phrase = request.trim().to_ascii_lowercase();
    let track_id = selector(doc, track)?;
    let build = |choice| variation(doc, selected, &track_id, patch.clone(), &phrase, choice);
    let choices = [build(0)?, build(1)?, build(2)?];
    // Only timing or level varies. Validate every patch locally, but walk
    // the identical routing graph just once, before offering Save or Apply.
    let mut tracks = doc.tracks().to_vec();
    tracks[index] = choices[0].patch.apply(track)?.into();
    validate_graph(&doc.clone().with_tracks(tracks))?;
    let active = match choices[0].shape {
        Shape::Fade | Shape::Pan | Shape::Filter => 0,
        Shape::Quieter | Shape::Duck | Shape::Send => 1,
    };
    Ok(Proposals { choices, active })
}

fn variation(
    doc: &Document,
    selected: TrackId,
    track_id: &str,
    mut patch: Patch,
    phrase: &str,
    choice: usize,
) -> Result<Plan, String> {
    let bars = [1, 2, 4][choice];
    let span = if bars == 1 {
        "bar 1".into()
    } else {
        format!("bars 1–{bars}")
    };
    let (shape, summary, mut action) = match phrase {
        "fade in" => (
            Shape::Fade,
            format!("Fade up over {span}, from −60 dB to the current fader level."),
            curve("volume", &mut patch.volume, -60., Some((bars, 0.)))?,
        ),
        "move left to right" | "move right to left" => {
            let (start, direction) = if phrase == "move left to right" {
                (-0.75, "75% left to 75% right")
            } else {
                (0.75, "75% right to 75% left")
            };
            (
                Shape::Pan,
                format!("Sweep the pan offset from {direction} over {span}, then hold."),
                curve("pan", &mut patch.pan, start, Some((bars, -start)))?,
            )
        }
        "open filter" | "close filter" => {
            let (start, end, direction) = if phrase == "open filter" {
                (300., 16000., "Open a low-pass filter from 300 Hz to 16 kHz")
            } else {
                (
                    16000.,
                    300.,
                    "Close a low-pass filter from 16 kHz to 300 Hz",
                )
            };
            (
                Shape::Filter,
                format!("{direction} over {span}, then hold."),
                curve("cutoff", &mut patch.cutoff, start, Some((bars, end)))?,
            )
        }
        "quieter" => {
            let db = [1., 3., 6.][choice];
            (
                Shape::Quieter,
                format!(
                    "Add a steady −{db} dB volume offset for the whole song. The fader stays put."
                ),
                curve("volume", &mut patch.volume, -db, None)?,
            )
        }
        _ if let Some(name) = phrase.strip_prefix("make space for ") => {
            let source = target(doc, selected, name.trim())?;
            if patch.duck_from.is_some() {
                return Err("This track already ducks. Edit its source in Mix Map.".into());
            }
            patch.duck_from = Some(source.id());
            patch.duck_db = [3., 6., 12.][choice];
            (
                Shape::Duck,
                format!(
                    "Dip this track by up to {} dB when “{}” plays.",
                    patch.duck_db,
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
            patch.send_db = [-18., -12., -6.][choice];
            (
                Shape::Send,
                format!(
                    "Send a post-fader copy to “{}” at −{} dB. Keep the main output.",
                    bus.name(),
                    -patch.send_db
                ),
                json!({"op":"route", "send":selector(doc, bus)?, "send_db":patch.send_db}),
            )
        }
        _ => {
            return Err("Choose one of the phrases above, or use a full track or bus name.".into());
        }
    };
    patch.validate()?;
    let label = match shape {
        Shape::Fade | Shape::Pan | Shape::Filter if bars == 1 => "1 bar".into(),
        Shape::Fade | Shape::Pan | Shape::Filter => format!("{bars} bars"),
        Shape::Quieter => format!("−{} dB", -patch.volume[0].value),
        Shape::Duck => format!("{} dB dip", patch.duck_db),
        Shape::Send => format!("−{} dB", -patch.send_db),
    };
    action["track"] = track_id.into();
    let recipe = json!({"version":1, "actions":[action]}).to_string();
    Ok(Plan {
        patch,
        shape,
        label,
        summary,
        recipe,
    })
}
