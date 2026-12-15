//! A template is a phrase, a bounded parameter schema and a binding rule.
//! Add variants as rows. Only the binder interprets rules; selector strings
//! are never evaluated or interpolated into a recipe. Insert controls accept
//! numeric constants or a `$name` referring to an integer parameter.
use serde_json::{Value, json};

fn track(default: &str) -> Value {
    json!({"type":"track","default":default})
}

fn integer(min: i64, max: i64, default: i64) -> Value {
    json!({"type":"integer","min":min,"max":max,"default":default})
}

pub(crate) fn catalog() -> Value {
    let last = 1_000_000_000 / super::BAR;
    let intents = [
        json!({"id":"harder-drop","phrase":"make the drop hit harder",
            "scope":"Raise whole kick clips inside the drop to an absolute gain floor. Check headroom with review.",
            "params":{"track":track("Kick"),"first":integer(1,last,25),"bars":integer(1,64,16),"gain_db":integer(1,3,2)},
            "rule":"clip_floor"}),
        json!({"id":"add-fill","phrase":"add a fill before bar 33",
            "scope":"Move the single short clip on a dedicated Fill track to end at the given bar. Does not copy or synthesize audio.",
            "params":{"track":track("Fill"),"before":integer(2,last,33)},"rule":"place_fill"}),
        json!({"id":"sidechain-bass","phrase":"sidechain the bass to the kick",
            "scope":"Set a minimum duck amount on overlapping tracks; preserve an existing detector and its timing.",
            "params":{"track":track("Bass"),"key":track("Kick"),"depth_db":integer(1,12,6)},"rule":"duck"}),
        json!({"id":"talking-bass","phrase":"make the bass talk",
            "scope":"Add a whole-track vowel wobble to Forge or a fresh Auto Filter. Depth is in percent.",
            "params":{"track":track("Bass"),"depth":integer(1,100,60)},
            "rule":"vowel","pattern":["1/8","1/8T","1/16","1/8T"]}),
        json!({"id":"clear-mud","phrase":"clear the mud",
            "scope":"Cut low mids with a new bell EQ across one track. Confirm the choice by listening.",
            "params":{"track":track("Bass"),"hz":integer(180,450,280),"cut_db":integer(-6,-1,-3)},
            "rule":"insert","device":"builtin.equalizer","controls":{
                "band3_enabled":1,"band3_mode":0,"band3_freq_hz":"$hz","band3_gain_db":"$cut_db","band3_q":1}}),
        json!({"id":"widen-chorus","phrase":"widen the chorus",
            "scope":"Widen an isolated stereo Chorus track, keeping the low end centered. Does not infer section boundaries.",
            "params":{"track":track("Chorus"),"width":integer(101,140,120)},
            "rule":"insert","device":"builtin.imager","stereo":true,
            "controls":{"width":"$width","mono_bass_hz":120}}),
        json!({"id":"half-time","phrase":"half-time the drums",
            "scope":"K8: move snares to beat three and thin kicks in the saved Studio drum draft only. Printed arrangement clips are unchanged.",
            "params":{},"rule":"half_time"}),
        json!({"id":"add-build","phrase":"add a build",
            "scope":"Start a noise rise and editable snare roll at the given bar. Choose four or eight bars.",
            "params":{"first":integer(1,last,17),"bars":{"type":"integer","choices":[4,8],"default":8}},
            "rule":"build"}),
    ];
    json!({"version":1,"dry_run":true,"selectors":"Exact unique track names or UUIDs; bars are one-based in 4/4.","intents":intents})
}

pub(super) fn parameters(template: &Value, raw: &[String]) -> Result<Value, String> {
    let schema = template["params"]
        .as_object()
        .ok_or("missing intent schema")?;
    let mut args = json!({});
    for arg in raw {
        let (key, value) = arg.split_once('=').ok_or("expected name=value")?;
        let spec = schema.get(key).ok_or("unknown intent parameter")?;
        if args.get(key).is_some() {
            return Err(format!("duplicate parameter {key}"));
        }
        args[key] = match spec["type"].as_str() {
            Some("track")
                if !value.trim().is_empty()
                    && value.chars().count() <= 128
                    && !value.chars().any(char::is_control) =>
            {
                json!(value)
            }
            Some("track") => return Err(format!("{key}: expected a track name or UUID")),
            Some("integer") => {
                let n = value
                    .parse::<i64>()
                    .map_err(|_| format!("{key}: expected an integer"))?;
                let allowed = if let Some(options) = spec["choices"].as_array() {
                    options.iter().any(|x| x.as_i64() == Some(n))
                } else {
                    (spec["min"].as_i64().ok_or("missing minimum")?
                        ..=spec["max"].as_i64().ok_or("missing maximum")?)
                        .contains(&n)
                };
                if !allowed {
                    return Err(format!("{key}: outside the allowed values in intents"));
                }
                json!(n)
            }
            _ => return Err("unknown intent parameter type".into()),
        };
    }
    for (key, spec) in schema {
        if args.get(key).is_none() {
            args[key] = spec["default"].clone();
        }
    }
    Ok(args)
}
