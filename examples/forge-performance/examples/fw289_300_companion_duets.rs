use serde_json::Value;

fn fw289_300_companion_duets_evidence_is_consistent() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/song-sketch/");
    let evidence: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{root}fw289-300-evidence.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(evidence["chain"]["invocations"], 52);
    assert_eq!(evidence["chain"]["exitZero"], 52);
    assert_eq!(evidence["chain"]["unexpectedNonzero"], 0);
    assert_eq!(evidence["pairRows"].as_array().unwrap().len(), 6);
    assert!(evidence["pairRows"].as_array().unwrap().iter().all(|row| row["savedReopenedMatchesIndex"] == true));
    for key in ["low-end", "pluck-articulated", "pad-keys", "leads", "gate-transition", "performance", "single-hand", "sparse", "softer", "simplified-gate"] {
        let render = &evidence["renderEvidence"][key];
        assert_eq!(render["nonzero"], true, "{key}");
        assert_eq!(render["unclipped"], true, "{key}");
        assert!(render["headroomMargin"].as_f64().unwrap() > 0.9, "{key}");
    }
    assert_eq!(evidence["fallbacks"].as_array().unwrap().len(), 4);
    assert!(evidence["fallbacks"].as_array().unwrap().iter().all(|row| row["renderDistinct"] == true));
}

fn main() {
    fw289_300_companion_duets_evidence_is_consistent();
    println!("fw289_300 companion-duet evidence ok");
}
