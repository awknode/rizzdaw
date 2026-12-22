use rizz_core::{DeviceId, NativeInstrumentSlot, Rgb, Track, TrackId};
use rizz_forge_visual_model::{RequestPresetTokenDecision, decide_request_preset_token};
use rizz_vm::forge::Preset;
use rizz_vm::forge::editor::SlotEditor;
use serde_json::{Value, json};

fn preset(name: &str) -> Result<Preset, String> {
    Preset::from_factory(rizz_dsp::forge::presets::find(name).ok_or("missing factory preset")?)
}
fn track_with_patch(name: &str, patch: &Value) -> Result<Track, String> {
    Ok(
        Track::new(TrackId::new(), name, Rgb::new(30, 180, 200)).with_native_instrument(Some(
            NativeInstrumentSlot {
                id: DeviceId::new(),
                enabled: true,
                patch_json: serde_json::to_string(patch).map_err(|e| e.to_string())?,
            },
        )),
    )
}
fn reopen(name: &str, patch: &Value, revision: u64) -> Result<SlotEditor, String> {
    SlotEditor::open(&track_with_patch(name, patch)?, revision)
}
fn opening_token(patch: &Value) -> Option<&str> {
    patch.get("preset").and_then(Value::as_str)
}
fn request_token(body: &Value) -> Option<&str> {
    body.get("preset").and_then(Value::as_str)
}
fn correct(opening_patch: &Value, request_body: &Value) -> (Value, RequestPresetTokenDecision) {
    let decision =
        decide_request_preset_token(opening_token(opening_patch), request_token(request_body));
    let mut corrected = request_body.clone();
    if let Some(token) = decision.token() {
        corrected["preset"] = json!(token);
    }
    (corrected, decision)
}
fn stable_json(value: &Value) -> Result<(String, String, Value), String> {
    let a = serde_json::to_string(value).map_err(|e| e.to_string())?;
    let b = serde_json::to_string(value).map_err(|e| e.to_string())?;
    let reparsed = serde_json::from_str(&a).map_err(|e| e.to_string())?;
    Ok((a, b, reparsed))
}
fn without_preset(mut patch: Value) -> Value {
    if let Some(object) = patch.as_object_mut() {
        object.remove("preset");
    }
    patch
}

fn edit_and_correct(
    editor: &mut SlotEditor,
    track: &Track,
    revision: u64,
    opening_patch: &Value,
    key: &str,
    value: f64,
) -> Result<(Value, Value, RequestPresetTokenDecision), String> {
    editor.draft_mut().set_plain(key, value)?;
    let request = editor
        .apply_request(track, revision)?
        .ok_or("missing edit request")?;
    let (corrected, decision) = correct(opening_patch, &request.body);
    Ok((request.body, corrected, decision))
}

