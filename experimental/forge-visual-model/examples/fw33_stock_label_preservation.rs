use rizz_core::{DeviceId, NativeInstrumentSlot, Rgb, Track, TrackId};
use rizz_forge_visual_model::{RequestPresetTokenDecision, decide_request_preset_token};
use rizz_vm::forge::Preset;
use rizz_vm::forge::editor::SlotEditor;
use serde_json::{Value, json};

fn gold_finch() -> Result<Preset, String> {
    Preset::from_factory(
        rizz_dsp::forge::presets::find("Gold Finch").ok_or("missing factory Gold Finch")?,
    )
}

fn track_with_patch(name: &str, patch_json: String) -> Track {
    Track::new(TrackId::new(), name, Rgb::new(30, 180, 200)).with_native_instrument(Some(
        NativeInstrumentSlot {
            id: DeviceId::new(),
            enabled: true,
            patch_json,
        },
    ))
}

fn editor_for_patch(name: &str, patch: &Value, revision: u64) -> Result<SlotEditor, String> {
    let patch_json = serde_json::to_string(patch).map_err(|e| e.to_string())?;
    SlotEditor::open(&track_with_patch(name, patch_json), revision)
}

fn opening_token(patch: &Value) -> Option<&str> {
    patch.get("preset").and_then(Value::as_str)
}

fn request_token(body: &Value) -> Option<&str> {
    body.get("preset").and_then(Value::as_str)
}

fn corrected_body(
    opening_patch: &Value,
    request_body: &Value,
) -> (Value, RequestPresetTokenDecision) {
    let decision =
        decide_request_preset_token(opening_token(opening_patch), request_token(request_body));
    let mut corrected = request_body.clone();
    if let Some(token) = decision.token() {
        corrected["preset"] = json!(token);
    }
    (corrected, decision)
}

fn patch_without_preset(mut patch: Value) -> Value {
    if let Some(object) = patch.as_object_mut() {
        object.remove("preset");
    }
    patch
}

