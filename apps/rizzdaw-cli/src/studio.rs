//! Headless edits of the same live synth recipes used by the piano roll.

use std::sync::Arc;

use rizz_core::{Clip, Document, MediaRef, Passthrough, Rgb, Track};
use rizz_engine::{
    CompileIssueKind, DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins,
    RenderPlan,
};
use serde_json::{Value, json};

const KEY: &str = "org.rizzdaw.pattern";

pub(crate) fn catalog() -> Vec<Value> {
    let track = "Required track UUID or exact name";
    let clip = "Clip UUID or exact name; optional on a single-clip track";
    vec![
        json!({
            "op":"compose",
            "description":"Replace a live synth clip's full pattern using the piano roll generator. Keeps timeline trims and backing WAV.",
            "fields": {"track":track,"clip":clip,"spec":{
                "style":"Required: chords, arp or bass", "root":"MIDI key 24..84 (60)",
                "scale":"major (default) or minor", "bars":"1..16; defaults to and must match the existing pattern",
                "swing":"Integer percent 0..60 (0)", "tone":"Silk (default), Prism or Hollow",
                "progression":"Repeating scale degrees 1..7, one per bar (default [1,5,6,4])"
            }},
            "example":{"op":"compose","track":"Lead","spec":{"style":"arp","scale":"minor","root":60,"swing":15}}
        }),
        json!({
            "op":"notes",
            "description":"Replace all notes of a live synth clip, keeping its tone, grid, timeline trims and backing WAV. [] clears the pattern.",
            "fields":{"track":track,"clip":clip,"notes":"Array of up to 4096 objects; at most 32 held at once. Required integers: start >= 0 and duration >= 1 in ticks from the full pattern origin (960/beat, 3840/bar, end within pattern), key 0..127, velocity 1..127."},
            "example":{"op":"notes","track":"Lead","notes":[{"start":0,"duration":720,"key":60,"velocity":96}]}
        }),
    ]
}

fn unique(mut indices: impl Iterator<Item = usize>, kind: &str) -> Result<usize, String> {
    let index = indices
        .next()
        .ok_or_else(|| format!("no matching {kind}"))?;
    if indices.next().is_some() {
        return Err(format!("ambiguous {kind}; specify a unique UUID"));
    }
    Ok(index)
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
        _ => return Err("expected compose or notes".into()),
    };
    for key in fields.keys() {
        if !["op", "track", "clip", payload].contains(&key.as_str()) {
            return Err(format!("unknown field {key}"));
        }
    }
    let selector = |key: &str| {
        action[key]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("{key} must be a UUID or name"))
    };
    let name = selector("track")?;
    let ti = unique(
        doc.tracks()
            .iter()
            .enumerate()
            .filter_map(|(i, t)| (t.name() == name || t.id().to_string() == name).then_some(i)),
        "track",
    )?;
    let track = &doc.tracks()[ti];
    let name = fields.get("clip").map(|_| selector("clip")).transpose()?;
    let ci = unique(
        track.clips().iter().enumerate().filter_map(|(i, c)| {
            name.is_none_or(|n| c.name() == n || c.id().to_string() == n)
                .then_some(i)
        }),
        "clip",
    )?;
    let clip = &track.clips()[ci];
    let rate = match doc.sample_rate_hint() {
        0 => 48_000,
        rate => rate,
    };
    let config = EngineConfig::new(rate, 64);
    require_live(doc, track, clip, config)?;
    let mut data: Value = serde_json::from_str(clip.passthrough().as_json().ok_or("missing MIDI")?)
        .map_err(|e| e.to_string())?;
    let midi = &mut data[KEY]["midi"];
    let bars = midi["bars"].as_u64().ok_or("missing MIDI bar count")?;
    if payload == "spec" {
        let mut spec = action["spec"]
            .as_object()
            .ok_or("spec must be an object")?
            .clone();
        spec.entry("bars").or_insert(json!(bars));
        let pattern = rizz_engine::compose::generate(&Value::Object(spec))?;
        if pattern["bars"] != bars {
            return Err(format!("keep the current pattern length of {bars} bars"));
        }
        *midi = pattern;
    } else {
        midi["notes"] = action["notes"].clone();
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
    compile(&result, config)?;
    Ok(result)
}
