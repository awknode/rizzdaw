use serde_json::{Value, json};

fn read_json(path: &str) -> Result<Value, String> {
    serde_json::from_str(&std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?)
        .map_err(|e| format!("{path}: {e}"))
}

fn blank_patch() -> Value {
    json!({"version":1,"set":{},"route":[]})
}

fn main() -> Result<(), String> {
    let song = read_json("song-sketch/fw133-live-forge-blank-patch-recipe.json")?;
    let half = read_json("song-sketch/fw137-lead-velocity-half-recipe.json")?;
    let hot = read_json("song-sketch/fw137-lead-velocity-hot-recipe.json")?;
    let evidence = read_json("song-sketch/fw131-140-evidence.json")?;

    let actions = song["actions"]
        .as_array()
        .ok_or_else(|| "missing FW133 actions".to_string())?;
    if actions.len() != 19 {
        return Err("FW133 must preserve the 19-action FW111 recipe".into());
    }
    for (index, name) in ["Bass", "Chords", "Lead"].iter().enumerate() {
        if actions[index] != json!({"op":"live_forge","name":name,"patch":blank_patch()}) {
            return Err(format!("initial live_forge action {index} drifted"));
        }
    }
    if actions
        .iter()
        .filter(|action| action["op"] == "add_return")
        .count()
        != 1
    {
        return Err("FW133 must embed exactly one FW117 Verb return".into());
    }
    let total_notes: usize = actions
        .iter()
        .filter(|action| action["op"] == "notes")
        .map(|action| action["notes"].as_array().map_or(0, Vec::len))
        .sum();
    if total_notes != 81 {
        return Err("FW133 note count drifted from 81".into());
    }
    for (recipe, low, high) in [(&half, 38, 53), (&hot, 91, 127)] {
        let notes = recipe["actions"][0]["notes"]
            .as_array()
            .ok_or_else(|| "missing velocity variation notes".to_string())?;
        let velocities: Vec<u64> = notes
            .iter()
            .filter_map(|note| note["velocity"].as_u64())
            .collect();
        if notes.len() != 20
            || velocities.iter().min() != Some(&low)
            || velocities.iter().max() != Some(&high)
        {
            return Err("velocity variation range drifted".into());
        }
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw131-140-live-forge-blank-verification",
            "schema":1,
            "basePin":evidence["baseCommit"],
            "combinedImplementation":evidence["combinedImplementation"],
            "blankVerification":evidence["blankVerification"],
            "liveForgeExecution":evidence["liveForgeExecution"],
            "identityAndReopen":evidence["identityAndReopen"],
            "muteRecoveryFromBlank":evidence["muteRecoveryFromBlank"],
            "velocityVariationFromBlank":evidence["velocityVariationFromBlank"],
            "savedRestoredAudioComparison":evidence["savedRestoredAudioComparison"],
            "reproduction":[
                "Build exact detached commit 85350a055f6bb21b67cb763c560c58f6fd3ee273 with cargo build --locked --release -p rizzdaw-cli",
                "Run rizzdaw-cli blank Blank.rizz in a fresh directory and use the returned revision to guard fw133-live-forge-blank-patch-recipe.json",
                "Apply once to Song.rizz and again to Replay.rizz; both renders must have SHA-256 97c63da2e957e389591f9624166cee6bc488c7fab62d9d11e0b1fb639323c57d",
                "Render with rizzdaw-cli render Song.rizz Song-r9.wav --range 9 --block 512; expected 864000 frames, peak0.08157751709222794, RMS0.01923432256425031",
                "Apply fw123 mute/unmute recipes for bit-exact recovery; use fw137 velocity recipes for bounded half/hot comparisons"
            ],
            "limitations":evidence["limitations"]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
