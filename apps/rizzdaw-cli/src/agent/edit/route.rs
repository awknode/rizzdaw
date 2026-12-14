//! Routing recipes. Legacy-only edits on v1 tracks stay on the legacy writer;
//! anything touching v2 fields (or an existing v2 track) uses the v2 model.

use rizz_core::{
    BuiltinKind, DeviceId, DeviceKind, DeviceSlot, Document, ParamValues, Rgb, Track, TrackId,
};
use rizz_engine::mix::Patch as Legacy;
use rizz_engine::mix::v2::{DeviceKey, Duck, Patch, Role, Send, Tap};
use serde_json::{Map, Value};

use super::{legacy_route, text, track_index, track_name, unique};

fn closed<'a>(
    value: &'a Value,
    label: &str,
    required: &[&str],
    allowed: &[&str],
) -> Result<&'a Map<String, Value>, String> {
    let map = value
        .as_object()
        .ok_or_else(|| format!("{label}: expected an object"))?;
    for key in required {
        if !map.contains_key(*key) {
            return Err(format!("{label}: missing field {key}"));
        }
    }
    if let Some(key) = map.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(format!("{label}: unknown field {key:?}"));
    }
    Ok(map)
}

// Validate against the catalog before narrowing to DSP precision.
fn number(value: &Value, label: &str) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| format!("{label}: expected a number"))
}

fn tap(value: &Value, label: &str) -> Result<Tap, String> {
    match value.as_str() {
        Some("pre") => Ok(Tap::PreFader),
        Some("post") => Ok(Tap::PostFader),
        _ => Err(format!("{label}: expected pre or post")),
    }
}

fn target(doc: &Document, value: &Value, label: &str) -> Result<TrackId, String> {
    let selector = value
        .as_str()
        .ok_or_else(|| format!("{label}: expected a string"))?;
    Ok(doc.tracks()[track_index(doc, selector)?].id())
}

fn sends(doc: &Document, value: &Value) -> Result<Vec<Send>, String> {
    let items = value.as_array().ok_or("sends: expected an array")?;
    if items.len() > rizz_engine::mix::v2::MAX_SENDS {
        return Err("At most 8 sends per track".into());
    }
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let label = format!("sends[{i}]");
        let map = closed(item, &label, &["to", "db", "tap"], &["to", "db", "tap"])?;
        let target = target(doc, &map["to"], &format!("{label}.to"))?;
        let db = number(&map["db"], &format!("{label}.db"))?;
        if !(-60.0..=6.).contains(&db) {
            return Err(format!("sends[{i}].db must be between -60 and +6"));
        }
        let tap = tap(&map["tap"], &format!("{label}.tap"))?;
        out.push(Send {
            target,
            db: db as f32,
            tap,
        });
    }
    Ok(out)
}

fn duck(doc: &Document, value: &Value, previous: Duck) -> Result<(TrackId, Duck), String> {
    let map = closed(
        value,
        "duck",
        &["from", "db", "tap"],
        &["from", "db", "attack_ms", "release_ms", "tap"],
    )?;
    let source = target(doc, &map["from"], "duck.from")?;
    let amount_db = number(&map["db"], "duck.db")?;
    if !(0.0..=24.0).contains(&amount_db) {
        return Err("Unsupported routing settings".into());
    }
    let attack_ms = map
        .get("attack_ms")
        .map(|v| number(v, "duck.attack_ms"))
        .transpose()?
        .unwrap_or_else(|| f64::from(Duck::default().attack_ms));
    let release_ms = map
        .get("release_ms")
        .map(|v| number(v, "duck.release_ms"))
        .transpose()?
        .unwrap_or_else(|| f64::from(Duck::default().release_ms));
    if !(0.1..=50.0).contains(&attack_ms) || !(10.0..=1000.0).contains(&release_ms) {
        return Err("Invalid duck attack, release or full depth".into());
    }
    let key_tap = tap(&map["tap"], "duck.tap")?;
    Ok((
        source,
        Duck {
            amount_db: amount_db as f32,
            attack_ms: attack_ms as f32,
            release_ms: release_ms as f32,
            full_depth_dbfs: previous.full_depth_dbfs,
            key_tap,
        },
    ))
}

