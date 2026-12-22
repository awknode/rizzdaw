use rizz_core::{Document, NativeInstrumentSlot, Track};
use rizz_engine::forge_patch::RecipeBanks;
use rizz_persist::{Extensions, ParamCodec, SaveOptions, open_project, save_atomic};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

struct AnyValidForge;
impl ParamCodec for AnyValidForge {
    fn accepts_forge(&self, _doc: &Document, _track: &Track, slot: &NativeInstrumentSlot) -> bool {
        RecipeBanks::default().bind(&slot.patch_json).is_ok()
    }
    fn choices(&self, _device_type: &str, _key: &str) -> Option<&'static [&'static str]> {
        None
    }
}

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let source = args
        .next()
        .ok_or("usage: <source.rizz> <new-output.rizz>")?;
    let output = args
        .next()
        .ok_or("usage: <source.rizz> <new-output.rizz>")?;
    if output.exists() {
        return Err("choose an unused output path".into());
    }
    let loaded = open_project(&source, &AnyValidForge).map_err(|e| format!("open: {e:?}"))?;
    let names = [
        ("Bass", "Velvet Anchor Bass"),
        ("Chords", "Slow Horizon Pad"),
        ("Lead", "Glass Velocity Keys"),
    ];
    let mut tracks = Vec::new();
    for track in loaded.document.tracks() {
        let Some((_, provenance)) = names.iter().find(|(name, _)| *name == track.name()) else {
            tracks.push(track.clone());
            continue;
        };
        let slot = track.native_instrument().ok_or("missing Forge slot")?;
        let mut patch: serde_json::Value =
            serde_json::from_str(&slot.patch_json).map_err(|e| format!("patch: {e}"))?;
        patch["preset"] = json!(provenance);
        let mut edited = slot.clone();
        edited.patch_json = patch.to_string();
        tracks.push(Arc::new(
            track.as_ref().clone().with_native_instrument(Some(edited)),
        ));
    }
    let document = loaded.document.as_ref().clone().with_tracks(tracks);
    let saved = save_atomic(
        &output,
        &document,
        &Extensions::default(),
        &AnyValidForge,
        &SaveOptions::default(),
    )
    .map_err(|e| format!("save: {e:?}"))?;
    let reopened = open_project(&output, &AnyValidForge).map_err(|e| format!("reopen: {e:?}"))?;
    let labels: Vec<_> = reopened
        .document
        .tracks()
        .iter()
        .map(|track| {
            let slot = track.native_instrument().ok_or("missing reopened slot")?;
            let patch: serde_json::Value =
                serde_json::from_str(&slot.patch_json).map_err(|e| format!("reopened: {e}"))?;
            Ok(json!({"track":track.name(),"preset":patch["preset"]}))
        })
        .collect::<Result<_, String>>()?;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw97-seed-embedded-provenance",
            "schema":1,
            "source":source,
            "output":output,
            "projectBytes":saved.bytes,
            "labels":labels,
            "nativeOnlyReason":"CLI forge edits preserve embedded labels, but the recipe schema intentionally offers no action that writes an arbitrary unknown preset/provenance label"
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
