//! Pure, revision-bound proposals. Only the host can load a project and
//! validate a proposal through the ordinary dry-run planner.
mod catalog;
mod motion;
#[cfg(test)]
mod tests;

pub(crate) use catalog::catalog;
use rizz_core::{Document, Track};
use rizz_engine::mix::v2::{Patch, Role};
use serde_json::{Value, json};

const BAR: i64 = 3840;
type Actions = Result<Vec<Value>, String>;

/// `state` must be the agent's inspection of this same loaded snapshot.
/// None means the requested settings are already present, not a zero-op recipe.
pub(crate) fn bind(
    id: &str,
    params: &[String],
    revision: &str,
    doc: &Document,
    state: &Value,
) -> Result<Option<Value>, String> {
    if revision.len() != 64
        || !revision
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        || state["project_id"] != doc.meta().id.to_string()
        || state["ppq"] != 960
        || state.get("revision").is_some_and(|r| r != revision)
    {
        return Err("expected a current inspected project and exact revision".into());
    }
    if state["read_only"] == true || state["warnings"].as_array().is_some_and(|w| !w.is_empty()) {
        return Err("resolve project warnings and read-only status first".into());
    }
    let data = catalog();
    let template = data["intents"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["id"] == id))
        .ok_or("unknown intent; list intents first")?;
    let args = catalog::parameters(template, params)?;
    let actions = match template["rule"].as_str() {
        Some("half_time") => motion::half_time(state),
        Some("build") => motion::build(doc, &args),
        Some(rule) => {
            let track = source(doc, &args["track"])?;
            match rule {
                "clip_floor" => clip_floor(track, &args),
                "place_fill" => place_fill(track, &args),
                "duck" => duck(doc, track, source(doc, &args["key"])?, &args),
                "insert" => insert(doc, track, template, &args),
                "vowel" => motion::vowel(track, template, &args),
                _ => Err("unsupported intent rule".into()),
            }
        }
        None => Err("missing intent rule".into()),
    }?;
    if actions.len() > 128 {
        return Err("intent exceeds recipe budget".into());
    }
    Ok((!actions.is_empty()).then(|| json!({"version":1,"revision":revision,"actions":actions})))
}

fn source<'a>(doc: &'a Document, selector: &Value) -> Result<&'a Track, String> {
    let index =
        crate::agent::track_index(doc, selector.as_str().ok_or("expected track selector")?)?;
    let track = &doc.tracks()[index];
    rizz_engine::freeze::ensure_editable(track)?;
    if Patch::read(track)?.role != Role::Track
        || track.mute()
        || !track.volume_db().get().is_finite()
        || (!track.solo() && doc.tracks().iter().any(|t| t.solo()))
        || !track.clips().iter().any(|c| c.gain_db().get().is_finite())
    {
        return Err("expected an active regular track with non-silent clip gain".into());
    }
    Ok(track)
}

fn span(args: &Value) -> Result<(i64, i64), String> {
    let start = (args["first"].as_i64().ok_or("missing first bar")? - 1) * BAR;
    let end = start + args["bars"].as_i64().ok_or("missing bar count")? * BAR;
    if end > 1_000_000_000 {
        return Err("requested span exceeds the project timeline".into());
    }
    Ok((start, end))
}

fn editable_clips(track: &Track) -> Result<(), String> {
    if track.native_instrument().is_some()
        || track
            .passthrough()
            .as_json()
            .is_some_and(|raw| raw.contains("org.rizzdaw.forge"))
    {
        return Err("cannot edit a Forge compatibility print as an ordinary clip".into());
    }
    Ok(())
}

fn clip_floor(track: &Track, args: &Value) -> Actions {
    editable_clips(track)?;
    let (start, end) = span(args)?;
    let floor = args["gain_db"].as_i64().ok_or("missing gain floor")? as f32;
    let mut found = false;
    let mut actions = Vec::new();
    for clip in track.clips() {
        let a = clip.start().get();
        let b = a
            .checked_add(clip.length().get())
            .ok_or("clip end overflow")?;
        if a >= end || b <= start {
            continue;
        }
        if a < start || b > end {
            return Err("split clips crossing the drop boundary first".into());
        }
        let gain = clip.gain_db().get();
        if gain < floor - 6. {
            return Err("refusing to unmute or raise clip gain by more than 6 dB".into());
        }
        found = true;
        if gain < floor {
            if actions.len() == 128 {
                return Err("too many clips; choose a shorter drop".into());
            }
            actions.push(
                json!({"op":"clip","track":track.id(),"clip":clip.id(),"gain_db":args["gain_db"]}),
            );
        }
    }
    if !found {
        return Err("no clips in the requested drop".into());
    }
    Ok(actions)
}

