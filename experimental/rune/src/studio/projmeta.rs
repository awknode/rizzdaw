//! Cheap project-metadata peeking for project cards and recent lists.
//!
//! Reads and decodes the document — no media decode, no engine, no audio
//! thread — so a welcome screen can show genuine facts (Bitwig shows
//! modification time and path on selection; nobody shows thumbnails).
//! Peeking a typical project costs milliseconds; callers still spread the
//! work across frames rather than decoding a dozen projects in one frame.

use std::path::Path;

pub struct Peek {
    pub title: String,
    pub tempo_bpm: f64,
    pub track_count: usize,
    /// Arrangement length in bars of 4/4 at the project grid, rounded up.
    pub length_bars: u32,
    pub modified_utc: String,
    pub app_version: String,
    /// The interchange format opens read-convert; native is the save-ready form.
    pub interchange: bool,
}

/// Decode just the document. `NoCodec` treats every parameter as numeric —
/// fine for facts like tempo and track count, which never depend on choice
/// tokens. Returns `None` for anything that is not a readable project.
pub fn peek(path: &Path) -> Option<Peek> {
    let bytes = std::fs::read(path).ok()?;
    let codec = rizz_persist::mapping::NoCodec;
    let loaded = rizz_persist::project::decode_any(&bytes, &codec).ok()?;
    let doc = &loaded.document;
    let meta = doc.meta();
    let ticks = doc
        .tracks()
        .iter()
        .flat_map(|t| t.clips())
        .map(|c| c.end().get())
        .max()
        .unwrap_or(0);
    let bar_ticks = rizz_core::PPQ as i64 * 4;
    let bar = bar_ticks.max(1);
    let length_bars = ((ticks + bar - 1) / bar) as u32;
    let interchange = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.to_lowercase().ends_with(".rizz.json"));
    Some(Peek {
        title: meta.title.clone(),
        tempo_bpm: doc.tempo().get(),
        track_count: doc.tracks().len(),
        length_bars,
        modified_utc: meta.modified_utc.clone(),
        app_version: meta.app_version.clone(),
        interchange,
    })
}

/// Filesystem modification time formatted for display, when available.
/// Preference is the document's own modified stamp; this is the fallback for
/// files whose embedded stamp is empty (very old or foreign projects).
pub fn display_modified(path: &Path, embedded: &str) -> String {
    if !embedded.is_empty() {
        return embedded.chars().take(10).collect();
    }
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map(|t| {
            let stamp = rizz_persist::autosave::format_utc_compact(t);
            format!("{}-{}-{}", &stamp[..4], &stamp[4..6], &stamp[6..8])
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peeks_night_market() {
        let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let demo = manifest.join("../../examples/night-market/Night Market.rizz.json");
        let peek = peek(&demo).expect("night market must peek");
        assert!(peek.tempo_bpm >= 20.0 && peek.tempo_bpm <= 999.0);
        assert!(peek.track_count >= 8, "{}", peek.track_count);
        assert!(peek.length_bars > 0);
        assert!(peek.interchange);
    }

    #[test]
    fn rejects_non_projects() {
        let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let not_a_project = manifest.join("Cargo.toml");
        assert!(peek(&not_a_project).is_none());
    }
}