fn main() -> Result<(), String> {
    let factory = gold_finch()?;
    let factory_patch_json = serde_json::to_string(&factory.patch).map_err(|e| e.to_string())?;
    let factory_parse_equal: Value =
        serde_json::from_str(&factory_patch_json).map_err(|e| e.to_string())?;

    // Actual consumer path at the Studio pin: SlotEditor opens the exact native
    // instrument slot patch. The track title is deliberately user-renamed.
    let stock_track = track_with_patch("User renamed lead track", factory_patch_json.clone());
    assert_eq!(stock_track.name(), "User renamed lead track");
    let mut stock_editor = SlotEditor::open(&stock_track, 77)?;
    let before_apply_name = stock_editor.draft().name().to_owned();
    stock_editor.draft_mut().set_plain("osc1.pos", 0.75)?;
    let stock_request = stock_editor
        .apply_request(&stock_track, 77)?
        .ok_or("missing stock edit request")?;
    let stock_opening_patch: Value =
        serde_json::from_str(&stock_track.native_instrument().unwrap().patch_json)
            .map_err(|e| e.to_string())?;
    let (stock_corrected, stock_decision) =
        corrected_body(&stock_opening_patch, &stock_request.body);
    let stock_uncorrected_reopen =
        editor_for_patch("User renamed lead track", &stock_request.body, 78)?;
    let stock_corrected_reopen = editor_for_patch("User renamed lead track", &stock_corrected, 78)?;

    // Actual chooser/selection behavior: Studio calls draft.select(preset). A
    // selected factory object already supplies identity in the Apply request.
    let empty_patch = json!({"version":1,"set":{}});
    let empty_track = track_with_patch(
        "User renamed selected-preset track",
        serde_json::to_string(&empty_patch).map_err(|e| e.to_string())?,
    );
    let mut selected_editor = SlotEditor::open(&empty_track, 90)?;
    selected_editor.draft_mut().select(&factory)?;
    selected_editor.draft_mut().set_plain("osc1.pos", 0.75)?;
    let selected_request = selected_editor
        .apply_request(&empty_track, 90)?
        .ok_or("missing selected edit request")?;
    let (selected_corrected, selected_decision) =
        corrected_body(&empty_patch, &selected_request.body);
    let selected_reopen = editor_for_patch(
        "User renamed selected-preset track",
        &selected_corrected,
        91,
    )?;

    // A user-controlled track title must not mint or overwrite patch identity.
    // Even when the title is exactly a factory preset name, a patch without a
    // preset token remains custom after the same correction decision.
    let custom_patch = patch_without_preset(factory.patch.clone());
    let custom_track = track_with_patch(
        "Gold Finch",
        serde_json::to_string(&custom_patch).map_err(|e| e.to_string())?,
    );
    let mut custom_editor = SlotEditor::open(&custom_track, 120)?;
    let custom_before = custom_editor.draft().name().to_owned();
    custom_editor.draft_mut().set_plain("osc1.pos", 0.75)?;
    let custom_request = custom_editor
        .apply_request(&custom_track, 120)?
        .ok_or("missing custom edit request")?;
    let (custom_corrected, custom_decision) = corrected_body(&custom_patch, &custom_request.body);
    let custom_reopen = editor_for_patch("Gold Finch", &custom_corrected, 121)?;

    let unknown_label_patch = {
        let mut patch = custom_patch.clone();
        patch["preset"] = json!("User bank name");
        patch
    };
    let unknown_decision = decide_request_preset_token(opening_token(&unknown_label_patch), None);
    let empty_label_patch = {
        let mut patch = custom_patch.clone();
        patch["preset"] = json!("");
        patch
    };
    let empty_label_decision = decide_request_preset_token(opening_token(&empty_label_patch), None);

    let output = json!({
        "fixture":"fw33-stock-label-preservation",
        "schema":1,
        "studioConsumerPin":"6e060c47522d7256beadd22bcf2902cd1a1f2d08",
        "consumerPathsReadOnly":[
            "crates/rizz-vm/src/forge.rs",
            "crates/rizz-vm/src/forge/editor.rs",
            "crates/rizz-ui/src/views/forge/mod.rs"
        ],
        "source":"actual canonical SlotEditor/Draft execution through native instrument slot patch_json, plus isolated reusable RequestPresetTokenDecision helper; no Studio mutation and no rendered UI",
        "helper":{
            "repositoryPath":"experimental/forge-visual-model/src/lib.rs",
            "function":"decide_request_preset_token",
            "rule":"keep an explicit request token from preset selection; otherwise restore the exact opening patch token; never infer identity from user-renamed track titles",
            "trackNameIsInput":false,
        },
        "directSavedStockEdit":{
            "trackName":"User renamed lead track",
            "openingPatchPreset":opening_token(&stock_opening_patch),
            "displayedBeforeApply":before_apply_name,
            "editedKey":"osc1.pos",
            "editedPhysical":0.75,
            "actualRequestPreset":request_token(&stock_request.body),
            "actualRequestOmitsPreset":stock_request.body.get("preset").is_none(),
            "actualUncorrectedReopenName":stock_uncorrected_reopen.draft().name(),
            "decisionAction":stock_decision.action_key(),
            "correctedRequestPreset":request_token(&stock_corrected),
            "correctedReopenName":stock_corrected_reopen.draft().name(),
            "correctedReopenAccepted":true,
            "labelPreserved":stock_corrected_reopen.draft().name()=="Gold Finch",
        },
        "presetSelectThenEdit":{
            "trackName":"User renamed selected-preset track",
            "selectionCall":"Draft::select(factory Gold Finch), matching Studio's preset picker path",
            "replace":selected_request.replace,
            "actualRequestPreset":request_token(&selected_request.body),
            "decisionAction":selected_decision.action_key(),
            "correctedEqualsActualRequest":selected_corrected==selected_request.body,
            "reopenName":selected_reopen.draft().name(),
            "labelPreserved":selected_reopen.draft().name()=="Gold Finch",
        },
        "userRenamedTrackDiscrimination":{
            "stockTrackRenameDidNotChangeOpeningDisplay":before_apply_name=="Gold Finch",
            "customPatchTrackName":"Gold Finch",
            "customPatchOpeningDisplay":custom_before,
            "customPatchHasPresetToken":custom_patch.get("preset").is_some(),
            "decisionAction":custom_decision.action_key(),
            "correctedRequestHasPresetToken":custom_corrected.get("preset").is_some(),
            "reopenName":custom_reopen.draft().name(),
            "trackTitleDidNotMintFactoryIdentity":custom_reopen.draft().name()=="Custom patch",
        },
        "metadataTokenBoundaries":{
            "unknownCustomLabelDecision":unknown_decision.action_key(),
            "unknownCustomLabelPreserved":unknown_decision.token()==Some("User bank name"),
            "explicitEmptyLabelDecision":empty_label_decision.action_key(),
            "explicitEmptyLabelPreservedExactly":empty_label_decision.token()==Some(""),
            "openingFactoryPatchParseEqual":factory_parse_equal==factory.patch,
        },
        "displayedBehaviorVsMirror":{
            "displayedBeforeApplyIsActualDraftName":true,
            "defectAppearsAfterApplyReopenNotInLocalDisplay":before_apply_name=="Gold Finch"&&stock_uncorrected_reopen.draft().name()=="Custom patch",
            "selectionPathAlreadyCorrectInActualConsumer":selected_corrected==selected_request.body,
            "mirrorMismatchOnly":false,
        },
        "boundaries":[
            "save/reopen is native-slot patch_json reopen through actual SlotEditor, not a full .rizz project-file persistence write",
            "the reusable decision helper is isolated in experimental/forge-visual-model and is not joined to Studio",
            "no rendered egui/font/accessibility-tree measurement was run",
            "factory playback remains self-contained; preset is identity/display metadata only"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
