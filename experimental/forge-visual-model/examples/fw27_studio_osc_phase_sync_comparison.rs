use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::Seed;
use rizz_dsp::forge::osc::{Osc, OscParams, Oscillator, Warp};
use rizz_dsp::forge::recipes;
use rizz_dsp::forge::tables::{TableBank, Tables};
use rizz_vm::forge::analysis::Frames;
use rizz_vm::forge::control::{Gesture, ScalarControl, parse, position};
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

const CYCLE: usize = 2048;
const STEP: f64 = 1.0 / CYCLE as f64;

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}
fn draft() -> Result<Draft, String> {
    Draft::new(target(), json!({"version":1,"preset":"FW27","set":{}}))
}
fn params(pos: f32, warp: Warp, amount: f32, unison: u8, detune: f32, random: f32) -> OscParams {
    OscParams {
        pos,
        warp,
        amount,
        unison,
        detune_cents: detune,
        curve: 1.,
        spread: 0.,
        blend: 0.5,
        random,
    }
}
fn seed() -> Seed {
    Seed {
        note_tick: 960,
        key: 60,
    }
}
fn render(tables: &Tables, p: OscParams, samples: usize) -> Vec<f32> {
    let mut osc = Osc::default();
    osc.reset(seed());
    (0..samples).map(|_| osc.next(tables, STEP, p)[0]).collect()
}
fn metrics(a: &[f32], b: &[f32]) -> Value {
    let n = a.len().min(b.len());
    let mut equal = 0usize;
    let mut first = None;
    let mut max = 0f32;
    let mut sq = 0f64;
    let mut aa = 0f64;
    let mut bb = 0f64;
    let mut ab = 0f64;
    for i in 0..n {
        if a[i].to_bits() == b[i].to_bits() {
            equal += 1;
        } else if first.is_none() {
            first = Some(i);
        }
        let e = b[i] - a[i];
        max = max.max(e.abs());
        sq += f64::from(e * e);
        aa += f64::from(a[i] * a[i]);
        bb += f64::from(b[i] * b[i]);
        ab += f64::from(a[i] * b[i]);
    }
    json!({"sampleCount":n,"bitEqualCount":equal,"firstDifferentIndex":first,"maxAbsError":max,"rmsError":(sq/n as f64).sqrt(),"correlation":if aa>0.&&bb>0.{Some(ab/(aa.sqrt()*bb.sqrt()))}else{None}})
}
fn first16(x: &[f32]) -> Vec<f32> {
    x.iter().take(16).copied().collect()
}

fn canonical_steps(key: &str, count: usize) -> Result<f64, String> {
    let mut draft = draft()?;
    for _ in 0..count {
        let c = ScalarControl::bind(&draft, key).ok_or("missing control")?;
        c.apply(&mut draft, c.step_gesture(1., false))?;
    }
    ScalarControl::bind(&draft, key)
        .and_then(|c| c.value().as_f64())
        .ok_or_else(|| "not numeric".into())
}
fn studio_steps(key: &str, count: usize) -> Result<f64, String> {
    let mut draft = draft()?;
    for _ in 0..count {
        let c = ScalarControl::bind(&draft, key).ok_or("missing control")?;
        let x = (c.normalized() as f32 + c.normalized_step() as f32).clamp(0., 1.);
        c.apply(&mut draft, Gesture::SetPosition(f64::from(x)))?;
    }
    ScalarControl::bind(&draft, key)
        .and_then(|c| c.value().as_f64())
        .ok_or_else(|| "not numeric".into())
}
fn canonical_type(key: &str, text: &str) -> Result<f64, String> {
    let mut draft = draft()?;
    let c = ScalarControl::bind(&draft, key).ok_or("missing control")?;
    c.apply(&mut draft, Gesture::Type(text.into()))?;
    ScalarControl::bind(&draft, key)
        .and_then(|c| c.value().as_f64())
        .ok_or_else(|| "not numeric".into())
}
fn studio_type(key: &str, text: &str) -> Result<f64, String> {
    let mut draft = draft()?;
    let c = ScalarControl::bind(&draft, key).ok_or("missing control")?;
    let parsed = parse(c.descriptor(), text)?;
    let x = position(c.descriptor(), &parsed).ok_or("position")? as f32;
    c.apply(&mut draft, Gesture::SetPosition(f64::from(x)))?;
    ScalarControl::bind(&draft, key)
        .and_then(|c| c.value().as_f64())
        .ok_or_else(|| "not numeric".into())
}
fn scalar_row(key: &str, typed: &str) -> Result<Value, String> {
    let c1 = canonical_steps(key, 1)?;
    let s1 = studio_steps(key, 1)?;
    let c10 = canonical_steps(key, 10)?;
    let s10 = studio_steps(key, 10)?;
    let ct = canonical_type(key, typed)?;
    let st = studio_type(key, typed)?;
    Ok(
        json!({"key":key,"coarse1":{"canonicalWire":c1,"studioWire":s1,"bitEqual":c1.to_bits()==s1.to_bits(),"absDifference":(c1-s1).abs()},"coarse10":{"canonicalWire":c10,"studioWire":s10,"bitEqual":c10.to_bits()==s10.to_bits(),"absDifference":(c10-s10).abs()},"typed":{"input":typed,"canonicalWire":ct,"studioWire":st,"bitEqual":ct.to_bits()==st.to_bits(),"absDifference":(ct-st).abs()}}),
    )
}

