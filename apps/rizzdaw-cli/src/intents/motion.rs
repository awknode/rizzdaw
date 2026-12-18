//! Musical generators and the saved-state signatures of their results.
use super::{Actions, BAR, span};
use rizz_core::{BuiltinKind, ConstantTempoMap, DeviceId, DeviceKind, Document, Track};
use rizz_engine::{automation, forge_node::lanes::Lanes, modulators, rack::Rack};
use serde_json::{Value, json};

fn fields(track: &Track) -> Result<Value, String> {
    serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))
        .map_err(|_| "unreadable track extensions".into())
}

// Extension's targets are private. Inspect the wire addresses only after
// validating the complete bank, including sources and device identities.
pub(super) fn modulated(
    track: &Track,
    device: DeviceId,
    param: Option<&str>,
) -> Result<bool, String> {
    if modulators::read(track)?.is_none() {
        return Ok(false);
    }
    let data = fields(track)?;
    Ok(data[modulators::KEY]["modulators"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|m| m["targets"].as_array().into_iter().flatten())
        .any(|t| {
            serde_json::from_value::<DeviceId>(t["device"].clone()).ok() == Some(device)
                && param.is_none_or(|key| t["param"] == key)
        }))
}

pub(super) fn half_time(state: &Value) -> Actions {
    if state.get("rack_error").is_some() {
        return Err("protected Studio rack".into());
    }
    let original: Rack = serde_json::from_value(state["rack"].clone())
        .map_err(|_| "save a Studio drum draft first")?;
    original.validate()?;
    for sound in ["kick", "snare"] {
        let mut pads = original.pads.iter().filter(|p| p.sound == sound);
        let pad = pads.next().ok_or_else(|| format!("missing {sound} pad"))?;
        if pads.next().is_some()
            || pad.mute
            || (original.pads.iter().any(|p| p.solo) && !pad.solo)
            || (pad.cycle != 0 && usize::from(pad.cycle) != original.steps())
        {
            return Err(format!("expected one active, full-length {sound} pad"));
        }
        for page in 0..original.bars() as usize {
            let hits = pad.page(page);
            if hits.iter().all(|&v| v == 0) || (sound == "kick" && hits[0] == 0 && hits[8] == 0) {
                return Err(format!("half-time would leave an empty {sound} bar"));
            }
        }
    }
    let mut rack = original.clone();
    crate::rack::half_time(&mut rack)?;
    // K8 also upgrades legacy serialization. Don't rewrite just for that.
    if rack.pads == original.pads {
        return Ok(vec![]);
    }
    Ok(vec![json!({"op":"rack","rack":rack})])
}

pub(super) fn vowel(track: &Track, template: &Value, args: &Value) -> Actions {
    let data = fields(track)?;
    let forge = data.get("org.rizzdaw.forge");
    if let Some(slot) = forge
        && (slot["enabled"] != true || slot["patch"]["version"] != 1)
    {
        return Err("expected an enabled Forge patch".into());
    }
    let mut filters = track
        .devices()
        .iter()
        .filter(|d| matches!(d.kind(), DeviceKind::Builtin(BuiltinKind::AutoFilter)));
    let filter = filters.next();
    let depth = args["depth"].as_i64().ok_or("missing depth")? as f64 / 100.;
    let pattern = &template["pattern"];
    if modulators::read(track)?.is_some() {
        let steps: Vec<_> = pattern
            .as_array()
            .ok_or("missing pattern")?
            .iter()
            .map(|rate| json!({"length":"1/4","rate":rate}))
            .collect();
        let source = json!({"type":"lfo","shape":"sine","sync":"1/4","phase_deg":90.,"retrigger":"transport","pattern":{"mode":"reset","steps":steps}});
        let targets = if forge.is_some() {
            json!([{"param":"forge.filter1.cutoff","depth":depth,"polarity":"bipolar"},
                {"param":"forge.osc1.pos","depth":depth,"polarity":"bipolar"}])
        } else {
            let slot = filter.ok_or("existing modulation; refusing to layer another wobble")?;
            if filters.next().is_some() || !slot.enabled() || slot.params().get("mode") != Some(4.)
            {
                return Err("expected one active formant Auto Filter".into());
            }
            let bank = automation::Lanes::read(track)?;
            let mix = bank.lanes.iter().find(|lane| lane.device == slot.id()
                && matches!(&lane.parameter, automation::Parameter::Builtin {kind:BuiltinKind::AutoFilter,key} if key == "mix")
                && !lane.points.is_empty());
            // A whole-track request cannot certify a gated or modulated mix.
            let wet = match mix {
                Some(lane) => lane.points.iter().all(|p| p.value > 0.),
                None => slot.params().get("mix").unwrap_or(100.) > 0.,
            };
            if !wet || modulated(track, slot.id(), Some("mix"))? {
                return Err("expected a wet Auto Filter mix throughout".into());
            }
            json!([{"device":slot.id(),"param":"cutoff_hz","depth":depth,"polarity":"bipolar"},
                {"device":slot.id(),"param":"vowel","depth":depth,"polarity":"unipolar"}])
        };
        if data[modulators::KEY]["modulators"]
            .as_array()
            .is_some_and(|mods| {
                mods.iter()
                    .any(|m| m["source"] == source && m["targets"] == targets)
            })
        {
            return Ok(vec![]);
        }
        return Err("existing modulation; refusing to layer another wobble".into());
    }
    if forge.is_none() && filter.is_some() {
        return Err("existing Auto Filter; use wobble explicitly to reuse it".into());
    }
    Ok(vec![
        json!({"op":"wobble","track":track.id(),"pattern":pattern,"step":"1/4","depth":depth,"vowel":true}),
    ])
}

