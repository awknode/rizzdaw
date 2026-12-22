use serde_json::{Value, json};
use std::collections::BTreeSet;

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
    let evidence = read_json("song-sketch/fw217-228-evidence.json")?;
    let catalog = read_json("expressive-patches/fw217-228-ensemble-bank.catalog.json")?;
    let patches = catalog["patchFiles"]
        .as_array()
        .ok_or("catalog patchFiles missing")?;
    if patches.len() != 6
        || catalog["shortPlayableStudies"]
            .as_array()
            .map_or(0, Vec::len)
            != 6
    {
        return Err("catalog does not contain six patches and six short studies".into());
    }
    let mut names = BTreeSet::new();
    for row in patches {
        let file = row["file"].as_str().ok_or("patch file missing")?;
        let patch = read_json(
            file.strip_prefix("experimental/forge-visual-model/")
                .unwrap_or(file),
        )?;
        let name = patch["preset"].as_str().ok_or("patch preset missing")?;
        if !names.insert(name.to_owned()) || patch["version"] != 1 {
            return Err("duplicate or malformed patch identity".into());
        }
        let routes = patch["route"].as_array().ok_or("patch route missing")?;
        if routes.is_empty() || routes.len() > 4 {
            return Err(format!("{name}: unexpected route count"));
        }
        for route in routes {
            let slot = route["slot"].as_u64().ok_or("route slot missing")?;
            if route["depth"] != 0.0
                || !patch["set"]
                    .get(format!("matrix.{slot}.depth"))
                    .is_some_and(Value::is_number)
            {
                return Err(format!(
                    "{name}: canonical depth wire representation drifted"
                ));
            }
        }
    }
    let expected = [
        ("song-sketch/fw217-222-foundation-bank-recipe.json", 8),
        (
            "song-sketch/fw224-complementary-voicing-study-recipe.json",
            6,
        ),
        ("song-sketch/fw225-dry-return-balance-recipe.json", 6),
        ("song-sketch/fw226-automated-depth-phrasing-recipe.json", 3),
        ("song-sketch/fw227-low-polyphony-variant-recipe.json", 6),
    ];
    for (path, count) in expected {
        if actions(path)?.len() != count {
            return Err(format!("{path}: action count drifted"));
        }
    }
    let notes_actions = actions("song-sketch/fw224-complementary-voicing-study-recipe.json")?;
    let mut total = 0usize;
    let mut ranges = serde_json::Map::new();
    for action in notes_actions {
        let track = action["track"].as_str().ok_or("notes track missing")?;
        let notes = action["notes"].as_array().ok_or("notes missing")?;
        total += notes.len();
        let low = notes
            .iter()
            .filter_map(|n| n["key"].as_u64())
            .min()
            .ok_or("empty notes")?;
        let high = notes
            .iter()
            .filter_map(|n| n["key"].as_u64())
            .max()
            .ok_or("empty notes")?;
        ranges.insert(
            track.to_owned(),
            json!({"notes":notes.len(),"keys":[low,high]}),
        );
    }
    if total != 260 {
        return Err("complementary study note count drifted".into());
    }
    if ranges["Pad"]["keys"] != json!([41, 69])
        || ranges["Bass"]["keys"] != json!([29, 48])
        || ranges["Lead"]["keys"] != json!([69, 79])
    {
        return Err("complementary voicing ranges drifted".into());
    }
    let low = actions("song-sketch/fw227-low-polyphony-variant-recipe.json")?;
    let poly: Vec<u64> = low
        .iter()
        .filter_map(|a| a["set"]["polyphony"].as_u64())
        .collect();
    if poly != [4, 3, 2, 3, 2, 4] {
        return Err("low-polyphony variant drifted".into());
    }
    let render = &evidence["rowEvidence"]["fw225DryVersusReturnBalance"];
    if render["hashesDistinct"] != true
        || evidence["rowEvidence"]["fw227LowPolyphonyVariant"]["hashDistinctFromWet"] != true
        || evidence["commands"]["exit0"] != 21
    {
        return Err("render or command evidence drifted".into());
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw217-228-ensemble-bank",
            "schema":1,
            "ok":true,
            "patchCount":patches.len(),
            "shortStudyCount":catalog["shortPlayableStudies"].as_array().map_or(0,Vec::len),
            "chainActions":expected.iter().map(|(_,n)|*n).sum::<usize>(),
            "studyNotes":total,
            "voicingRanges":ranges,
            "lowPolyphony":poly,
            "renderRepeatsBitIdentical":evidence["rowEvidence"]["fw228ReplayMeasurementLimitations"]["repeatBitIdentical"]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
