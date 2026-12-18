//! A fixed legacy snapshot has two write paths: DTO export and verified
//! replacement. They encode the same project but can order keys differently.
use super::common::{TempDir, TestCodec, dir_entries};
use super::{FROZEN, LIVE, k4, legacy, project_v1, tokens};
use rizz_persist::{
    FileFormat, SaveOptions, container, decode_any, encode, open_project, save_atomic,
};
use rizz_score_wire::Invalid;
use serde_json::{Value, json};
use std::fs;

// Captured independently from archived 800e9fbf20a73d8aadee2c6e47810e0ecf88c982
// using legacy.rs. The DTO encoder and save_atomic's Value encoder produce
// distinct bytes, even when the compact and pretty lengths happen to match.
fn check_previous(format: FileFormat, export: &[u8], saved: &[u8]) {
    let check = |bytes: &[u8], length: usize, digest: &str| {
        assert_eq!(bytes.len(), length);
        assert_eq!(blake3::hash(bytes).to_hex().as_str(), digest);
    };
    match format {
        FileFormat::Json => {
            check(
                export,
                5315,
                "d3f6353d6b52e756de2e1496778b01725ed43af13bf6b7f714cb39bf700cb2f0",
            );
            check(
                saved,
                5315,
                "56106da981610cccda2c36337d76c99e494dfd4c8a1744ada3c84b2779f77809",
            );
        }
        FileFormat::Rizz => {
            check(
                export,
                1131,
                "a3c1d08c9fd7c43d7413fc8ab542f78efe1300d1b032432df3c19a329e1cc4cd",
            );
            check(
                saved,
                1139,
                "6f3e3bfd33a1917b67546c593fedc6dd1ce7ad96670474b2755c4540a96933b3",
            );
            check(
                &container::decode(export).unwrap(),
                2812,
                "36e44ecfe2d7d3f848746f2082574374a78c48ef8705d5c13ab6b092336f46db",
            );
            check(
                &container::decode(saved).unwrap(),
                2812,
                "d33461f7d850d499427c1d133d96bebce27a34db3d70076a700833793588d1fb",
            );
        }
    }
}

#[test]
fn clearing_expression_round_trips_the_live_and_frozen_v1_snapshot() {
    let pretty = legacy::encode_snapshot(FileFormat::Json);
    let parsed: Value = serde_json::from_slice(&pretty).unwrap();
    let mut normalized = parsed.clone();
    for (i, key) in [LIVE, FROZEN].into_iter().enumerate() {
        let recipe = &mut normalized["project"]["tracks"][i]["clips"][0][key];
        let original = recipe.clone();
        let tone = if i == 0 {
            json!({"preset":"Nova","patch":{"cutoff":0}})
        } else {
            json!({"preset":"Nova","patch":{}})
        };
        // Stand-in for the two validated catalog cases in k4_catalog.rs.
        let resolve = |raw: &str| {
            let received: Value = serde_json::from_str(raw).map_err(|_| Invalid)?;
            (received == tone)
                .then_some(k4::Tone::Validated)
                .ok_or(Invalid)
        };
        recipe["version"] = json!(2);
        recipe["midi"]["version"] = json!(2);
        recipe["midi"]["notes"][0]["pressure"] = json!([{"tick":0,"value":0}]);
        assert_eq!(
            project_v1::unexpressed(&serde_json::to_vec(recipe).unwrap(), resolve),
            Ok(None)
        );
        recipe["midi"]["notes"][0]
            .as_object_mut()
            .unwrap()
            .remove("pressure");
        let projected = project_v1::unexpressed(&serde_json::to_vec(recipe).unwrap(), resolve)
            .unwrap()
            .unwrap();
        *recipe = serde_json::from_str(&projected).unwrap();
        assert_eq!(*recipe, original);
    }
    assert_eq!(normalized, parsed);
    let flat = normalized.to_string();
    assert!(tokens(&flat).unwrap().is_empty());
    let input = decode_any(flat.as_bytes(), &TestCodec).unwrap();
    let dir = TempDir::new("k4-v1-writers");
    for (name, format) in [
        ("song.rizz", FileFormat::Rizz),
        ("song.rizz.json", FileFormat::Json),
    ] {
        let target = dir.join(name);
        let exported = encode(&input.document, &input.extensions, &TestCodec, format).unwrap();
        assert_eq!(exported, legacy::encode_snapshot(format));
        save_atomic(
            &target,
            &input.document,
            &input.extensions,
            &TestCodec,
            &SaveOptions::default(),
        )
        .unwrap();
        let bytes = fs::read(&target).unwrap();
        check_previous(format, &exported, &bytes);
        let loaded = open_project(&target, &TestCodec).unwrap();
        assert_eq!(loaded.document, input.document);
        assert_eq!(loaded.extensions, input.extensions);
        save_atomic(
            &target,
            &loaded.document,
            &loaded.extensions,
            &TestCodec,
            &SaveOptions::default(),
        )
        .unwrap();
        assert_eq!(fs::read(target).unwrap(), bytes);
    }
    assert_eq!(dir_entries(dir.path()), ["song.rizz", "song.rizz.json"]);
}

#[cfg(all(feature = "fault-injection", debug_assertions))]
#[test]
fn verification_refusal_keeps_the_original_snapshot_in_both_formats() {
    use rizz_persist::{Fault, SaveErrorKind, SaveStep};
    for (name, format) in [
        ("song.rizz", FileFormat::Rizz),
        ("song.rizz.json", FileFormat::Json),
    ] {
        let dir = TempDir::new("k4-verify-refusal");
        let path = dir.join(name);
        let bytes = legacy::encode_snapshot(format);
        fs::write(&path, &bytes).unwrap();
        let loaded = open_project(&path, &TestCodec).unwrap();
        let mut meta = loaded.document.meta().clone();
        meta.title = "Refused publication".into();
        let edited = (*loaded.document).clone().with_meta(meta);
        let options = SaveOptions {
            fault: Some(Fault::FailAfter(SaveStep::Verify)),
            ..SaveOptions::default()
        };
        let error =
            save_atomic(&path, &edited, &loaded.extensions, &TestCodec, &options).unwrap_err();
        assert_eq!(error.step, SaveStep::Verify);
        assert_eq!(error.kind, SaveErrorKind::Injected);
        assert_eq!(error.cleanup_error, None);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(
            open_project(&path, &TestCodec).unwrap().document,
            loaded.document
        );
        assert_eq!(dir_entries(dir.path()), [name]);
    }
}
