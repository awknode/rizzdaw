use rizz_forge_visual_model::HOSTED_SCALAR_IDENTITIES;
use serde_json::json;

fn main() -> Result<(), String> {
    let fixture_path = "fixtures/fw87-forge-vst3-inventory.json";
    let text = std::fs::read_to_string(fixture_path).map_err(|e| e.to_string())?;
    let inventory: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let rows = inventory["inventory"]
        .as_array()
        .ok_or("missing inventory")?;
    let expected_ids = [
        0x4647_0001u32,
        0x4647_0002,
        0x4647_0003,
        0x4647_0004,
        0x4647_0005,
        0x4647_0006,
        0x4647_0007,
        0x4647_0101,
        0x4647_0102,
        0x4647_0103,
        0x4647_0104,
        0x4647_0105,
        0x4647_0106,
        0x4647_0107,
    ];
    let scalar_rows = rows
        .iter()
        .take(7)
        .map(|row| {
            let key = row["title"].as_str().ok_or("missing scalar title")?;
            let mirror = HOSTED_SCALAR_IDENTITIES
                .iter()
                .find(|identity| identity.key == key)
                .ok_or_else(|| format!("unmirrored scalar {key}"))?;
            Ok::<_, String>(json!({
                "key":key,
                "actualParamIdHex":row["paramIdHex"],
                "mirrorParamIdHex":format!("0x{:08x}",mirror.vst3_param_id),
                "frozenIdentityMatches":row["paramId"].as_u64()==Some(u64::from(mirror.vst3_param_id)),
                "sameLabelAsCanonicalDescriptor":rizz_dsp::forge::params::V1::get(key).is_some(),
                "canonicalDescriptorUnit":rizz_dsp::forge::params::V1::get(key).map(|d|d.unit),
                "actualUnits":row["units"],
                "automatable":row["automatable"],
                "semanticIndex":row["semanticIndex"],
                "canonicalRotaryHostIndex":mirror.rotary_host_index,
            }))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let ids = rows
        .iter()
        .map(|row| row["paramId"].as_u64().unwrap_or_default() as u32)
        .collect::<Vec<_>>();
    let titles = rows
        .iter()
        .map(|row| row["title"].as_str().unwrap_or_default())
        .collect::<Vec<_>>();
    let duplicate_titles = titles
        .iter()
        .enumerate()
        .filter(|(index, title)| titles[..*index].contains(title))
        .map(|(_, title)| *title)
        .collect::<Vec<_>>();
    let id_exact = ids == expected_ids;
    let automatable_indices = rows
        .iter()
        .filter(|row| row["automatable"].as_bool() == Some(true))
        .map(|row| row["semanticIndex"].as_u64().unwrap_or_default())
        .collect::<Vec<_>>();
    let frozen_automation_exact = automatable_indices == [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]
        && rows[10]["stepCount"].as_u64() == Some(1)
        && rows[11]["stepCount"].as_u64() == Some(1)
        && rows[12]["stepCount"].as_u64() == Some(1)
        && rows[13]["stepCount"].as_str() == Some("program_steps()")
        && rows[13]["flags"].as_str() == Some("kIsList|kIsProgramChange");
    let assigned: Vec<u32> = inventory["midiMappingAssignments"]
        .as_array()
        .ok_or("missing assignments")?
        .iter()
        .filter_map(|assignment| {
            let constant = assignment["param"].as_str()?;
            rows.iter()
                .find(|row| row["constant"].as_str() == Some(constant))?["paramId"]
                .as_u64()
                .map(|id| id as u32)
        })
        .collect();
    let unavailable_rows = rows
        .iter()
        .filter(|row| {
            let id = row["paramId"].as_u64().unwrap_or_default() as u32;
            !assigned.contains(&id)
        })
        .map(|row| {
            json!({
                "semanticIndex":row["semanticIndex"],
                "title":row["title"],
                "paramIdHex":row["paramIdHex"],
                "unavailableMapping":"no IMidiMapping assignment in actual #6 inventory",
                "automationExposure":row["flags"],
            })
        })
        .collect::<Vec<_>>();
    let canonical_unavailable_keys = ["env1.attack", "matrix.1.depth", "lfo1.rate", "polyphony"]
        .iter()
        .map(|key| {
            json!({
                "key":key,
                "canonicalDescriptorPresent":rizz_dsp::forge::params::V1::get(key).is_some(),
                "vst3AutomationIdentity":"unavailable: no actual #6 ParamID",
                "reason":"actual inventory exposes only seven scalars plus seven performance/program controls"
            })
        })
        .collect::<Vec<_>>();
    let mut changed = rows[0].clone();
    changed["paramId"] = json!(0x4647_0008u32);
    let same_label_changed_param_id_detected = changed["title"] == rows[0]["title"]
        && changed["paramId"] != rows[0]["paramId"]
        && scalar_rows[0]["frozenIdentityMatches"] == true;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw87-88-vst3-automation-identity",
            "schema":1,
            "actualInventory":{
                "pin":inventory["pin"],
                "sourceFiles":inventory["sourceFiles"],
                "rowCount":rows.len(),
                "idsExactlyFrozen":id_exact,
                "titlesUnique":duplicate_titles.is_empty(),
                "duplicateTitles":duplicate_titles,
                "scalarRows":scalar_rows,
            },
            "sameLabelChangedParamIdCheck":{
                "checkedLabel":rows[0]["title"],
                "frozenParamIdHex":rows[0]["paramIdHex"],
                "mutatedParamIdHex":"0x46470008",
                "changedIdDetectedAgainstFrozenInventory":same_label_changed_param_id_detected,
                "meaning":"same label plus any different numeric ID is drift; the actual inventory identity is the frozen numeric ID, not the label alone"
            },
            "frozenAutomationIdentity":{
                "automatableSemanticIndices":automatable_indices,
                "continuousAutomatable":"indices0–9: seven scalars plus wheel/pressure/bend",
                "steppedNonAutomatable":"indices10–12 sustain/all-notes-off/panic have stepCount1 and no kCanAutomate",
                "program":"index13 is kIsList|kIsProgramChange and not kCanAutomate",
                "exact":frozen_automation_exact,
                "remapPolicy":inventory["remapPolicy"],
            },
            "unavailableMappings":{
                "inventoryRowsWithoutMidiAssignment":unavailable_rows,
                "canonicalForgeKeysWithoutVst3ParamId":canonical_unavailable_keys,
            },
            "coordinationBoundary":{
                "pr6Pin":"58928671b545c8c96e45cdf6520fa29d80f4881e",
                "pr8Pin":"bbb079b3c9d9d23f53988a9770041bfadaa1685e",
                "consumption":"read-only comparison of #6 actual inventory; #8 is not consumed or merged in this lane and the visual pin is not its descendant",
                "noAdapterMutation":true
            },
            "boundaries":[
                "inventory evidence is read-only extraction plus canonical comparison; no VST3 binary or commercial host executed here",
                "same-label mutation row is a negative comparison model only; it does not change the plugin",
                "unavailable means absent from actual #6 ParamID/IMidiMapping inventory, not a promise that a host cannot automate exposed continuous rows"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
