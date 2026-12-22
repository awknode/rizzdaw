//! Pure Forge patch edits shared by recipe planning and publication.
//! Resolving backing files is a separate, explicitly trusted host operation.

use rizz_core::{BuiltinKind, DeviceKind, NativeInstrumentSlot, Track};
use rizz_dsp::forge::params::{RATE_PATTERNS, Taper, V1};
use rizz_dsp::forge::presets;
use rizz_engine::forge_patch::RecipeBanks;
use serde_json::{Map, Value, json};

pub const WOBBLE: &str = "Wobble 1/8T";

// Expand only explicit preset selections. A stored patch never needs a
// matching name (or a particular revision of the factory sound bank).
fn factory(name: &Value, macros: Option<&Value>) -> Result<Value, String> {
    let name = name.as_str().ok_or(
        "preset: expected an exact factory name from forge_presets. \
         Import patch or portable session JSON via Studio Browser > User presets.",
    )?;
    let preset = presets::find(name).ok_or_else(|| {
        // Show the whole v1 ID, but don't echo an unbounded recipe field.
        let id: String = name.chars().take(64).collect();
        let suffix = if id.len() < name.len() { "…" } else { "" };
        format!(
            "preset: unknown Forge preset {id:?}{suffix}. Choose an exact factory name from \
             `rizzdaw-cli actions` (forge_presets), or omit preset for set/route edits. \
             Import patch or portable session JSON via Studio Browser > User presets."
        )
    })?;
    let raw = if let Some(values) = macros {
        let keys = ["M1", "M2", "M3", "M4"];
        let fields = object(values, "macros", &keys)?;
        if fields.is_empty() {
            return Err("macros: supply at least one value".into());
        }
        let mut knobs = [None; 4];
        for (key, knob) in keys.into_iter().zip(&mut knobs) {
            if let Some(v) = fields.get(key) {
                *knob = Some(
                    v.as_f64()
                        .filter(|v| (0.0..=1.).contains(v))
                        .ok_or_else(|| format!("macros.{key}: expected 0..1"))?,
                );
            }
        }
        preset
            .with_macros(knobs)
            .ok_or("macros: choose a Wobble or Bass preset")?
    } else {
        preset.patch_json()
    };
    serde_json::from_str(&raw).map_err(|e| format!("preset: invalid factory patch: {e}"))
}

/// Apply the optional external part of the performance Grit control. Only
/// one enabled local Shaper may follow M3. Keep all other insert settings.
pub fn shaper_grit(track: &Track, normalized: f64) -> Result<Option<Track>, String> {
    if !(0.0..=1.).contains(&normalized) {
        return Err("macros.M3: expected 0..1".into());
    }
    let mut matches = track.devices().iter().enumerate().filter(|(_, d)| {
        d.enabled() && matches!(d.kind(), DeviceKind::Builtin(BuiltinKind::Shaper))
    });
    let Some((index, slot)) = matches.next() else {
        return Ok(None);
    };
    if matches.next().is_some() {
        return Err(
            "macros.M3: multiple enabled Shapers; set filter1.drive and address each insert by ID"
                .into(),
        );
    }
    let mut devices = track.devices().to_vec();
    devices[index] = (**slot)
        .clone()
        .with_params(
            slot.params()
                .clone()
                .with("drive_db", (normalized * 36.) as f32),
        )
        .into();
    Ok(Some(track.clone().with_devices(devices)))
}

fn object<'a>(
    v: &'a Value,
    path: &str,
    allowed: &[&str],
) -> Result<&'a Map<String, Value>, String> {
    let map = v
        .as_object()
        .ok_or_else(|| format!("{path}: expected object"))?;
    if let Some(key) = map.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(format!("{path}.{key}: unknown field"));
    }
    Ok(map)
}

fn controls(v: &Value) -> Result<&Map<String, Value>, String> {
    let set = v.as_object().ok_or("set: expected object")?;
    for (key, value) in set {
        if RATE_PATTERNS.contains(&key.as_str()) {
            if !value.is_null() {
                rizz_engine::modulators::rate_pattern(value, &format!("set.{key}"))?;
            }
            continue;
        }
        let desc = V1::get(key).ok_or_else(|| format!("set.{key}: unsupported control"))?;
        let valid = match desc.taper {
            Taper::Linear | Taper::Log => value.as_f64().is_some_and(|x| (0.0..=1.).contains(&x)),
            Taper::Integer => value
                .as_u64()
                .is_some_and(|n| (desc.min as u64..=desc.max as u64).contains(&n)),
            Taper::Choice(_) if desc.is_boolean() => value.is_boolean(),
            Taper::Choice(items) => value.as_str().is_some_and(|s| items.contains(&s)),
        };
        if !valid {
            return Err(format!("set.{key}: invalid value"));
        }
    }
    Ok(set)
}

