//! Discovery describes recipe inputs, before names and shorthand are
//! resolved into the stricter, fully specified persistence format.
use super::{Value, json, number};

pub(super) fn division() -> Value {
    json!({"type":"string","pattern":"^1/(1|2|4|8|16|32|64)[DT]?$"})
}

pub(super) fn source(track: &Value) -> Value {
    let mut sync = division();
    sync["default"] = json!("1/4");
    let pattern = json!({"type":"object","additionalProperties":false,"required":["steps"],
    "properties":{"mode":{"enum":["reset","continuous"],"default":"reset"},
        "steps":{"type":"array","minItems":1,"maxItems":32,"items":{
            "type":"object","additionalProperties":false,"required":["length","rate"],
            "properties":{"length":division(),"rate":{"oneOf":[division(),{"const":"hold"}]}}
        }}}});
    let step = json!({"type":"object","additionalProperties":false,"required":["value"],
        "properties":{"value":number(-1.,1.),
            "glide":{"type":"number","minimum":0,"maximum":1,"default":0},
            "probability":{"type":"number","minimum":0,"maximum":1,"default":1}}});
    json!({"type":"object","oneOf":[
        {"type":"object","additionalProperties":false,"required":["type"],"properties":{
            "type":{"const":"lfo"},"sync":sync,"pattern":pattern,
            "depth_window":{"type":"object","additionalProperties":false,"required":["start_tick","end_tick"],
                "description":"Anchor step one at start_tick; stop before end_tick, which must be later.",
                "properties":{"start_tick":{"type":"integer","minimum":0,"maximum":999999999},"end_tick":{"type":"integer","minimum":1,"maximum":1000000000}}},
            "shape":{"enum":["sine","triangle","saw_up","saw_down","square","sample_hold","smooth_random"],"default":"sine"},
            "retrigger":{"const":"transport","default":"transport"},"phase_deg":number(0.,360.)}},
        {"type":"object","additionalProperties":false,"required":["type","steps"],"properties":{
            "type":{"const":"steps"},"sync":sync,"swing":{"type":"number","minimum":0,"maximum":0.6,"default":0},
            "steps":{"type":"array","minItems":2,"maxItems":64,"items":{"oneOf":[number(-1.,1.),step]}}}},
        {"type":"object","additionalProperties":false,"required":["type","from"],"properties":{
            "type":{"const":"follower"},"from":track,"focus_hz":number(20.,20000.),
            "attack_ms":{"type":"number","minimum":0.1,"maximum":500,"default":10},
            "release_ms":{"type":"number","minimum":1,"maximum":2000,"default":100},
            "gain_db":{"type":"number","minimum":-24,"maximum":24,"default":0}}}
    ]})
}

pub(super) fn generator(tick: &Value) -> Value {
    json!({"type":"object","additionalProperties":false,
        "description":"Inclusive tick range, plain units, up to 1024 points. Steps are normalized fractions between min and max.",
        "required":["shape","from_tick","to_tick","period","min","max"],
        "properties":{"shape":{"enum":["sine","triangle","ramp_up","ramp_down","square","steps"]},
            "from_tick":tick,"to_tick":tick,"period":{"oneOf":[division(),{"const":"span","description":"One ramp across the inclusive range"}]},"min":{"type":"number"},"max":{"type":"number"},
            "steps":{"type":"array","minItems":2,"maxItems":64,"items":number(0.,1.)}},
        "allOf":[{"if":{"properties":{"period":{"const":"span"}}},"then":{"properties":{"shape":{"enum":["ramp_up","ramp_down"]}}}}],
        "if":{"properties":{"shape":{"const":"steps"}}},
        "then":{"required":["steps"]},"else":{"not":{"required":["steps"]}}})
}

pub(super) fn alternatives(mut action: Value) -> Value {
    action["oneOf"] = json!([
        {"required":["lane","points"],"properties":{"target":false,"generator":false}},
        {"required":["target","points"],"properties":{"lane":false,"generator":false}},
        {"required":["target","generator"],"properties":{"lane":false,"points":false}}
    ]);
    action
}
