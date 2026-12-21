//! Device edits use the same keys and ranges as the processors. Never probe
//! a plugin for its parameters or deserialize its native state.

use rizz_core::{BuiltinKind, DeviceId, DeviceKind, DeviceSlot, Document};
use serde_json::Value;

use super::{text, track_index, unique};

fn parameters(slot: DeviceSlot, changes: &Value) -> Result<DeviceSlot, String> {
    let DeviceKind::Builtin(kind) = slot.kind() else {
        return Err("plugin parameters are opaque".into());
    };
    let descs = rizz_dsp::builtin_params(*kind);
    let mut params = slot.params().clone();
    let fields = changes.as_object().ok_or("expected params object")?;
    if fields.is_empty() {
        return Err("params: supply at least one parameter".into());
    }
    for (key, value) in fields {
        if *kind == BuiltinKind::Delay && key == "bpm" {
            return Err("Delay sync follows project tempo; use tempo".into());
        }
        let (_, p) = rizz_core::params::find_param(descs, key)
            .ok_or_else(|| format!("unknown parameter {key:?} for {}", kind.type_str()))?;
        let n = value
            .as_f64()
            .or_else(|| p.choice_index(value.as_str()?).map(|i| i as f64));
        let Some(n) = n.filter(|n| {
            (p.min..=p.max).contains(&(*n as f32)) && (!p.is_discrete() || n.fract() == 0.)
        }) else {
            return Err(if p.is_discrete() {
                format!("{key}: expected one of {:?} or integer index", p.choices)
            } else {
                format!("{key}: expected {}..={}", p.min, p.max)
            });
        };
        params = params.with(key, n as f32);
    }
    Ok(slot.with_params(params))
}

pub fn edit(doc: &Document, a: &Value, op: &str) -> Result<Document, String> {
    let track = a["track"]
        .as_str()
        .map(|s| track_index(doc, s))
        .transpose()?;
    let mut slots = match track {
        Some(i) => doc.tracks()[i].devices(),
        None => doc.master().devices(),
    }
    .to_vec();
    let index = if op == "insert" {
        let kind = BuiltinKind::from_type_str(text(a, "type")?).ok_or("unknown built-in type")?;
        slots.push(DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(kind)).into());
        slots.len() - 1
    } else {
        if a.get("params").is_none() && a.get("enabled").is_none() {
            return Err("device: supply params or enabled".into());
        }
        let selector = text(a, "device")?;
        let id = selector.parse::<DeviceId>().ok();
        unique(
            slots.iter().enumerate().filter_map(|(i, slot)| {
                let by_type =
                    matches!(slot.kind(),DeviceKind::Builtin(kind) if kind.type_str()==selector);
                (by_type || Some(slot.id()) == id).then_some(i)
            }),
            "device",
            selector,
        )?
    };
    let mut slot = (*slots[index]).clone();
    // The wire enum also recognizes preserved slots from newer builds.
    // Don't create or edit one even if the request supplies no parameters.
    if let DeviceKind::Builtin(kind) = slot.kind()
        && rizz_dsp::builtin_params(*kind).is_empty()
    {
        return Err(format!("{} is unavailable in this build", kind.type_str()));
    }
    if let Some(enabled) = a["enabled"].as_bool() {
        slot = slot.with_enabled(enabled);
    }
    if let Some(params) = a.get("params") {
        slot = parameters(slot, params)?;
    }
    slots[index] = slot.into();
    if let Some(i) = track {
        let mut tracks = doc.tracks().to_vec();
        tracks[i] = (*tracks[i]).clone().with_devices(slots).into();
        Ok(doc.clone().with_tracks(tracks))
    } else {
        Ok(doc
            .clone()
            .with_master((**doc.master()).clone().with_devices(slots).into()))
    }
}
