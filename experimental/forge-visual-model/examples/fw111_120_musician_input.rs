use serde_json::{Value, json};

fn read_json(path: &str) -> Result<Value, String> {
    serde_json::from_str(&std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?)
        .map_err(|e| format!("{path}: {e}"))
}

fn note_count(recipe: &Value, track: &str) -> Result<usize, String> {
    recipe["actions"]
        .as_array()
        .and_then(|actions| {
            actions
                .iter()
                .find(|action| action["op"] == "notes" && action["track"] == track)
        })
        .and_then(|action| action["notes"].as_array())
        .map(Vec::len)
        .ok_or_else(|| format!("missing notes action for {track}"))
}

fn main() -> Result<(), String> {
    let draft = read_json("song-sketch/fw111-single-original-live-forge-draft.json")?;
    let current = read_json("song-sketch/fw111-current-equivalent-recipe.json")?;
    let sparse = read_json("song-sketch/fw107-sparse-chorus-answer-recipe.json")?;
    let chorus = read_json("song-sketch/fw115-contrasting-chorus-recipe.json")?;
    let fx = read_json("song-sketch/fw117-fx-return-mix-recipe.json")?;
    let evidence = read_json("song-sketch/fw111-120-evidence.json")?;

    let actions = draft["actions"]
        .as_array()
        .ok_or("draft actions must be an array")?;
    if actions.len() != 19 {
        return Err("single original recipe action count drifted".into());
    }
    let expected_first = json!([
        {"op":"live_forge","name":"Bass","preset":"Deep Diction"},
        {"op":"live_forge","name":"Chords","preset":"Pad High Window"},
        {"op":"live_forge","name":"Lead","preset":"Pluck/Keys Porcelain"}
    ]);
    if json!(actions[..3]) != expected_first {
        return Err("first three live_forge bootstrap actions drifted".into());
    }
    if current["actions"] != json!(actions[3..]) {
        return Err("current fallback recipe is not exactly the draft without live_forge".into());
    }
    for action in actions.iter().filter(|action| action["op"] == "forge") {
        if action.get("preset").is_some() {
            return Err("expressive replacement must not use preset lookup".into());
        }
        if action["set"].as_object().is_none_or(|set| set.is_empty())
            || action["route"]
                .as_array()
                .is_none_or(|route| route.is_empty())
        {
            return Err("expressive replacement is not a self-contained set/route body".into());
        }
    }

    let sparse_counts: Vec<_> = ["Bass", "Chords", "Lead"]
        .iter()
        .map(|track| note_count(&sparse, track))
        .collect::<Result<_, _>>()?;
    let chorus_counts: Vec<_> = ["Bass", "Chords", "Lead"]
        .iter()
        .map(|track| note_count(&chorus, track))
        .collect::<Result<_, _>>()?;
    if sparse_counts != [37, 24, 20] || chorus_counts != [44, 46, 30] {
        return Err("section note counts drifted".into());
    }
    for action in chorus["actions"].as_array().unwrap() {
        if action["op"] == "notes" && action["clip"] != action["track"] {
            return Err(
                "follow-up clip selector no longer uses the documented original name".into(),
            );
        }
    }
    if fx["actions"].as_array().map(Vec::len) != Some(7)
        || fx["actions"][0] != json!({"op":"add_return","name":"Verb","effect":"reverb"})
    {
        return Err("FX return recipe drifted".into());
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw111-120-musician-input",
            "schema":1,
            "basePin":evidence["baseCommit"],
            "singleOriginalRecipe":{
                "path":"song-sketch/fw111-single-original-live-forge-draft.json",
                "sha256":evidence["singleOriginalRecipe"]["sha256"],
                "firstThreeActions":evidence["singleOriginalRecipe"]["firstThreeActions"],
                "portableControlTranscription":evidence["singleOriginalRecipe"]["portableControlTranscription"]
            },
            "pendingCliBoundary":evidence["pendingCliBoundary"],
            "clipNamingAndNotesContract":evidence["clipNamingAndNotesContract"],
            "verifiedEightBarSections":evidence["verifiedEightBarSections"],
            "currentEquivalentOnKnownSeedFallback":evidence["currentEquivalentOnKnownSeedFallback"],
            "fxReturnMix":evidence["fxReturnMix"],
            "chosenEditReversal":evidence["chosenEditReversal"],
            "numericRenderCriteria":evidence["numericRenderCriteria"],
            "unsupportedOrPendingRecipeInputs":evidence["unsupportedOrPendingRecipeInputs"],
            "userFacingReplayInstructions":[
                "Current fallback: seed the known blank direct-Forge project, then apply song-sketch/fw111-current-equivalent-recipe.json to Blank.rizz; this is exactly the single draft without its first three pending live_forge actions",
                "Future path once blank/live_forge lands: create the CLI blank project and apply song-sketch/fw111-single-original-live-forge-draft.json unchanged; the first three bootstrap presets are exact factory names, then full self-contained original patch bodies replace them without further factory lookup",
                "Use track/clip names Bass/Bass, Chords/Chords and Lead/Lead for follow-up note edits; do not rely on regenerated clip UUIDs",
                "For the contrasting chorus, apply song-sketch/fw115-contrasting-chorus-recipe.json to the automated seed-fallback sketch; for the sparse answer use song-sketch/fw107-sparse-chorus-answer-recipe.json",
                "For the return/mix move, apply song-sketch/fw117-fx-return-mix-recipe.json; render at least 12 bars if you need post-roll tail criteria",
                "To reverse the chosen bass sound edit, apply fw97-embedded-dark-recipe.json then fw103-quick-edit-reversal-recipe.json; measured project bytes returned exactly"
            ],
            "limitations":evidence["limitations"]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
