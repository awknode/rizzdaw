use serde_json::{Value, json};

fn read_json(path: &str) -> Result<Value, String> {
    serde_json::from_str(&std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?)
        .map_err(|e| format!("{path}: {e}"))
}

fn lead_notes(recipe: &Value) -> Result<&[Value], String> {
    recipe["actions"]
        .as_array()
        .and_then(|actions| {
            actions
                .iter()
                .find(|action| action["op"] == "notes" && action["track"] == "Lead")
        })
        .and_then(|action| action["notes"].as_array())
        .map(Vec::as_slice)
        .ok_or_else(|| "missing Lead notes action".into())
}

fn main() -> Result<(), String> {
    let c4 = read_json("song-sketch/fw121-gold-finch-c4-note-recipe.json")?;
    let empty = read_json("song-sketch/fw121-gold-finch-empty-control-recipe.json")?;
    let edge = read_json("song-sketch/fw121-gold-finch-range-edge-quiet-recipe.json")?;
    let mute = read_json("song-sketch/fw123-mute-lead-recipe.json")?;
    let unmute = read_json("song-sketch/fw123-unmute-lead-recipe.json")?;
    let exclude = read_json("song-sketch/fw125-exclude-lead-recipe.json")?;
    let restore_solo = read_json("song-sketch/fw125-restore-solo-recipe.json")?;
    let later = read_json("song-sketch/fw127-gold-finch-later-note-recipe.json")?;
    let fx = read_json("song-sketch/fw129-active-fx-send-recipe.json")?;
    let recover_fx = read_json("song-sketch/fw129-recover-dry-routing-recipe.json")?;
    let evidence = read_json("song-sketch/fw121-130-evidence.json")?;

    if lead_notes(&c4)? != [json!({"start":0,"duration":480,"key":60,"velocity":96})] {
        return Err("Gold Finch C4 diagnostic note drifted".into());
    }
    if !lead_notes(&empty)?.is_empty() {
        return Err("empty-note control is not empty".into());
    }
    if lead_notes(&edge)? != [json!({"start":0,"duration":480,"key":48,"velocity":48})] {
        return Err("quiet exact-range-edge fallback drifted".into());
    }
    if lead_notes(&later)? != [json!({"start":1920,"duration":480,"key":60,"velocity":96})] {
        return Err("later-note diagnostic drifted".into());
    }
    for action in [&c4, &empty, &edge, &later]
        .into_iter()
        .flat_map(|recipe| recipe["actions"].as_array().unwrap().iter())
        .filter(|action| action["op"] == "forge")
    {
        if action != &json!({"op":"forge","track":"Lead","preset":"Gold Finch"}) {
            return Err("Gold Finch factory selection drifted".into());
        }
    }
    if mute["actions"][0] != json!({"op":"mix","track":"Lead","mute":true})
        || unmute["actions"][0] != json!({"op":"mix","track":"Lead","mute":false})
    {
        return Err("mute/unmute recovery pair drifted".into());
    }
    if exclude["actions"][0] != json!({"op":"mix","track":"Bass","solo":true})
        || restore_solo["actions"].as_array().map(Vec::len) != Some(3)
    {
        return Err("solo exclusion/restore pair drifted".into());
    }
    if fx["actions"][0] != json!({"op":"add_return","name":"Verb","effect":"reverb"})
        || recover_fx["actions"][0] != json!({"op":"route","track":"Lead","sends":[]})
    {
        return Err("FX send/recovery pair drifted".into());
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw121-130-gold-finch-diagnostics",
            "schema":1,
            "basePin":evidence["baseCommit"],
            "context":evidence["context"],
            "noteAndEmptyControl":evidence["noteAndEmptyControl"],
            "muteRecovery":evidence["muteRecovery"],
            "soloExclusionRecovery":evidence["soloExclusionRecovery"],
            "timingAndRange":evidence["timingAndRange"],
            "fxSendState":evidence["fxSendState"],
            "fallbacks":evidence["fallbacks"],
            "musicianRecoveryGuide":evidence["musicianRecoveryGuide"],
            "quickDiagnosticOrder":[
                "Apply fw121-gold-finch-empty-control-recipe.json: exact silence proves the patch alone does not create sound without notes",
                "Apply fw121-gold-finch-c4-note-recipe.json: key60/velocity96/tick0/length480 is the positive control",
                "If silent in a saved song, apply fw123-unmute-lead-recipe.json or clear mute in the host UI",
                "If still silent, solo Lead with fw103-solo-lead-recipe.json; if sound returns, another solo/mute routing state was excluding it, then clear solos with fw125-restore-solo-recipe.json",
                "If the note is later in the clip, render the full range; fw127 shows the same sound shifted exactly one second at tick1920",
                "If FX is suspected, inspect the send state, then apply fw129-recover-dry-routing-recipe.json; recovered dry audio is bit-identical even though the empty return remains in project metadata",
                "If the key/velocity feel is uncertain, use fw121-gold-finch-range-edge-quiet-recipe.json: key48/velocity48 is the quieter exact lower-edge fallback"
            ],
            "limitations":evidence["limitations"]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
