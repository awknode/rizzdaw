use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::control::{Gesture, ScalarControl};
use rizz_vm::forge::vectors::validate_draft_compare_vectors;
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

const STUDIO_MOD: &str = include_str!("../../../crates/rizz-ui/src/views/forge/mod.rs");
const STUDIO_TESTS: &str = include_str!("../../../crates/rizz-ui/src/views/forge/tests.rs");
const RUNE_CONTROLS: &str = include_str!("../../rune/src/studio/forge/controls.rs");
const RUNE_DOCK: &str = include_str!("../../rune/src/studio/forge/dock.rs");
const RUNE_EDITOR: &str = include_str!("../../rune/src/studio/forge/editor.rs");

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}
fn line(source: &str, needle: &str) -> Option<usize> {
    source
        .lines()
        .position(|line| line.contains(needle))
        .map(|i| i + 1)
}
fn canonical_reset_cancel() -> Result<Value, String> {
    let opening = json!({"version":1,"set":{"osc1.pos":0.5},"route":[]});
    let mut reset_draft = Draft::new(target(), opening.clone())?;
    let control = ScalarControl::bind(&reset_draft, "osc1.pos").ok_or("missing osc1.pos")?;
    control.apply(&mut reset_draft, control.step_gesture(1., false))?;
    let stepped = reset_draft.patch()["set"]["osc1.pos"].clone();
    let reset_changed = control.apply(&mut reset_draft, Gesture::Reset)?;
    let reset_value = reset_draft.value("osc1.pos");

    let mut cancel_draft = Draft::new(target(), opening.clone())?;
    cancel_draft.set_plain("filter1.cutoff", 300.)?;
    let dirty_before_cancel = cancel_draft.dirty();
    cancel_draft.cancel();
    Ok(json!({
        "steppedOsc1Pos":stepped,
        "resetChanged":reset_changed,
        "resetValue":reset_value,
        "dirtyBeforeCancel":dirty_before_cancel,
        "cancelRestoresOpeningPatch":cancel_draft.patch()==&opening,
        "cancelDirty":cancel_draft.dirty(),
        "cancelRequestAbsent":cancel_draft.request().is_none(),
    }))
}

