//! Patch-topology and structural-audition vectors shared by Forge hosts.

use super::DIRECT_VECTOR_EPSILON;
use crate::forge::control::{Gesture, ScalarControl, ScalarTransaction};
use crate::forge::modulation::{RatePatternEdit, RouteField};
use crate::forge::{Draft, Preset, Target, json};
use serde::Serialize;
use serde_json::Value;

/// Opening patch state for a topology-aware vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum TopologyVectorOpening {
    /// Canonical empty v1 patch: implicit defaults and no routes.
    Empty,
    /// Fully expanded canonical factory preset patch.
    FactoryPreset(&'static str),
}

/// Which structural interaction surface a topology vector exercises.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum TopologyVectorKind {
    RoutingDepth,
    RhythmicLfo,
    PresetAudition,
    MacroPerformance,
}

/// One host-neutral structural or topology interaction. Scalar inputs still go
/// through `ScalarTransaction`; structural operations use the validated Draft
/// boundary rather than raw `patch_json` manipulation.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum TopologyVectorInput {
    Key {
        key: &'static str,
        steps: f64,
        fine: bool,
    },
    Type {
        key: &'static str,
        text: &'static str,
    },
    Reset {
        key: &'static str,
    },
    SetRoutePresent {
        slot: u64,
        present: bool,
    },
    CycleRoute {
        slot: u64,
        field: RouteField,
        backwards: bool,
    },
    RatePatternStarter {
        key: &'static str,
    },
    CycleRateStepLength {
        key: &'static str,
        index: usize,
        backwards: bool,
    },
    CycleRateStepRate {
        key: &'static str,
        index: usize,
        backwards: bool,
    },
    SetRatePatternContinuous {
        key: &'static str,
        continuous: bool,
    },
    AddRatePatternStep {
        key: &'static str,
    },
    RemoveRatePatternStep {
        key: &'static str,
        index: usize,
    },
    ClearRatePattern {
        key: &'static str,
    },
    WobbleRate(&'static str),
    SearchFactoryPreset {
        query: &'static str,
    },
    SelectFactoryPreset(&'static str),
    PerformanceFactoryMacro {
        preset: &'static str,
        label: &'static str,
        plain: f64,
    },
    CancelDraft,
}

/// One complete patch-topology vector. These vectors cover interactions whose
/// correctness depends on routes, pattern objects, factory preset expansion or
/// performance mappings rather than one isolated scalar default.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct TopologyInteractionVector {
    pub id: &'static str,
    pub title: &'static str,
    pub kind: TopologyVectorKind,
    pub opening: TopologyVectorOpening,
    pub inputs: &'static [TopologyVectorInput],
}

use TopologyVectorInput as T;

const ROUTING_DEPTH: &[TopologyVectorInput] = &[
    T::Key {
        key: "matrix.2.depth",
        steps: 2.,
        fine: false,
    },
    T::Key {
        key: "matrix.2.depth",
        steps: -1.,
        fine: true,
    },
];
const RHYTHMIC_LFO: &[TopologyVectorInput] = &[
    T::RatePatternStarter {
        key: "lfo1.pattern",
    },
    T::CycleRateStepRate {
        key: "lfo1.pattern",
        index: 1,
        backwards: false,
    },
    T::CycleRateStepRate {
        key: "lfo1.pattern",
        index: 1,
        backwards: false,
    },
    T::CycleRateStepLength {
        key: "lfo1.pattern",
        index: 0,
        backwards: false,
    },
    T::SetRatePatternContinuous {
        key: "lfo1.pattern",
        continuous: true,
    },
    T::AddRatePatternStep {
        key: "lfo1.pattern",
    },
    T::CancelDraft,
];
const PRESET_AUDITION: &[TopologyVectorInput] = &[
    T::SearchFactoryPreset {
        query: "bank:wobble genre:dubstep character:wide",
    },
    T::SelectFactoryPreset("Wobble 1/8T"),
    T::Key {
        key: "osc1.pos",
        steps: 5.,
        fine: false,
    },
    T::CancelDraft,
];
const MACRO_PERFORMANCE: &[TopologyVectorInput] = &[
    T::WobbleRate("1/16"),
    T::PerformanceFactoryMacro {
        preset: "Wobble 1/8T",
        label: "Wobble Depth",
        plain: 0.5,
    },
    T::PerformanceFactoryMacro {
        preset: "Wobble 1/8T",
        label: "Grit",
        plain: 9.,
    },
    T::PerformanceFactoryMacro {
        preset: "Wobble 1/8T",
        label: "Vowel/Table",
        plain: 0.625,
    },
];

