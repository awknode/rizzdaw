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

fn note_count(actions: &[Value], track: &str) -> Result<usize, String> {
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
        ("song-sketch/fw141-foundation-rhythm-recipe.json", 6),
        ("song-sketch/fw141-foundation-harmony-recipe.json", 4),
        ("song-sketch/fw142-147-strict-arrangement-recipe.json", 4),
        ("song-sketch/fw148-performance-pass-recipe.json", 4),
        ("song-sketch/fw149-matrix-patches-recipe.json", 4),
        ("song-sketch/fw150-automation-recipe.json", 4),
        ("song-sketch/fw151-mix-fx-recipe.json", 12),
    ];
    for (path, expected) in chain {
        let found = actions(path)?.len();
        if found != expected {
            return Err(format!(
                "{path}: expected {expected} actions, found {found}"
            ));
        }
    }

    let strict = actions("song-sketch/fw142-147-strict-arrangement-recipe.json")?;
    let performance = actions("song-sketch/fw148-performance-pass-recipe.json")?;
    let expected_counts = [("Bass", 184), ("Drums", 469), ("Pad", 179), ("Lead", 113)];
    for (track, count) in expected_counts {
        if note_count(&strict, track)? != count || note_count(&performance, track)? != count {
            return Err(format!("{track}: note count drifted from {count}"));
        }
    }
    let mut moved = 0usize;
    let mut velocities = 0usize;
    let mut durations = 0usize;
    for (before, after) in strict.iter().zip(&performance) {
        let a = before["notes"].as_array().ok_or("strict notes not array")?;
        let b = after["notes"]
            .as_array()
            .ok_or("performance notes not array")?;
        for (x, y) in a.iter().zip(b) {
            moved += usize::from(x["start"] != y["start"]);
            velocities += usize::from(x["velocity"] != y["velocity"]);
            durations += usize::from(x["duration"] != y["duration"]);
        }
    }
    if (moved, velocities, durations) != (493, 618, 245) {
        return Err(format!(
            "performance pass drifted: moved={moved}, velocities={velocities}, durations={durations}"
        ));
    }

    let supported = [
        "filter1.cutoff",
        "filter2.cutoff",
        "osc1.pos",
        "osc2.pos",
        "osc1.level",
        "osc2.level",
        "glide.time",
    ];
    let matrix = actions("song-sketch/fw149-matrix-patches-recipe.json")?;
    let mut route_count = 0usize;
    for action in &matrix {
        for route in action["route"]
            .as_array()
            .ok_or("matrix action missing route")?
        {
            let dest = route["dest"].as_str().ok_or("route dest not string")?;
            if !supported.contains(&dest) {
                return Err(format!("unsupported matrix destination {dest}"));
            }
            route_count += 1;
        }
    }
    if route_count != 11 {
        return Err(format!("expected 11 matrix routes, found {route_count}"));
    }

    let automation = actions("song-sketch/fw150-automation-recipe.json")?;
    let points: usize = automation
        .iter()
        .map(|a| a["points"].as_array().map_or(0, Vec::len))
        .sum();
    if points != 22 {
        return Err(format!("expected 22 automation points, found {points}"));
    }
    for action in &automation {
        let target = action["target"]
            .as_str()
            .and_then(|s| s.strip_prefix("forge:"))
            .ok_or("automation target is not forge:")?;
        if !supported.contains(&target) {
            return Err(format!("unsupported automation target {target}"));
        }
    }

    let mix = actions("song-sketch/fw151-mix-fx-recipe.json")?;
    if mix.iter().filter(|a| a["op"] == "add_return").count() != 2 {
        return Err("expected exactly Verb and Echo returns".into());
    }

    let sparse = actions("song-sketch/fw155-sparse-chorus-fallback-recipe.json")?;
    let sparse_notes = note_count(&sparse, "Drums")? + note_count(&sparse, "Lead")?;
    if sparse_notes != 446 {
        return Err(format!(
            "sparse replacement note count drifted: {sparse_notes}"
        ));
    }

    let evidence = read_json("song-sketch/fw141-156-evidence.json")?;
    if evidence["fw155ListeningCandidates"]["masterWav"]["sha256"]
        != "7632c27a108be32b0024db840ace9a1b57b29e62f3fd352b4fe2c7a8d8d354e8"
    {
        return Err("master render evidence hash drifted".into());
    }
    if evidence["fw153Rebuild"]["bitExactAudio"] != true {
        return Err("FW153 rebuild evidence must remain bit-exact".into());
    }

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "example":"fw141-156-original-production",
            "schema":1,
            "title":"Northbound Static",
            "chainActions":chain.iter().map(|(_,n)|n).sum::<usize>(),
            "tracks":4,
            "editableNotes":945,
            "matrixRoutes":route_count,
            "automationPoints":points,
            "performancePass":{"movedStarts":moved,"changedVelocities":velocities,"changedDurations":durations},
            "sparseReplacementNotes":sparse_notes,
            "masterRenderSha256":"7632c27a108be32b0024db840ace9a1b57b29e62f3fd352b4fe2c7a8d8d354e8",
            "walkthrough":"song-sketch/FW141-156-PRODUCTION.md",
            "limitations":evidence["limitations"]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