fn main() -> Result<(), String> {
    let gold = preset("Gold Finch")?;
    let wobble = preset("Wobble 1/8T")?;

    // First native-slot save/reopen cycle for a stock patch opened directly.
    let stock_track = track_with_patch("Original track title", &gold.patch)?;
    let mut stock_editor = SlotEditor::open(&stock_track, 200)?;
    let (stock_raw_request, stock_corrected, stock_decision) = edit_and_correct(
        &mut stock_editor,
        &stock_track,
        200,
        &gold.patch,
        "osc1.pos",
        0.75,
    )?;
    let (stock_save_a, stock_save_b, stock_save_reparse) = stable_json(&stock_corrected)?;
    let reopened_stock_track = track_with_patch("Renamed after first save", &stock_save_reparse)?;
    let mut reopened_stock = SlotEditor::open(&reopened_stock_track, 201)?;
    let first_reopen_name = reopened_stock.draft().name().to_owned();

    // A second save/reopen generation proves the correction is reusable rather
    // than a one-time migration. Canonical Draft::request still omits the token
    // when the editor was opened directly from a saved stock patch.
    let (second_raw_request, second_corrected, second_decision) = edit_and_correct(
        &mut reopened_stock,
        &reopened_stock_track,
        201,
        &stock_save_reparse,
        "filter1.cutoff",
        800.0,
    )?;
    let (second_save_a, second_save_b, second_save_reparse) = stable_json(&second_corrected)?;
    let second_reopen = reopen("Renamed again", &second_save_reparse, 202)?;

    // Intentional preset selection is the only case in these fixtures that
    // replaces immutable identity. It is not a user track rename.
    let empty = json!({"version":1,"set":{}});
    let select_track = track_with_patch("User controlled track title", &empty)?;
    let mut select_editor = SlotEditor::open(&select_track, 300)?;
    select_editor.draft_mut().select(&wobble)?;
    let (select_raw_request, select_corrected, select_decision) = edit_and_correct(
        &mut select_editor,
        &select_track,
        300,
        &empty,
        "osc1.pos",
        0.75,
    )?;
    let select_reopen = reopen("User controlled track title", &select_corrected, 301)?;

    // A custom patch without a token remains custom across the same slot
    // save/reopen path even when the user-controlled track title names a factory preset.
    let custom = without_preset(gold.patch.clone());
    let custom_track = track_with_patch("Gold Finch", &custom)?;
    let mut custom_editor = SlotEditor::open(&custom_track, 400)?;
    let (_custom_raw, custom_corrected, custom_decision) = edit_and_correct(
        &mut custom_editor,
        &custom_track,
        400,
        &custom,
        "osc1.pos",
        0.75,
    )?;
    let custom_reopen = reopen("Gold Finch", &custom_corrected, 401)?;

    // Valid non-factory custom labels are immutable patch metadata too and are
    // preserved exactly; this does not make them factory stock identities.
    let mut unknown = custom.clone();
    unknown["preset"] = json!("User bank name");
    let unknown_track = track_with_patch("Some other track title", &unknown)?;
    let mut unknown_editor = SlotEditor::open(&unknown_track, 500)?;
    let (_unknown_raw, unknown_corrected, unknown_decision) = edit_and_correct(
        &mut unknown_editor,
        &unknown_track,
        500,
        &unknown,
        "osc1.pos",
        0.75,
    )?;
    let unknown_reopen = reopen("Some other track title", &unknown_corrected, 501)?;

    let output = json!({
        "fixture":"fw34-stock-label-save-reopen",
        "schema":1,
        "studioConsumerPin":"6e060c47522d7256beadd22bcf2902cd1a1f2d08",
        "source":"exact native instrument slot patch_json serialization and SlotEditor reopen cycles; reusable experimental identity decision applied before saving; no full project document write",
        "firstStockSaveReopen":{
            "rawRequestPreset":request_token(&stock_raw_request),
            "rawRequestOmitsPreset":stock_raw_request.get("preset").is_none(),
            "decisionAction":stock_decision.action_key(),
            "correctedPreset":request_token(&stock_corrected),
            "serializedA":stock_save_a,
            "serializedB":stock_save_b,
            "serializationStable":stock_save_a==stock_save_b,
            "reparseEqualsCorrected":stock_save_reparse==stock_corrected,
            "reopenTrackName":"Renamed after first save",
            "reopenName":first_reopen_name,
            "labelSurvivesTrackRename":first_reopen_name=="Gold Finch",
        },
        "secondGenerationSaveReopen":{
            "rawRequestPreset":request_token(&second_raw_request),
            "rawRequestOmitsPreset":second_raw_request.get("preset").is_none(),
            "decisionAction":second_decision.action_key(),
            "correctedPreset":request_token(&second_corrected),
            "serializationStable":second_save_a==second_save_b,
            "reparseEqualsCorrected":second_save_reparse==second_corrected,
            "editedFilter1CutoffWire":second_corrected["set"]["filter1.cutoff"],
            "reopenName":second_reopen.draft().name(),
            "identityPreservedAcrossTwoGenerations":second_reopen.draft().name()=="Gold Finch",
        },
        "intentionalPresetSelectionReplacement":{
            "selectedFactory":"Wobble 1/8T",
            "rawRequestPreset":request_token(&select_raw_request),
            "decisionAction":select_decision.action_key(),
            "correctedEqualsRawRequest":select_corrected==select_raw_request,
            "replace":true,
            "reopenName":select_reopen.draft().name(),
            "selectionIntentionallyReplacesIdentity":select_reopen.draft().name()=="Wobble 1/8T",
        },
        "customPatchAndTrackRenameBoundary":{
            "trackName":"Gold Finch",
            "openingPatchHadPresetToken":custom.get("preset").is_some(),
            "decisionAction":custom_decision.action_key(),
            "correctedHasPresetToken":custom_corrected.get("preset").is_some(),
            "reopenName":custom_reopen.draft().name(),
            "trackRenameDidNotPersistFactoryIdentity":custom_reopen.draft().name()=="Custom patch",
        },
        "customLabelMetadata":{
            "label":"User bank name",
            "decisionAction":unknown_decision.action_key(),
            "correctedPreset":request_token(&unknown_corrected),
            "reopenName":unknown_reopen.draft().name(),
            "customLabelPreservedExactly":unknown_reopen.draft().name()=="User bank name",
        },
        "integrationExpectedData":{
            "applyBeforeSave":"if request body lacks preset but opening native slot patch has a string token, copy that exact token before embedding patch_json",
            "doNotUse":"track title, browser query, factory lookup by track title, or audio state",
            "selectionReplacement":"an explicit Draft::select/Apply token intentionally replaces prior identity",
            "customNoToken":"omit preset when neither opening patch nor selected request has a token"
        },
        "boundaries":[
            "save/reopen means exact native-slot patch_json serialization and reopen, not a full .rizz project container write",
            "helper remains isolated in experimental/forge-visual-model; Studio is read-only",
            "no rendered UI or user gesture recording was performed",
            "unknown custom labels are preserved as metadata but do not acquire factory metadata/search identity"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