fn main() -> Result<(), String> {
    let recipe = recipes::find("Basic").expect("Basic");
    let frames = Frames::build(recipe);
    let tables = Tables::build(&recipe.frames()).expect("Basic tables");
    let preview0 = frames.samples(0.0);
    let preview_half = frames.samples(0.5);
    let unwarped = render(&tables, params(0., Warp::None, 0., 1, 0., 0.), CYCLE);
    let sync = render(&tables, params(0., Warp::Sync, 0.5, 1, 0., 0.), CYCLE);
    let sync_zero = render(&tables, params(0., Warp::Sync, 0., 1, 0., 0.), CYCLE);
    let random_half = render(&tables, params(0., Warp::None, 0., 1, 0., 0.5), CYCLE);
    let unison4 = render(&tables, params(0., Warp::None, 0., 4, 50., 0.), CYCLE);
    let pos_half_actual = render(&tables, params(0.5, Warp::None, 0., 1, 0., 0.), CYCLE);

    let scalar_comparisons = [
        scalar_row("osc1.pos", "0.625")?,
        scalar_row("osc1.warp.amount", "0.5")?,
        scalar_row("osc1.random", "0.5")?,
        scalar_row("osc1.detune", "50 cents")?,
    ];

    let output = json!({
        "fixture":"fw27-studio-osc-phase-sync-comparison",
        "schema":1,
        "source":"direct canonical rizz-dsp oscillator oracle plus rizz-vm Frames preview compared with the exact existing Studio oscillator transform in crates/rizz-ui/src/views/forge/sound.rs: d.plain(oscN.pos) cast to f32, frames.samples(x), plot height84; controls use the f32 Knob chain or direct ComboBox/integer branches",
        "measurementSetup":{"table":"Basic","canonicalStepCyclesPerSample":STEP,"cycleSamples":CYCLE,"seed":{"noteTick":960,"key":60}},
        "scalarComparisons":scalar_comparisons,
        "previewSelectionComparison":{
            "canonicalPreviewAtPos0First16":first16(&preview0),
            "canonicalPreviewAtPosHalfFirst16":first16(&preview_half),
            "actualStudioInputTransform":"x = d.plain(&oscN.pos).unwrap_or_default() as f32; frames.samples(x)",
            "previewDependsOn":"only table recipe identity and morph position x",
            "previewIgnores":"warp.mode,warp.amount,random,voice seed,unison,detune,curve,spread,blend,level,pitch/sample-rate timebase,transport phase and any oscillator-to-oscillator phase relation"
        },
        "actualOscillatorOracle":{
            "unwarpedVsPreviewPos0":metrics(&preview0,&unwarped),
            "unwarpedFirst16":first16(&unwarped),
            "posHalfActualVsPreviewPosHalf":metrics(&preview_half,&pos_half_actual),
            "syncAmountHalfVsStaticPreviewPos0":metrics(&preview0,&sync),
            "syncAmountZeroVsUnwarped":metrics(&unwarped,&sync_zero),
            "syncFirst16":first16(&sync),
            "randomHalfVsUnwarped":metrics(&unwarped,&random_half),
            "randomHalfFirst16":first16(&random_half),
            "unison4Detune50VsStaticPreview":metrics(&preview0,&unison4),
            "unison4First16":first16(&unison4),
            "phaseLawBoundary":"voice-start seeded phases are multiplied by oscN.random once; random0 aligns lanes at phase zero initially, while random>0 depends on seed. There is no deterministic user phase-offset control.",
            "syncLawBoundary":"sync is self-warp read-phase multiplication carrierPhase*(1+7*amount), not oscillator-to-oscillator slave sync; amount0 is identity."
        },
        "choiceAndDiscreteTransformComparison":{
            "osc1.warp.mode":"Studio Choice branch direct ComboBox draft.set; final legal value matches canonical but lacks canonical keyboard step/reset/local cancel transaction",
            "osc1.table":"same Choice branch; changing table also changes preview recipe identity after worker completion",
            "osc1.unison":"Studio Taper::Integer branch uses an egui integer Slider direct draft.set; it does not use ScalarControl keyboard-step/reset/type transaction semantics",
            "cacheTransform":"frame cache is retained by recipe name; morph x is evaluated live each frame, while a changed table waits for worker completion and may temporarily show Preparing table"
        },
        "driftByKey":{
            "osc1.pos":"same f32 quantization class as ENV bend keys; preview itself is morph-position only, not oscillator phase",
            "osc1.warp.amount":"f32 quantization plus preview completely ignores sync/warp output",
            "osc1.random":"f32 quantization plus preview ignores seed-dependent phase scattering",
            "osc1.detune":"f32 quantization plus preview ignores lane detune; detune is inert at unison1",
            "osc1.warp.mode":"legal direct values match but sync/sync-aa are not represented in preview and canonical keyboard/reset/cancel are absent",
            "osc1.unison":"direct integer slider bypasses canonical scalar transaction semantics; unison phase/lane mixture absent from preview"
        },
        "boundaries":[
            "oracle measurements are canonical DSP output against normalized table previews; they are not a combined waveform UI contract",
            "f32 wire differences are input/presentation precision drift, not evidence of audible DSP error",
            "static Studio source transform rows are exact structural extraction, not rendered egui/font measurements",
            "no Studio behavior changed and no product UI joined"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
