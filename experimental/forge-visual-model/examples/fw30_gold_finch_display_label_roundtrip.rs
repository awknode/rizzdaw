use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::browser::{
    PresetBrowser, factory_preset_metadata_summary, factory_session_status,
    scoped_factory_metadata_query,
};
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::{Value, json};

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}
fn preset() -> Result<Preset, String> {
    Preset::from_factory(rizz_dsp::forge::presets::find("Gold Finch").ok_or("missing Gold Finch")?)
}
fn status_json(draft: &Draft) -> Value {
    let status = factory_session_status(draft);
    json!({
        "name":status.name,
        "factoryModification":format!("{:?}",status.factory_modification),
        "editState":format!("{:?}",status.edit_state),
        "compactText":status.compact_text,
        "accessibilityText":status.accessibility_text,
    })
}
fn label_variant(patch: &Value, label: Option<Value>) -> Value {
    let mut copy = patch.clone();
    if let Some(label) = label {
        copy["preset"] = label;
    } else if let Some(object) = copy.as_object_mut() {
        object.remove("preset");
    }
    copy
}
fn probe_variant(patch: &Value, label: Option<Value>) -> Value {
    let variant = label_variant(patch, label.clone());
    match Draft::new(target(), variant.clone()) {
        Ok(draft) => json!({
            "inputPreset":label,
            "accepted":true,
            "error":null,
            "draftName":draft.name(),
            "serializedPreset":serde_json::to_string(draft.patch()).ok().and_then(|s|serde_json::from_str::<Value>(&s).ok()).map(|v|v.get("preset").cloned().unwrap_or(Value::Null)),
            "status":status_json(&draft),
        }),
        Err(error) => {
            json!({"inputPreset":label,"accepted":false,"error":error,"draftName":null,"serializedPreset":null,"status":null})
        }
    }
}
fn main() -> Result<(), String> {
    let preset = preset()?;
    let stock_saved = Draft::new(target(), preset.patch.clone())?;
    let stock_serialized_a =
        serde_json::to_string(stock_saved.patch()).map_err(|e| e.to_string())?;
    let stock_serialized_b =
        serde_json::to_string(stock_saved.patch()).map_err(|e| e.to_string())?;
    let reparsed: Value = serde_json::from_str(&stock_serialized_a).map_err(|e| e.to_string())?;
    let reparsed_draft = Draft::new(target(), reparsed.clone())?;

    let mut opening = Draft::new(target(), json!({"version":1,"set":{}}))?;
    let mut browser = PresetBrowser::new();
    browser.choose(&mut opening, &preset)?;
    let selected_label = opening.name().to_owned();
    let selected_status_before_publish = status_json(&opening);

    let library = std::slice::from_ref(&preset);
    let mut restore = PresetBrowser::new();
    restore.set_query("bank:\"Lead\" flute");
    let scoped_matches = restore.matching_indices(library);
    let restored_cursor = restore.restore_cursor_to_selection(library, reparsed_draft.name());
    let mut clear = PresetBrowser::new();
    clear.set_query("flute");
    let clear_cursor = clear.clear_query_to_selection(library, reparsed_draft.name());

    let mut edited = Draft::new(target(), preset.patch.clone())?;
    edited.set_plain("osc1.pos", 0.75)?;
    let edited_status = status_json(&edited);
    let request = edited.request().ok_or("missing edited request")?;
    let request_reparsed: Value =
        serde_json::from_str(&serde_json::to_string(&request.body).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let request_draft = Draft::new(target(), request_reparsed.clone())?;

    let variants = [
        probe_variant(&preset.patch, None),
        probe_variant(&preset.patch, Some(json!("Not A Factory Preset"))),
        probe_variant(&preset.patch, Some(json!(""))),
        probe_variant(&preset.patch, Some(json!(0))),
        probe_variant(&preset.patch, Some(Value::Null)),
    ];

    let output = json!({
        "fixture":"fw30-gold-finch-display-label-roundtrip",
        "schema":1,
        "source":"direct canonical factory patch, Draft, PresetBrowser and factory_session_status round-trip; no rendered host UI",
        "stockIdentity":{
            "name":preset.name,
            "patchPresetLabel":preset.patch["preset"],
            "metadataSummary":factory_preset_metadata_summary("Gold Finch"),
            "scopedBankQuery":rizz_dsp::forge::presets::find("Gold Finch").map(|p|scoped_factory_metadata_query("bank",p.bank)),
            "factoryLookupSameName":rizz_dsp::forge::presets::find("Gold Finch").is_some(),
        },
        "savedStockRoundTrip":{
            "initialStatus":status_json(&stock_saved),
            "serializedA":stock_serialized_a,
            "serializedB":stock_serialized_b,
            "serializeStable":stock_serialized_a==stock_serialized_b,
            "reparsedEqualsPatch":reparsed==preset.patch,
            "reparsedDraftAccepted":true,
            "reparsedDraftName":reparsed_draft.name(),
            "reparsedStatus":status_json(&reparsed_draft),
            "labelPreservedExactly":reparsed["preset"]==json!("Gold Finch"),
        },
        "chooserCreatedDisplay":{
            "selectedLabel":selected_label,
            "selectedStatusBeforePublish":selected_status_before_publish,
            "selectionDoesNotRewriteLabel":opening.patch()["preset"]==json!("Gold Finch"),
        },
        "browserSelectionRoundTrip":{
            "scopedQuery":"bank:\"Lead\" flute",
            "scopedMatches":scoped_matches,
            "restoredCursor":restored_cursor,
            "clearQueryCursor":clear_cursor,
            "clearQueryAfterClear":clear.query(),
        },
        "editedPatchLabelRoundTrip":{
            "editedStatus":edited_status,
            "requestPresetLabel":request.body["preset"],
            "requestReparsedEqualsBody":request_reparsed==request.body,
            "requestDraftName":request_draft.name(),
            "requestDraftStatus":status_json(&request_draft),
            "labelPreservedWhileModified":request_draft.name()=="Gold Finch"&&request_reparsed["preset"]==json!("Gold Finch"),
        },
        "labelBoundaryProbes":variants,
        "interpretation":{
            "stockLabelIsDisplayMetadata":"preset string round-trips as display/selection metadata while the patch remains self-contained for playback",
            "factoryModificationUsesPatchIdentity":"status modification is derived from current patch vs factory expansion, not merely label equality",
            "missingLabelFallback":"missing preset label displays Custom patch",
            "unknownLabelPreservedIfValid":"unknown non-empty string labels are preserved as custom display names when patch schema accepts them"
        },
        "boundaries":[
            "no rendered Studio/browser UI or font measurement was run",
            "factory metadata search works because Gold Finch is a stock factory name; unknown labels do not gain factory metadata",
            "status strings are canonical view-model text, not screenshots",
            "no host document/preset-file persistence command was executed"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
