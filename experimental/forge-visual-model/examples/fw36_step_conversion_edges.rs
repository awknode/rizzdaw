use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::continuous_step_conversion;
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
fn wire_number(d: &Draft, key: &str) -> Result<f64, String> {
    ScalarControl::bind(d, key)
        .and_then(|control| control.value().as_f64())
        .ok_or_else(|| format!("missing numeric wire {key}"))
}
fn set_position(d: &mut Draft, key: &str, position: f64) -> Result<(), String> {
    let control = ScalarControl::bind(d, key).ok_or("missing control")?;
    control.apply(d, Gesture::SetPosition(position))?;
    Ok(())
}

fn helper_step(
    d: &mut Draft,
    key: &str,
    delta: f64,
    fine: bool,
) -> Result<(f64, f64, String, bool, f64), String> {
    let control = ScalarControl::bind(d, key).ok_or("missing control")?;
    let effective_delta = if fine { delta * 0.1 } else { delta };
    let conversion = continuous_step_conversion(
        control.normalized(),
        control.normalized_step(),
        effective_delta,
    )?;
    let canonical_wire = control.change(control.step_gesture(delta, fine))?;
    let automation_wire = control.change(Gesture::SetPosition(conversion.canonical_position))?;
    control.apply(d, Gesture::SetPosition(conversion.canonical_position))?;
    Ok((
        conversion.canonical_position,
        wire_number(d, key)?,
        format!("{:?}", conversion.clamp),
        automation_wire == canonical_wire,
        conversion.f32_writeback_abs_error,
    ))
}

fn legacy_step(d: &mut Draft, key: &str, delta: f32, fine: bool) -> Result<f64, String> {
    // Exact structural mirror of current Studio Knob arithmetic. If clamping
    // leaves the f32 value unchanged, response.changed() is false and no write occurs.
    let control = ScalarControl::bind(d, key).ok_or("missing control")?;
    let old = control.normalized() as f32;
    let step = control.normalized_step() as f32;
    let key_step = if fine { step * 0.1 } else { step };
    let x = (old + delta * key_step).clamp(0., 1.);
    if (x - old).abs() > f32::EPSILON {
        control.apply(d, Gesture::SetPosition(f64::from(x)))?;
    }
    wire_number(d, key)
}

fn sequence(key: &str, start: Option<f64>, steps: &[(f64, bool, &str)]) -> Result<Value, String> {
    let mut canonical = draft()?;
    let mut legacy = draft()?;
    if let Some(start) = start {
        set_position(&mut canonical, key, start)?;
        set_position(&mut legacy, key, start)?;
    }
    let initial_wire = wire_number(&canonical, key)?;
    let mut rows = Vec::new();
    for (index, (delta, fine, label)) in steps.iter().enumerate() {
        let (position, canonical_wire, clamp, automation_equivalent, f32_error) =
            helper_step(&mut canonical, key, *delta, *fine)?;
        let legacy_wire = legacy_step(&mut legacy, key, *delta as f32, *fine)?;
        rows.push(json!({
            "index":index,
            "label":label,
            "delta":delta,
            "fine":fine,
            "canonicalPosition":position,
            "canonicalWire":canonical_wire,
            "clamp":clamp,
            "automationEquivalentToCanonicalStep":automation_equivalent,
            "displayOnlyF32WritebackAbsError":f32_error,
            "legacyStudioF32Wire":legacy_wire,
            "legacyEqualsCanonical":legacy_wire==canonical_wire,
            "legacyAbsDifference":(legacy_wire-canonical_wire).abs(),
        }));
    }
    let final_wire = wire_number(&canonical, key)?;
    Ok(json!({
        "startPosition":start,
        "initialWire":initial_wire,
        "steps":rows,
        "finalCanonicalWire":final_wire,
        "finalLegacyWire":wire_number(&legacy,key)?,
        "reverseRestoredInitialExactly":final_wire==initial_wire,
    }))
}

fn key_cases(key: &str) -> Result<Value, String> {
    Ok(json!({
        "reverseNeutral":sequence(key,None,&[(1.0,false,"coarse up"),(-1.0,false,"coarse down")])?,
        "upperEndStop":sequence(key,Some(0.995),&[(1.0,false,"cross upper"),(1.0,false,"repeat at upper"),(-1.0,false,"reverse down")])?,
        "lowerEndStop":sequence(key,Some(0.005),&[(-1.0,false,"cross lower"),(-1.0,false,"repeat at lower"),(1.0,false,"reverse up")])?,
        "fineReverse":sequence(key,None,&[(1.0,true,"fine up"),(-1.0,true,"fine down")])?,
        "arbitraryPrecisionNoGridSnap":sequence(key,Some(0.625123456789),&[(1.0,false,"coarse up"),(-1.0,false,"coarse down")])?,
    }))
}

fn main() -> Result<(), String> {
    let output = json!({
        "fixture":"fw36-step-conversion-edges",
        "schema":1,
        "studioConsumerPin":"6e060c47522d7256beadd22bcf2902cd1a1f2d08",
        "source":"sequential canonical helper execution compared with exact structural mirror of current Studio f32 Knob step conversion; no rendered UI",
        "env1AttackCurve":key_cases("env1.attack_curve")?,
        "osc1Pos":key_cases("osc1.pos")?,
        "integrationExpectedData":{
            "endStops":"clamp once in f64; repeated input at an end stop leaves the canonical wire unchanged; reverse input leaves the end stop immediately",
            "reverseSteps":"coarse and fine reverse sequences restore exact grid-aligned starting wire values",
            "automationEquivalence":"for every row, SetPosition(helper canonical_position) equals canonical Gesture::Step wire output",
            "publicPrecision":"arbitrary direct input is not snapped to a step grid; stepping adds exact f64 normalized delta to that input"
        },
        "boundaries":[
            "structural mirror is exact arithmetic/control-flow evidence, not rendered egui measurement",
            "no DAW automation lane was executed; automation equivalence is canonical normalized patch-state equivalence",
            "legacy mirror includes Knob response.changed epsilon behavior at end stops",
            "helper is isolated experimental reference code and not joined to Studio"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
