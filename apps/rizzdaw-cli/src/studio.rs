//! Headless edits of the same live synth recipes used by the piano roll.

use std::sync::Arc;

use rizz_core::{Clip, Document, MediaRef, Passthrough, Rgb, Track};
use rizz_engine::{
    CompileIssueKind, DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins,
    RenderPlan,
};
use serde_json::{Value, json};

use crate::agent::{clip_index, track_index};
use rizz_engine::inspire::Tone;

const KEY: &str = "org.rizzdaw.pattern";

mod phrase;

#[cfg(test)]
mod tests;

pub(crate) fn catalog() -> Vec<Value> {
    let presets = Tone::presets().map(Tone::name).collect::<Vec<_>>();
    let tone = json!({"oneOf":[{"enum":presets},{"type":"object","required":["preset","patch"],"additionalProperties":false,"properties":{"preset":{"enum":&presets[3..]},"patch":{"type":"object","description":"Inspire parameter overrides; see docs/inspire-synth.md"}}}]});
    let track = json!({"type":"string","description":"Track UUID or exact unique name"});
    let clip = json!({"type":"string","description":"Clip UUID or exact unique name; optional on a single-clip track"});
    vec![
        phrase::catalog(&track, &clip),
        json!({
            "op":"compose",
            "description":"Replace a live synth clip's full pattern using the piano roll generator. Keeps timeline trims and backing WAV.",
            "required":["track","spec"],
            "fields":{"track":track,"clip":clip,"spec":{
                "type":"object","additionalProperties":false,"required":["style"],
                "properties":{
                    "style":{"enum":["chords","arp","bass","wobble_bass","riddim","808","reese","pluck","hook","pad"]},
                    "root":{"type":"integer","minimum":24,"maximum":84,"default":60},
                    "section":{"enum":["intro","build","drop","break","outro"]},
                    "seed":{"type":"integer","minimum":0,"default":0},
                    "scale":{"enum":["major","minor","natural-minor","harmonic-minor","melodic-minor","dorian","phrygian","lydian","mixolydian","locrian","major-pentatonic","minor-pentatonic","blues","whole-tone","chromatic","phrygian-dominant","hungarian-minor"],"default":"major"},
                    "bars":{"type":"integer","minimum":1,"maximum":rizz_engine::music::MAX_PATTERN_BARS,"description":"Defaults to and must match the existing pattern"},
                    "swing":{"type":"integer","minimum":0,"maximum":60,"default":0,"description":"Offbeat delay as a percentage of an eighth note"},
                    "tone":tone,
                    "progression":{"type":"array","minItems":1,"default":[1,5,6,4],"description":"Repeating scale degrees, one per bar",
                        "items":{"type":"integer","minimum":1,"maximum":7}}
                }
            }},
            "example":{"op":"compose","track":"Lead","spec":{"style":"arp","scale":"minor","root":60,"swing":15}}
        }),
        json!({
            "op":"tone",
            "description":"Change one live MIDI clip's synth sound. Preserves notes and timing. Unlink a shared track first.",
            "required":["track","tone"],
            "fields":{"track":track,"clip":clip,"tone":tone},
            "example":{"op":"tone","track":"Lead","tone":{"preset":"Nova","patch":{"cutoff":58,"unison":3}}}
        }),
        json!({
            "op":"notes",
            "description":"Replace all notes of a live synth clip, keeping its tone, grid, timeline trims and backing WAV. [] clears the pattern.",
            "required":["track","notes"],
            "fields":{"track":track,"clip":clip,"notes":{
                "type":"array","maxItems":4096,
                "description":"At most 32 held at once. Times in ticks from the full pattern origin (960/beat, 3840/bar); end within pattern.",
                "items":{"type":"object","additionalProperties":false,"required":["start","duration","key","velocity"],
                    "properties":{
                        "start":{"type":"integer","minimum":0},
                        "duration":{"type":"integer","minimum":1},
                        "key":{"type":"integer","minimum":0,"maximum":127},
                        "velocity":{"type":"integer","minimum":1,"maximum":127}
                    }}
            }},
            "example":{"op":"notes","track":"Lead","notes":[{"start":0,"duration":720,"key":60,"velocity":96}]}
        }),
    ]
}

struct NoMedia;

impl MediaProvider for NoMedia {
    fn decoded(&self, _: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
        None
    }
}

fn compile(doc: &Document, config: EngineConfig) -> Result<RenderPlan, String> {
    let plan = rizz_engine::compile(doc, &NoMedia, &DspProcessorFactory, &NoPlugins, config)
        .map_err(|report| report.to_string())?;
    if let Some(issue) = plan
        .report()
        .warnings
        .iter()
        .find(|w| w.kind == CompileIssueKind::SynthBudgetExceeded)
    {
        return Err(issue.message.clone());
    }
    Ok(plan)
}

fn project_rate(doc: &Document) -> u32 {
    match doc.sample_rate_hint() {
        0 => 48_000,
        rate => rate,
    }
}

pub(crate) fn validate_budget(doc: &Document) -> Result<(), String> {
    compile(doc, EngineConfig::new(project_rate(doc), 64)).map(|_| ())
}

