//! Resolve authoring shorthand on the original track before engine validation.
use super::{Document, Track, Value, text, track_index, v2};
use rizz_core::{BuiltinKind, DeviceId, DeviceKind, params::ParamDesc};
use rizz_engine::modulators::{KEY, Owner};
use serde_json::json;
use std::collections::BTreeSet;

pub(super) fn control(
    track: &Track,
    selector: &str,
    key: &str,
) -> Result<(DeviceId, BuiltinKind, &'static ParamDesc), String> {
    let id = selector.parse::<DeviceId>().ok();
    let kind = BuiltinKind::from_label(selector);
    let mut matches = track.devices().iter().filter(|d| {
        Some(d.id()) == id || matches!(d.kind(),DeviceKind::Builtin(k) if Some(*k)==kind)
    });
    let slot = matches
        .next()
        .ok_or_else(|| format!("device: no local insert {selector:?}"))?;
    if matches.next().is_some() {
        return Err(format!("device: ambiguous {selector:?}; use UUID"));
    }
    let DeviceKind::Builtin(kind) = slot.kind() else {
        return Err("device: expected built-in insert".into());
    };
    let desc = rizz_dsp::builtin_params(*kind)
        .iter()
        .find(|p| {
            p.key == key
                && p.key != "bpm"
                && !p.is_discrete()
                && p.check().is_ok()
                && slot.enabled()
        })
        .ok_or_else(|| format!("param: unavailable continuous control {key:?}"))?;
    Ok((slot.id(), *kind, desc))
}

fn source(doc: &Document, value: &Value) -> Result<Value, String> {
    let mut source = value.as_object().ok_or("source: expected object")?.clone();
    match text(value, "type")? {
        "lfo" => {
            source.entry("shape").or_insert(json!("sine"));
            source.entry("sync").or_insert(json!("1/4"));
            source.entry("retrigger").or_insert(json!("transport"));
        }
        "steps" => {
            source.entry("sync").or_insert(json!("1/4"));
            source.entry("swing").or_insert(json!(0));
            let steps = source
                .get_mut("steps")
                .and_then(Value::as_array_mut)
                .filter(|s| (2..=64).contains(&s.len()))
                .ok_or("source.steps: expected 2–64 steps")?;
            for step in steps {
                if step.is_number() {
                    *step = json!({"value":step});
                }
                let point = step
                    .as_object_mut()
                    .ok_or("source.steps: expected numbers or step objects")?;
                point.entry("probability").or_insert(json!(1));
                point.entry("glide").or_insert(json!(0));
            }
        }
        "follower" => {
            let key = track_index(doc, text(value, "from")?)?;
            source.insert("from".into(), json!(doc.tracks()[key].id()));
            source.entry("gain_db").or_insert(json!(0));
            source.entry("attack_ms").or_insert(json!(10));
            source.entry("release_ms").or_insert(json!(100));
        }
        _ => return Err("source.type: expected lfo, steps or follower".into()),
    }
    Ok(Value::Object(source))
}

pub(in crate::agent) fn append(doc: &Document, t: &Track, a: &Value) -> Result<Track, String> {
    let fields: Value =
        serde_json::from_str(t.passthrough().as_json().unwrap_or("{}")).map_err(super::message)?;
    let mut graph = fields
        .get(KEY)
        .cloned()
        .unwrap_or_else(|| json!({"version":1,"modulators":[]}));
    rizz_engine::modulators::decode(&graph)?;
    let slots = graph["modulators"]
        .as_array_mut()
        .ok_or("modulators: expected array")?;
    let index = (0..8)
        .find(|i| {
            !slots
                .iter()
                .any(|s| s["slot"].as_f64() == Some(f64::from(*i)))
        })
        .ok_or("modulators: all eight slots occupied")?;
    let targets = a["targets"]
        .as_array()
        .filter(|v| (1..=8).contains(&v.len()))
        .ok_or("targets: expected 1–8 controls")?;
    let src = source(doc, &a["source"])?;
    let polarity = if src["type"] == "follower" {
        "unipolar"
    } else {
        "bipolar"
    };
    let mut resolved = Vec::with_capacity(targets.len());
    let forge = targets
        .iter()
        .any(|t| t["param"].as_str().is_some_and(|p| p.starts_with("forge:")));
    for (i, target) in targets.iter().enumerate() {
        let key = text(target, "param")?;
        let mut target = target.as_object().ok_or("target: expected object")?.clone();
        if let Some(suffix) = key.strip_prefix("forge:") {
            if target.contains_key("device") || src["type"] == "follower" {
                return Err(format!(
                    "targets[{i}]: Forge requires a local source and no device selector"
                ));
            }
            if rizz_engine::forge_node::control_id(suffix).is_none() {
                return Err(format!("targets[{i}].param: unavailable Forge control"));
            }
            target.insert("param".into(), json!(format!("forge.{suffix}")));
        } else {
            if forge {
                return Err(format!(
                    "targets[{i}].param: cannot combine insert and Forge targets in a compatibility print"
                ));
            }
            let selector = target
                .get("device")
                .and_then(Value::as_str)
                .ok_or("device: expected string")?;
            let (id, _, _) = control(t, selector, key)?;
            target.insert("device".into(), json!(id));
        }
        target.entry("polarity").or_insert(json!(polarity));
        resolved.push(target);
    }
    slots.push(json!({"slot":index,"source":src,"targets":resolved}));
    // Include audio and sidechain paths as well as existing follower links.
    rizz_engine::mix::validate_graph(doc)?;
    let keys = doc.tracks().iter().map(|t| t.id()).collect::<BTreeSet<_>>();
    let mut edges = Vec::new();
    let mut others = Vec::new();
    for track in doc.tracks() {
        let id = track.id();
        let p = v2::Patch::read(track)?;
        edges.extend(
            p.output
                .into_iter()
                .chain(p.sends.iter().map(|s| s.target))
                .map(|to| (id, to)),
        );
        edges.extend(
            p.duck_from
                .into_iter()
                .chain(p.device_keys.iter().map(|k| k.source))
                .map(|from| (from, id)),
        );
        if id != t.id() {
            others.extend(
                Owner {
                    track,
                    keys: &keys,
                    forge: None,
                }
                .resolve()
                .dependencies(|_| vec![id]),
            );
        }
    }
    let owner = Owner {
        track: t,
        keys: &keys,
        forge: if forge {
            Some(&rizz_engine::forge_node::Controls)
        } else {
            None
        },
    };
    let data = owner.edit(graph, &edges, &others, |_| vec![t.id()])?;
    Ok(t.clone().with_passthrough(data))
}
