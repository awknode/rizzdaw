use serde_json::{Value, json};

fn read_json(path: &str) -> Result<Value, String> {
    serde_json::from_str(&std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?)
        .map_err(|e| format!("{path}: {e}"))
}

fn notes<'a>(recipe: &'a Value, track: &str) -> Result<&'a [Value], String> {
    recipe["actions"]
        .as_array()
        .and_then(|actions| {
            actions
                .iter()
                .find(|action| action["op"] == "notes" && action["track"] == track)
        })
        .and_then(|action| action["notes"].as_array())
        .map(Vec::as_slice)
        .ok_or_else(|| format!("missing notes action for {track}"))
}

fn key_range(notes: &[Value]) -> Result<(u64, u64), String> {
    let low = notes
        .iter()
        .filter_map(|note| note["key"].as_u64())
        .min()
        .ok_or("missing low key")?;
    let high = notes
        .iter()
        .filter_map(|note| note["key"].as_u64())
        .max()
        .ok_or("missing high key")?;
    Ok((low, high))
}

fn count_in_ticks(notes: &[Value], low: u64, high: u64) -> usize {
    notes
        .iter()
        .filter(|note| {
            note["start"]
                .as_u64()
                .is_some_and(|start| (low..high).contains(&start))
        })
        .count()
}

