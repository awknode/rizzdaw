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
        ("song-sketch/fw205-foundation-theme-recipe.json", 14),
        ("song-sketch/fw205-original-theme-notes-recipe.json", 4),
        ("song-sketch/fw205-section-copies-recipe.json", 12),
        ("song-sketch/fw216-min-inversion-pivot64-recipe.json", 1),
        ("song-sketch/fw216-min-retrograde-full-span-recipe.json", 1),
        (
            "song-sketch/fw216-min-invert-retrograde-copy-recipe.json",
            1,
        ),
        (
            "song-sketch/fw209-210-bass-countermelody-thin-texture-recipe.json",
            3,
        ),
        (
            "song-sketch/fw211-212-crescendo-matrix-return-recipe.json",
            14,
        ),
    ];
    for (path, expected) in chain {
        let found = actions(path)?.len();
        if found != expected {
            return Err(format!(
                "{path}: expected {expected} actions, found {found}"
            ));
        }
    }

    let inversion = actions("song-sketch/fw216-min-inversion-pivot64-recipe.json")?;
    if inversion[0]["edit"]["invert_key"] != 64
        || inversion[0]["edit"]["from_tick"] != 0
        || inversion[0]["edit"]["to_tick"] != 15360
    {
        return Err("minimum inversion recipe drifted".into());
    }
    let retrograde = actions("song-sketch/fw216-min-retrograde-full-span-recipe.json")?;
    if retrograde[0]["edit"]["retrograde"] != true || retrograde[0]["edit"]["to_tick"] != 15360 {
        return Err("minimum retrograde recipe drifted".into());
    }
    let both = actions("song-sketch/fw216-min-invert-retrograde-copy-recipe.json")?;
    if both[0]["edit"]["invert_key"] != 64
        || both[0]["edit"]["retrograde"] != true
        || both[0]["edit"]["copy"] != true
    {
        return Err("combined transformation recipe drifted".into());
    }

    let foundation = actions("song-sketch/fw205-foundation-theme-recipe.json")?;
    if foundation
        .iter()
        .filter(|a| a["op"] == "clip" && a["name"] == "Theme")
        .count()
        != 4
    {
        return Err("expected four Theme clip renames".into());
    }
    let copies = actions("song-sketch/fw205-section-copies-recipe.json")?;
    if copies.len() != 12
        || copies.iter().filter(|a| a["name"] == "Answer").count() != 4
        || copies.iter().filter(|a| a["name"] == "Retro").count() != 4
        || copies.iter().filter(|a| a["name"] == "Reprise").count() != 4
    {
        return Err("section copies drifted".into());
    }

    let crescendo = actions("song-sketch/fw211-212-crescendo-matrix-return-recipe.json")?;
    if crescendo[0]["edit"]["velocity_ramp"] != serde_json::json!([48, 96]) {
        return Err("crescendo velocity ramp drifted".into());
    }
    let matrix_points: usize = crescendo
        .iter()
        .filter(|a| {
            a["target"]
                .as_str()
                .unwrap_or("")
                .starts_with("forge:matrix.")
        })
        .map(|a| a["points"].as_array().map_or(0, Vec::len))
        .sum();
    if matrix_points != 16 {
        return Err(format!(
            "expected 16 matrix expression points, found {matrix_points}"
        ));
    }

    let evidence = read_json("song-sketch/fw205-216-evidence.json")?;
    if evidence["fw206TonalAnswerInversion"]["exact"] != true
        || evidence["fw207RetrogradeFullDurations"]["durationMultisetPreserved"] != true
        || evidence["fw208BothOnIndependentCopy"]["pitchStartDurationExact"] != true
        || evidence["fw213InverseRestorationWithoutVelocityLoss"]["velocitiesExact"] != true
    {
        return Err("core transformation evidence drifted".into());
    }
    if evidence["fw214CutCrossingRejectionSourceSafety"]["sourceUnchanged"] != true
        || evidence["fw215RenderContrastVerification"]["block127Equals512"] != true
        || evidence["fw215RenderContrastVerification"]["rebuildBitExact"] != true
    {
        return Err("safety/render evidence drifted".into());
    }
    if evidence["fw209BassCountermelodyRegister"]["keyMin"] != 40
        || evidence["fw209BassCountermelodyRegister"]["keyMax"] != 47
    {
        return Err("bass register evidence drifted".into());
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "example": "fw205-216-transformations",
            "schema": 1,
            "chainActions": 50,
            "minimumTransformationRecipes": 3,
            "matrixExpressionPoints": matrix_points,
            "ok": true
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