fn keys(doc: &Document, track: &Track, value: &Value) -> Result<Vec<DeviceKey>, String> {
    let items = value.as_array().ok_or("key: expected an array")?;
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let label = format!("key[{i}]");
        let map = closed(
            item,
            &label,
            &["device", "from", "tap"],
            &["device", "from", "tap"],
        )?;
        let selector = map["device"]
            .as_str()
            .ok_or_else(|| format!("{label}.device: expected a string"))?;
        let id = selector.parse::<DeviceId>().ok();
        let slots = track.devices();
        let index = unique(
            slots.iter().enumerate().filter_map(|(slot_index, slot)| {
                if let Some(id) = id {
                    return (slot.id() == id).then_some(slot_index);
                }
                let by_type = matches!(
                    slot.kind(),
                    DeviceKind::Builtin(kind) if kind.type_str() == selector
                );
                let by_name = matches!(
                    slot.kind(),
                    DeviceKind::Clap { plugin_name, .. } if plugin_name == selector
                );
                (by_type || by_name).then_some(slot_index)
            }),
            "device",
            selector,
        )?;
        let source = target(doc, &map["from"], &format!("{label}.from"))?;
        let tap = tap(&map["tap"], &format!("{label}.tap"))?;
        out.push(DeviceKey {
            device: slots[index].id(),
            source,
            tap,
        });
    }
    Ok(out)
}

fn legacy_to_v2(doc: &Document, a: &Value, p: &mut Patch) -> Result<(), String> {
    if let Some(v) = a.get("output") {
        p.output = if v.is_null() {
            None
        } else {
            Some(target(doc, v, "output")?)
        };
    }
    if let Some(v) = a.get("duck_from") {
        p.duck_from = if v.is_null() {
            None
        } else {
            Some(target(doc, v, "duck_from")?)
        };
    }
    if let Some(v) = a.get("duck_db") {
        let db = number(v, "duck_db")?;
        if !(0.0..=24.0).contains(&db) {
            return Err("Unsupported routing settings".into());
        }
        p.duck.amount_db = db as f32;
    }
    if let Some(v) = a.get("send") {
        if v.is_null() {
            if !p.sends.is_empty() {
                p.sends.remove(0);
            }
        } else {
            let destination = target(doc, v, "send")?;
            if let Some(first) = p.sends.first_mut() {
                first.target = destination;
            } else {
                let db = p.idle_send_db;
                p.sends.push(Send {
                    target: destination,
                    db,
                    tap: Tap::PostFader,
                });
                p.idle_send_db = -12.;
            }
        }
    }
    if let Some(v) = a.get("send_db") {
        let db = number(v, "send_db")?;
        if !(-60.0..=0.).contains(&db) {
            return Err("Unsupported routing settings".into());
        }
        // Clearing slot zero shifts its siblings left. The level belongs to
        // the disconnected send, never to its newly promoted neighbor.
        if !a.get("send").is_some_and(Value::is_null)
            && let Some(first) = p.sends.first_mut()
        {
            first.db = db as f32;
        } else {
            p.idle_send_db = db as f32;
        }
    }
    Ok(())
}

pub(super) fn patch(doc: &Document, track: &Track, a: &Value) -> Result<Track, String> {
    let v2_fields = ["sends", "duck", "key"]
        .iter()
        .any(|key| a.get(*key).is_some());
    if !v2_fields && let Ok(mut p) = Legacy::read(track) {
        legacy_route(doc, a, &mut p)?;
        return p.apply(track);
    }
    let mut p = Patch::read(track)?;
    legacy_to_v2(doc, a, &mut p)?;
    if let Some(v) = a.get("sends") {
        let parsed = sends(doc, v)?;
        if !parsed.is_empty() && p.sends.is_empty() {
            p.idle_send_db = -12.;
        }
        p.sends = parsed;
    }
    if let Some(v) = a.get("duck") {
        if v.is_null() {
            p.duck_from = None;
        } else {
            let (source, settings) = duck(doc, v, p.duck)?;
            p.duck_from = Some(source);
            p.duck = settings;
        }
    }
    if let Some(v) = a.get("key") {
        p.device_keys = keys(doc, track, v)?;
    }
    p.apply(track)
}

pub(super) fn add_return(doc: &Document, a: &Value) -> Result<Document, String> {
    let name = track_name(doc, text(a, "name")?, None)?;
    let kind = match text(a, "effect")? {
        "reverb" => Some(BuiltinKind::Reverb),
        "delay" => Some(BuiltinKind::Delay),
        "none" => None,
        _ => return Err("effect: expected reverb, delay or none".into()),
    };
    let mut track = Track::new(TrackId::new(), name, Rgb::new(97, 183, 205));
    if let Some(kind) = kind {
        let slot = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(kind))
            .with_params(ParamValues::new().with("mix", 100.));
        track = track.with_devices(vec![slot.into()]);
    }
    let patch = Patch {
        role: Role::Return,
        ..Patch::default()
    };
    Ok(doc.clone().with_track(patch.apply(&track)?.into()))
}