fn routes(v: &Value) -> Result<&[Value], String> {
    let routes = v
        .as_array()
        .filter(|r| r.len() <= 16)
        .ok_or("route: expected up to 16 assignments")?;
    for (i, r) in routes.iter().enumerate() {
        let path = format!("route[{i}]");
        let fields = object(r, &path, &["slot", "source", "via", "dest", "depth"])?;
        if !r["slot"].as_u64().is_some_and(|s| (1..=16).contains(&s)) {
            return Err(format!("{path}.slot: expected 1..16"));
        }
        for key in ["source", "via"] {
            if (key == "source" || fields.contains_key(key)) && !r[key].is_string() {
                return Err(format!("{path}.{key}: expected source name"));
            }
        }
        if r["dest"].as_str().and_then(V1::destination).is_none() {
            return Err(format!("{path}.dest: unsupported destination"));
        }
        if !r["depth"]
            .as_f64()
            .is_some_and(|d| (-1.0..=1.).contains(&d))
        {
            return Err(format!("{path}.depth: expected -1..1"));
        }
    }
    Ok(routes)
}

fn previous_patch(raw: &str, banks: &mut RecipeBanks) -> Result<Value, String> {
    // The raw Saved decoder checks the byte cap, duplicate object fields,
    // decoded set keys and nested pattern fields *before* Value can lose them.
    banks.bind(raw).map_err(|e| format!("previous.{e}"))?;
    let v: Value = serde_json::from_str(raw).map_err(|e| format!("previous: {e}"))?;
    // Serde structs also accept positional sequences. The wire requires maps.
    object(&v, "previous", &["version", "set", "route", "preset"])?;
    if let Some(r) = v.get("route") {
        routes(r).map_err(|e| format!("previous.{e}"))?;
    }
    Ok(v)
}

/// Validate a self-contained original sound using the same wire contract as
/// subsequent edits. Its label is metadata, never an instruction to expand it.
///
/// # Errors
/// Reject malformed patches and labels that would impersonate factory sounds.
/// The recipe reader must already have rejected duplicate keys.
pub fn original_patch(value: &Value) -> Result<String, String> {
    let raw = value.to_string();
    let mut patch =
        previous_patch(&raw, &mut RecipeBanks::default()).map_err(|why| format!("patch: {why}"))?;
    if let Some(label) = patch["preset"].as_str() {
        if label.trim() != label || label.chars().any(char::is_control) {
            return Err("patch.preset: omit the label or use a name without surrounding spaces or control characters".into());
        }
        if presets::ALL
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(label))
        {
            return Err(
                "patch.preset: use an original label or select the factory preset directly".into(),
            );
        }
    }
    if let Some(routes) = patch.get_mut("route").and_then(Value::as_array_mut) {
        routes.sort_by_key(|r| r["slot"].as_u64());
    }
    patch.sort_all_objects();
    Ok(patch.to_string())
}

