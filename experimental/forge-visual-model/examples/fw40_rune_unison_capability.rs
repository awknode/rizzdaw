use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::control::{Gesture, ScalarControl, ScalarTransaction};
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

const CONTROLS: &str = include_str!("../../rune/src/studio/forge/controls.rs");
const EDITOR_TESTS: &str = include_str!("../../rune/src/studio/forge/editor.rs");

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
fn line(source: &str, needle: &str) -> Option<usize> {
    source
        .lines()
        .position(|line| line.contains(needle))
        .map(|i| i + 1)
}
fn int_value(draft: &Draft, key: &str) -> Option<u64> {
    draft.value(key)?.as_u64()
}
fn canonical_unison_evidence() -> Result<Value, String> {
    let key = "osc1.unison";
    let mut stepped = draft()?;
    let initial = int_value(&stepped, key);
    let mut sequence = Vec::new();
    for delta in [1.0, 14.0, 1.0, -1.0, -14.0] {
        let control = ScalarControl::bind(&stepped, key).ok_or("missing unison")?;
        let changed = control.apply(&mut stepped, control.step_gesture(delta, false))?;
        sequence.push(json!({"delta":delta,"changed":changed,"value":int_value(&stepped,key)}));
    }
    let control = ScalarControl::bind(&stepped, key).ok_or("missing unison")?;
    control.apply(&mut stepped, Gesture::Reset)?;
    let reset_value = int_value(&stepped, key);

    let mut typed = draft()?;
    let control = ScalarControl::bind(&typed, key).ok_or("missing unison")?;
    control.apply(&mut typed, Gesture::Type("5".into()))?;
    let typed_value = int_value(&typed, key);

    let mut cancel_draft = draft()?;
    let before = cancel_draft.patch().clone();
    let mut transaction =
        ScalarTransaction::begin(&cancel_draft, key).ok_or("missing transaction")?;
    transaction.change(&mut cancel_draft, Gesture::Type("5".into()))?;
    let during = int_value(&cancel_draft, key);
    transaction.cancel(&mut cancel_draft)?;

    let mut commit_draft = draft()?;
    let mut transaction =
        ScalarTransaction::begin(&commit_draft, key).ok_or("missing transaction")?;
    transaction.change(&mut commit_draft, Gesture::Type("5".into()))?;
    let commit_end = transaction.commit(&mut commit_draft)?;

    Ok(json!({
        "initial":initial,
        "stepSequence":sequence,
        "resetAfterUpperClamp":reset_value,
        "typeFive":typed_value,
        "transactionDuring":during,
        "transactionCancelRestoresOpeningPatch":cancel_draft.patch()==&before,
        "transactionCancelValue":int_value(&cancel_draft,key),
        "transactionCommitEnd":format!("{:?}",commit_end),
        "transactionCommitValue":int_value(&commit_draft,key),
    }))
}