// Ask the actual synth parser, including its strict version, field and size
// checks. Isolate the target so even an ordinary clip sharing its backing
// media cannot mask which clip requested fallback decoding.
fn require_live(
    doc: &Document,
    track: &Track,
    clip: &Arc<Clip>,
    config: EngineConfig,
) -> Result<(), String> {
    let media = doc
        .media()
        .get(&clip.media())
        .ok_or("missing backing media reference")?;
    let probe = Document::new(doc.meta().clone())
        .with_tempo(doc.tempo())
        .with_media(media.clone())
        .with_track(Arc::new(
            Track::new(track.id(), "Probe", Rgb::new(0, 0, 0)).with_clip(clip.clone()),
        ));
    let plan = compile(&probe, config)?;
    if plan
        .report()
        .warnings
        .iter()
        .any(|w| w.kind == CompileIssueKind::MediaUnavailable)
    {
        return Err("expected a supported live synth MIDI clip; refusing audio fallback".into());
    }
    Ok(())
}

fn validate_notes(notes: &Value, bars: u64, rate: u32) -> Result<(), String> {
    let notes = notes.as_array().ok_or("notes must be an array")?;
    if notes.len() > 4096 {
        return Err("maximum 4096 notes per pattern".into());
    }
    let limit = bars * rizz_core::time::TICKS_PER_BAR as u64;
    for (i, note) in notes.iter().enumerate() {
        let field = |key: &str| {
            note[key]
                .as_u64()
                .ok_or_else(|| format!("notes[{i}].{key} must be a nonnegative integer"))
        };
        let start = field("start")?;
        let duration = field("duration")?;
        let key = field("key")?;
        let velocity = field("velocity")?;
        if note.as_object().is_none_or(|obj| obj.len() != 4) {
            return Err(format!("unknown field in notes[{i}]"));
        }
        if start >= limit || duration == 0 || duration > limit - start {
            return Err(format!(
                "notes[{i}] needs positive duration within 0..{limit} ticks"
            ));
        }
        if key > 127 || !(1..=127).contains(&velocity) {
            return Err(format!(
                "notes[{i}] requires key 0..127 and velocity 1..127"
            ));
        }
        if 440. * 2_f64.powf((key as f64 - 69.) / 12.) >= f64::from(rate) * 0.5 {
            return Err(format!("notes[{i}] pitch cannot play at {rate} Hz"));
        }
    }
    Ok(())
}

pub(crate) fn edit(doc: &Document, action: &Value) -> Result<Document, String> {
    let fields = action.as_object().ok_or("expected MIDI action object")?;
    let payload = match action["op"].as_str() {
        Some("compose") => "spec",
        Some("notes") => "notes",
        Some("note_edit") => "edit",
        Some("tone") => "tone",
        _ => return Err("expected compose, tone, note_edit or notes".into()),
    };
    for key in fields.keys() {
        if !["op", "track", "clip", payload].contains(&key.as_str()) {
            return Err(format!("unknown field {key}"));
        }
    }
    let selector = |key: &str| {
        action[key]
            .as_str()
            .ok_or_else(|| format!("{key} must be a UUID or name"))
    };
    let ti = track_index(doc, selector("track")?)?;
    let track = &doc.tracks()[ti];
    rizz_engine::freeze::ensure_editable(track)?;
    let ci = if fields.contains_key("clip") {
        clip_index(track, selector("clip")?)?
    } else {
        match track.clips() {
            [_] => 0,
            [] => return Err("no matching clip".into()),
            _ => return Err("ambiguous clip; specify a unique UUID".into()),
        }
    };
    let clip = &track.clips()[ci];
    let rate = project_rate(doc);
    let config = EngineConfig::new(rate, 64);
    require_live(doc, track, clip, config)?;
    let mut data: Value = serde_json::from_str(clip.passthrough().as_json().ok_or("missing MIDI")?)
        .map_err(|e| e.to_string())?;
    let midi = &mut data[KEY]["midi"];
    let bars = midi["bars"].as_u64().ok_or("missing MIDI bar count")?;
    let track_data: Value = serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))
        .map_err(|e| e.to_string())?;
    let linked = track_data.get("org.rizzdaw.instrument");
    if payload == "spec" {
        let mut spec = action["spec"]
            .as_object()
            .ok_or("spec must be an object")?
            .clone();
        spec.entry("bars").or_insert(json!(bars));
        if linked.is_some() {
            spec.entry("tone").or_insert(midi["tone"].clone());
        }
        let pattern = rizz_engine::compose::generate(&Value::Object(spec))?;
        if pattern["bars"] != bars {
            return Err(format!("keep the current pattern length of {bars} bars"));
        }
        *midi = pattern;
    } else if payload == "edit" {
        phrase::apply(midi, &action["edit"])?;
    } else if payload == "tone" {
        midi["tone"] = json!(
            serde_json::from_value::<Tone>(action["tone"].clone()).map_err(|e| e.to_string())?
        );
    } else {
        midi["notes"] = action["notes"].clone();
    }
    if matches!(payload, "spec" | "tone") && linked.is_some_and(|v| v["tone"] != midi["tone"]) {
        return Err("Unlink the shared track voice before changing clip tone".into());
    }
    validate_notes(&midi["notes"], bars, rate)?;
    let replacement = Arc::new(
        (**clip)
            .clone()
            .with_passthrough(Passthrough::from_json(data.to_string())),
    );
    require_live(doc, track, &replacement, config)?;
    let mut clips = track.clips().to_vec();
    clips[ci] = replacement;
    let mut tracks = doc.tracks().to_vec();
    tracks[ti] = Arc::new((**track).clone().with_clips(clips));
    let result = doc.clone().with_tracks(tracks);
    // Check shared synth lane and note budgets across the whole arrangement.
    validate_budget(&result)?;
    Ok(result)
}
