use serde_json::Value;

fn fw277_288_arrangement_workflow_evidence_is_consistent() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/song-sketch/");
    let evidence: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{root}fw277-288-evidence.json")).unwrap(),
    )
    .unwrap();

    assert_eq!(evidence["chain"]["invocations"], 29);
    assert_eq!(evidence["chain"]["successful"], 26);
    assert_eq!(evidence["chain"]["intentionalNonzero"], 3);
    assert_eq!(evidence["chain"]["unexpectedNonzero"], 0);
    assert_eq!(evidence["cells"]["writtenCellNotes"], 235);
    assert_eq!(evidence["editableDuplicate"]["allIndependentMedia"], true);
    assert_eq!(evidence["editableDuplicate"]["allCopiesInitiallyEqual"], true);
    assert_eq!(evidence["editableDuplicate"]["allSourcesUnchangedAfterVariation"], true);
    assert_eq!(
        evidence["editableDuplicate"]["rows"].as_array().unwrap().len(),
        6
    );

    let renders = &evidence["renderEvidence"];
    assert_eq!(renders["primary"]["sha256"], renders["primaryrepeat"]["sha256"]);
    assert_ne!(renders["duplicate"]["sha256"], renders["primary"]["sha256"]);
    assert_ne!(renders["primary"]["sha256"], renders["alternate"]["sha256"]);
    assert_eq!(renders["primary"]["frames"], 1813333);
    assert!(renders["primary"]["headroomMargin"].as_f64().unwrap() > 0.9);
    assert!(renders["alternate"]["headroomMargin"].as_f64().unwrap() > 0.9);

    let blockers = evidence["blockerCases"].as_array().unwrap();
    assert_eq!(blockers.len(), 3);
    assert!(blockers.iter().all(|row| row["exit"] == 64));
    assert_eq!(
        evidence["arrangementWorkflow"]["patternVariationChangedRowsByTrack"]["Copper Chorus Poly Keys"],
        3
    );
    assert_eq!(
        evidence["arrangementWorkflow"]["alternateChangedRowsByTrack"]["Meridian Bright Lead"],
        12
    );
}

fn main() {
    fw277_288_arrangement_workflow_evidence_is_consistent();
    println!("fw277_288 arrangement-workflow evidence ok");
}