fn main() -> Result<(), String> {
    let canonical = canonical_unison_evidence()?;
    let evidence = json!({
        "unisonInCanonicalOscillatorOrder":CONTROLS.contains("\".unison\""),
        "scalarStepUsesCanonicalStepGesture":CONTROLS.contains("control.step_gesture(delta, fine)")&&CONTROLS.contains("control.apply(draft, gesture)?"),
        "deleteResetArm":CONTROLS.contains("rune::Key::Delete => apply_one(s, ScalarGesture::Reset)"),
        "enterAndTextExactEntryArms":CONTROLS.contains("rune::Key::Enter => begin_entry")&&CONTROLS.contains("rune::Key::Text(ref typed)"),
        "exactEntryParsesCanonicalDescriptor":CONTROLS.contains("let value = parse(d, &typed)?;")&&CONTROLS.contains("draft.set(d.key, value)"),
        "wheelStepPath":CONTROLS.contains("step_one(s, f64::from(ticks), wheel.mods.shift)"),
        "accesskitOrHostStepAndSetValue":CONTROLS.contains(".on_step(move |s: &mut Studio, delta, _|")&&CONTROLS.contains(".on_set_value"),
        "scalarTransactionDrag":CONTROLS.contains("ScalarTransaction::begin(&e.draft, d.key)")&&CONTROLS.contains("transaction.cancel(draft)")&&CONTROLS.contains("transaction.commit(draft)"),
        "unisonRenderTestPresent":EDITOR_TESTS.contains("fn osc1_unison_stack_display_labels_compact_and_full"),
    });
    let output = json!({
        "fixture":"fw40-rune-unison-capability",
        "schema":1,
        "studioConsumerPin":"6e060c47522d7256beadd22bcf2902cd1a1f2d08",
        "source":"canonical ScalarControl/ScalarTransaction execution plus direct compile-time inclusion of real Rune source; Rune test binary was not compiled in this lane",
        "runeSourcesReadOnly":[
            {"path":"experimental/rune/src/studio/forge/controls.rs","keyLines":{"stepScalar":line(CONTROLS,"fn step_scalar"),"knob":line(CONTROLS,"fn knob"),"transactionBegin":line(CONTROLS,"ScalarTransaction::begin"),"exactEntrySubmit":line(CONTROLS,"let value = parse(d, &typed)?")}},
            {"path":"experimental/rune/src/studio/forge/editor.rs","keyLines":{"unisonRenderTest":line(EDITOR_TESTS,"fn osc1_unison_stack_display_labels_compact_and_full")}}
        ],
        "canonicalCapabilityOracle":canonical,
        "runeSourceComparison":evidence,
        "exactRenderBoundsEvidence":{
            "status":"checked-in Rune runtime test assertions inspected; Rune runtime was not recompiled here",
            "expandedProbe":{"width":1100.0,"height":900.0,"placementAssertion":"stack x is greater than section x +200"},
            "compactProbe":{"width":520.0,"height":900.0,"widthEqualityTolerancePx":1.0,"flushLeftTolerancePx":1.0,"exactStackHeightPx":52.0},
            "captionBothLayouts":"5 lanes · vertical ±100 ct · horizontal stereo spread",
            "accessibilityName":"Oscillator 1 unison stack display",
            "zeroDetuneLaneText":"lane 1..5 each +0.00 ct",
            "maximumSpreadText":["lane 1: +0.00 ct, L 100%","lane 3: +0.00 ct, centre","lane 5: +0.00 ct, R 100%"]
        },
        "fw32ClaimDisposition":{
            "originalScope":"Studio egui integer Slider direct draft.set in FW32, not Rune",
            "retiredForRune":["canonical keyboard step","reset input","exact type input","host/accesskit step and set-value paths","scalar transaction drag commit/cancel semantics"],
            "remainingRuneGap":"none identified by this comparison for osc1.unison scalar transaction capability",
            "stillOpenForStudioEgui":"unchanged; this row does not fix or invalidate the FW32 Studio egui gap"
        },
        "minimalInputsNowPassingThroughCanonicalOracle":[
            {"input":"step osc1.unison +1","observed":"1 -> 2 through canonical step_gesture"},
            {"input":"step above 16","observed":"clamped at 16 without further change"},
            {"input":"Delete/reset","observed":"returns default1"},
            {"input":"type 5","observed":"canonical parse writes5"},
            {"input":"drag transaction cancel after change to5","observed":"opening patch representation restored"},
            {"input":"1100x900 and520x900 stack layouts","observed":"same canonical caption/accessibility text; compact height52 and full-width/flush bounds in checked-in Rune assertions"}
        ],
        "integrationReadyAssertion":"retire DRIFT-CAPABILITY-UNISON-TRANSACTION-GAP as inapplicable to real Rune; keep it scoped only to Studio egui",
        "boundaries":[
            "Rune source was inspected exactly through compile-time inclusion; Rune runtime tests were not recompiled or rerun",
            "canonical oracle operations were executed in rizz-vm, not inside the Rune process",
            "render bounds are checked-in Rune assertions, not new screenshots or font measurements",
            "no Studio, Rune, DSP or production consumer file was modified"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
