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
        ("song-sketch/fw181-foundation-modal-motif-recipe.json", 10),
        ("song-sketch/fw181-sparse-modal-motif-recipe.json", 4),
        ("song-sketch/fw182-named-section-duplicates-recipe.json", 8),
        (
            "song-sketch/fw183-186-phrase-development-edits-recipe.json",
            5,
        ),
        (
            "song-sketch/fw187-189-filtered-reprise-shared-return-recipe.json",
            14,
        ),
        ("song-sketch/fw189-varied-motif-recipe.json", 1),
    ];
    for (path, expected) in chain {
        let found = actions(path)?.len();
        if found != expected {
            return Err(format!(
                "{path}: expected {expected} actions, found {found}"
            ));
        }
    }

    let copies = actions("song-sketch/fw182-named-section-duplicates-recipe.json")?;
    if copies.iter().filter(|a| a["op"] == "midi_clip").count() != 8 {
        return Err("expected eight midi_clip actions".into());
    }
    if copies
        .iter()
        .any(|a| a["copy_from"].as_str().is_none() || a.get("bars").is_some())
    {
        return Err("FW182 must use copy_from rather than bars".into());
    }
    for (index, at_bar) in [
        (0, 5),
        (1, 9),
        (2, 5),
        (3, 9),
        (4, 5),
        (5, 9),
        (6, 5),
        (7, 9),
    ] {
        if copies[index]["at_bar"] != at_bar {
            return Err("FW182 named section placement drifted".into());
        }
    }

    let edits = actions("song-sketch/fw183-186-phrase-development-edits-recipe.json")?;
    if edits.iter().filter(|a| a["op"] == "note_edit").count() != 5 {
        return Err("expected five note_edit actions".into());
    }
    let pitch = edits
        .iter()
        .find(|a| a["track"] == "Harmony" && a["edit"]["transpose"] == 2)
        .ok_or("missing Harmony pitch-band transpose")?;
    if pitch["edit"]["low_key"] != 50 || pitch["edit"]["copy"] != Value::Null {
        return Err("Harmony pitch-band edit drifted".into());
    }
    let ramp = edits
        .iter()
        .find(|a| a["edit"]["velocity_ramp"].is_array())
        .ok_or("missing velocity ramp")?;
    if ramp["edit"]["velocity_ramp"] != serde_json::json!([52, 86]) {
        return Err("velocity ramp endpoints drifted".into());
    }
    let fifth = edits
        .iter()
        .find(|a| a["clip"] == "Harmony Reprise")
        .ok_or("missing fifth copy")?;
    if fifth["edit"]["transpose"] != 7 || fifth["edit"]["copy"] != true {
        return Err("fifth copy edit drifted".into());
    }
    for clip in ["Drums Echo", "Drums Reprise"] {
        let edit = edits
            .iter()
            .find(|a| a["clip"] == clip)
            .ok_or("missing drums counter-rhythm edit")?;
        if edit["edit"]["quantize"] != true
            || edit["edit"]["shift_ticks"] != 120
            || edit["edit"]["copy"] != true
        {
            return Err("drums counter-rhythm edit drifted".into());
        }
    }

    let shared = actions("song-sketch/fw187-189-filtered-reprise-shared-return-recipe.json")?;
    if shared
        .iter()
        .filter(|a| a["op"] == "add_return" && a["name"] == "Shared Verb")
        .count()
        != 1
    {
        return Err("missing shared return".into());
    }
    let matrix_points: usize = shared
        .iter()
        .filter(|a| a["target"].as_str().unwrap_or("") == "forge:matrix.1.depth")
        .map(|a| a["points"].as_array().map_or(0, Vec::len))
        .sum();
    if matrix_points != 12 {
        return Err(format!(
            "expected 12 matrix depth automation points, found {matrix_points}"
        ));
    }
    let harmony_lane = shared
        .iter()
        .find(|a| a["track"] == "Harmony" && a["target"] == "forge:matrix.1.depth")
        .ok_or("missing Harmony matrix lane")?;
    if !harmony_lane["points"]
        .as_array()
        .is_some_and(|p| p.iter().all(|x| x["value"].as_f64().unwrap_or(0.0) < 0.0))
    {
        return Err("Harmony signed matrix lane must remain negative".into());
    }

    let inverse = actions("song-sketch/fw190-inverse-restore-probe.json")?;
    if inverse.len() != 2
        || inverse[0]["edit"]["transpose"] != 2
        || inverse[1]["edit"]["transpose"] != -2
    {
        return Err("inverse transpose probe drifted".into());
    }

    let evidence = read_json("song-sketch/fw181-192-evidence.json")?;
    if evidence["fw182NamedSectionDuplicate"]["copyActions"] != 8
        || evidence["fw183PitchBandPreservePedal"]["pedalPitchStartDurationExact"] != true
        || evidence["fw186CounterRhythm"]["missingExpectedShiftCopies"] != 0
        || evidence["fw190InverseOperationsRestore"]["sourceRevisionEqualsOutputRevision"] != true
    {
        return Err("core FW181-190 evidence drifted".into());
    }
    if evidence["fw191FreshReplayReopenLandmarks"]["block127Equals512"] != true
        || evidence["fw191FreshReplayReopenLandmarks"]["rebuildRenderBitExact"] != true
    {
        return Err("FW191 replay evidence drifted".into());
    }
    if evidence["fw192StructuredFailures"]
        .as_array()
        .map_or(0, Vec::len)
        != 4
    {
        return Err("FW192 must retain four structured failures".into());
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "example": "fw181-192-reversible-phrase",
            "schema": 1,
            "chainActions": 43,
            "copyActions": 8,
            "noteEdits": 5,
            "matrixDepthPoints": matrix_points,
            "structuredFailures": 4,
            "ok": true
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
