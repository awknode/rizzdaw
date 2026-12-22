use rizz_core::{DeviceId, TrackId};
use rizz_forge_visual_model::{
    ComparisonReadoutUnit, ComparisonSectionOrder, ExternalLevelModulation,
    comparison_selection_state, continuous_comparison_readout, group_changed_parameters_by_section,
    oscillator_control_activity,
};
use rizz_vm::forge::compare::DraftCompare;
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::json;

fn line(path: &str, needle: &str) -> usize {
    std::fs::read_to_string(path)
        .expect("read Rune source")
        .lines()
        .position(|line| line.contains(needle))
        .expect("find Rune call-site line")
        + 1
}

fn target() -> Target {
    Target {
        track: TrackId::from_u128(630),
        slot: DeviceId::from_u128(6300),
        revision: 1,
    }
}

fn main() -> Result<(), String> {
    let gold = rizz_dsp::forge::presets::find("Gold Finch").ok_or("missing factory Gold Finch")?;
    let factory = Preset::from_factory(gold)?;
    let applied_reference = factory.patch.clone();
    let mut audition = Draft::new(target(), factory.patch)?;
    audition.set_plain("filter1.cutoff", 8000.0)?;
    audition.set_plain("osc1.pos", 0.72)?;

    let mut compare = DraftCompare::new();
    let compare_entered = compare.begin(&audition)?;
    let dirty_view = compare.view(&audition)?;
    let dirty_keys = dirty_view
        .changes
        .iter()
        .map(|row| row.key)
        .collect::<Vec<_>>();
    let dirty_revision = audition.edit_revision();
    audition.cancel();
    let canceled_same_as_applied = audition.patch() == &applied_reference;
    let cancel_advanced_revision = audition.edit_revision() > dirty_revision;
    let compare_reenter_after_cancel = compare.begin(&audition)?;
    let canceled_view = compare.view(&audition)?;

    let sections = [ComparisonSectionOrder {
        section_id: "filter1",
        visual_title: "Filter 1",
        accessibility_caption: "Filter 1",
        ordered_keys: &["filter1.cutoff", "filter1.resonance"],
    }];
    let empty_grouping = group_changed_parameters_by_section(&sections, &[])?;
    let latent_selection = comparison_selection_state("filter1.cutoff", &empty_grouping)?;

    let patch_before_preflight = audition.patch().clone();
    let revision_before_preflight = audition.edit_revision();
    let nonfinite_error = audition
        .set_plain("filter1.cutoff", f64::NAN)
        .expect_err("nonfinite cutoff must reject");
    let after_nonfinite_same_patch = audition.patch() == &patch_before_preflight;
    let after_nonfinite_same_revision = audition.edit_revision() == revision_before_preflight;
    let out_of_range_error = audition
        .set_plain("filter1.cutoff", 30_000.0)
        .expect_err("out-of-range cutoff must reject");
    let after_out_of_range_same_patch = audition.patch() == &patch_before_preflight;
    let after_out_of_range_same_revision = audition.edit_revision() == revision_before_preflight;

    let nonfinite_presentation = continuous_comparison_readout(
        "Filter 1 cutoff",
        f64::NAN,
        8000.0,
        ComparisonReadoutUnit::FrequencyHz,
    )
    .expect_err("nonfinite presentation must reject");
    let out_of_range_activity =
        oscillator_control_activity("osc1.pos", 1.1, ExternalLevelModulation::Absent)?;

    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw53-62-fallbacks",
            "schema":1,
            "studioConsumerPin":"9b31016a7ff912852fe770da1f05fde25b2a50dd",
            "runeCallSite":{
                "path":"experimental/rune/src/studio/forge/editor.rs",
                "function":"compare_surface",
                "lineAtLocalRuneSource":line("../rune/src/studio/forge/editor.rs","fn compare_surface("),
                "lineAtStudioPin9b31016":544,
                "readoutKeyPattern":"forge-compare-row-{key}",
                "integrationPoint":"use canonical compare cancellation/preflight results before projecting rows in compare_surface; no Rune edit made here"
            },
            "canceledAuditionVsAppliedReference":{
                "compareEnteredWhileAuditionDirty":compare_entered,
                "dirtyScalarChangeCount":dirty_view.scalar_change_count,
                "dirtyKeys":dirty_keys,
                "dirtyStatusText":dirty_view.status_text,
                "cancelAdvancedRevision":cancel_advanced_revision,
                "canceledSameAsAppliedReference":canceled_same_as_applied,
                "compareReenteredAfterCancel":compare_reenter_after_cancel,
                "canceledScalarChangeCount":canceled_view.scalar_change_count,
                "canceledRouteChangeCount":canceled_view.route_change_count,
                "canceledRatePatternChangeCount":canceled_view.rate_pattern_change_count,
                "canceledPresetIdentityChanged":canceled_view.preset_identity_changed,
                "canceledStatusText":canceled_view.status_text,
                "canceledAccessibilityText":canceled_view.accessibility_text,
                "selectionAfterZeroDiff":{
                    "selectedKey":latent_selection.selected_key,
                    "currentDiffEmpty":latent_selection.current_diff_empty,
                    "retainedLatentSelection":latent_selection.retained_latent_selection,
                    "compactText":latent_selection.compact_text,
                    "accessibleText":latent_selection.accessible_text
                }
            },
            "preflightWithoutDraftMutation":{
                "control":"filter1.cutoff",
                "nonfiniteInput":"NaN",
                "nonfiniteError":nonfinite_error,
                "afterNonfiniteSamePatch":after_nonfinite_same_patch,
                "afterNonfiniteSameRevision":after_nonfinite_same_revision,
                "outOfRangeInput":30000.0,
                "outOfRangeError":out_of_range_error,
                "afterOutOfRangeSamePatch":after_out_of_range_same_patch,
                "afterOutOfRangeSameRevision":after_out_of_range_same_revision,
                "nonfinitePresentationError":nonfinite_presentation,
                "outOfRangeActivityPresentation":{
                    "activity":out_of_range_activity.activity.label(),
                    "reason":out_of_range_activity.reason,
                    "accessibleText":out_of_range_activity.accessible_text
                }
            },
            "canonicalPointers":{
                "draftCancel":"crates/rizz-vm/src/forge.rs Draft::cancel restores current from original",
                "draftSetPlain":"crates/rizz-vm/src/forge.rs Draft::set_plain validates normalized range before Draft::set",
                "draftCompare":"crates/rizz-vm/src/forge/compare.rs DraftCompare compare/restore inspection state"
            },
            "boundaries":[
                "canceled audition evidence uses canonical local draft cancellation, not host undo or audio audition",
                "preflight evidence proves invalid input leaves patch bytes and edit revision unchanged before projection",
                "out-of-range oscillator activity is presentation-only unknown state and does not mutate the patch",
                "no fixture bundle, Studio/Rune mutation or audition/audio claim"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
