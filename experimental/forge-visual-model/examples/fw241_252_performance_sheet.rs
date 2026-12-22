use serde_json::Value;

fn fw241_252_performance_sheet_evidence_is_consistent() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/song-sketch/");
    let evidence: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{root}fw241-252-evidence.json")).unwrap(),
    )
    .unwrap();
    let sheet: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{root}fw241-252-performance-ingestion-sheet.json")).unwrap(),
    )
    .unwrap();

    assert_eq!(evidence["chain"]["invocations"], 23);
    assert_eq!(evidence["chain"]["exitZero"], 23);
    assert_eq!(evidence["chain"]["nonzero"], 0);
    assert_eq!(sheet["rows"].as_array().unwrap().len(), 6);
    assert_eq!(
        evidence["gestureMatrix"]["measuredDeltas"].as_array().unwrap().len(),
        6
    );
    assert_eq!(evidence["gestureMatrix"]["inverseExactAllVoices"], true);
    assert_eq!(evidence["projects"]["noteCounts"]["original"], 134);
    assert_eq!(evidence["projects"]["noteCounts"]["modified"], 134);
    assert_eq!(evidence["projects"]["noteCounts"]["inverse"], 134);
    assert_eq!(evidence["projects"]["noteCounts"]["octave"], 138);

    let renders = &evidence["renderEvidence"];
    assert_eq!(renders["original"]["sha256"], renders["inverse"]["sha256"]);
    assert_eq!(renders["original"]["sha256"], renders["originalRepeat"]["sha256"]);
    assert_ne!(renders["original"]["sha256"], renders["modified"]["sha256"]);
    assert_ne!(renders["original"]["sha256"], renders["reduced"]["sha256"]);
    assert_ne!(renders["original"]["sha256"], renders["octave"]["sha256"]);
    assert_eq!(renders["original"]["frames"], 576000);
    assert_eq!(renders["original"]["bytes"], 4608068);

    assert_eq!(
        evidence["fallbacks"]["highVsReducedPolyphony"]["reducedDistinctFromOriginal"],
        true
    );
    assert_eq!(
        evidence["fallbacks"]["octaveAliasingByPitch"]["checkPassed"],
        true
    );
    assert_eq!(evidence["fallbacks"]["octaveAliasingByPitch"]["exactOctavePairs"], 4);
}

fn main() {
    fw241_252_performance_sheet_evidence_is_consistent();
    println!("fw241_252 performance-sheet evidence ok");
}
