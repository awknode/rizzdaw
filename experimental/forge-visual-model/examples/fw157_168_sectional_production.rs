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

fn count_notes(actions: &[Value], track: &str) -> Result<usize, String> {
    let action = actions
        .iter()
        .find(|a| a["op"] == "notes" && a["track"] == track)
        .ok_or_else(|| format!("missing notes action for {track}"))?;
    action["notes"]
        .as_array()
        .map(Vec::len)
        .ok_or_else(|| format!("notes action for {track} is not an array"))
}

fn main() -> Result<(), String> {
    let chain = [
        ("song-sketch/fw157-foundation-sectional-recipe.json", 10),
        ("song-sketch/fw158-lead-section-clips-recipe.json", 5),
        ("song-sketch/fw158-pad-section-clips-recipe.json", 5),
        ("song-sketch/fw159-bass-section-clips-recipe.json", 5),
        ("song-sketch/fw159-drums-section-clips-recipe.json", 5),
        ("song-sketch/fw158-160-sectional-notes-recipe.json", 24),
        ("song-sketch/fw161-second-chorus-only-recipe.json", 1),
        ("song-sketch/fw162-163-signed-matrix-patches-recipe.json", 4),
        (
            "song-sketch/fw162-163-matrix-depth-automation-recipe.json",
            5,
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

    let expected_sections = [
        ("Verse", 3usize, 6usize),
        ("Chorus A", 9, 8),
        ("Breakdown", 17, 4),
        ("Chorus B", 21, 8),
        ("Outro", 29, 4),
    ];
    for file in [
        "song-sketch/fw158-lead-section-clips-recipe.json",
        "song-sketch/fw158-pad-section-clips-recipe.json",
        "song-sketch/fw159-bass-section-clips-recipe.json",
        "song-sketch/fw159-drums-section-clips-recipe.json",
    ] {
        let track = actions(file)?[0]["track"]
            .as_str()
            .ok_or("midi_clip missing track")?
            .to_owned();
        for ((section, at_bar, len), action) in expected_sections.iter().zip(actions(file)?) {
            if action["op"] != "midi_clip"
                || action["track"] != track
                || action["name"] != format!("{track} {section}")
                || action["at_bar"] != *at_bar
                || action["bars"] != *len
            {
                return Err(format!("{file}: section clip placement drifted"));
            }
        }
    }

    let notes = actions("song-sketch/fw158-160-sectional-notes-recipe.json")?;
    if notes.len() != 24 || notes.iter().filter(|a| a["op"] == "notes").count() != 24 {
        return Err("expected exactly 24 section note replacement actions".into());
    }
    let mut total = 0usize;
    let mut clip_local_bad = 0usize;
    for action in &notes {
        total += action["notes"].as_array().map_or(0, Vec::len);
        for note in action["notes"]
            .as_array()
            .ok_or("notes payload not array")?
        {
            if note["start"].as_i64().unwrap_or(-1) < 0 {
                clip_local_bad += 1;
            }
        }
    }
    if total != 945 || clip_local_bad != 0 {
        return Err(format!(
            "sectional notes drifted: total={total}, negativeStarts={clip_local_bad}"
        ));
    }
    for (track, expected) in [("Bass", 184), ("Drums", 469), ("Pad", 179), ("Lead", 113)] {
        let found: usize = notes
            .iter()
            .filter(|a| a["track"] == track)
            .map(|a| count_notes(std::slice::from_ref(a), track).unwrap_or(0))
            .sum();
        if found != expected {
            return Err(format!("{track}: expected {expected} notes, found {found}"));
        }
    }

    let chorus_edit = actions("song-sketch/fw161-second-chorus-only-recipe.json")?;
    if chorus_edit.len() != 1 || chorus_edit[0]["clip"] != "Lead Chorus B" {
        return Err("FW161 must target only Lead Chorus B".into());
    }
    if chorus_edit[0]["notes"].as_array().map_or(0, Vec::len) != 42 {
        return Err("Lead Chorus B replacement must keep 42 notes".into());
    }

    let patches = actions("song-sketch/fw162-163-signed-matrix-patches-recipe.json")?;
    let mut signed_depths = 0usize;
    for action in &patches {
        for route in action["route"]
            .as_array()
            .ok_or("patch action missing routes")?
        {
            let depth = route["depth"].as_f64().ok_or("route depth not numeric")?;
            if !(-1.0..=1.0).contains(&depth) {
                return Err(format!("route depth outside signed range: {depth}"));
            }
            signed_depths += 1;
        }
    }
    if signed_depths != 11 {
        return Err(format!(
            "expected 11 signed matrix routes, found {signed_depths}"
        ));
    }

    let depth_auto = actions("song-sketch/fw162-163-matrix-depth-automation-recipe.json")?;
    let mut depth_points = 0usize;
    for action in &depth_auto {
        let target = action["target"].as_str().ok_or("depth target not string")?;
        if !target.starts_with("forge:matrix.") || !target.ends_with(".depth") {
            return Err(format!("unexpected depth target {target}"));
        }
        for point in action["points"]
            .as_array()
            .ok_or("depth points not array")?
        {
            let value = point["value"]
                .as_f64()
                .ok_or("depth point value not numeric")?;
            if !(-1.0..=1.0).contains(&value) {
                return Err(format!("depth point outside signed range: {value}"));
            }
            depth_points += 1;
        }
    }
    if depth_points != 29 {
        return Err(format!(
            "expected 29 signed depth points, found {depth_points}"
        ));
    }

    let lifecycle = actions("song-sketch/fw165-clear-route-change-rebind-recipe.json")?;
    if lifecycle.len() != 3
        || lifecycle[0]["op"] != "automate"
        || lifecycle[0]["points"].as_array().map_or(1, Vec::len) != 0
        || lifecycle[1]["op"] != "forge"
        || lifecycle[2]["op"] != "automate"
    {
        return Err("FW165 lifecycle must be clear -> route patch -> rebind".into());
    }

    let evidence = read_json("song-sketch/fw157-168-evidence.json")?;
    if evidence["fw167DeterministicRebuild"]["semanticEqual"] != true
        || evidence["fw167DeterministicRebuild"]["rebuildBitExact"] != true
        || evidence["fw167DeterministicRebuild"]["blockComparison"] != "bit-exact"
    {
        return Err("FW167 deterministic evidence drifted".into());
    }
    if evidence["fw166ReopenMixSoloWetDry"]["unsoloBitExactFinal"] != true {
        return Err("FW166 unsolo evidence drifted".into());
    }
    if evidence["fw168ListeningMapAndGaps"]["minimalExecutableGaps"]
        .as_array()
        .map_or(0, Vec::len)
        != 3
    {
        return Err("FW168 must retain three executable CLI gap probes".into());
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "example":"fw157-168-sectional-production",
            "schema":1,
            "title":"Northbound Static — sectional edition",
            "sectionalChainActions":64,
            "fullPositiveChainActions":80,
            "tracks":4,
            "editableClips":24,
            "editableNotes":total,
            "signedMatrixRoutes":signed_depths,
            "signedDepthAutomationPoints":depth_points,
            "masterRenderSha256":evidence["fw167DeterministicRebuild"]["block512Sha256"],
            "walkthrough":"song-sketch/FW157-168-SECTIONAL-PRODUCTION.md",
            "limitations":evidence["limitations"]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
