use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::control::{Gesture, ScalarControl, parse, position};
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
    Draft::new(target(), json!({"version":1,"preset":"FW26","set":{}}))
}

fn wire_f64(draft: &Draft, key: &str) -> Result<f64, String> {
    ScalarControl::bind(draft, key)
        .and_then(|control| control.value().as_f64())
        .ok_or_else(|| format!("missing numeric wire {key}"))
}

fn canonical_steps(key: &str, delta: f64, count: usize) -> Result<Vec<f64>, String> {
    let mut draft = draft()?;
    let mut wires = Vec::new();
    for _ in 0..count {
        let control = ScalarControl::bind(&draft, key).ok_or("missing control")?;
        control.apply(&mut draft, control.step_gesture(delta, false))?;
        wires.push(wire_f64(&draft, key)?);
    }
    Ok(wires)
}

fn canonical_typed(key: &str, text: &str) -> Result<f64, String> {
    let mut draft = draft()?;
    let control = ScalarControl::bind(&draft, key).ok_or("missing control")?;
    control.apply(&mut draft, Gesture::Type(text.into()))?;
    wire_f64(&draft, key)
}

fn canonical_reset_after_steps(key: &str) -> Result<f64, String> {
    let mut draft = draft()?;
    for _ in 0..3 {
        let control = ScalarControl::bind(&draft, key).ok_or("missing control")?;
        control.apply(&mut draft, control.step_gesture(1., false))?;
    }
    let control = ScalarControl::bind(&draft, key).ok_or("missing control")?;
    control.apply(&mut draft, Gesture::Reset)?;
    wire_f64(&draft, key)
}

// Mirror the exact numeric transform chain in crates/rizz-ui/src/views/forge/mod.rs
// and widgets/knob.rs: canonical normalized f64 -> f32 knob position -> f32
// step arithmetic -> clamp -> Gesture::SetPosition(f64::from(f32)).
fn studio_steps(key: &str, steps: f32, count: usize) -> Result<Vec<f64>, String> {
    let mut draft = draft()?;
    let mut wires = Vec::new();
    for _ in 0..count {
        let control = ScalarControl::bind(&draft, key).ok_or("missing control")?;
        let step = control.normalized_step() as f32;
        let mut x = control.normalized() as f32;
        x = (x + steps * step).clamp(0., 1.);
        control.apply(&mut draft, Gesture::SetPosition(f64::from(x)))?;
        wires.push(wire_f64(&draft, key)?);
    }
    Ok(wires)
}

fn studio_typed(key: &str, text: &str) -> Result<f64, String> {
    let mut draft = draft()?;
    let control = ScalarControl::bind(&draft, key).ok_or("missing control")?;
    let parsed = parse(control.descriptor(), text)?;
    let x = position(control.descriptor(), &parsed).ok_or("position")? as f32;
    control.apply(&mut draft, Gesture::SetPosition(f64::from(x)))?;
    wire_f64(&draft, key)
}

fn studio_reset_after_steps(key: &str) -> Result<f64, String> {
    let mut draft = draft()?;
    for _ in 0..3 {
        let control = ScalarControl::bind(&draft, key).ok_or("missing control")?;
        let step = control.normalized_step() as f32;
        let x = (control.normalized() as f32 + step).clamp(0., 1.);
        control.apply(&mut draft, Gesture::SetPosition(f64::from(x)))?;
    }
    let control = ScalarControl::bind(&draft, key).ok_or("missing control")?;
    let x = rizz_vm::forge::control::default_position(control.descriptor()) as f32;
    control.apply(&mut draft, Gesture::SetPosition(f64::from(x)))?;
    wire_f64(&draft, key)
}

fn compare_series(canonical: &[f64], studio: &[f64]) -> Value {
    let first = canonical
        .iter()
        .zip(studio)
        .position(|(a, b)| a.to_bits() != b.to_bits());
    let max_abs = canonical
        .iter()
        .zip(studio)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f64, f64::max);
    json!({
        "canonicalFinal":canonical.last(),
        "studioFinal":studio.last(),
        "bitEqualFinal":canonical.last().map(|x|x.to_bits())==studio.last().map(|x|x.to_bits()),
        "firstBitDifferenceStep":first.map(|i|i+1),
        "maxAbsDifference":max_abs,
        "canonicalFirstFive":canonical.iter().take(5).collect::<Vec<_>>(),
        "studioFirstFive":studio.iter().take(5).collect::<Vec<_>>(),
    })
}

fn compare_scalar(key: &str, text: &str) -> Result<Value, String> {
    let coarse1 = compare_series(&canonical_steps(key, 1., 1)?, &studio_steps(key, 1., 1)?);
    let coarse10 = compare_series(&canonical_steps(key, 1., 10)?, &studio_steps(key, 1., 10)?);
    let fine10 = compare_series(
        &canonical_steps(key, 0.1, 10)?,
        &studio_steps(key, 0.1, 10)?,
    );
    let canonical_type = canonical_typed(key, text)?;
    let studio_type = studio_typed(key, text)?;
    let canonical_reset = canonical_reset_after_steps(key)?;
    let studio_reset = studio_reset_after_steps(key)?;
    Ok(json!({
        "key":key,
        "coarse1":coarse1,
        "coarse10":coarse10,
        "fine10":fine10,
        "typedInput":text,
        "typed":{"canonicalWire":canonical_type,"studioWire":studio_type,"bitEqual":canonical_type.to_bits()==studio_type.to_bits(),"absDifference":(canonical_type-studio_type).abs()},
        "resetAfterThreeSteps":{"canonicalWire":canonical_reset,"studioWire":studio_reset,"bitEqual":canonical_reset.to_bits()==studio_reset.to_bits(),"absDifference":(canonical_reset-studio_reset).abs()},
    }))
}