/// Canonical topology vectors consumed by both Plugin and Rune harnesses.
pub fn topology_vectors() -> &'static [TopologyInteractionVector] {
    &[
        TopologyInteractionVector {
            id: "topology-routing-depth-override-feedback",
            title: "matrix depth override updates signed route feedback while preserving base depth",
            kind: TopologyVectorKind::RoutingDepth,
            opening: TopologyVectorOpening::FactoryPreset("Deep Diction"),
            inputs: ROUTING_DEPTH,
        },
        TopologyInteractionVector {
            id: "topology-rhythmic-lfo-pattern-edit-cancel",
            title: "rhythmic LFO pattern steps edit through the validated object boundary and cancel exactly",
            kind: TopologyVectorKind::RhythmicLfo,
            opening: TopologyVectorOpening::Empty,
            inputs: RHYTHMIC_LFO,
        },
        TopologyInteractionVector {
            id: "topology-preset-search-audition-cancel",
            title: "metadata-aware preset search selects a whole audition patch, accepts a scalar override and cancels exactly",
            kind: TopologyVectorKind::PresetAudition,
            opening: TopologyVectorOpening::Empty,
            inputs: PRESET_AUDITION,
        },
        TopologyInteractionVector {
            id: "topology-macro-performance-feedback",
            title: "factory performance macros expose rate, depth, grit and table feedback through real patch wires",
            kind: TopologyVectorKind::MacroPerformance,
            opening: TopologyVectorOpening::FactoryPreset("Wobble 1/8T"),
            inputs: MACRO_PERFORMANCE,
        },
    ]
}

/// Serializable owned form of `RouteFeedback` for machine-readable witnesses.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TopologyRouteWitness {
    pub slot: u64,
    pub source: String,
    pub via: Option<String>,
    pub destination: String,
    pub base_depth: f64,
    pub depth: f64,
    pub depth_overridden: bool,
}

/// State after one topology input. `patch` is the whole canonical draft patch;
/// these patches are small, bounded offline fixtures, not audio-thread data.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TopologyStageReport {
    pub input_index: usize,
    pub input: TopologyVectorInput,
    pub edit_revision: u64,
    pub dirty: bool,
    pub name: String,
    pub patch: Value,
    pub preview_bytes: Option<usize>,
    pub preview_error: Option<String>,
    pub request: Option<Value>,
    pub last_touched: Option<&'static str>,
    pub grit: Option<f64>,
    pub search_results: Vec<String>,
    pub routes: Vec<TopologyRouteWitness>,
}

/// Machine-readable result of replaying one topology vector.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TopologyVectorReport {
    pub vector_id: &'static str,
    pub kind: TopologyVectorKind,
    pub opening: TopologyVectorOpening,
    pub input_count: usize,
    pub stages: Vec<TopologyStageReport>,
    pub errors: Vec<String>,
}

fn opening_patch(opening: TopologyVectorOpening) -> Result<Value, String> {
    match opening {
        TopologyVectorOpening::Empty => Ok(json!({"version":1,"set":{}})),
        TopologyVectorOpening::FactoryPreset(name) => {
            let factory = rizz_dsp::forge::presets::find(name)
                .ok_or_else(|| format!("Unknown factory preset {name}"))?;
            Ok(Preset::from_factory(factory)?.patch)
        }
    }
}

fn scalar_input(draft: &mut Draft, key: &str, gesture: Gesture) -> Result<(), String> {
    let mut tx = ScalarTransaction::begin(draft, key).ok_or("Missing topology scalar control")?;
    tx.change(draft, gesture)?;
    tx.commit(draft)?;
    Ok(())
}