fn main() -> Result<(), String> {
    let variation = read_json("song-sketch/fw95-variation-silence-recipe.json")?;
    let touch = read_json("song-sketch/fw105-touch-exercise-recipe.json")?;
    let chorus = read_json("song-sketch/fw107-sparse-chorus-answer-recipe.json")?;
    let low_end = read_json("song-sketch/fw107-sparse-chorus-answer-low-end-plus12-recipe.json")?;
    let reversal = read_json("song-sketch/fw103-quick-edit-reversal-recipe.json")?;
    let evidence = read_json("song-sketch/fw103-110-evidence.json")?;

    let mut register = serde_json::Map::new();
    for track in ["Bass", "Chords", "Lead"] {
        let source = notes(&variation, track)?;
        let arranged = notes(&chorus, track)?;
        let (low, high) = key_range(arranged)?;
        if !arranged.iter().all(|note| {
            source.iter().any(|source_note| {
                source_note["start"] == note["start"]
                    && source_note["key"] == note["key"]
                    && source_note["duration"] == note["duration"]
                    && source_note["velocity"] == note["velocity"]
            })
        }) {
            return Err(format!(
                "{track} chorus answer is not exact reused clip material"
            ));
        }
        register.insert(
            track.to_owned(),
            json!({
                "keys":[low,high],
                "noteCount":arranged.len(),
                "lastEndTicks":arranged.iter().map(|note| note["start"].as_u64().unwrap()+note["duration"].as_u64().unwrap()).max().unwrap_or(0),
            }),
        );
    }

    let bass = notes(&chorus, "Bass")?;
    let low_bass = notes(&low_end, "Bass")?;
    if bass.len() != low_bass.len()
        || !bass.iter().zip(low_bass).all(|(normal, raised)| {
            normal["start"] == raised["start"]
                && normal["duration"] == raised["duration"]
                && normal["velocity"] == raised["velocity"]
                && raised["key"].as_u64() == normal["key"].as_u64().map(|key| key + 12)
        })
    {
        return Err("low-end fallback is not an exact +12 semitone bass transpose".into());
    }

    let lead_touch = notes(&touch, "Lead")?;
    if lead_touch.len() != 28
        || count_in_ticks(lead_touch, 0, 7_680) != 8
        || count_in_ticks(lead_touch, 7_680, 15_360) != 8
        || count_in_ticks(lead_touch, 15_360, 23_040) != 8
        || count_in_ticks(lead_touch, 23_040, 26_880) != 4
    {
        return Err("touch exercise section counts drifted".into());
    }
    for note in lead_touch {
        let bar_index = note["start"].as_u64().unwrap() / 3_840;
        let expected = match bar_index {
            0 | 1 => (64, 192),
            2 | 3 => (104, 192),
            4 | 5 => (64, 576),
            6 => (104, 576),
            _ => return Err("touch exercise note entered bar8".into()),
        };
        if note["velocity"].as_u64() != Some(expected.0)
            || note["duration"].as_u64() != Some(expected.1)
        {
            return Err("touch exercise velocity/duration contract drifted".into());
        }
    }

    let reverse_set = reversal["actions"][0]["set"].clone();
    if reverse_set
        != json!({
            "filter1.cutoff":0.32204724424634423,
            "env1.release":0.45436616348972114,
            "matrix.3.depth":0.535
        })
    {
        return Err("quick reversal no longer restores the exact original bass values".into());
    }

    let controls = json!({
        "keyboard":{
            "Bass":"E1..F2 (keys28..41); optional +12 transpose E2..F3 (keys40..53)",
            "Chords":"F3..C#5 (keys53..73); easiest answer chord keys57/61/69",
            "Lead":"G4..G5 (keys67..79); best two-bar excerpt keys69..78"
        },
        "touchExercise":{
            "samePitches":[69,72,76,74],
            "startsWithinBarTicks":[0,960,1920,2880],
            "velocityContrast":[64,104],
            "durationContrastTicks":[192,576],
            "fixedPatch":"Lead patch remains unchanged; Bass/Chords are cleared only in this exercise"
        },
        "soundEditAndReversal":{
            "quickEdit":"existing fw97-embedded-dark recipe: filter1.cutoff 140Hz, env1.release 0.07s, matrix.3.depth +0.03 physical",
            "reversal":"fw103-quick-edit-reversal restores exact wire cutoff0.32204724424634423, release0.45436616348972114, depth0.535"
        },
        "automation":"Chords forge.filter1.cutoff in Hz: 650 at tick0, 1400 at tick15360, 900 at tick26880"
    });

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw103-110-musician-playthrough",
            "schema":1,
            "basePin":evidence["baseCommit"],
            "sectionMap":evidence["sectionMap"],
            "keyboardRegister":register,
            "bestPlayableExcerpts":evidence["bestPlayableExcerpts"],
            "touchExercise":{
                "recipe":"song-sketch/fw105-touch-exercise-recipe.json",
                "measuredRatios":evidence["touchExercise"]["measuredRatios"],
                "sections":evidence["touchExercise"]["sections"]
            },
            "sparseChorusAnswer":{
                "recipe":"song-sketch/fw107-sparse-chorus-answer-recipe.json",
                "construction":evidence["sparseChorusAnswer"]["construction"],
                "noteCounts":evidence["sparseChorusAnswer"]["chorusNoteCounts"],
                "render":evidence["sparseChorusAnswer"]["render"]
            },
            "lowEndFallback":evidence["lowEndFallback"],
            "relocation":evidence["relocation"],
            "recoveredVariationIdentity":evidence["recoveredVariationIdentity"],
            "quickEditReversal":evidence["quickEditReversal"],
            "controls":controls,
            "userFacingReplayInstructions":[
                "Build once from the repository root: cargo build --release -p rizzdaw-cli",
                "Seed a blank editable direct-Forge project: cargo run --locked --release --manifest-path experimental/forge-visual-model/Cargo.toml --example fw93_seed_blank_live_project -- /tmp/forge-play",
                "Apply the sketch, variation and automation in order, keeping every output in /tmp/forge-play: fw93-blank-sketch-recipe.json, then fw95-variation-silence-recipe.json, then fw97-automation-recipe.json",
                "For the concise chorus playthrough, apply song-sketch/fw107-sparse-chorus-answer-recipe.json; if keys28..41 are below your keyboard, apply song-sketch/fw107-sparse-chorus-answer-low-end-plus12-recipe.json instead",
                "Practice the touch exercise by applying song-sketch/fw105-touch-exercise-recipe.json to a copy of the automated sketch: same four pitches, soft/short then loud/short then soft/long then loud/long",
                "Validate with rizzdaw-cli validate, inspect note_count/tracks with rizzdaw-cli inspect, and render 9 bars with rizzdaw-cli render --range 9 --block 512; bar8 is deliberate release-tail silence and bar9 is post-roll",
                "For a quick sound reversal, apply the existing fw97-embedded-dark edit then song-sketch/fw103-quick-edit-reversal-recipe.json; the measured project bytes returned exactly to the pre-edit hash"
            ],
            "limitations":evidence["limitations"]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