pub(super) fn build(doc: &Document, args: &Value) -> Actions {
    let (start, end) = span(args)?;
    let first = args["first"].as_i64().ok_or("missing first bar")?;
    let bars = args["bars"].as_u64().ok_or("missing build length")? as u8;
    let fx = format!("FX Rise {first}");
    let roll = format!("Snare Build {first}");
    if doc
        .tracks()
        .iter()
        .any(|t| t.name() == fx || t.name() == roll)
    {
        let fx = &doc.tracks()[crate::agent::track_index(doc, &fx)?];
        let drums = &doc.tracks()[crate::agent::track_index(doc, &roll)?];
        if !fx.mute()
            && !drums.mute()
            && noise_rise(doc, fx, start, end)?
            && snare_roll(drums, start, bars)?
        {
            return Ok(vec![]);
        }
        return Err("existing build differs; choose another start or edit it explicitly".into());
    }
    Ok(vec![
        json!({"op":"riser","at_bar":first,"bars":bars,"style":"noise","snare_roll":true,"to":"drop"}),
    ])
}

// Validate the wrapper and its source metadata at the original media rate.
// This is a settings check; it neither resolves nor authenticates a WAV.
pub(super) fn score(
    doc: &Document,
    track: &Track,
) -> Result<Option<rizz_engine::forge_score::Prepared>, String> {
    let data = fields(track)?;
    let device = if let Some(native) = track.native_instrument() {
        native.id
    } else if let Some(slot) = data.get("org.rizzdaw.forge") {
        serde_json::from_value(slot["id"].clone()).map_err(|_| "invalid Forge device")?
    } else {
        // A detached print still carries padding. Never count it as ordinary audio.
        for clip in track.clips() {
            if let Some(raw) = clip.passthrough().as_json() {
                let data: Value =
                    serde_json::from_str(raw).map_err(|_| "unreadable clip extensions")?;
                if data.get(rizz_engine::forge_score::KEY).is_some() {
                    return Err("Forge score without an instrument owner".into());
                }
            }
        }
        return Ok(None);
    };
    let [wrapper] = track.clips() else {
        return Err("expected one Forge print".into());
    };
    let media = doc
        .media()
        .get(&wrapper.media())
        .ok_or("missing Forge media")?;
    let map = ConstantTempoMap::new(doc.tempo(), media.native_rate())
        .map_err(|_| "invalid Forge rate")?;
    let score = rizz_engine::forge_score::read(doc, track, device, &map, &mut Default::default())?;
    Ok(Some(score))
}

fn noise_rise(doc: &Document, track: &Track, start: i64, end: i64) -> Result<bool, String> {
    let data = fields(track)?;
    let slot = &data["org.rizzdaw.forge"];
    let settings = &slot["patch"]["set"];
    if slot["enabled"] != true
        || settings["filter1.mode"] != "low"
        || settings["osc1.table"] != "White Rapids"
        || settings["osc2.level"].as_f64() != Some(0.)
        || track.clips().len() != 1
    {
        return Ok(false);
    }
    // A printed wrapper can include release padding. Match the source score.
    let score = score(doc, track)?.ok_or("missing Forge score")?;
    let [clip] = score.clips.as_slice() else {
        return Ok(false);
    };
    let source: Value = serde_json::from_str(clip.passthrough().as_json().unwrap_or("{}"))
        .map_err(|_| "unreadable Forge source")?;
    let length = end - start;
    if clip.start().get() != start
        || clip.length().get() != length
        || clip.source_offset().get() != 0
        || source["org.rizzdaw.pattern"]
            != json!({"version":1,"instrument":"synth","midi":{
            "version":1,"bars":length/BAR,"step":240,"root":0,"scale":"Chromatic","tone":"Silk",
            "notes":[{"start":0,"duration":length,"key":48,"velocity":100}]}})
    {
        return Ok(false);
    }
    let lanes = Lanes::read(track)?;
    let ramps = [
        ("forge.filter1.cutoff", 160., 14000.),
        ("forge.osc1.level", 0.01, 0.42),
        ("forge.osc1.pos", 0.1, 0.95),
    ];
    Ok(ramps.iter().all(|&(name, low, high)| {
        lanes.lanes.iter().any(|lane| {
            lane.target == name
                && matches!(lane.points.as_slice(), [a,b]
                if a.shape == automation::Shape::Linear && (a.tick, a.value, b.tick, b.value) == (start, low, end - 1, high))
        })
    }))
}

fn snare_roll(track: &Track, start: i64, bars: u8) -> Result<bool, String> {
    let expected = crate::rack::apply_build(&mut Rack::preset("empty")?, bars)?;
    if track.clips().len() != expected.len() {
        return Ok(false);
    }
    for (i, (clip, rack)) in track.clips().iter().zip(expected).enumerate() {
        let data: Value = serde_json::from_str(clip.passthrough().as_json().unwrap_or("{}"))
            .map_err(|_| "unreadable build clip")?;
        if clip.start().get() != start + i as i64 * 4 * BAR
            || clip.length().get() != 4 * BAR
            || data["org.rizzdaw.rack"] != json!(rack)
        {
            return Ok(false);
        }
    }
    Ok(true)
}