/// Prepare a complete v1 draft on a worker. Accept either an edit body or
/// a `forge` action; the caller resolves the track. Explicit preset selection
/// resets the patch. Otherwise merge `set` into existing overrides. Supplying
/// `route` replaces all slots (including old matrix depth overrides); `[]`
/// clears. New overrides are applied last. No host state is changed.
/// A null `lfoN.pattern` removes that pattern before binding, so the same
/// edit can select free Hz. Null is never stored in a patch.
///
/// # Errors
/// Reject malformed previous data, unsupported edits and patches that cannot
/// bind. The outer recipe reader must reject duplicate action keys.
pub fn patch(previous: Option<&str>, action: &Value) -> Result<String, String> {
    let fields = object(
        action,
        "forge",
        &["op", "track", "version", "preset", "macros", "set", "route"],
    )?;
    if fields.get("op").is_some_and(|op| op != "forge") {
        return Err("op: expected forge".into());
    }
    if fields
        .get("track")
        .is_some_and(|t| t.as_str().is_none_or(|s| s.trim().is_empty()))
    {
        return Err("track: expected name or UUID".into());
    }
    if fields.get("version").is_some_and(|v| v.as_u64() != Some(1)) {
        return Err("version: expected 1".into());
    }
    let set = fields.get("set").map(controls).transpose()?;
    let replacement = fields.get("route").map(routes).transpose()?;
    let preset = fields.get("preset");
    let macros = fields.get("macros");
    if macros.is_some() && preset.is_none() {
        return Err("macros: select a preset in this action".into());
    }
    if preset.is_none() && replacement.is_none() && set.is_none_or(Map::is_empty) {
        return Err("forge: expected preset, nonempty set or route".into());
    }
    let mut banks = RecipeBanks::default();
    let mut draft = previous
        .map(|s| previous_patch(s, &mut banks))
        .transpose()?
        .unwrap_or_else(|| json!({"version":1,"set":{}}));
    if let Some(name) = preset {
        draft = factory(name, macros)?;
    }
    if let Some(r) = replacement {
        draft["route"] = Value::Array(r.to_vec());
    }
    let params = draft["set"]
        .as_object_mut()
        .ok_or("previous.set: expected object")?;
    if replacement.is_some() {
        params.retain(|k, _| !k.starts_with("matrix."));
    }
    if let Some(updates) = set {
        for (key, value) in updates {
            if value.is_null() {
                // controls() admits null only for the four rate patterns.
                params.remove(key);
            } else {
                params.insert(key.clone(), value.clone());
            }
        }
    }
    if draft.get("route").is_none() {
        draft["route"] = json!([]);
    }
    // Validate in caller order so route error indices still point into the
    // submitted action. Only then canonicalize by the unique slot numbers.
    let raw = draft.to_string();
    if raw.len() > NativeInstrumentSlot::MAX_PATCH_BYTES {
        return Err("patch: exceeds 128 KiB".into());
    }
    banks.bind(&raw)?;
    if let Some(items) = draft["route"].as_array_mut() {
        items.sort_by_key(|r| r["slot"].as_u64());
    }
    draft.sort_all_objects();
    Ok(draft.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn j1_expansion_keeps_the_published_single_copy_patch() {
        let data: Value =
            serde_json::from_str(&patch(None, &json!({"preset":WOBBLE})).unwrap()).unwrap();
        assert_eq!(
            data,
            json!({"version":1,"preset":"Wobble 1/8T","set":{
            "osc1.table":"Basic","osc1.pos":0.5,"osc1.unison":1,"osc1.level":0.45,
            "filter1.mode":"low","filter1.cutoff":0.534,"filter1.resonance":0.35,
            "lfo1.global":true,"lfo1.origin":"transport","lfo1.shape":"sine",
            "lfo1.sync":"1/8T","lfo1.bipolar":true},
            "route":[{"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":0.32}]})
        );
    }

    #[test]
    fn embedded_labels_never_select_a_factory_sound_during_edits() {
        for name in [WOBBLE, "wobble 1/8T", "User / Réed"] {
            let saved = json!({"version":1,"preset":name,"set":{"osc1.level":0.125}});
            let edited =
                patch(Some(&saved.to_string()), &json!({"set":{"osc1.pos":0.25}})).unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&edited).unwrap(),
                json!({
                    "version":1,"preset":name,"set":{"osc1.level":0.125,"osc1.pos":0.25},"route":[]
                })
            );
            let error = patch(None, &json!({"preset":saved})).unwrap_err();
            assert!(
                error.contains("forge_presets") && error.contains("User presets"),
                "{error}"
            );
            if name != WOBBLE {
                let error = patch(None, &saved).unwrap_err();
                assert!(
                    error.contains(name) && error.contains("User presets"),
                    "{error}"
                );
            }
        }
    }

    #[test]
    fn macro_edits_require_explicit_compatible_preset_and_closed_ranges() {
        for a in [
            json!({"macros":{"M2":0.5},"set":{"osc1.pos":0.1}}),
            json!({"preset":WOBBLE,"macros":{}}),
            json!({"preset":WOBBLE,"macros":{"M1":null}}),
            json!({"preset":WOBBLE,"macros":{"M3":1.01}}),
            json!({"preset":WOBBLE,"macros":{"M2":-0.01}}),
            json!({"preset":WOBBLE,"macros":{"M4":"0.5"}}),
            json!({"preset":WOBBLE,"macros":{"M5":1}}),
            json!({"preset":"Copper Kite","macros":{"M1":0.1}}),
        ] {
            assert!(patch(None, &a).unwrap_err().starts_with("macros"), "{a}");
        }
    }

    #[test]
    fn only_pattern_edits_accept_null_and_saved_patterns_remain_strict() {
        let pattern = json!({"steps":[{"length":"1/4","rate":"1/8T"}]});
        let mut inherited = json!({"macro7":0.75});
        for key in RATE_PATTERNS {
            inherited[key] = pattern.clone();
        }
        let raw = patch(None, &json!({"set":inherited})).unwrap();
        let mut reset = json!({});
        for key in RATE_PATTERNS {
            reset[key] = Value::Null;
        }
        let result = patch(Some(&raw), &json!({"set":reset})).unwrap();
        let data: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(data["set"], json!({"macro7":0.75}));
        for key in [
            "lfo1.rate",
            "lfo1.sync",
            "lfo01.pattern",
            "lfo5.pattern",
            "macro7",
        ] {
            let error = patch(Some(&raw), &json!({"set":{(key):null}})).unwrap_err();
            assert!(error.contains(&format!("set.{key}")), "{error}");
        }
        let malformed = r#"{"version":1,"set":{"lfo1.pattern":null}}"#;
        assert!(patch(Some(malformed), &json!({"set":reset})).is_err());
    }

    #[test]
    fn raw_previous_cannot_hide_duplicates_or_be_overwritten_by_a_reset() {
        let reset = json!({"preset":WOBBLE});
        for bad in [
            r#"{"version":1,"versi\u006fn":1,"set":{}}"#,
            r#"{"version":1,"set":{"macro1":0,"macro\u0031":1}}"#,
            r#"{"version":1,"set":{"lfo1.pattern":{"steps":[{"rate":"hold","r\u0061te":"1/8","length":"1/4"}]}}}"#,
            r#"{"version":1,"set":{},"route":[{"slot":1,"source":"key","dest":"osc1.pos","depth":0,"de\u0070th":1}]}"#,
            r#"{"version":1,"set":{},"route":[[1,"key","velocity","osc1.pos",1]]}"#,
            r#"{"version":2,"set":{}}"#,
            r#"{"version":1,"set":{"fx.1.mix":0.5}}"#,
        ] {
            assert!(
                patch(Some(bad), &reset)
                    .unwrap_err()
                    .starts_with("previous"),
                "{bad}"
            );
        }
        let mut raw = r#"{"version":1,"set":{}}"#.to_owned();
        raw.push_str(&" ".repeat(NativeInstrumentSlot::MAX_PATCH_BYTES - raw.len()));
        patch(Some(&raw), &reset).unwrap();
        raw.push(' ');
        assert!(patch(Some(&raw), &reset).unwrap_err().contains("128 KiB"));
    }

    #[test]
    fn rejects_malformed_fields_with_paths() {
        for (a, path) in [
            (json!({}), "forge"),
            (json!({"set":{}}), "forge"),
            (json!({"preset":"wobble 1/8T"}), "preset"),
            (json!({"version":2,"route":[]}), "version"),
            (json!({"set":null}), "set"),
            (json!({"track":false,"preset":WOBBLE}), "track"),
            (json!({"op":"other","preset":WOBBLE}), "op"),
            (json!({"preset":WOBBLE,"path":"test"}), "forge.path"),
            (json!({"set":{"osc1.table":"Basic "}}), "set.osc1.table"),
            (json!({"set":{"matrix.1.depth":1}}), "set.matrix.1.depth"),
            (json!({"set":{"lfo1.origin":"free"}}), "set.lfo1.origin"),
            (
                json!({"set":{"lfo1.global":true,"lfo1.origin":"note"}}),
                "set.lfo1.global",
            ),
            (
                json!({"set":{"lfo1.pattern":{"steps":[{"length":"1/8","rate":"1/3"}]}}}),
                "set.lfo1.pattern.steps[0].rate",
            ),
            (json!({"route":[{}]}), "route[0].slot"),
            (
                json!({"route":[{"slot":1,"source":"velocity","dest":"lfo1.rate","depth":1}]}),
                "route[0].dest",
            ),
        ] {
            let err = patch(None, &a).unwrap_err();
            assert!(err.contains(path), "{path}: {err}");
        }
    }
}
