use rizz_engine::forge_live::{
    BEND, PARAM_COUNT, PRESSURE, PROGRAM, RecipeStateClass, SUSTAIN, WHEEL, decode_session_state,
    encode_session_state, patch_parameters,
};
use serde_json::json;

fn scalar_index(key: &str) -> usize {
    [
        "filter1.cutoff",
        "filter2.cutoff",
        "osc1.pos",
        "osc2.pos",
        "osc1.level",
        "osc2.level",
        "glide.time",
    ]
    .into_iter()
    .position(|candidate| candidate == key)
    .expect("hosted scalar")
}

fn set_scalar(params: &mut [f64; PARAM_COUNT], key: &str, physical: f64) -> serde_json::Value {
    let index = scalar_index(key);
    let descriptor = rizz_dsp::forge::params::DESCRIPTORS[index];
    let normalized = descriptor.normalize(physical).expect("in range");
    params[index] = normalized;
    json!({
        "index":index,
        "key":key,
        "physical":physical,
        "normalized":normalized,
        "readout":format!("{physical:.3} {}",descriptor.unit),
    })
}

fn move_state(
    bass: bool,
    base: [f64; PARAM_COUNT],
    scalar_edits: &[(&str, f64)],
    wheel: f64,
    pressure: f64,
    bend: f64,
    sustain: f64,
) -> ([f64; PARAM_COUNT], Vec<serde_json::Value>) {
    let mut params = base;
    let mut edits = Vec::new();
    for (key, physical) in scalar_edits {
        edits.push(set_scalar(&mut params, key, *physical));
    }
    params[WHEEL] = wheel;
    params[PRESSURE] = pressure;
    params[BEND] = bend;
    params[SUSTAIN] = sustain;
    edits.push(json!({"index":WHEEL,"key":"wheel","physical":wheel,"normalized":wheel,"readout":format!("{:.0}%",wheel*100.0)}));
    edits.push(json!({"index":PRESSURE,"key":"pressure","physical":pressure,"normalized":pressure,"readout":format!("{:.0}%",pressure*100.0)}));
    edits.push(json!({"index":BEND,"key":"bend","physical":bend*2.0-1.0,"normalized":bend,"readout":format!("{:+.0}%",(bend*2.0-1.0)*100.0)}));
    edits.push(json!({"index":SUSTAIN,"key":"sustain","physical":sustain,"normalized":sustain,"readout":if sustain>=0.5{"on"}else{"off"}}));
    let _ = bass;
    (params, edits)
}

fn sequence(name: &str, final_edits: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let mut rows = Vec::new();
    for (step, edit) in final_edits.iter().enumerate() {
        rows.push(json!({
            "order":step+1,
            "gesture":if name.starts_with('L') {"settle-in"}else{"open-up"},
            "control":edit["key"],
            "toNormalized":edit["normalized"],
            "toPhysical":edit["physical"],
            "readout":edit["readout"],
        }));
    }
    rows
}

fn main() -> Result<(), String> {
    let patch_file = "expressive-patches/glass-velocity-keys.patch.json";
    let text = std::fs::read_to_string(patch_file).map_err(|e| e.to_string())?;
    let patch_value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let patch_json = serde_json::to_string(&patch_value).map_err(|e| e.to_string())?;
    let opening = patch_parameters(&patch_json);
    let cases = [
        (
            "Low Bend Sustain",
            move_state(
                true,
                opening,
                &[
                    ("filter1.cutoff", 620.0),
                    ("osc1.pos", 0.18),
                    ("osc1.level", 0.65),
                    ("glide.time", 0.03),
                ],
                0.82,
                0.68,
                0.31,
                1.0,
            ),
        ),
        (
            "High Bend Dry",
            move_state(
                false,
                opening,
                &[
                    ("filter1.cutoff", 3400.0),
                    ("osc1.pos", 0.72),
                    ("osc2.level", 0.24),
                    ("glide.time", 0.0),
                ],
                0.18,
                0.22,
                0.79,
                0.0,
            ),
        ),
    ];
    let mut rows = Vec::new();
    for (name, (params, edits)) in cases {
        let encoded = encode_session_state(&patch_json, params, RecipeStateClass::Exact)
            .map_err(|e| format!("encode: {e:?}"))?;
        let decoded =
            decode_session_state(encoded.as_bytes()).map_err(|e| format!("decode: {e:?}"))?;
        let default = opening;
        let changed_indices = params
            .iter()
            .enumerate()
            .filter(|(index, value)| **value != default[*index])
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        rows.push(json!({
            "name":name,
            "patch":"Glass Velocity Keys",
            "moveSequence":sequence(name,&edits),
            "finalExposedState":edits,
            "changedIndices":changed_indices,
            "untouchedSafetyIndices":{"program":params[PROGRAM],"allNotesOff":params[11],"panic":params[12]},
            "nonDefault":params!=default,
            "usesOnlyCurrentlyExposedControls":true,
            "stateBytes":encoded.len(),
            "recall":{
                "patchJsonExact":decoded.patch_json==patch_json,
                "paramsExact":decoded.params==params,
                "nonDefaultRecalled":decoded.params!=default,
                "recipeStateExact":decoded.recipe_state==RecipeStateClass::Exact,
                "changedIndicesRecalled":decoded.params.iter().enumerate().filter(|(index,value)|**value!=default[*index]).map(|(index,_)|index).collect::<Vec<_>>(),
            }
        }));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw85-86-performance-recall",
            "schema":1,
            "exposedControlInventory":"shared semantic bank: 7 hosted scalars indices0–6 plus wheel7/pressure8/bend9/sustain10/all-notes-off11/panic12/program13; musical moves use only indices0–10 and leave safety/program untouched",
            "cases":rows,
            "boundaries":[
                "control-state and recall evidence only; no audio/listening or commercial-host claim",
                "no hidden patch key is edited; scalar moves are represented only in the currently exposed normalized control bank",
                "host adapter remains responsible for begin/perform/end automation gestures and byte-stream framing"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