fn mutate_rate_pattern(
    draft: &mut Draft,
    key: &str,
    mutate: impl FnOnce(&mut RatePatternEdit) -> Result<(), String>,
) -> Result<(), String> {
    let mut pattern = draft
        .rate_pattern(key)
        .ok_or("Missing rate pattern for topology input")?;
    mutate(&mut pattern)?;
    draft.pattern(key, Some(pattern.into_value()))
}

fn apply_input(
    draft: &mut Draft,
    input: TopologyVectorInput,
    search_results: &mut Vec<String>,
) -> Result<(), String> {
    search_results.clear();
    match input {
        T::Key { key, steps, fine } => {
            let control =
                ScalarControl::bind(draft, key).ok_or("Missing topology scalar control")?;
            scalar_input(draft, key, control.step_gesture(steps, fine))
        }
        T::Type { key, text } => scalar_input(draft, key, Gesture::Type(text.into())),
        T::Reset { key } => scalar_input(draft, key, Gesture::Reset),
        T::SetRoutePresent { slot, present } => draft.set_route_present(slot, present),
        T::CycleRoute {
            slot,
            field,
            backwards,
        } => draft.cycle_route(slot, field, backwards),
        T::RatePatternStarter { key } => {
            draft.pattern(key, Some(RatePatternEdit::starter().into_value()))
        }
        T::CycleRateStepLength {
            key,
            index,
            backwards,
        } => mutate_rate_pattern(draft, key, |pattern| {
            pattern.cycle_step_length(index, backwards)
        }),
        T::CycleRateStepRate {
            key,
            index,
            backwards,
        } => mutate_rate_pattern(draft, key, |pattern| {
            pattern.cycle_step_rate(index, backwards)
        }),
        T::SetRatePatternContinuous { key, continuous } => {
            mutate_rate_pattern(draft, key, |pattern| {
                pattern.set_continuous(continuous);
                Ok(())
            })
        }
        T::AddRatePatternStep { key } => mutate_rate_pattern(draft, key, RatePatternEdit::add_step),
        T::RemoveRatePatternStep { key, index } => {
            let mut pattern = draft
                .rate_pattern(key)
                .ok_or("Missing rate pattern for topology input")?;
            if pattern.remove_step(index)? {
                draft.pattern(key, None)
            } else {
                draft.pattern(key, Some(pattern.into_value()))
            }
        }
        T::ClearRatePattern { key } => draft.pattern(key, None),
        T::WobbleRate(rate) => draft.wobble_rate(rate),
        T::SearchFactoryPreset { query } => {
            for factory in rizz_dsp::forge::presets::ALL {
                let preset = Preset::from_factory(factory)?;
                if preset.matches_query(query) {
                    search_results.push(preset.name);
                }
            }
            Ok(())
        }
        T::SelectFactoryPreset(name) => {
            let factory = rizz_dsp::forge::presets::find(name)
                .ok_or_else(|| format!("Unknown factory preset {name}"))?;
            let preset = Preset::from_factory(factory)?;
            draft.select(&preset)
        }
        T::PerformanceFactoryMacro {
            preset,
            label,
            plain,
        } => {
            let factory = rizz_dsp::forge::presets::find(preset)
                .ok_or_else(|| format!("Unknown factory preset {preset}"))?;
            let preset = Preset::from_factory(factory)?;
            let mapping = preset
                .mappings
                .iter()
                .find(|mapping| mapping.label == label)
                .ok_or_else(|| format!("Unknown performance macro {label}"))?;
            draft.performance(mapping, plain)
        }
        T::CancelDraft => {
            draft.cancel();
            Ok(())
        }
    }
}

fn routes(draft: &Draft) -> Vec<TopologyRouteWitness> {
    let mut rows = std::collections::BTreeMap::new();
    for route in draft.routes() {
        let Some(destination) = route["dest"].as_str() else {
            continue;
        };
        for feedback in draft.routes_to(destination) {
            rows.insert(
                feedback.slot,
                TopologyRouteWitness {
                    slot: feedback.slot,
                    source: feedback.source.into(),
                    via: feedback.via.map(str::to_owned),
                    destination: feedback.destination.into(),
                    base_depth: feedback.base_depth,
                    depth: feedback.depth,
                    depth_overridden: feedback.depth_overridden,
                },
            );
        }
    }
    rows.into_values().collect()
}