fn place_fill(track: &Track, args: &Value) -> Actions {
    editable_clips(track)?;
    let [clip] = track.clips() else {
        return Err("select a dedicated Fill track with one existing clip".into());
    };
    let length = clip.length().get();
    if !(1..=BAR).contains(&length) {
        return Err("expected a fill of at most one bar".into());
    }
    let start = (args["before"].as_i64().ok_or("missing destination bar")? - 1) * BAR - length;
    if clip.start().get() == start {
        return Ok(vec![]);
    }
    Ok(vec![
        json!({"op":"clip","track":track.id(),"clip":clip.id(),"start_ticks":start}),
    ])
}

fn duck(doc: &Document, track: &Track, key: &Track, args: &Value) -> Actions {
    if track.id() == key.id() {
        return Err("choose distinct bass and kick tracks".into());
    }
    let patch = Patch::read(track)?;
    if patch.duck_from.is_some_and(|source| source != key.id()) {
        return Err("refusing to replace another duck detector".into());
    }
    let depth = args["depth_db"].as_i64().ok_or("missing duck amount")? as f32;
    // Sort local intervals only; the document need not store its clips in time order.
    let intervals = |t: &Track| -> Result<Vec<(i64, i64)>, String> {
        let span = |c: &rizz_core::Clip| {
            let at = c.start().get();
            c.gain_db()
                .get()
                .is_finite()
                .then_some((at, at.saturating_add(c.length().get())))
        };
        let mut spans: Vec<_> = match motion::score(doc, t)? {
            Some(score) => score.clips.iter().filter_map(span).collect(),
            None => t.clips().iter().filter_map(|c| span(c)).collect(),
        };
        spans.sort_unstable();
        Ok(spans)
    };
    let beats = intervals(key)?;
    let mut i = 0;
    for (a, b) in intervals(track)? {
        while i < beats.len() && beats[i].1 <= a {
            i += 1;
        }
        if i < beats.len() && beats[i].0 < b {
            if patch.duck_from.is_some() && patch.duck.amount_db >= depth {
                return Ok(vec![]);
            }
            return Ok(vec![
                json!({"op":"route","track":track.id(),"duck_from":key.id(),"duck_db":args["depth_db"]}),
            ]);
        }
    }
    Err("no overlapping bass and kick clips".into())
}

fn insert(doc: &Document, track: &Track, template: &Value, args: &Value) -> Actions {
    if template["stereo"] == true
        && !track.clips().iter().any(|c| {
            c.gain_db().get().is_finite()
                && doc
                    .media()
                    .get(&c.media())
                    .is_some_and(|m| m.channels() == 2)
        })
    {
        return Err("expected stereo source media on the chorus track".into());
    }
    let kind = template["device"].as_str().ok_or("missing insert type")?;
    let mut params = template["controls"].clone();
    let controls = params.as_object_mut().ok_or("missing insert controls")?;
    for value in controls.values_mut() {
        if let Some(key) = value.as_str().and_then(|s| s.strip_prefix('$')) {
            *value = args
                .get(key)
                .filter(|v| v.is_number())
                .ok_or("missing numeric control")?
                .clone();
        }
    }
    let mut existing = track
        .devices()
        .iter()
        .filter(|d| matches!(d.kind(), rizz_core::DeviceKind::Builtin(k) if k.type_str() == kind));
    if let Some(slot) = existing.next() {
        if existing.next().is_some() || !slot.enabled() {
            return Err("ambiguous or disabled insert".into());
        }
        if rizz_engine::automation::Lanes::read(track)?
            .lanes
            .iter()
            .any(|lane| lane.device == slot.id())
            || motion::modulated(track, slot.id(), None)?
        {
            return Err("cannot infer static settings under automation or modulation".into());
        }
        let rizz_core::DeviceKind::Builtin(builtin) = slot.kind() else {
            return Err("expected built-in".into());
        };
        // Solo replaces the normal EQ chain with audition bandpasses, even
        // when the band being auditioned is the requested bell itself.
        if *builtin == rizz_core::BuiltinKind::Equalizer
            && rizz_dsp::equalizer::bands(|_, p| slot.params().get(p.key))
                .iter()
                .any(|band| band.enabled && band.solo)
        {
            return Err("cannot confirm a bell cut while EQ solo is active".into());
        }
        let descriptors = rizz_dsp::builtin_params(*builtin);
        if controls.iter().all(|(key, v)| {
            let actual = slot.params().get(key).or_else(|| {
                descriptors
                    .iter()
                    .find(|p| p.key == key.as_str())
                    .map(|p| p.default)
            });
            actual.is_some_and(|x| Some(f64::from(x)) == v.as_f64())
        }) {
            return Ok(vec![]);
        }
        return Err(
            "different settings already present; refusing to stack or overwrite inserts".into(),
        );
    }
    Ok(vec![
        json!({"op":"insert","track":track.id(),"type":kind,"params":params}),
    ])
}
