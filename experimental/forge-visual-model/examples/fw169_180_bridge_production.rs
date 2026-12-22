use serde_json::Value;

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
    let chain = [
        ("song-sketch/fw169-foundation-bridge-recipe.json", 12),
        ("song-sketch/fw169-section-clips-recipe.json", 15),
        ("song-sketch/fw169-176-bridge-notes-recipe.json", 20),
        ("song-sketch/fw171-174-expression-depth-recipe.json", 11),
        ("song-sketch/fw173-legato-lead-patch-recipe.json", 1),
        ("song-sketch/fw176-bridge-mix-recipe.json", 5),
        ("song-sketch/fw178-pluck-bridge-c-revision-recipe.json", 1),
        ("song-sketch/fw175-wet-reprise-transition-recipe.json", 10),
        ("song-sketch/fw179-complete-bridge-recipe.json", 75),
    ];
    for (path, expected) in chain {
        let found = actions(path)?.len();
        if found != expected {
            return Err(format!(
                "{path}: expected {expected} actions, found {found}"
            ));
        }
    }

    let clips = actions("song-sketch/fw169-section-clips-recipe.json")?;
    if clips.iter().filter(|a| a["op"] == "midi_clip").count() != 15 {
        return Err("expected 15 midi_clip actions".into());
    }
    for action in &clips {
        if action["bars"] != 4 || ![5, 9, 13].contains(&action["at_bar"].as_i64().unwrap_or(0)) {
            return Err("bridge section clip placement drifted".into());
        }
    }

    let notes = actions("song-sketch/fw169-176-bridge-notes-recipe.json")?;
    if notes.len() != 20 || notes.iter().filter(|a| a["op"] == "notes").count() != 20 {
        return Err("expected exactly 20 clip note actions".into());
    }
    let total: usize = notes
        .iter()
        .map(|a| a["notes"].as_array().map_or(0, Vec::len))
        .sum();
    if total != 359 {
        return Err(format!(
            "pre-revision arrangement expected 359 notes, found {total}"
        ));
    }
    for action in &notes {
        for note in action["notes"]
            .as_array()
            .ok_or("notes payload not array")?
        {
            if note["start"].as_i64().unwrap_or(-1) < 0
                || note["start"].as_i64().unwrap_or(15360) >= 15360
            {
                return Err("note start escaped its four-bar clip".into());
            }
            if note["start"].as_i64().unwrap_or(0) + note["duration"].as_i64().unwrap_or(0) > 15360
            {
                return Err("note tail escaped its four-bar clip".into());
            }
        }
    }

    let expression = actions("song-sketch/fw171-174-expression-depth-recipe.json")?;
    let pad = expression
        .iter()
        .find(|a| a["op"] == "forge" && a["track"] == "Pad")
        .ok_or("missing Pad expression routes")?;
    let routes = pad["route"].as_array().ok_or("Pad routes not array")?;
    if routes
        .iter()
        .any(|r| r["source"].as_str().unwrap_or("").contains("pressure"))
    {
        return Err("Pad must remain pressure-free".into());
    }
    if routes
        .iter()
        .filter(|r| r["depth"].as_f64().unwrap_or(0.0) < 0.0)
        .count()
        != 1
    {
        return Err("Pad must retain one signed negative route depth".into());
    }
    let depth_points: usize = expression
        .iter()
        .filter(|a| {
            a["target"]
                .as_str()
                .unwrap_or("")
                .starts_with("forge:matrix.")
        })
        .map(|a| a["points"].as_array().map_or(0, Vec::len))
        .sum();
    if depth_points != 20 {
        return Err(format!(
            "expected 20 signed matrix depth points, found {depth_points}"
        ));
    }

    let wet = actions("song-sketch/fw175-wet-reprise-transition-recipe.json")?;
    if wet.iter().filter(|a| a["op"] == "add_return").count() != 2 {
        return Err("wet transition must add Verb and Echo returns".into());
    }
    for track in ["Verb", "Echo"] {
        let lane = wet
            .iter()
            .find(|a| a["op"] == "automate" && a["track"] == track && a["lane"] == "volume")
            .ok_or("missing return volume lane")?;
        let points = lane["points"]
            .as_array()
            .ok_or("return lane points not array")?;
        if points.first().and_then(|p| p["value"].as_f64()) != Some(-60.0)
            || points.last().and_then(|p| p["value"].as_f64()) != Some(0.0)
        {
            return Err("return volume transition endpoints drifted".into());
        }
    }

    let revision = actions("song-sketch/fw178-pluck-bridge-c-revision-recipe.json")?;
    if revision.len() != 1 || revision[0]["clip"] != "Pluck Bridge C" {
        return Err("FW178 must target only Pluck Bridge C".into());
    }
    if revision[0]["notes"].as_array().map_or(0, Vec::len) != 17 {
        return Err("Pluck Bridge C revision must contain 17 notes".into());
    }

    let complete = actions("song-sketch/fw179-complete-bridge-recipe.json")?;
    if complete.len() != 75 {
        return Err("complete bridge recipe must contain 75 actions".into());
    }

    let control_map = read_json("song-sketch/fw174-reusable-control-map.json")?;
    let bass_cutoff = control_map["voices"]["Bass"]["continuous"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["key"] == "filter1.cutoff"))
        .and_then(|r| r["physical"].as_f64())
        .ok_or("missing Bass cutoff physical map")?;
    if (bass_cutoff - 209.43).abs() > 0.01 {
        return Err(format!("Bass cutoff physical map drifted: {bass_cutoff}"));
    }

    let evidence = read_json("song-sketch/fw169-180-evidence.json")?;
    if evidence["fw179CompleteRecipeAndExport"]["completeRenderBitExactFinal"] != true
        || evidence["fw179CompleteRecipeAndExport"]["rebuildRenderBitExact"] != true
        || evidence["fw179CompleteRecipeAndExport"]["block127Equals512"] != true
    {
        return Err("FW179 replay/export evidence drifted".into());
    }
    if evidence["fw178SingleClipRevision"]["changedOnly"]
        .as_array()
        .map_or(0, Vec::len)
        != 1
    {
        return Err("FW178 single-clip evidence drifted".into());
    }
    if evidence["fw180LandmarksAndGaps"]["smallestExpressiveBlockers"]
        .as_array()
        .map_or(0, Vec::len)
        != 4
    {
        return Err("FW180 must retain four structured blockers".into());
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "example":"fw169-180-bridge-production",
            "schema":1,
            "title":"Northbound Static — three-part bridge study",
            "tracks":5,
            "returns":2,
            "editableClips":20,
            "preRevisionNotes":total,
            "finalNotes":362,
            "signedDepthAutomationPoints":depth_points,
            "completeRecipeActions":complete.len(),
            "masterRenderSha256":evidence["fw179CompleteRecipeAndExport"]["renderSha256"],
            "walkthrough":"song-sketch/FW169-180-BRIDGE-PRODUCTION.md",
            "limitations":evidence["limitations"]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