fn main() -> Result<(), String> {
    let reset_cancel = canonical_reset_cancel()?;
    let compare_report = validate_draft_compare_vectors(target())?;
    let studio = json!({
        "cancelButtonCallsDraftCancel":STUDIO_MOD.contains("draft.cancel();")&&STUDIO_MOD.contains("action = Some(Action::Cancel)"),
        "keyboardResetTestedForHomeAndDelete":STUDIO_TESTS.contains("fn shared_scalar_slider_keyboard_reset_reports_canonical_change")&&STUDIO_TESTS.contains("egui::Key::Home")&&STUDIO_TESTS.contains("egui::Key::Delete"),
        "cancelRuntimeTestUsesClickNotKeyboard":STUDIO_TESTS.contains("h.get_by_label(\"Cancel\").click();"),
        "explicitKeyboardCancelActivationEvidence":false,
        "compareSurfacePresent":STUDIO_MOD.contains("Compare")||STUDIO_MOD.contains("compare"),
    });
    let rune = json!({
        "dockRingDeleteReset":RUNE_DOCK.contains("Key::Delete => (item.act)(s, Gesture::Reset, tx)"),
        "dockRingEnterPress":RUNE_DOCK.contains("Key::Enter =>")&&RUNE_DOCK.contains("(item.act)(s, Gesture::Press, tx)"),
        "dockButtonRegistersRingAction":RUNE_DOCK.contains("pub(super) fn button")&&RUNE_DOCK.contains("self.bind(face, key"),
        "scalarDeleteReset":RUNE_CONTROLS.contains("rune::Key::Delete => apply_one(s, ScalarGesture::Reset)"),
        "compareUsesDockButton":RUNE_EDITOR.contains("dock.button(compare_button, \"forge-compare\""),
        "compareRestoreUsesDockButton":RUNE_EDITOR.contains("dock.button(restore, \"forge-compare-restore\""),
        "cancelUsesDockButton":RUNE_EDITOR.contains("dock.button(cancel_button, \"forge-cancel\""),
        "applyUsesDockButton":RUNE_EDITOR.contains("dock.button(apply_button, \"forge-apply\""),
        "keyboardCancelRuntimeAssertion":RUNE_EDITOR.contains("assert_eq!(active_control(&rt), \"forge-cancel\");")&&RUNE_EDITOR.contains("key(&mut rt, Key::Enter);")&&RUNE_EDITOR.contains("assert!(rt.state.forge.editor.is_none());"),
        "tabRingIncludesApplyAndCancel":RUNE_EDITOR.contains("Apply unreachable by Tab")&&RUNE_EDITOR.contains("Cancel unreachable by Tab"),
        "scalarDeleteRuntimeAssertion":RUNE_EDITOR.contains("assert!((read(&rt, \"osc1.level\") - 0.5).abs() < 1e-6);"),
        "compareClickRuntimeAssertions":RUNE_EDITOR.contains("rt.click(\"forge-compare\")")&&RUNE_EDITOR.contains("forge-compare-surface")&&RUNE_EDITOR.contains("cancel_while_comparing_closes_the_session"),
        "explicitKeyboardCompareActivationRuntimeAssertion":false,
    });
    let output = json!({
        "fixture":"fw42-keyboard-reset-compare-cancel",
        "schema":1,
        "studioConsumerPin":"6e060c47522d7256beadd22bcf2902cd1a1f2d08",
        "source":"canonical scalar/draft/compare execution plus direct compile-time inclusion of Studio and Rune source/tests; neither Studio nor Rune UI was recompiled in this lane",
        "sourceLineReferences":{
            "studioCancel":line(STUDIO_MOD,"draft.cancel();"),
            "studioKeyboardResetTest":line(STUDIO_TESTS,"fn shared_scalar_slider_keyboard_reset_reports_canonical_change"),
            "runeDockHandler":line(RUNE_DOCK,"fn handle"),
            "runeScalarKnob":line(RUNE_CONTROLS,"fn knob"),
            "runeKeyboardCancelTest":line(RUNE_EDITOR,"fn short_dock_exposes_zoom_and_keyboard_cancel_without_a_print"),
            "runeTraversalTest":line(RUNE_EDITOR,"fn editor_keyboard_traversal_reaches_apply_and_cancel"),
            "runeCompareTest":line(RUNE_EDITOR,"fn compare_exits_on_newer_edit_revision_and_cancels_cleanly"),
            "runeCancelCompareTest":line(RUNE_EDITOR,"fn cancel_while_comparing_closes_the_session"),
        },
        "canonicalOracle":{
            "resetAndDraftCancel":reset_cancel,
            "draftCompareVectorReport":compare_report,
        },
        "studioComparison":studio,
        "runeComparison":rune,
        "keyboardReachabilityDisposition":{
            "reset":"canonical reset exists in both consumers: Studio has checked-in Home/Delete harness evidence; Rune routes Delete through both scalar lanes and dock ring",
            "draftCancel":"Rune has explicit keyboard activation evidence in a short high-DPI dock and Tab-ring reachability evidence. Studio executes draft.cancel on Cancel but checked-in evidence activates it by click; keyboard activation is explicitly unmeasured here",
            "compare":"canonical compare/restore behavior passes the rizz-vm vector oracle. Rune compare and restore are dock buttons, so dock Enter activates them by direct source control flow, but no checked-in runtime test explicitly navigates to forge-compare and presses Enter; runtime keyboard activation is explicitly unmeasured. Studio egui has no compare surface in the inspected implementation"
        },
        "explicitUnmeasuredStatus":{
            "status":"PARTIALLY UNMEASURED",
            "measuredOrDirectEvidence":["canonical compare vector oracle executed","Rune source control-flow maps dock Enter/Delete to press/reset","checked-in Rune tests assert keyboard cancel/apply/reset behavior","checked-in Studio tests assert Home/Delete scalar reset"],
            "unmeasured":["new runtime activation of Studio Cancel by keyboard","new runtime activation of Rune forge-compare by keyboard navigation plus Enter","accessibility-tree focus order in this lane"],
            "noProvenProductDefect":"no new failing runtime input is claimed from static evidence alone"
        },
        "minimalMeasurementInputsForConsumers":[
            {"host":"Studio egui","input":"focus Cancel and press Space/Enter after dirtying osc1.pos","requiredAssertion":"Action::Cancel emitted, opening patch restored, focus does not escape the editor"},
            {"host":"Rune docked editor","input":"dirty filter1.drive, navigate dock ring to forge-compare, press Enter","requiredAssertion":"compare surface mounts, focus lands on forge-compare-restore, draft/edit revision unchanged"},
            {"host":"Rune compare surface","input":"with compare active navigate to forge-compare-restore and press Enter","requiredAssertion":"editable draft returns with edits intact and focus returns to forge-compare"},
            {"host":"Rune docked editor","input":"focus a dirty scalar lane and press Delete","requiredAssertion":"canonical Gesture::Reset runs without disturbing other draft edits"}
        ],
        "integrationReadyAssertion":"reuse rizz-vm::forge::compare::DraftCompare and scalar Gesture::Reset; Rune's dock.button/ring is the directly applicable implementation model, while Studio compare/keyboard-cancel remain consumer work outside this isolated lane",
        "boundaries":[
            "Studio/Rune runtimes were not recompiled or rerun; checked-in test/source evidence only",
            "canonical compare oracle was executed in rizz-vm",
            "no Studio, Rune, DSP or production consumer file was modified"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
