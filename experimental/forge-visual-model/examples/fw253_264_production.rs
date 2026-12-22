use serde_json::Value;

fn fw253_264_production_evidence_is_consistent() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/song-sketch/");
    let evidence: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{root}fw253-264-evidence.json")).unwrap(),
    )
    .unwrap();
    let phrase: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{root}fw253-264-phrase-map.json")).unwrap(),
    )
    .unwrap();

    assert_eq!(evidence["chain"]["invocations"], 52);
    assert_eq!(evidence["chain"]["exitZero"], 52);
    assert_eq!(evidence["chain"]["nonzero"], 0);
    assert_eq!(phrase["tempoBpm"], 108);
    assert_eq!(phrase["key"], "D natural minor");
    assert_eq!(phrase["sections"].as_array().unwrap().len(), 5);
    assert_eq!(phrase["hostUnitSuggestions"].as_array().unwrap().len(), 6);

    assert_eq!(evidence["projects"]["noteCounts"]["dry"], 473);
    assert_eq!(evidence["projects"]["noteCounts"]["final"], 473);
    assert_eq!(evidence["projects"]["noteCounts"]["sparse"], 102);
    assert_eq!(evidence["projects"]["inverseProjectEqualsTransitioned"], true);
    assert_eq!(evidence["projects"]["inverseNoteRowsEqualDry"], true);
    assert_eq!(
        evidence["production"]["variationMeasurements"].as_array().unwrap().len(),
        2
    );

    let renders = &evidence["renderEvidence"];
    assert_eq!(renders["final"]["sha256"], renders["finalrepeat"]["sha256"]);
    assert_ne!(renders["dry"]["sha256"], renders["final"]["sha256"]);
    for key in ["sparse", "alt", "octave", "lowpoly"] {
        assert_ne!(renders[key]["sha256"], renders["final"]["sha256"]);
        assert_eq!(renders[key]["frames"], 2240000);
        assert_eq!(renders[key]["bytes"], 17920068);
    }
    for section in ["intro", "phraseA", "phraseB", "turnaround", "releaseEnding"] {
        let row = &renders["final"]["sectionMetrics"][section];
        assert!(row["left"]["peak"].is_number());
        assert!(row["right"]["peak"].is_number());
        assert!(row["mid"]["peak"].is_number());
    }

    assert_eq!(
        evidence["fallbacks"]["octaveDownStudy"]["exactLeadKeyDeltas"],
        serde_json::json!([-12])
    );
    assert_eq!(evidence["fallbacks"]["octaveDownStudy"]["allRowsMatched"], true);
    assert_eq!(
        evidence["fallbacks"]["alternateMeterWithin4over4"]["alternateRepresentativeKey36or50Offsets"],
        serde_json::json!([0, 1440, 2880])
    );
}

fn main() {
    fw253_264_production_evidence_is_consistent();
    println!("fw253_264 production evidence ok");
}
