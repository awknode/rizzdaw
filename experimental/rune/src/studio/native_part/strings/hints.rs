//! Optional P4a copy, from ShamanicArts/manifold (MIT), commit
//! 867338f14de3c0e2e084485b14be223a51962b32, byte-identical to
//! crates/manifold-pack-synth/tests/fixtures/plucked_string_presentation_v1.json.
//! Only captions leave this adapter. UIW11 owns gestures and the host owns
//! saved values, voice input, attack and the interpretation of zero pressure.
use super::ui::descriptor::{PARAMS, TYPE_ID, VERSION};
use serde_json::Value;
use std::sync::OnceLock;

const SOURCE: &str = include_str!("../../../../fixtures/plucked-string_presentation_v1.json");

pub(super) struct Hint {
    pub label: String,
    pub help: String,
}

pub(super) struct Hints {
    pub title: String,
    pub summary: String,
    pub params: [Hint; 7],
}

pub(super) fn load() -> Option<&'static Hints> {
    static CACHE: OnceLock<Option<Hints>> = OnceLock::new();
    CACHE
        .get_or_init(|| validate(&serde_json::from_str(SOURCE).ok()?))
        .as_ref()
}

fn caption(v: &Value, limit: usize) -> Option<String> {
    let s = v.as_str()?;
    (!s.trim().is_empty()
        && s.len() <= limit
        && s.bytes().all(|b| b.is_ascii_graphic() || b == b' '))
    .then(|| s.to_owned())
}

// Binding is by numeric ID, never array position or presentation label.
fn index<'a>(rows: &'a Value, field: &str) -> Option<[&'a Value; 9]> {
    let mut slots = [None; 9];
    for row in rows.as_array()? {
        let id = usize::try_from(row[field].as_u64()?).ok()?;
        if slots.get_mut(id)?.replace(row).is_some() {
            return None;
        }
    }
    slots
        .into_iter()
        .collect::<Option<Vec<_>>>()?
        .try_into()
        .ok()
}

