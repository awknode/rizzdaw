use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::params::V1;
use rizz_dsp::motion::division::Division;
use rizz_forge_visual_model::{TempoDivisionDuration, tempo_time_label};
use rizz_vm::forge::control::ScalarControl;
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

const RUNE_ADSR: &str = include_str!("../../rune/src/studio/forge/adsr.rs");

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}

fn normalized(key: &str, seconds: f64) -> Result<f64, String> {
    V1::get(key)
        .and_then(|d| d.normalize(seconds))
        .ok_or_else(|| format!("cannot normalize {key} {seconds}"))
}

fn opening_patch() -> Result<Value, String> {
    Ok(json!({
        "version":1,
        "preset":"FW47",
        "set":{
            "env1.attack":normalized("env1.attack",0.5)?,
            "env1.decay":normalized("env1.decay",0.2)?,
            "env1.release":normalized("env1.release",1.0)?
        }
    }))
}

fn canonical_divisions(bpm: f64) -> Result<Vec<TempoDivisionDuration<'static>>, String> {
    rizz_vm::forge::modulation::divisions()
        .iter()
        .map(|label| {
            let division: Division = label
                .parse()
                .map_err(|_| format!("canonical division {label} failed to parse"))?;
            Ok(TempoDivisionDuration {
                label,
                seconds: division.ticks() as f64 * 60.0 / (bpm * 960.0),
            })
        })
        .collect()
}

fn label_json(label: &rizz_forge_visual_model::TempoTimeLabel) -> Value {
    json!({
        "seconds":label.seconds,
        "bpm":label.bpm,
        "beats":label.beats,
        "freeCompactText":label.free_compact_text,
        "freeAccessibleText":label.free_accessible_text,
        "compactText":label.compact_text,
        "accessibleText":label.accessible_text,
        "exactDivisionLabel":label.exact_division_label,
        "nearestDivisionLabel":label.nearest_division_label,
        "nearestDivisionSeconds":label.nearest_division_seconds,
        "nearestErrorSeconds":label.nearest_error_seconds,
        "nearestErrorPercentOfDivision":label.nearest_error_percent_of_division,
        "exactToleranceSeconds":label.exact_tolerance_seconds,
    })
}

fn row(draft: &Draft, key: &str, bpm: f64) -> Result<Value, String> {
    let control = ScalarControl::bind(draft, key).ok_or_else(|| format!("missing {key}"))?;
    let seconds = control
        .plain()
        .ok_or_else(|| format!("{key} is not scalar time"))?;
    let divisions = canonical_divisions(bpm)?;
    let label = tempo_time_label(seconds, bpm, &divisions, 1e-12)?;
    Ok(json!({
        "key":key,
        "canonicalReadout":control.readout(),
        "physicalSeconds":seconds,
        "tempoLabel":label_json(&label),
    }))
}

fn line(source: &str, needle: &str) -> usize {
    source
        .lines()
        .enumerate()
        .find_map(|(i, line)| line.contains(needle).then_some(i + 1))
        .unwrap_or(0)
}

fn main() -> Result<(), String> {
    let draft = Draft::new(target(), opening_patch()?)?;
    let keys = ["env1.attack", "env1.decay", "env1.release"];
    let rows120 = keys
        .iter()
        .map(|key| row(&draft, key, 120.0))
        .collect::<Result<Vec<_>, _>>()?;
    let rows140 = keys
        .iter()
        .map(|key| row(&draft, key, 140.0))
        .collect::<Result<Vec<_>, _>>()?;
    let output = json!({
        "fixture":"fw47-env-tempo-free-time-labels",
        "schema":1,
        "studioConsumerPin":"875754ee96447c7c7c05dc4c56e8f983c33d70ea",
        "source":"canonical envelope scalar values and canonical division tick table converted by isolated reusable tempo/free-time label helper",
        "helper":{
            "repositoryPath":"experimental/forge-visual-model/src/lib.rs",
            "function":"tempo_time_label(seconds, bpm, caller_supplied_canonical_divisions, exact_tolerance_seconds)",
            "semantics":"tempo-reference explanatory label only; exact free time is always retained and no envelope tempo-sync mode is implied",
            "exactToleranceSeconds":1e-12,
            "divisionSource":"canonical rizz-vm modulation::divisions parsed by rizz-dsp Division; durations use canonical 960 PPQ ticks"
        },
        "runeCallSite":{
            "path":"experimental/rune/src/studio/forge/adsr.rs",
            "function":"view lane closure",
            "lineAtLocalRuneSource":line(RUNE_ADSR,"tile("),
            "lineAtStudioPin875754":314,
            "readoutKeyPattern":"forge-tile-{key}",
            "integrationPoint":"for envN.attack/decay/release, augment the scalar tile accessibility/help with TempoTimeLabel.accessible_text; compact visual text may use exact division only when exact, otherwise free time; no Rune edit made here"
        },
        "existingImplementationAssessment":"canonical readout displays free seconds/ms only and Forge ENV descriptors have no tempo-sync mode; no existing consumer exposes a truthful tempo-reference conversion",
        "patch":draft.patch(),
        "rowsAt120Bpm":rows120,
        "rowsAt140Bpm":rows140,
        "boundaries":[
            "ENV attack/decay/release remain free-running seconds in patch and DSP; the division label is explanatory tempo reference, never a sync mode or quantized write",
            "the compact label uses a division only when the free time matches within the explicit 1 picosecond tolerance; otherwise it remains unit-preserving free time",
            "nearest-division error is signed as free seconds minus division seconds and is always exposed in accessible text",
            "division durations are continuous musical periods from canonical 960 PPQ ticks, not rounded audio-frame periods",
            "tempo is host context input; the helper does not read transport state or mutate DSP"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
