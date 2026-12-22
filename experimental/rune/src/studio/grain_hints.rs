//! Optional, data-only Manifold presentation pilot. The embedded MIT golden
//! fixture is from ShamanicArts/manifold c88bc82452d7f34c17efad4df7747f45ab4a68b6
//! (crates/manifold-pack-spectral/tests/fixtures). It cannot add controls,
//! supply parameter values, change the DSP domain or load project resources.
use serde_json::Value;

const SOURCE: &str = include_str!("../../fixtures/granulator_presentation_v1.json");

pub struct Hints {
    pub title: String,
    pub help: [String; 4],
}

pub fn load() -> Option<Hints> {
    let data = serde_json::from_str(SOURCE).ok()?;
    validate(&data)
}

fn caption(value: &Value, limit: usize) -> Option<String> {
    let s = value.as_str()?.trim();
    (!s.is_empty() && s.len() <= limit && !s.chars().any(char::is_control)).then(|| s.to_owned())
}

fn validate(data: &Value) -> Option<Hints> {
    const DEVICE: &str = "manifold/granulator";
    let spec = &data["presentation"];
    let descriptor = &data["descriptor"];
    if spec["schema_version"] != 1
        || spec["device_type_id"] != DEVICE
        || descriptor["typeId"] != DEVICE
        || descriptor["version"] != "0.1.0"
        || spec["device_version"] != descriptor["version"]
    {
        return None;
    }
    let [cloud] = spec["visuals"].as_array()?.as_slice() else {
        return None;
    };
    if cloud["kind"] != "granular_cloud"
        || cloud["coord_space"] != "full_supplied_buffer"
        || cloud["max_snapshots"] != 64
        || cloud["spray_span_fraction"].as_f64()? != 0.2
    {
        return None;
    }
    let mut help = [const { String::new() }; 4];
    // The selected source-only adapter owns these four bindings. Never infer
    // a binding from label text, array order, or an upstream widget name.
    for (out, (id, key, binding)) in help.iter_mut().zip([
        (2, "position", "position_param_id"),
        (4, "spray", "spray_param_id"),
        (9, "regionStart", "region_start_param_id"),
        (10, "regionEnd", "region_end_param_id"),
    ]) {
        let mut params = spec["parameters"]
            .as_array()?
            .iter()
            .filter(|p| p["param_id"] == id);
        let param = params.next()?;
        let mut defs = descriptor["parameters"]
            .as_array()?
            .iter()
            .filter(|p| p["id"] == id);
        let def = defs.next()?;
        let mut modes = param["mode_roles"]
            .as_array()?
            .iter()
            .filter(|m| m["mode"] == "source-only");
        let role = modes.next().map_or(&param["role"], |m| &m["role"]);
        if params.next().is_some()
            || defs.next().is_some()
            || modes.next().is_some()
            || role != "user"
            || cloud["bindings"][binding] != id
            || def["name"] != key
            || def["discrete"] != false
            || def["min"].as_f64()? != 0.
            || def["max"].as_f64()? != 1.
            || param["scale"]["kind"] != "linear"
            || param["unit"] != "%"
            || param["display_scale"].as_f64()? != 100.
        {
            return None;
        }
        *out = caption(&param["help"], 200)?;
    }
    Some(Hints {
        title: caption(&cloud["label"], 32)?,
        help,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_hints_fail_closed_on_mismatched_domains_roles_or_schema() {
        let data: Value = serde_json::from_str(SOURCE).unwrap();
        assert_eq!(load().unwrap().title, "Grain Cloud");
        for path in [
            "/presentation/schema_version",
            "/presentation/visuals/0/bindings/spray_param_id",
            "/presentation/parameters/9/mode_roles/0/role",
            "/descriptor/parameters/2/max",
        ] {
            let mut changed = data.clone();
            *changed.pointer_mut(path).unwrap() = Value::Null;
            assert!(validate(&changed).is_none(), "{path}");
        }
    }
}
