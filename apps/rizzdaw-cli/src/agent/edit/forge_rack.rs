//! Map the track's eight Rizz Rack controls without taking over existing
//! Clip FX, synth layers or an unsupported rack version.
use super::{Track, Value, message};
use rizz_core::Passthrough;
use rizz_engine::{
    forge_node::lanes::{Mappings, RACK_KEY, RackInputs},
    inspire::Tone,
    mix::{MusicRack, RackChain},
};
use serde_json::json;

fn empty() -> MusicRack {
    MusicRack {
        version: 1,
        name: "Forge".into(),
        bypass: false,
        instrument: true,
        labels: std::array::from_fn(|i| format!("Macro {}", i + 1)),
        macros: [0.; 8],
        chains: vec![RackChain {
            name: "Forge".into(),
            mute: false,
            gain_db: 0.,
            pan: 0.,
            tone: Tone::SILK,
            keys: [0, 127],
            velocities: [1, 127],
            transpose: 0,
            swing: 0.,
            beats: 1,
            stages: vec![],
        }],
    }
}

pub(super) fn edit(track: &Track, action: &Value) -> Result<Track, String> {
    let mut fields: serde_json::Map<String, Value> =
        serde_json::from_str(track.passthrough().as_json().unwrap_or("{}")).map_err(message)?;
    let mut rack = match (MusicRack::read(track)?, Mappings::read(track)?) {
        (Some(rack), Some(_)) => rack,
        (None, None) => empty(),
        _ => return Err("track: cannot replace an unrelated or incomplete rack".into()),
    };
    if let Some(raw) = action.get("values") {
        let values = raw
            .as_array()
            .filter(|v| v.len() == 8)
            .ok_or("values: expected eight macro settings")?;
        for (i, (value, base)) in values.iter().zip(&mut rack.macros).enumerate() {
            *base = value
                .as_f64()
                .filter(|v| (0.0..=1.).contains(v))
                .ok_or_else(|| format!("values[{i}]: expected 0–1"))? as f32;
        }
    }
    if let Some(mappings) = action.get("mappings") {
        fields.insert(RACK_KEY.into(), json!({"version":1,"mappings":mappings}));
    } else if !fields.contains_key(RACK_KEY) {
        return Err("mappings: supply a mapping list for a new rack".into());
    }
    rack.check_track(track)?;
    fields.insert(MusicRack::KEY.into(), json!(rack));
    let text = Value::Object(fields).to_string();
    if text.len() > 1024 * 1024 {
        return Err("Track metadata exceeds 1 MiB".into());
    }
    let track = track.clone().with_passthrough(Passthrough::from_json(text));
    RackInputs::read(&track)?;
    Ok(track)
}
