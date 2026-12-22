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
        ("song-sketch/fw193-foundation-named-intro-recipe.json", 14),
        ("song-sketch/fw193-intro-notes-recipe.json", 4),
        ("song-sketch/fw193-echo-tick-copies-recipe.json", 4),
        (
            "song-sketch/fw194-echo-development-preautomation-recipe.json",
            5,
        ),
        (
            "song-sketch/fw194-198-move-and-align-automation-recipe.json",
            6,
        ),
        ("song-sketch/fw196-offgrid-answer-copies-recipe.json", 4),
        ("song-sketch/fw197-late-answer-transforms-recipe.json", 3),
        ("song-sketch/fw198-reprise-shared-return-recipe.json", 12),
    ];
    for (path, expected) in chain {
        let found = actions(path)?.len();
        if found != expected {
            return Err(format!(
                "{path}: expected {expected} actions, found {found}"
            ));
        }
    }

    let foundation = actions("song-sketch/fw193-foundation-named-intro-recipe.json")?;
    let renames: Vec<_> = foundation
        .iter()
        .filter(|a| a["op"] == "clip" && a["name"] == "Intro")
        .collect();
    if renames.len() != 4 {
        return Err("expected four Intro clip renames".into());
    }

    let echo = actions("song-sketch/fw193-echo-tick-copies-recipe.json")?;
    if echo
        .iter()
        .any(|a| a["at_tick"] != 9600 || a["copy_from"] != "Intro")
    {
        return Err("Echo tick copies drifted".into());
    }
    let movement = actions("song-sketch/fw194-198-move-and-align-automation-recipe.json")?;
    if movement
        .iter()
        .filter(|a| a["op"] == "clip" && a["start_ticks"] == 9622)
        .count()
        != 4
    {
        return Err("whole-section +22 tick movement drifted".into());
    }
    for track in ["Lead", "Harmony"] {
        let lane = movement
            .iter()
            .find(|a| a["op"] == "automate" && a["track"] == track)
            .ok_or("missing aligned automation lane")?;
        let ticks: Vec<i64> = lane["points"]
            .as_array()
            .ok_or("automation points not array")?
            .iter()
            .filter_map(|p| p["tick"].as_i64())
            .collect();
        if ticks != [9622, 17302] {
            return Err(format!("{track} automation alignment drifted: {ticks:?}"));
        }
    }

    let answer = actions("song-sketch/fw196-offgrid-answer-copies-recipe.json")?;
    if answer
        .iter()
        .any(|a| a["at_tick"] != 20160 || a["copy_from"] != "Intro")
    {
        return Err("off-grid Answer copies drifted".into());
    }
    let late = actions("song-sketch/fw197-late-answer-transforms-recipe.json")?;
    if late
        .iter()
        .any(|a| a["edit"]["from_tick"] != 3840 || a["edit"]["to_tick"] != 7680)
    {
        return Err("late-attack selection must remain [3840,7680)".into());
    }

    let inverse = actions("song-sketch/fw200-compact-inverse-edit-batch.json")?;
    if inverse.len() != 4
        || inverse[0]["edit"]["transpose"] != 2
        || inverse[1]["edit"]["transpose"] != -2
        || inverse[2]["edit"]["velocity_delta"] != 6
        || inverse[3]["edit"]["velocity_delta"] != -6
    {
        return Err("compact inverse batch drifted".into());
    }
    let uuid_restore = actions("song-sketch/fw199-restore-answer-by-uuid-recipe.json")?;
    if uuid_restore.len() != 4
        || uuid_restore.iter().any(|a| {
            !a["clip"]
                .as_str()
                .is_some_and(|s| s.len() == 36 && s.chars().filter(|c| *c == '-').count() == 4)
                || a["start_ticks"] != 20160
        })
    {
        return Err("UUID restore recipe drifted".into());
    }

    let evidence = read_json("song-sketch/fw193-204-evidence.json")?;
    if evidence["fw193NamedIntro"]["allFourVoicesUseIntro"] != true
        || evidence["fw195TailsPreservedWithGaps"]["allClipNoteEndsWithinPattern"] != true
        || evidence["fw199RestoreByUuidAfterReordering"]["restoredRevisionEqualsFinalRevision"]
            != true
        || evidence["fw200CompactInverseEditBatch"]["sourceRevisionEqualsOutputRevision"] != true
    {
        return Err("core FW193-200 evidence drifted".into());
    }
    if evidence["fw202MultiStageVsSingleFileChain"]["bitExact"] != true
        || evidence["fw203CompleteMasterReferenceComparison"]["exactMatchesFw167Reference"] != true
        || evidence["render"]["block127Equals512"] != true
        || evidence["render"]["rebuildBitExact"] != true
    {
        return Err("FW202/render evidence drifted".into());
    }
    if evidence["fw201ClippingOverlapRefusals"]
        .as_array()
        .map_or(0, Vec::len)
        != 3
    {
        return Err("FW201 must retain three structured refusals".into());
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "example": "fw193-204-tick-precision-phrase",
            "schema": 1,
            "chainActions": 52,
            "introRenames": 4,
            "uuidRestoreActions": 4,
            "structuredRefusals": 3,
            "ok": true
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
