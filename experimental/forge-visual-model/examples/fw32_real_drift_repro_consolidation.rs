use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::Seed;
use rizz_dsp::forge::osc::{Osc, OscParams, Oscillator, Warp};
use rizz_dsp::forge::recipes;
use rizz_dsp::forge::tables::{TableBank, Tables};
use rizz_vm::forge::analysis::Frames;
use rizz_vm::forge::control::{Gesture, ScalarControl};
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}
fn draft() -> Result<Draft, String> {
    Draft::new(target(), json!({"version":1,"set":{}}))
}
fn wire(draft: &Draft, key: &str) -> Result<f64, String> {
    ScalarControl::bind(draft, key)
        .and_then(|c| c.value().as_f64())
        .ok_or_else(|| format!("missing numeric {key}"))
}
fn canonical_step(key: &str) -> Result<f64, String> {
    let mut draft = draft()?;
    let control = ScalarControl::bind(&draft, key).ok_or("missing control")?;
    control.apply(&mut draft, control.step_gesture(1., false))?;
    wire(&draft, key)
}
fn studio_step(key: &str) -> Result<f64, String> {
    let mut draft = draft()?;
    let control = ScalarControl::bind(&draft, key).ok_or("missing control")?;
    let x = (control.normalized() as f32 + control.normalized_step() as f32).clamp(0., 1.);
    control.apply(&mut draft, Gesture::SetPosition(f64::from(x)))?;
    wire(&draft, key)
}
fn first16(samples: &[f32]) -> Vec<f32> {
    samples.iter().take(16).copied().collect()
}
fn sync_repro() -> Result<Value, String> {
    let recipe = recipes::find("Basic").ok_or("missing Basic")?;
    let frames = Frames::build(recipe);
    let preview = frames.samples(0.0);
    let tables = Tables::build(&recipe.frames()).expect("Basic tables");
    let params = OscParams {
        pos: 0.,
        warp: Warp::Sync,
        amount: 0.5,
        unison: 1,
        detune_cents: 0.,
        curve: 1.,
        spread: 0.,
        blend: 0.5,
        random: 0.,
    };
    let mut osc = Osc::default();
    osc.reset(Seed {
        note_tick: 960,
        key: 60,
    });
    let actual: Vec<f32> = (0..2048)
        .map(|_| osc.next(&tables, 1.0 / 2048.0, params)[0])
        .collect();
    let first_diff = preview
        .iter()
        .zip(&actual)
        .position(|(a, b)| a.to_bits() != b.to_bits());
    let equal = preview
        .iter()
        .zip(&actual)
        .filter(|(a, b)| a.to_bits() == b.to_bits())
        .count();
    Ok(json!({
        "id":"DRIFT-VISUAL-SYNC-STATIC-PREVIEW",
        "class":"visualization fidelity boundary",
        "minimalInput":{"table":"Basic","osc1.pos":0.0,"osc1.warp.mode":"sync","osc1.warp.amount":0.5,"unison":1,"random":0,"seed":{"noteTick":960,"key":60},"stepCyclesPerSample":1.0/2048.0,"samples":2048},
        "canonicalStudioPreviewTransform":"frames.samples(d.plain(osc1.pos) as f32) with no warp input",
        "canonicalDspActualTransform":"Osc::next with Warp::Sync amount0.5",
        "expectedIfPreviewWereTruthful":"preview accounts for sync read-phase multiplication or is labeled morph-position-only",
        "actualObserved":{"bitEqualCount":equal,"sampleCount":2048,"firstDifferentIndex":first_diff,"previewFirst16":first16(&preview),"actualFirst16":first16(&actual)},
        "integrationReadyAssertion":"bitEqualCount == 0 and firstDifferentIndex == 0 for this exact input",
        "evidence":"FW27 fixture fw27-studio-osc-phase-sync-comparison"
    }))
}
fn label_repro() -> Result<Value, String> {
    let factory = rizz_dsp::forge::presets::find("Gold Finch").ok_or("missing Gold Finch")?;
    let patch: Value = serde_json::from_str(&factory.patch_json()).map_err(|e| e.to_string())?;
    let mut draft = Draft::new(target(), patch.clone())?;
    draft.set_plain("osc1.pos", 0.75)?;
    let before_name = draft.name().to_owned();
    let request = draft.request().ok_or("missing request")?;
    let body = request.body.clone();
    let reconstructed = Draft::new(target(), body.clone())?;
    Ok(json!({
        "id":"DRIFT-METADATA-STOCK-LABEL-LOSS",
        "class":"metadata/state integration defect",
        "minimalInput":{"openPatch":"factory Gold Finch patch JSON directly, not chooser-selected Preset object","edit":{"key":"osc1.pos","physical":0.75},"publishLikeRead":"Draft::request body then Draft::new round-trip"},
        "patchPresetBefore":patch["preset"],
        "localNameBeforeRequest":before_name,
        "requestPreset":body.get("preset").cloned().unwrap_or(Value::Null),
        "requestSetOsc1Pos":body["set"]["osc1.pos"],
        "reconstructedName":reconstructed.name(),
        "expectedIntegrationData":{"requestPresetShouldRemain":"Gold Finch","reconstructedNameShouldRemain":"Gold Finch"},
        "actualObserved":{"requestPresetIsMissing":body.get("preset").is_none(),"reconstructedName":"Custom patch"},
        "integrationReadyAssertion":"body.get('preset').is_none() and reconstructed.name() == 'Custom patch' on current revision",
        "contrast":"chooser-created FW29 path preserves preset because Draft::select stores the Preset object",
        "evidence":"FW30 fixture fw30-gold-finch-display-label-roundtrip"
    }))
}
fn scalar_repro(key: &str, id: &str) -> Result<Value, String> {
    let canonical = canonical_step(key)?;
    let studio = studio_step(key)?;
    Ok(json!({
        "id":id,
        "class":"input/presentation precision drift",
        "minimalInput":{"openPatch":"empty v1 patch","key":key,"gesture":"one coarse keyboard step from default","canonicalTransform":"ScalarControl::step_gesture(1,false) f64","studioTransform":"normalized f32 knob position + normalized_step f32 then Gesture::SetPosition(f64::from(f32))"},
        "canonicalWire":canonical,
        "studioWire":studio,
        "bitEqual":canonical.to_bits()==studio.to_bits(),
        "absDifference":(canonical-studio).abs(),
        "expectedIfCanonical":"wire equals canonical f64 step result",
        "actualObserved":"Studio f32 knob chain writes nearest f32-derived value",
        "integrationReadyAssertion":"bitEqual == false and absDifference matches fixture for exact key/input on current revision",
        "sonicBoundary":"input/presentation precision only; no audible DSP defect claim",
        "evidence":if key.starts_with("env1."){"FW26 fixture fw26-studio-env1-compact-comparison"}else{"FW27 fixture fw27-studio-osc-phase-sync-comparison"},
    }))
}
fn capability_repros() -> Value {
    json!([
        {
            "id":"DRIFT-CAPABILITY-RETRIGGER-TRANSACTION-GAP",
            "class":"keyboard/accessibility capability gap",
            "minimalInput":{"key":"env1.retrigger","StudioTransform":"ComboBox direct draft.set(item)","canonicalTransform":"ScalarControl choice step/reset/transaction cancel"},
            "finalValueWhenDirectlySelectingLegato":"matches canonical legato",
            "missingInStudio":["canonical keyboard step","reset input","local cancellation transaction","accesskit numeric step"],
            "integrationReadyAssertion":"direct final values match; capability list is structural and not a sonic/value defect",
            "evidence":"FW26 fixture fw26-studio-env1-compact-comparison"
        },
        {
            "id":"DRIFT-CAPABILITY-UNISON-TRANSACTION-GAP",
            "class":"keyboard/accessibility capability gap",
            "minimalInput":{"key":"osc1.unison","StudioTransform":"egui integer Slider direct draft.set","canonicalTransform":"ScalarControl integer step/reset/type transaction"},
            "missingInStudio":["canonical scalar transaction semantics for keyboard/reset/type"],
            "integrationReadyAssertion":"legal integer values still validate; capability list is structural and not a sonic/value defect",
            "evidence":"FW27 fixture fw27-studio-osc-phase-sync-comparison"
        }
    ])
}
fn main() -> Result<(), String> {
    let repros = vec![
        scalar_repro("env1.attack_curve", "DRIFT-F32-STEP-ENV1-ATTACK-CURVE")?,
        scalar_repro("osc1.pos", "DRIFT-F32-STEP-OSC1-POS")?,
        sync_repro()?,
        label_repro()?,
    ];
    let output = json!({
        "fixture":"fw32-real-drift-repro-consolidation",
        "schema":1,
        "source":"freshly regenerated smallest executable repros consolidating FW26/FW27/FW30 evidence for Astra; no copied fixture-only claims",
        "realExecutableDriftRepros":repros,
        "structuralCapabilityRepros":capability_repros(),
        "notClassifiedAsProductDrift":[
            {"case":"canonical matrix explicit focus_order versus Studio implicit egui traversal","reason":"observability/API difference without demonstrated wrong user-visible ordering; empty slots are skipped by both"},
            {"case":"canonical ENV560 tier versus Studio page-wide1080 column structure","reason":"visual-model contract mismatch/layout divergence, but no independent product requirement proving Studio geometry wrong"},
            {"case":"inactive cache lazy catchup","reason":"measured bounded caching behavior; no stale display after redisplay and no product defect demonstrated"},
            {"case":"unwarped oscillator preview tiny interpolation error","reason":"canonical-cycle normalized timebase comparison has max error5.96e-8 and is analysis precision, not established user-visible drift"}
        ],
        "integrationPriority":[
            {"rank":1,"id":"DRIFT-METADATA-STOCK-LABEL-LOSS","why":"loses user-visible stock display identity across request round-trip; smallest concrete integration defect"},
            {"rank":2,"id":"DRIFT-F32-STEP-ENV1-ATTACK-CURVE","why":"canonical/host wire state differs on first step; affects exact state comparison/automation bit identity"},
            {"rank":3,"id":"DRIFT-F32-STEP-OSC1-POS","why":"same root f32 precision class at oscillator morph control"},
            {"rank":4,"id":"DRIFT-VISUAL-SYNC-STATIC-PREVIEW","why":"large waveform mismatch but currently a declared morph-preview fidelity boundary rather than DSP error"},
            {"rank":5,"id":"DRIFT-CAPABILITY-RETRIGGER-TRANSACTION-GAP","why":"keyboard/accessibility capability gap; final direct values remain correct"}
        ],
        "expectedDataUse":"Astra can paste minimalInput plus integrationReadyAssertion into upstream tests; expectedIntegrationData distinguishes current observed behavior from desired integration behavior where a defect is asserted",
        "boundaries":[
            "Studio transforms are exact structural mirrors, not rendered egui tests",
            "f32 wire drift is exact input/state precision evidence, not audible DSP error",
            "visual sync mismatch is large but does not by itself prove preview requirements; it proves static preview cannot represent sync output",
            "no Studio/shared implementation or product UI was changed"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
