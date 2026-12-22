use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::browser::{PresetBrowser, factory_session_status};
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::{Value, json};

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    }
}

fn gold_finch() -> Result<Preset, String> {
    Preset::from_factory(
        rizz_dsp::forge::presets::find("Gold Finch").ok_or("missing factory Gold Finch")?,
    )
}

fn main() -> Result<(), String> {
    let factory = gold_finch()?;
    let mut draft = Draft::new(target(), json!({"version":1,"set":{}}))?;
    let mut browser = PresetBrowser::new();
    browser.set_query("gold finch");
    let library = std::slice::from_ref(&factory);
    let matches_before = browser.matching_indices(library);
    let chosen = browser.choose(&mut draft, &factory)?;
    let chosen_patch = draft.patch().clone();
    let factory_patch_serialized =
        serde_json::to_string(&factory.patch).map_err(|e| e.to_string())?;
    let chosen_patch_serialized =
        serde_json::to_string(&chosen_patch).map_err(|e| e.to_string())?;
    let factory_raw = rizz_dsp::forge::presets::find("Gold Finch")
        .unwrap()
        .patch_json();
    let initial_status = factory_session_status(&draft);

    // Automation-like host gestures are canonical scalar edits. Repetition is
    // state collapse, not an event stream: only the final validated value is serialized.
    draft.set_plain("osc1.pos", 0.625)?;
    draft.set_plain("osc1.pos", 0.75)?;
    draft.set_plain("filter1.cutoff", 800.0)?;
    let request = draft
        .request()
        .ok_or("missing request after automation-like edits")?;
    let request_body = request.body.clone();
    let request_serialized_a = serde_json::to_string(&request_body).map_err(|e| e.to_string())?;
    let request_serialized_b = serde_json::to_string(&request_body).map_err(|e| e.to_string())?;
    let reparsed: Value = serde_json::from_str(&request_serialized_a).map_err(|e| e.to_string())?;
    let reconstructed = Draft::new(target(), request_body.clone())?;
    let edited_status = factory_session_status(&draft);
    let reconstructed_status = factory_session_status(&reconstructed);

    let output = json!({
        "fixture":"fw29-gold-finch-automation-serialization",
        "schema":1,
        "source":"direct canonical factory Preset, PresetBrowser::choose, Draft scalar edits and serde_json serialization round-trip; no host document automation execution",
        "factoryIdentity":{
            "name":factory.name,
            "bank":rizz_dsp::forge::presets::find("Gold Finch").map(|p|p.bank),
            "genre":rizz_dsp::forge::presets::find("Gold Finch").map(|p|p.genre),
            "character":rizz_dsp::forge::presets::find("Gold Finch").map(|p|p.character),
            "hasFactoryPerformanceMacros":rizz_dsp::forge::presets::find("Gold Finch").map(|p|p.has_macros()),
            "canonicalMappings":factory.mappings.iter().map(|m|json!({"label":m.label,"key":m.key})).collect::<Vec<_>>(),
            "rawPatchJson":factory_raw,
        },
        "chooserCreation":{
            "query":"gold finch",
            "matchingIndices":matches_before,
            "chosenName":chosen.name,
            "browserQueryAfterChoose":browser.query(),
            "browserCursorAfterChoose":browser.cursor(),
            "draftName":draft.name(),
            "chosenPatchEqualsFactoryPatch":chosen_patch==factory.patch,
            "chosenPatchSerializedEqualsFactorySerialized":chosen_patch_serialized==factory_patch_serialized,
            "factorySerializedPatch":factory_patch_serialized,
            "chosenSerializedPatch":chosen_patch_serialized,
            "initialStatus":{
                "compactText":initial_status.compact_text,
                "accessibilityText":initial_status.accessibility_text,
            },
        },
        "automationLikeEditSerialization":{
            "gestures":[
                {"key":"osc1.pos","physical":0.625},
                {"key":"osc1.pos","physical":0.75},
                {"key":"filter1.cutoff","physical":800.0}
            ],
            "repeatedKeyCollapse":"two osc1.pos edits serialize only final normalized state; Draft::request is patch state, not an automation event stream",
            "replace":request.replace,
            "lastTouched":request.last_touched,
            "grit":request.grit,
            "body":request_body,
            "serializedA":request_serialized_a,
            "serializedB":request_serialized_b,
            "serializeStable":request_serialized_a==request_serialized_b,
            "reparseEqualsBody":reparsed==request_body,
            "finalValues":{
                "osc1PosWire":request_body["set"]["osc1.pos"].clone(),
                "osc1PosPhysical":draft.plain("osc1.pos"),
                "filter1CutoffWire":request_body["set"]["filter1.cutoff"].clone(),
                "filter1CutoffPhysical":draft.plain("filter1.cutoff"),
            },
            "editedStatus":{
                "compactText":edited_status.compact_text,
                "accessibilityText":edited_status.accessibility_text,
            },
        },
        "roundTrip":{
            "reconstructedAccepted":true,
            "reconstructedPatchEqualsRequestBody":reconstructed.patch()==&request_body,
            "reconstructedName":reconstructed.name(),
            "reconstructedStatus":{
                "compactText":reconstructed_status.compact_text,
                "accessibilityText":reconstructed_status.accessibility_text,
            },
            "mappingsEmptyAfterFactoryRoundTrip":factory.mappings.is_empty(),
            "presetFieldRoundTrip":request_body["preset"].clone(),
        },
        "boundaries":[
            "automation-like means canonical scalar state edits; no Studio/host automation lane, document command, undo or audio-thread publication was executed",
            "Gold Finch is not a Wobble/Bass macro preset, so canonical performance mappings are intentionally empty",
            "preset is display/selection metadata; playback patch remains self-contained and does not look up the label",
            "JSON object key order in serialized strings is serde_json implementation evidence for this revision, not a cross-version storage-format guarantee"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
