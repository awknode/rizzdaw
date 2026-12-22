use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::{Draft, Target};
use serde_json::json;

fn edits(index: usize, voicing: usize) -> &'static [(&'static str, f64)] {
    const BASS_DARK: &[(&str, f64)] = &[
        ("filter1.cutoff", 140.0),
        ("env1.release", 0.07),
        ("matrix.3.depth", 0.03),
    ];
    const BASS_BRIGHT: &[(&str, f64)] = &[
        ("filter1.cutoff", 260.0),
        ("env1.release", 0.12),
        ("glide.time", 0.025),
    ];
    const KEYS_DARK: &[(&str, f64)] = &[
        ("filter1.cutoff", 2200.0),
        ("osc2.level", 0.06),
        ("env1.release", 0.22),
    ];
    const KEYS_BRIGHT: &[(&str, f64)] = &[
        ("filter1.cutoff", 3800.0),
        ("osc2.level", 0.20),
        ("matrix.2.depth", 0.65),
    ];
    const PAD_DARK: &[(&str, f64)] = &[
        ("filter1.cutoff", 650.0),
        ("matrix.1.depth", 0.15),
        ("matrix.3.depth", 0.16),
    ];
    const PAD_BRIGHT: &[(&str, f64)] = &[
        ("filter1.cutoff", 1400.0),
        ("env1.attack", 1.1),
        ("matrix.1.depth", 0.36),
    ];
    match (index, voicing) {
        (_, 0) => &[],
        (0, 1) => BASS_DARK,
        (0, 2) => BASS_BRIGHT,
        (1, 1) => KEYS_DARK,
        (1, 2) => KEYS_BRIGHT,
        (2, 1) => PAD_DARK,
        (2, 2) => PAD_BRIGHT,
        _ => &[],
    }
}

fn main() -> Result<(), String> {
    let files = [
        "expressive-patches/velvet-anchor-bass.patch.json",
        "expressive-patches/glass-velocity-keys.patch.json",
        "expressive-patches/slow-horizon-pad.patch.json",
    ];
    let target = Target {
        track: TrackId::from_u128(9701),
        slot: DeviceId::from_u128(9702),
        revision: 1,
    };
    let mut sounds = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let patch: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?,
        )
        .map_err(|e| format!("{file}: {e}"))?;
        let name = patch["preset"]
            .as_str()
            .ok_or("missing example provenance")?;
        let mut voicings = Vec::new();
        for voicing in 0..3 {
            let mut draft = Draft::new(target, patch.clone())?;
            for &(key, plain) in edits(index, voicing) {
                draft.set_plain(key, plain)?;
            }
            let values: serde_json::Map<_, _> = edits(index, voicing)
                .iter()
                .map(|&(key, plain)| {
                    (
                        key.to_owned(),
                        json!({
                            "physical":plain,
                            "wire":draft.patch()["set"][key],
                        }),
                    )
                })
                .collect();
            let mut apply_body = draft.patch().clone();
            let removed = apply_body.as_object_mut().unwrap().remove("preset");
            let voicing_name = ["Original", "Darker Close", "Brighter Open"][voicing];
            voicings.push(json!({
                "voicing":voicing_name,
                "draftName":draft.name(),
                "exactPerformEdits":values,
                "applyRemovesUnknownExamplePreset":removed==Some(json!(name)),
                "applyBodyHasPreset":apply_body.get("preset").is_some(),
                "playbackIdentity":"full self-contained set/route body; no factory lookup",
            }));
        }
        sounds.push(json!({"name":name,"source":file,"voicings":voicings}));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw97-98-perform-exact-values",
            "schema":1,
            "studioPerformPin":"042a23e8f5a65ef9366a52cfec3a309083b0011c",
            "comparedReadOnly":true,
            "sounds":sounds,
            "provenanceCases":[
                "embedded example/factory-style label: preserved as patch metadata, never expanded unless explicitly requested as an exact factory preset",
                "unlabeled/label removed on Perform apply: playback remains the full self-contained patch; Studio names it Custom patch",
                "known exact factory label: factory lookup is supported only when the recipe explicitly selects that exact factory name"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
