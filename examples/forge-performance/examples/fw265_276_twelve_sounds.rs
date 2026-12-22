use serde_json::Value;

fn fw265_276_twelve_sounds_evidence_is_consistent() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/song-sketch/");
    let evidence: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{root}fw265-276-evidence.json")).unwrap(),
    )
    .unwrap();
    let index: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{root}fw265-276-studio-role-index.json")).unwrap(),
    )
    .unwrap();

    assert_eq!(evidence["chain"]["invocations"], 24);
    assert_eq!(evidence["chain"]["exitZero"], 24);
    assert_eq!(evidence["chain"]["nonzero"], 0);
    assert_eq!(index["sounds"].as_array().unwrap().len(), 12);
    assert_eq!(index["registerResponsePairs"].as_array().unwrap().len(), 6);
    assert_eq!(evidence["soundRows"].as_array().unwrap().len(), 12);
    assert_eq!(evidence["projects"]["noteCounts"]["original"], 86);

    let renders = &evidence["renderEvidence"];
    assert_eq!(renders["original"]["sha256"], renders["originalrepeat"]["sha256"]);
    assert_ne!(renders["original"]["sha256"], renders["variation"]["sha256"]);
    assert_ne!(renders["original"]["sha256"], renders["chord"]["sha256"]);
    assert_ne!(renders["original"]["sha256"], renders["swung"]["sha256"]);
    assert_eq!(renders["original"]["frames"], 1497600);
    assert_eq!(renders["original"]["bytes"], 11980868);

    assert_eq!(evidence["identityVariation"]["allNotesUnchanged"], true);
    assert_eq!(
        evidence["db0bFeatureChecks"]["boundedChordInversion"]["passed"],
        true
    );
    assert_eq!(
        evidence["db0bFeatureChecks"]["boundedChordInversion"]["invertedKeys"],
        serde_json::json!([65, 60, 64])
    );
    assert_eq!(
        evidence["db0bFeatureChecks"]["swungGridQuantize"]["changedRows"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    for row in evidence["soundRows"].as_array().unwrap() {
        assert!(row["demoBarHeadroomMargin"].as_f64().unwrap() > 0.0);
        assert!(row["demoBarMetrics"]["left"]["peak"].is_number());
        assert!(row["demoBarMetrics"]["right"]["peak"].is_number());
        assert!(row["demoBarMetrics"]["mid"]["peak"].is_number());
        assert!(!row["expressiveMappings"].as_array().unwrap().is_empty());
    }
}

fn main() {
    fw265_276_twelve_sounds_evidence_is_consistent();
    println!("fw265_276 twelve-sound evidence ok");
}
