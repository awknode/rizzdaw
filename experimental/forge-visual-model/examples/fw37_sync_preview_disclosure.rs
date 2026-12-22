use rizz_dsp::forge::Seed;
use rizz_dsp::forge::osc::{Osc, OscParams, Oscillator, Warp};
use rizz_dsp::forge::recipes;
use rizz_dsp::forge::tables::{TableBank, Tables};
use rizz_forge_visual_model::{OscillatorPreviewSemantics, oscillator_preview_disclosure};
use rizz_vm::forge::analysis::Frames;
use serde_json::{Value, json};

const CYCLE: usize = 2048;
const STEP: f64 = 1.0 / CYCLE as f64;

fn params(warp: Warp, amount: f32) -> OscParams {
    OscParams {
        pos: 0.0,
        warp,
        amount,
        unison: 1,
        detune_cents: 0.0,
        curve: 1.0,
        spread: 0.0,
        blend: 0.5,
        random: 0.0,
    }
}
fn render(tables: &Tables, p: OscParams) -> Vec<f32> {
    let mut osc = Osc::default();
    osc.reset(Seed {
        note_tick: 960,
        key: 60,
    });
    (0..CYCLE).map(|_| osc.next(tables, STEP, p)[0]).collect()
}
fn metrics(reference: &[f32], actual: &[f32]) -> Value {
    let n = reference.len().min(actual.len());
    let mut bit_equal = 0usize;
    let mut first = None;
    let mut max_abs = 0f32;
    for i in 0..n {
        if reference[i].to_bits() == actual[i].to_bits() {
            bit_equal += 1;
        } else if first.is_none() {
            first = Some(i);
        }
        max_abs = max_abs.max((actual[i] - reference[i]).abs());
    }
    json!({"sampleCount":n,"bitEqualCount":bit_equal,"firstDifferentIndex":first,"maxAbsError":max_abs})
}
fn first16(x: &[f32]) -> Vec<f32> {
    x.iter().take(16).copied().collect()
}

fn main() -> Result<(), String> {
    let recipe = recipes::find("Basic").ok_or("missing Basic recipe")?;
    let frames = Frames::build(recipe);
    let tables = Tables::build(&recipe.frames()).expect("Basic tables");
    let preview = frames.samples(0.0);
    let unwarped = render(&tables, params(Warp::None, 0.0));
    let sync_half = render(&tables, params(Warp::Sync, 0.5));
    let sync_zero = render(&tables, params(Warp::Sync, 0.0));

    let static_disclosure =
        oscillator_preview_disclosure(OscillatorPreviewSemantics::StaticTableCycle);
    let history_disclosure =
        oscillator_preview_disclosure(OscillatorPreviewSemantics::TimeVaryingHistory);
    let actual_description = recipe.description;
    let actual_discloses_static =
        actual_description.contains("Static") || actual_description.contains("static");
    let actual_discloses_time_varying =
        actual_description.contains("time-varying") || actual_description.contains("time varying");

    let output = json!({
        "fixture":"fw37-sync-preview-disclosure",
        "schema":1,
        "studioConsumerPin":"6e060c47522d7256beadd22bcf2902cd1a1f2d08",
        "consumerPathsReadOnly":[
            "crates/rizz-ui/src/views/forge/sound.rs",
            "crates/rizz-vm/src/forge/analysis.rs",
            "crates/rizz-dsp/src/forge/recipes.rs"
        ],
        "source":"actual canonical Frames/oscillator oracle execution plus read-only Studio source inspection; no rendered UI and no Studio mutation",
        "actualStudioPreview":{
            "transform":"Frames::build(recipe); frames.samples(d.plain(oscN.pos) as f32); describe(plot, recipe.description)",
            "semantics":"StaticTableCycle",
            "cacheIdentity":"recipe name",
            "liveInput":"morph position only",
            "description":actual_description,
            "descriptionDisclosesStatic":actual_discloses_static,
            "descriptionDisclosesTimeVarying":actual_discloses_time_varying,
            "actualDisplayedBehaviorBoundary":"source exposes recipe description as the hover/accessibility help text; no static-cycle limitation is disclosed by that text",
        },
        "correctedDisclosureReference":{
            "repositoryPath":"experimental/forge-visual-model/src/lib.rs",
            "function":"oscillator_preview_disclosure",
            "staticTableCycle":{
                "visualLabel":static_disclosure.visual_label,
                "accessibilityLabel":static_disclosure.accessibility_label,
                "represents":static_disclosure.represents,
                "omits":static_disclosure.omits,
            },
            "timeVaryingHistory":{
                "visualLabel":history_disclosure.visual_label,
                "accessibilityLabel":history_disclosure.accessibility_label,
                "represents":history_disclosure.represents,
                "omits":history_disclosure.omits,
            }
        },
        "whySyncNeedsDisclosure":{
            "measurementSetup":{"table":"Basic","pos":0.0,"seed":{"noteTick":960,"key":60},"stepCyclesPerSample":STEP,"sampleCount":CYCLE},
            "staticPreviewFirst16":first16(&preview),
            "unwarpedFirst16":first16(&unwarped),
            "syncAmountHalfFirst16":first16(&sync_half),
            "unwarpedVsStaticPreview":metrics(&preview,&unwarped),
            "syncAmountHalfVsStaticPreview":metrics(&preview,&sync_half),
            "syncAmountZeroVsUnwarped":metrics(&unwarped,&sync_zero),
            "interpretation":"sync amount0.5 is time-varying self-warp phase multiplication and is not represented by the static morph table cycle; sync amount0 remains identity"
        },
        "integrationExpectedData":{
            "whenShowingCurrentFramesPreview":static_disclosure.visual_label,
            "whenShowingSeededOscillatorRender":history_disclosure.visual_label,
            "mustNotClaim":"current Frames preview is not time-varying oscillator history",
            "consumerChangeScope":"disclosure text/key adapter only; no DSP or Studio mutation in this lane"
        },
        "boundaries":[
            "structural source evidence is exact, but no rendered egui/font/accessibility-tree measurement was run",
            "the reference disclosure helper is isolated experimental code and not joined to Studio",
            "waveform metrics are normalized-cycle oracle comparisons, not audible quality measurements",
            "time-varying disclosure is availability for a future accurate preview; this row does not implement a production time-history renderer"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