fn validate(data: &Value) -> Option<Hints> {
    let spec = &data["presentation"];
    let descriptor = &data["descriptor"];
    let ownership = &data["host_ownership_notes"];
    if data["fixture_kind"] != "manifold_device_presentation_golden_v1"
        || data["license"] != "MIT"
        || data["step_units"] != "raw_factory"
        || spec["schema_version"] != 1
        || descriptor["schemaVersion"] != 1
        || spec["device_type_id"] != TYPE_ID
        || descriptor["typeId"] != TYPE_ID
        || spec["device_version"] != VERSION
        || descriptor["version"] != VERSION
        || spec["title"] != descriptor["displayName"]
        || !spec["visuals"].as_array()?.is_empty()
        || !ownership["host_attack_ids_in_spec"].as_array()?.is_empty()
        || ownership["poly_voice_exposed_ids"] != serde_json::json!([1, 2, 3, 4, 5, 6, 7])
        || ownership["poly_voice_internal_ids"] != serde_json::json!([0, 8])
    {
        return None;
    }
    let groups = spec["groups"].as_array()?;
    if groups.len() != 3
        || ["voice", "string", "output"]
            .iter()
            .any(|&id| !groups.iter().any(|g| g["id"] == id))
    {
        return None;
    }
    let defs = index(&descriptor["parameters"], "id")?;
    let hints = index(&spec["parameters"], "param_id")?;
    let mut params = Vec::with_capacity(PARAMS.len());
    for (id, (def, hint)) in defs.into_iter().zip(hints).enumerate() {
        let (key, min, max, default) = match id {
            0 => ("freqHz", 20., 8000., 220.),
            8 => ("trigger", 0., 1., 0.),
            _ => {
                let p = &PARAMS[id - 1];
                if usize::from(p.index) != id {
                    return None;
                }
                (p.key, p.min, p.max, p.default)
            }
        };
        let (group, widget, unit, display_scale) = match id {
            0 => ("voice", "knob", "Hz", 1.),
            1 => ("string", "knob", "s", 1.),
            3 => ("string", "slider", "%", 100.),
            6 => ("output", "knob", "%", 100.),
            7 => ("output", "slider", "x", 1.),
            8 => ("voice", "toggle", "", 1.),
            _ => ("string", "knob", "%", 100.),
        };
        let scale = if id <= 1 { "logarithmic" } else { "linear" };
        if def["name"] != key
            || def["discrete"] != (id == 8)
            || def["unit"] != ""
            || def["min"].as_f64()? as f32 != min
            || def["max"].as_f64()? as f32 != max
            || def["default"].as_f64()? as f32 != default
            || hint["role"] != "user"
            || hint["group_id"] != group
            || hint["widget"] != widget
            || hint["scale"]["kind"] != scale
            || hint["unit"] != unit
            || hint["display_scale"].as_f64()? != display_scale
            || hint["step"]["units"] != "raw_factory"
        {
            return None;
        }
        let roles = hint["mode_roles"].as_array()?;
        if matches!(id, 0 | 8) {
            let [role] = roles.as_slice() else {
                return None;
            };
            if role["mode"] != "poly-voice" || role["role"] != "internal" {
                return None;
            }
            continue;
        }
        // These are advisory raw-unit increments, not UIW11 step sizes.
        let coarse = hint["step"]["coarse"].as_f64()?;
        let fine = hint["step"]["fine"].as_f64()?;
        if !roles.is_empty()
            || !hint["choices"].as_array()?.is_empty()
            || fine <= 0.
            || coarse < fine
            || coarse > f64::from(max - min)
        {
            return None;
        }
        let label = caption(&hint["label"], 24)?;
        // All seven known P4a captions match the host labels except case.
        if !label.eq_ignore_ascii_case(PARAMS[id - 1].label) {
            return None;
        }
        params.push(Hint {
            label,
            help: caption(&hint["help"], 200)?,
        });
    }
    Some(Hints {
        title: caption(&spec["title"], 32)?,
        summary: caption(&spec["summary"], 200)?,
        params: params.try_into().ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn presentation_order_cannot_retarget_the_saved_controls() {
        let mut data: Value = serde_json::from_str(SOURCE).unwrap();
        data["descriptor"]["parameters"]
            .as_array_mut()
            .unwrap()
            .reverse();
        data["presentation"]["parameters"]
            .as_array_mut()
            .unwrap()
            .rotate_left(4);
        let hints = validate(&data).unwrap();
        assert_eq!(load().unwrap().title, "Plucked String");
        assert_eq!(hints.params[2].label, "Pick Position");
        assert!(hints.params[2].help.contains("comb-notch"));
        assert_eq!(hints.params[4].label, "Bow Pressure");
        assert_eq!(hints.params[6].label, "Level");
    }

    #[test]
    fn unsupported_incomplete_or_spoofed_hints_fall_back_as_a_unit() {
        let source: Value = serde_json::from_str(SOURCE).unwrap();
        for (path, spoof) in [
            ("/presentation/schema_version", json!(99)),
            ("/descriptor/schemaVersion", json!("1")),
            (
                "/presentation/device_type_id",
                json!("manifold/bowed-string"),
            ),
            ("/descriptor/version", json!("0.2.0")),
            ("/descriptor/parameters/3/id", json!("3")),
            ("/descriptor/parameters/3/name", json!("bowPressure")),
            ("/descriptor/parameters/5/discrete", json!(true)),
            ("/descriptor/parameters/7/max", json!(1.0)),
            ("/presentation/groups/1/id", json!("voice")),
            ("/presentation/parameters/4/step/coarse", Value::Null),
            ("/presentation/parameters/3/param_id", json!(5)),
            ("/presentation/parameters/5/unit", json!("dB")),
            ("/presentation/parameters/5/display_scale", json!(1)),
            ("/presentation/parameters/1/scale/kind", json!("linear")),
            (
                "/presentation/parameters/8/mode_roles/0/role",
                json!("user"),
            ),
            ("/presentation/parameters/0/mode_roles", json!([])),
            (
                "/presentation/parameters/5/mode_roles",
                json!([{"mode":"poly-voice","role":"internal"}]),
            ),
            ("/presentation/parameters/5/label", json!("Attack")),
            ("/presentation/parameters/5/help", json!("line\nbreak")),
            ("/presentation/parameters/6/help", Value::Null),
            ("/host_ownership_notes/host_attack_ids_in_spec", json!([8])),
            ("/presentation/visuals", json!([{"kind":"unsupported"}])),
        ] {
            let mut data = source.clone();
            *data.pointer_mut(path).unwrap() = spoof;
            assert!(validate(&data).is_none(), "accepted {path}");
        }
    }
}
