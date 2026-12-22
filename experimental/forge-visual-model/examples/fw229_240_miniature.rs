use serde_json::{Value, json};

fn read_json(path: &str) -> Result<Value, String> {
    serde_json::from_str(&std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?)
        .map_err(|e| format!("{path}: {e}"))
}

fn actions(path: &str) -> Result<Vec<Value>, String> {
    read_json(path)?["actions"]
        .as_array()
        .cloned()
        .ok_or_else(|| format!("{path}: missing actions"))
}

fn main() -> Result<(), String> {
    let evidence = read_json("song-sketch/fw229-240-evidence.json")?;
    let expected = [
        ("song-sketch/fw229-foundation-miniature-recipe.json", 8),
        (
            "song-sketch/fw230-235-control-miniature-notes-recipe.json",
            6,
        ),
        ("song-sketch/fw236-lead-transform-inverse-recipe.json", 2),
        (
            "song-sketch/fw237-238-send-transition-automation-recipe.json",
            10,
        ),
        (
            "song-sketch/fw239-alternate-reharmonization-fallback-recipe.json",
            2,
        ),
        ("song-sketch/fw240-sparse-duet-fallback-recipe.json", 6),
    ];
    for (path, count) in expected {
        if actions(path)?.len() != count {
            return Err(format!("{path}: action count drifted"));
        }
    }
    let notes_actions = actions("song-sketch/fw230-235-control-miniature-notes-recipe.json")?;
    let mut total = 0usize;
    let mut ranges = serde_json::Map::new();
    for action in notes_actions {
        let track = action["track"].as_str().ok_or("missing notes track")?;
        let notes = action["notes"].as_array().ok_or("missing notes")?;
        total += notes.len();
        let low = notes
            .iter()
            .filter_map(|n| n["key"].as_u64())
            .min()
            .unwrap_or(0);
        let high = notes
            .iter()
            .filter_map(|n| n["key"].as_u64())
            .max()
            .unwrap_or(0);
        ranges.insert(
            track.to_owned(),
            json!({"notes":notes.len(),"keys":[low,high]}),
        );
    }
    if total != 308 {
        return Err("miniature note count drifted".into());
    }
    let transform = actions("song-sketch/fw236-lead-transform-inverse-recipe.json")?;
    let edit = &transform[0]["edit"];
    if edit["diatonic"]["steps"] != 2
        || edit["diatonic"]["root"] != 2
        || edit["diatonic"]["scale"] != "natural-minor"
        || edit["rhythm_ratio"] != json!([1, 2])
        || edit["length_ratio"] != json!([3, 4])
        || edit["humanize"]["seed"] != 229
    {
        return Err("new transform recipe drifted".into());
    }
    if transform[1]["edit"]["diatonic"]["steps"] != -2 {
        return Err("inverse scale-step edit drifted".into());
    }
    if evidence["newTransformEvidence"]["inversePitchRestorationExact"] != true
        || evidence["newTransformEvidence"]["controlKeys"]
            != json!([74, 72, 70, 69, 67, 65, 67, 69])
        || evidence["newTransformEvidence"]["controlKeys"]
            != evidence["newTransformEvidence"]["finalKeys"]
    {
        return Err("inverse pitch restoration evidence drifted".into());
    }
    if evidence["rowEvidence"]["fw239AlternateReharmonizationFallback"]["hashDistinctFromFinal"]
        != true
        || evidence["rowEvidence"]["fw240SparseDuetFallback"]["hashDistinctFromFinal"] != true
        || evidence["renderEvidence"]["final"]["repeatBitIdentical"] != true
        || evidence["commands"]["exit0"] != 20
    {
        return Err("fallback/render/command evidence drifted".into());
    }
    let sparse = actions("song-sketch/fw240-sparse-duet-fallback-recipe.json")?;
    let empty = sparse
        .iter()
        .filter(|a| a["notes"].as_array().is_some_and(Vec::is_empty))
        .count();
    if empty != 4 {
        return Err("sparse duet fallback no longer clears four voices".into());
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw229-240-miniature",
            "schema":1,
            "ok":true,
            "chainActions":expected.iter().map(|(_,n)|*n).sum::<usize>(),
            "miniatureNotes":total,
            "voicingRanges":ranges,
            "inversePitchRestorationExact":true,
            "fallbacks":["alternate-reharmonization","sparse-duet"],
            "renderRepeatsBitIdentical":evidence["renderEvidence"]["final"]["repeatBitIdentical"]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