fn choice_comparison() -> Result<Value, String> {
    let key = "env1.retrigger";
    let mut canonical = draft()?;
    let control = ScalarControl::bind(&canonical, key).ok_or("missing retrigger")?;
    control.apply(&mut canonical, control.step_gesture(1., false))?;
    let canonical_wire = canonical.patch()["set"][key].clone();

    let mut studio = draft()?;
    // Actual Studio Mod-page Choice branch directly sets the ComboBox item.
    studio.set(key, json!("legato"))?;
    let studio_wire = studio.patch()["set"][key].clone();

    let mut canonical_reset = draft()?;
    let control = ScalarControl::bind(&canonical_reset, key).ok_or("missing retrigger")?;
    control.apply(&mut canonical_reset, control.step_gesture(1., false))?;
    let control = ScalarControl::bind(&canonical_reset, key).ok_or("missing retrigger")?;
    control.apply(&mut canonical_reset, Gesture::Reset)?;
    let canonical_reset_wire = canonical_reset.patch()["set"][key].clone();

    Ok(json!({
        "key":key,
        "canonicalChoices":["restart","legato","reset-to-zero"],
        "canonicalOneCoarseStepWire":canonical_wire,
        "studioDirectComboBoxLegatoWire":studio_wire,
        "finalWireEqual":canonical_wire==studio_wire,
        "canonicalResetAfterStepWire":canonical_reset_wire,
        "actualStudioTransform":"egui ComboBox direct draft.set(key, json!(item)); no scalar transaction, keyboard step, reset gesture, cancellation transaction or accesskit numeric step in this branch",
        "capabilityDrift":{
            "keyboardStep":"canonical supports exact one-item coarse step; Studio ComboBox branch has no canonical keyboard step implementation",
            "reset":"canonical Reset returns restart; Studio ComboBox branch has no reset input",
            "cancel":"canonical ScalarTransaction can cancel and restore opening bits; Studio ComboBox edits immediately with no local cancel transaction",
            "fine":"fine input is irrelevant/discrete in canonical contract and absent in Studio branch"
        }
    }))
}

fn main() -> Result<(), String> {
    let keys = [
        "env1.attack_curve",
        "env1.decay_curve",
        "env1.release_curve",
    ];
    let typed = ["20", "-20", "20"];
    let scalars = keys
        .iter()
        .zip(typed)
        .map(|(key, text)| compare_scalar(key, text))
        .collect::<Result<Vec<_>, _>>()?;
    let output = json!({
        "fixture":"fw26-studio-env1-compact-comparison",
        "schema":1,
        "source":"direct canonical ScalarControl execution compared with the exact numeric f32 transform chain used by existing Studio Knob code; Studio layout/choice structure statically inspected in crates/rizz-ui/src/views/forge/modulation.rs, mod.rs and widgets/knob.rs",
        "scalarComparisons":scalars,
        "retriggerComparison":choice_comparison()?,
        "compactLayoutComparison":{
            "canonicalModel":"ENV section width280 minimum, compact below560, expanded at exactly560; required height390 compact/454 expanded",
            "actualStudioModulation":"Mod page uses two columns only when whole available width >=1080; envelope card is one column content with horizontal_wrapped control rows and no env-specific 560 breakpoint",
            "actualStudioControlGeometry":"continuous bend uses Knob diameter68; noninline allocation width max(d,56)=68 and height d+34=102; choice branch reserves width134 and uses ComboBox width134",
            "width1079":"single-column layout despite narrow overall host; bend row can use full column width",
            "width1080":"two-column layout; each column is narrower and subject to horizontal wrapping, but no canonical 560 tier is measured or reported",
            "driftByKey":{
                "layoutBreakpoint":"canonical env-specific 560 vs Studio page-wide 1080 columns/horizontal wrapping",
                "env1.attack_curve":"f32 knob position quantization can differ in wire bits while readout/step direction remain aligned",
                "env1.decay_curve":"same f32 quantization class",
                "env1.release_curve":"same f32 quantization class",
                "env1.retrigger":"final direct choice values match, but keyboard step/reset/cancel capability is missing in Studio ComboBox branch"
            }
        },
        "boundaries":[
            "numeric studio rows are exact transform-chain mirrors, not rendered egui measurements; no GUI frame or font rasterization was run",
            "wire-bit drift is presentation/input precision drift, not evidence of audible DSP error; physical readout rounding may hide it",
            "retrigger direct ComboBox selection is validated by Draft::set but does not provide canonical transaction cancellation",
            "no Studio behavior is changed and no product UI is joined"
        ]
    });
    println!("{}", serde_json::to_string_pretty(&output).unwrap());
    Ok(())
}