fn stage(
    draft: &Draft,
    input: TopologyVectorInput,
    input_index: usize,
    search_results: &[String],
) -> TopologyStageReport {
    let preview = draft.preview().to_bounded_json();
    let request = draft.request().map(|request| {
        json!({
            "replace": request.replace,
            "body": request.body,
            "last_touched": request.last_touched,
            "grit": request.grit,
        })
    });
    TopologyStageReport {
        input_index,
        input,
        edit_revision: draft.edit_revision(),
        dirty: draft.dirty(),
        name: draft.name().into(),
        patch: draft.patch().clone(),
        preview_bytes: preview.as_ref().map(Vec::len).ok(),
        preview_error: preview.err(),
        request,
        last_touched: draft.last_touched(),
        grit: draft.grit,
        search_results: search_results.to_vec(),
        routes: routes(draft),
    }
}

/// Replay one topology vector against the canonical draft model.
pub fn replay_topology_vector(
    vector: &TopologyInteractionVector,
    target: Target,
) -> Result<TopologyVectorReport, String> {
    let patch = opening_patch(vector.opening)?;
    let mut draft = Draft::new(target, patch)?;
    let mut stages = Vec::new();
    let mut errors = Vec::new();
    let mut search_results = Vec::new();
    for (input_index, input) in vector.inputs.iter().copied().enumerate() {
        if let Err(error) = apply_input(&mut draft, input, &mut search_results) {
            errors.push(format!("input {input_index}: {error}"));
            break;
        }
        stages.push(stage(&draft, input, input_index, &search_results));
    }
    Ok(TopologyVectorReport {
        vector_id: vector.id,
        kind: vector.kind,
        opening: vector.opening,
        input_count: vector.inputs.len(),
        stages,
        errors,
    })
}

fn error(vector: &TopologyInteractionVector, message: impl Into<String>) -> String {
    format!("{}: {}", vector.id, message.into())
}

fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() <= DIRECT_VECTOR_EPSILON
}

