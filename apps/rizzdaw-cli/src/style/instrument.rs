//! A pack authors a named factory sound with self-contained overrides.
//! Validation exercises the actual Forge and modulation decoders before IO.
use super::{Result, Value, array, json, text};
use rizz_core::{Document, ProjectId, ProjectMeta, Rgb, Track, TrackId};

/// An automate edit replaces the entire lane. Expand each A7 span separately
/// then publish all linear endpoints together so earlier builds survive.
pub(super) fn rise(role: &str, spans: impl Iterator<Item = (i64, i64)>) -> Result<Value> {
    let scratch = Track::new(TrackId::new(), role, Rgb::new(95, 175, 201));
    let mut points = Vec::new();
    for (start, end) in spans {
        let action = json!({"op":"automate","track":role,"target":"forge:filter1.cutoff",
            "generator":{"shape":"ramp_up","period":"span","from_tick":start,"to_tick":end-1,"min":160,"max":14000}});
        let track = crate::agent::style_cutoff(&scratch, &action)?;
        let bank = rizz_engine::forge_node::lanes::Lanes::read(&track)?;
        for p in &bank.lanes.first().ok_or("missing rise lane")?.points {
            points.push(json!({"tick":p.tick,"value":p.value}));
        }
    }
    let action =
        json!({"op":"automate","track":role,"target":"forge:filter1.cutoff","points":points});
    crate::agent::style_cutoff(&scratch, &action)?;
    Ok(action)
}

pub(super) fn actions(row: &Value, actions: &mut Vec<Value>) -> Result<()> {
    let role = text(&row["role"]);
    let Some(spec) = row["source"].get("forge") else {
        if row.get("modulators").is_some() {
            return Err(format!("{role}.modulators: require a Forge source"));
        }
        return Ok(());
    };
    let mut patch = spec.clone();
    // Version belongs to the pack input; the action inherits recipe v1.
    patch
        .as_object_mut()
        .ok_or("Expected Forge object")?
        .remove("version");
    patch["op"] = json!("forge");
    patch["track"] = json!(role);
    rizzdaw_cli::forge_edit::patch(None, &patch)
        .map_err(|e| format!("{role}.source.forge: {e}"))?;
    actions.push(patch);
    if row.get("modulators").is_none() {
        return Ok(());
    }
    let mut track = Track::new(TrackId::new(), role, Rgb::new(95, 175, 201));
    let doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Style check",
        "2026-01-01T00:00:00Z",
        env!("CARGO_PKG_VERSION"),
    ))
    .with_track(track.clone().into());
    for (i, motion) in array(&row["modulators"]).iter().enumerate() {
        let mut action = motion.clone();
        action["op"] = json!("modulate");
        action["track"] = json!(role);
        track = crate::agent::style_motion(&doc, &track, &action)
            .map_err(|e| format!("{role}.modulators[{i}]: {e}"))?;
        actions.push(action);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{generate, parse};

    #[test]
    fn style_uses_real_factory_patterns_and_local_motion_after_clip_edits() {
        let mut pack = parse(include_bytes!(
            "../../../../examples/styles/minimal/style.json"
        ))
        .unwrap();
        let role = pack["tracks"][0]["role"].clone();
        let pattern = json!({"mode":"reset","steps":[{"length":"1/4","rate":"1/8T"},{"length":"1/4","rate":"1/16"}]});
        pack["tracks"][0]["source"]["forge"] =
            json!({"version":1,"preset":"Crosswalk","set":{"lfo1.pattern":pattern}});
        pack["tracks"][0]["modulators"] = json!([{"source":{"type":"lfo","sync":"1/4"},"targets":[{"param":"forge:osc1.pos","depth":0.25}]}]);
        let plan = generate(&pack, 7).unwrap();
        assert_eq!(plan, generate(&pack, 7).unwrap());
        let actions = array(&plan["recipe"]["actions"]);
        let [.., forge, motion] = actions else {
            panic!("Expected Forge with modulation")
        };
        assert_eq!(forge["op"], "forge");
        assert_eq!(forge["track"], role);
        assert_eq!(forge["set"]["lfo1.pattern"], pattern);
        assert_eq!(motion["op"], "modulate");
        assert_eq!(motion["track"], role);
        for (path, value) in [
            ("/source/forge/preset", json!("Not a preset")),
            ("/source/forge/set/lfo1.pattern/steps/0/rate", json!("1/0")),
            ("/modulators/0/source/sync", json!("1/0")),
            ("/modulators/0/source/type", json!("follower")),
            ("/modulators/0/targets/0/param", json!("forge:osc1.unison")),
            ("/modulators/0/targets/0/depth", json!(1.1)),
        ] {
            let mut invalid = pack.clone();
            *invalid["tracks"][0].pointer_mut(path).unwrap() = value;
            assert!(generate(&invalid, 7).is_err(), "{path}");
        }
        pack["tracks"][0]["source"]
            .as_object_mut()
            .unwrap()
            .remove("forge");
        assert!(generate(&pack, 7).is_err());
    }
}
