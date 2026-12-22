use rizz_core::{DeviceId, NativeInstrumentSlot, Rgb, Track, TrackId};
use rizz_vm::forge::compare::{DraftCompare, DraftComparePhase};
use rizz_vm::forge::editor::SlotEditor;
use rizz_vm::forge::vectors::{
    validate_draft_compare_vectors, validate_session_workflow, validate_stale_apply_fixture,
};
use rizz_vm::forge::{DRAFT_PREVIEW_SERIALIZED_LIMIT, Draft, Target};
use serde_json::{Value, json};

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 41,
    }
}

fn track_for(target: Target, patch_json: String) -> Track {
    Track::new(target.track, "Forge bass", Rgb::new(30, 180, 200)).with_native_instrument(Some(
        NativeInstrumentSlot {
            id: target.slot,
            enabled: true,
            patch_json,
        },
    ))
}

fn opening_patch() -> Value {
    json!({
        "version":1,
        "preset":"Orbit",
        "set":{"filter1.cutoff":0.25},
        "route":[{"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":0.4}]
    })
}

fn main() -> Result<(), String> {
    let target = target();

    let opening = opening_patch();
    let mut compare_draft = Draft::new(target, opening.clone())?;
    let mut compare = DraftCompare::new();
    let clean_compare_rejected = !compare.begin(&compare_draft)?;
    compare_draft.set_plain("filter1.cutoff", 8800.0)?;
    let edited_patch_before_compare = compare_draft.patch().clone();
    let edit_revision_before_compare = compare_draft.edit_revision();
    let compare_entered = compare.begin(&compare_draft)?;
    let compare_revision_after_begin = compare.compare_revision();
    let repeated_compare_revision_unchanged = compare.begin(&compare_draft)?
        && compare.compare_revision() == compare_revision_after_begin;
    let compare_view = compare.view(&compare_draft)?;
    let (loaded_preview_matches_opening, bounded_preview_len, preview_target_matches) = {
        let preview = compare.preview(&compare_draft)?;
        let bounded = preview.to_bounded_json()?;
        (
            preview.patch() == &opening,
            bounded.len(),
            preview.target() == target,
        )
    };
    let compare_did_not_mutate_patch = compare_draft.patch() == &edited_patch_before_compare;
    let compare_did_not_mutate_revision =
        compare_draft.edit_revision() == edit_revision_before_compare;
    let restore_exited = compare.restore(&compare_draft)?;
    let restore_preserved_edit = compare_draft.patch() == &edited_patch_before_compare;
    let compare_revision_after_restore = compare.compare_revision();
    let restore_when_already_draft = compare.restore(&compare_draft)?;

    compare.begin(&compare_draft)?;
    compare_draft.set_plain("filter1.resonance", 0.65)?;
    let edit_during_compare_exits =
        compare.sync(&compare_draft)? && compare.phase() == DraftComparePhase::Draft;
    let newer_edit_preserved = compare_draft
        .plain("filter1.resonance")
        .is_some_and(|value| (value - 0.65).abs() < 1e-3)
        && compare_draft
            .plain("filter1.cutoff")
            .is_some_and(|value| (value - 8800.0).abs() < 1.0);
    let compare_edit_revision_after_newer_edit = compare_draft.edit_revision();

    let canonical_compare = validate_draft_compare_vectors(target)?;
    let session_workflow = validate_session_workflow(target)?;
    let stale_apply = validate_stale_apply_fixture(target)?;

    let factory = rizz_dsp::forge::presets::find("Wobble 1/8T")
        .ok_or("missing Wobble 1/8T factory preset")?;
    let patch_json = factory.patch_json();
    let track = track_for(target, patch_json.clone());
    let original_patch: Value = serde_json::from_str(&patch_json).map_err(|e| e.to_string())?;
    let mut editor = SlotEditor::open(&track, target.revision)?;
    let open_clean_apply_none = editor.apply_request(&track, target.revision)?.is_none();
    let open_edit_revision = editor.draft().edit_revision();
    editor.draft_mut().set_plain("osc1.pos", 0.625)?;
    editor.draft_mut().set_plain("filter1.cutoff", 2400.0)?;
    editor.draft_mut().set_plain("env1.attack", 0.08)?;
    let edit_revision_after_three_scalars = editor.draft().edit_revision();
    let valid_request = editor.apply_request(&track, target.revision)?;
    let (valid_apply_some, valid_apply_target_matches, valid_apply_keys) = match valid_request {
        Some(request) => (
            true,
            request.target == target,
            request.body["set"].get("osc1.pos").is_some()
                && request.body["set"].get("filter1.cutoff").is_some()
                && request.body["set"].get("env1.attack").is_some(),
        ),
        None => (false, false, false),
    };
    editor.cancel()?;
    let cancel_restored_opening_patch = editor.draft().patch() == &original_patch;
    let cancel_clean_apply_none = editor.apply_request(&track, target.revision)?.is_none();
    let cancel_edit_revision = editor.draft().edit_revision();
    let cancel_is_ordinary_revision = cancel_edit_revision == edit_revision_after_three_scalars + 1;

    let mut stale_editor = SlotEditor::open(&track, target.revision)?;
    stale_editor.draft_mut().set_plain("osc1.pos", 0.875)?;
    let wrong_track = Track::new(TrackId::new(), "Other", Rgb::new(1, 2, 3))
        .with_native_instrument(track.native_instrument().cloned());
    let wrong_track_error = stale_editor
        .apply_request(&wrong_track, target.revision)
        .err();
    let stale_revision_error = stale_editor
        .apply_request(&track, target.revision + 1)
        .err();
    let wrong_slot_track = track
        .clone()
        .with_native_instrument(Some(NativeInstrumentSlot {
            id: DeviceId::new(),
            ..track.native_instrument().expect("slot").clone()
        }));
    let wrong_slot_error = stale_editor
        .apply_request(&wrong_slot_track, target.revision)
        .err();
    let changed_patch_track = track
        .clone()
        .with_native_instrument(Some(NativeInstrumentSlot {
            patch_json: json!({"version":1,"set":{"osc1.pos":0.25}}).to_string(),
            ..track.native_instrument().expect("slot").clone()
        }));
    let foreign_patch_error = stale_editor
        .apply_request(&changed_patch_track, target.revision)
        .err();
    let stale_rejections_preserved_dirty_draft = stale_editor.draft().dirty();

    let missing_error = SlotEditor::open(
        &Track::new(TrackId::new(), "Audio", Rgb::new(1, 2, 3)),
        target.revision,
    )
    .err();
    let mut disabled_slot = track.native_instrument().expect("slot").clone();
    disabled_slot.enabled = false;
    let disabled_track = Track::new(TrackId::new(), "Audio", Rgb::new(1, 2, 3))
        .with_native_instrument(Some(disabled_slot));
    let disabled_error = SlotEditor::open(&disabled_track, target.revision).err();

    let output = json!({
        "schema":1,
        "fixture":"fw11-patch-compare-slot-invariants",
        "visualThreadSafety":"control/UI thread only; no DSP or audio state read",
        "contract":{
            "compareInspectionOnly":true,
            "compareNeverMutatesDraft":true,
            "restoreOnlyExitsInspection":true,
            "explicitApplyIsOnlyPublication":true,
            "cancelIsLocalAndNeverPublishes":true,
            "targetIdentityUsesExactTrackSlotAndRevision":true,
            "draftPreviewSerializedLimitBytes":DRAFT_PREVIEW_SERIALIZED_LIMIT,
            "draftPreviewIsPatchStateNotAudioOrParameterStream":true,
            "editRevisionWrapsAndIsNotHostRevision":true,
        },
        "compareInteraction":{
            "cleanCompareRejected":clean_compare_rejected,
            "compareEntered":compare_entered,
            "compareRevisionAfterBegin":compare_revision_after_begin,
            "repeatedCompareRevisionUnchanged":repeated_compare_revision_unchanged,
            "view":compare_view,
            "loadedPreviewMatchesOpening":loaded_preview_matches_opening,
            "boundedPreviewLen":bounded_preview_len,
            "previewTargetMatches":preview_target_matches,
            "compareDidNotMutatePatch":compare_did_not_mutate_patch,
            "compareDidNotMutateRevision":compare_did_not_mutate_revision,
            "restoreExited":restore_exited,
            "restorePreservedEdit":restore_preserved_edit,
            "restoreWhenAlreadyDraftReturnedFalse":!restore_when_already_draft,
            "compareRevisionAfterRestore":compare_revision_after_restore,
            "editDuringCompareExits":edit_during_compare_exits,
            "newerEditPreserved":newer_edit_preserved,
            "editRevisionAfterNewerEdit":compare_edit_revision_after_newer_edit,
        },
        "canonicalReports":{
            "draftCompare":canonical_compare,
            "sessionWorkflow":session_workflow,
            "staleApplyFixture":stale_apply,
        },
        "slotTargeting":{
            "openCleanApplyNone":open_clean_apply_none,
            "openEditRevision":open_edit_revision,
            "editRevisionAfterThreeScalars":edit_revision_after_three_scalars,
            "validApplySome":valid_apply_some,
            "validApplyTargetMatches":valid_apply_target_matches,
            "validApplyKeys":valid_apply_keys,
            "cancelRestoredOpeningPatch":cancel_restored_opening_patch,
            "cancelCleanApplyNone":cancel_clean_apply_none,
            "cancelEditRevision":cancel_edit_revision,
            "cancelIsOrdinaryRevision":cancel_is_ordinary_revision,
            "wrongTrackError":wrong_track_error,
            "staleRevisionError":stale_revision_error,
            "wrongSlotError":wrong_slot_error,
            "foreignPatchError":foreign_patch_error,
            "staleRejectionsPreservedDirtyDraft":stale_rejections_preserved_dirty_draft,
            "missingInstrumentOpenError":missing_error,
            "disabledInstrumentOpenError":disabled_error,
        },
        "unavailable":[
            "loaded-vs-draft compare is immutable patch inspection; it is not dry audio, offline render truth or DSP output",
            "DraftPreview does not authorize publication; hosts own document isolation, undo, threading, compilation and plan swapping",
            "compare restore does not cancel edits; cancellation is the separate Draft/SlotEditor cancellation path",
            "local edit_revision is session-local and wraps, so host worker identity needs exact target/revision plus its own session generation"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