/// Replay and compare one topology vector with its canonical structural,
/// preview, feedback and cancellation expectations.
pub fn validate_topology_vector(
    vector: &TopologyInteractionVector,
    target: Target,
) -> Result<TopologyVectorReport, String> {
    let report = replay_topology_vector(vector, target)?;
    if !report.errors.is_empty() {
        return Err(error(
            vector,
            format!("unexpected topology input errors: {:?}", report.errors),
        ));
    }
    if report.stages.len() != vector.inputs.len() {
        return Err(error(vector, "not all topology inputs replayed"));
    }
    match vector.kind {
        TopologyVectorKind::RoutingDepth => {
            let first = &report.stages[0];
            let second = &report.stages[1];
            let first_route = first
                .routes
                .iter()
                .find(|row| row.destination == "osc1.pos")
                .ok_or_else(|| error(vector, "missing first route feedback"))?;
            let second_route = second
                .routes
                .iter()
                .find(|row| row.destination == "osc1.pos")
                .ok_or_else(|| error(vector, "missing second route feedback"))?;
            if !first_route.depth_overridden
                || !second_route.depth_overridden
                || first_route.depth <= second_route.depth
                || !close(first_route.base_depth, second_route.base_depth)
            {
                return Err(error(
                    vector,
                    format!(
                        "depth feedback mismatch: {:?} then {:?}",
                        first_route, second_route
                    ),
                ));
            }
            let wire = second.patch["set"]["matrix.2.depth"]
                .as_f64()
                .ok_or_else(|| error(vector, "matrix depth override is implicit"))?;
            let plain = rizz_dsp::forge::params::V1::get("matrix.2.depth")
                .and_then(|descriptor| descriptor.denormalize(wire))
                .ok_or_else(|| error(vector, "matrix depth wire is invalid"))?;
            if !close(plain, second_route.depth) {
                return Err(error(
                    vector,
                    format!(
                        "effective depth {plain} does not match feedback {}",
                        second_route.depth
                    ),
                ));
            }
        }
        TopologyVectorKind::RhythmicLfo => {
            let edited = &report.stages[report.stages.len() - 2];
            let final_stage = report
                .stages
                .last()
                .ok_or_else(|| error(vector, "missing final stage"))?;
            let pattern = &edited.patch["set"]["lfo1.pattern"];
            let steps = pattern["steps"].as_array();
            if pattern["mode"] != json!("continuous")
                || steps.is_none_or(|steps| steps.len() != 5)
                || pattern["steps"][0]["length"] != json!("1/2D")
                || pattern["steps"][1]["rate"] != json!("1/8T")
            {
                return Err(error(
                    vector,
                    format!("edited rate pattern mismatch: {pattern}"),
                ));
            }
            if final_stage.patch != json!({"version":1,"set":{}})
                || final_stage.edit_revision <= edited.edit_revision
                || final_stage.dirty
            {
                return Err(error(
                    vector,
                    "rhythmic LFO cancellation did not restore the opening patch",
                ));
            }
        }
        TopologyVectorKind::PresetAudition => {
            let search = &report.stages[0];
            if !search
                .search_results
                .iter()
                .any(|name| name == "Wobble 1/8T")
            {
                return Err(error(
                    vector,
                    format!(
                        "metadata search did not find Wobble 1/8T: {:?}",
                        search.search_results
                    ),
                ));
            }
            let selected = &report.stages[1];
            if selected.name != "Wobble 1/8T"
                || selected.patch["preset"] != json!("Wobble 1/8T")
                || selected
                    .request
                    .as_ref()
                    .is_none_or(|request| request["replace"] != json!(true))
                || selected.preview_bytes.is_none()
            {
                return Err(error(
                    vector,
                    "preset selection did not produce a replaceable bounded preview",
                ));
            }
            let edited = &report.stages[2];
            if edited.patch["set"].get("osc1.pos").is_none() {
                return Err(error(vector, "post-selection oscillator override missing"));
            }
            let final_stage = &report.stages[3];
            if final_stage.patch != json!({"version":1,"set":{}})
                || final_stage.dirty
                || final_stage.edit_revision <= edited.edit_revision
            {
                return Err(error(
                    vector,
                    "preset audition cancellation did not restore the opening patch",
                ));
            }
        }
        TopologyVectorKind::MacroPerformance => {
            let final_stage = report
                .stages
                .last()
                .ok_or_else(|| error(vector, "missing final stage"))?;
            if final_stage.patch["set"]["lfo1.sync"] != json!("1/16")
                || !close(final_stage.grit.unwrap_or_default(), 0.5)
                || final_stage.last_touched != Some("osc1.pos")
            {
                return Err(error(
                    vector,
                    format!(
                        "macro final state mismatch: sync {:?}, grit {:?}, last {:?}",
                        final_stage.patch["set"].get("lfo1.sync"),
                        final_stage.grit,
                        final_stage.last_touched
                    ),
                ));
            }
            for (key, expected) in [
                ("matrix.1.depth", 0.5),
                ("filter1.drive", 9.),
                ("osc1.pos", 0.625),
            ] {
                let wire = final_stage.patch["set"][key]
                    .as_f64()
                    .ok_or_else(|| error(vector, format!("missing macro wire {key}")))?;
                let plain = rizz_dsp::forge::params::V1::get(key)
                    .and_then(|descriptor| descriptor.denormalize(wire))
                    .ok_or_else(|| error(vector, format!("invalid macro wire {key}")))?;
                if !close(plain, expected) {
                    return Err(error(
                        vector,
                        format!("{key} plain mismatch: got {plain}, expected {expected}"),
                    ));
                }
            }
            if !final_stage.routes.iter().any(|row| {
                row.slot == 1
                    && row.source == "lfo1"
                    && row.destination == "filter1.cutoff"
                    && row.depth_overridden
                    && close(row.depth, 0.5)
            }) {
                return Err(error(
                    vector,
                    format!(
                        "macro depth route feedback missing: {:?}",
                        final_stage.routes
                    ),
                ));
            }
            if final_stage
                .request
                .as_ref()
                .is_none_or(|request| request["grit"] != json!(0.5))
            {
                return Err(error(vector, "macro Grit request witness missing"));
            }
        }
    }
    if report
        .stages
        .iter()
        .any(|stage| stage.preview_bytes.is_none())
    {
        return Err(error(
            vector,
            "a topology stage could not serialize a bounded preview",
        ));
    }
    Ok(report)
}
