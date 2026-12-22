//! Recent-project memory: persisted in layout.json, deduplicated, pin-aware.
//!
//! Conventions researched across six major DAWs: recents are name-plus-path
//! lists of roughly ten entries (FL shows 10 with 50 under "More"; Ableton and
//! Logic ~10; Bitwig adds modification time and path on selection). No major
//! DAW offers pinning — the owner spec requires it, so pinned entries form a
//! stable section above the recency-ordered remainder. Recovery artifacts,
//! backups, internal staging and temp paths must never enter the list.

use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

pub const MAX_RECENTS: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentEntry {
    pub path: PathBuf,
    /// Compact UTC of the last open or save in this application.
    pub last_used_utc: String,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recents {
    pub entries: Vec<RecentEntry>,
}

/// Paths that must never appear in user-facing history: recovery checkpoints,
/// timestamped backup siblings, save-staging artifacts and autosave copies.
/// They are valid `.rizz` files, but opening one is a recovery action, not a
/// project the musician chose to work on.
pub fn is_internal_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return true;
    };
    if name.starts_with("Rune Backup ") || name.starts_with("Rune Copy ") {
        return true;
    }
    if name.starts_with(".rune") || name.starts_with("autosave-") {
        return true;
    }
    // Recovery checkpoints carry a `.rune_<id>` infix before the extension.
    if name.contains(".rune_") {
        return true;
    }
    // Anything inside a temp directory is a test fixture or a transient copy.
    let temp = std::env::temp_dir();
    if path.starts_with(&temp) {
        return true;
    }
    path.components().any(|c| match c {
        Component::Normal(part) => {
            let part = part.to_string_lossy();
            part.starts_with("rune-save-adopt-") || part.starts_with("rune-studio-")
        }
        _ => false,
    })
}

pub fn is_project_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_lowercase();
    lower.ends_with(".rizz") || lower.ends_with(".rizz.json")
}

/// Keep the user's spelling, but fold case and separators for Windows lookup.
#[cfg(windows)]
fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase().replace('/', "\\")
}

// A backslash is a valid filename byte on Unix. Collapsing it into a
// separator can silently remove a different project's recovery scan input.
#[cfg(not(windows))]
fn key(path: &Path) -> &Path {
    path
}

fn now_stamp() -> String {
    rizz_persist::autosave::format_utc_compact(std::time::SystemTime::now())
}

impl Recents {
    /// Record an open or save. Pinned entries keep their pin; the entry moves
    /// to the front of its section. Unpinned entries beyond the cap drop off.
    pub fn record(&mut self, path: &Path) {
        self.record_open(path, None);
    }

    pub fn relocate(&mut self, missing: &Path, chosen: &Path) {
        self.record_open(chosen, Some(missing));
    }

    fn record_open(&mut self, path: &Path, missing: Option<&Path>) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        // A non-UTF-8 parent also makes PathBuf fail JSON serialization.
        // Don't lose the entire layout (including other recovery sources).
        if path.to_str().is_none() || is_internal_path(&path) || !is_project_file(&path) {
            return;
        }
        let k = key(&path);
        let stale = missing.map(key);
        let mut pinned = false;
        self.entries.retain(|e| {
            let existing = key(&e.path);
            let replace = existing == k || Some(&existing) == stale.as_ref();
            pinned |= replace && e.pinned;
            !replace
        });
        let entry = RecentEntry {
            path,
            last_used_utc: now_stamp(),
            pinned,
        };
        // Pinned entries form the leading section in pin order, then unpinned
        // by recency. Insert at the head of the matching section.
        let section_start = if pinned {
            0
        } else {
            self.entries.iter().filter(|e| e.pinned).count()
        };
        self.entries.insert(section_start, entry);
        // Evict only unpinned entries beyond the cap; pins are never evicted.
        let mut unpinned_seen = 0;
        self.entries.retain(|e| {
            if e.pinned {
                return true;
            }
            unpinned_seen += 1;
            unpinned_seen <= MAX_RECENTS
        });
    }

    pub fn remove(&mut self, path: &Path) {
        let k = key(path);
        self.entries.retain(|e| key(&e.path) != k);
    }

    /// Clear history. Pinned entries survive — clearing is about forgetting
    /// the recency list, not about unfavoriting what the user chose to keep.
    pub fn clear(&mut self) {
        self.entries.retain(|e| e.pinned);
    }

    pub fn set_pinned(&mut self, path: &Path, pinned: bool) {
        let k = key(path);
        if let Some(entry) = self.entries.iter_mut().find(|e| key(&e.path) == k) {
            entry.pinned = pinned;
        }
        self.resort();
    }

    fn resort(&mut self) {
        let pins: Vec<RecentEntry> = self.entries.iter().filter(|e| e.pinned).cloned().collect();
        let rest: Vec<RecentEntry> = self.entries.iter().filter(|e| !e.pinned).cloned().collect();
        self.entries = pins.into_iter().chain(rest).collect();
    }

    /// The most recent entry that currently exists on disk — the "reopen last
    /// project" startup target. `None` when nothing is usable.
    pub fn last_existing(&self) -> Option<&RecentEntry> {
        // Pinning changes display order, not the last project used. Rank
        // before probing the filesystem so an older offline share needn't
        // be touched. Preserve list order for ties and legacy timestamps.
        let mut candidates: Vec<_> = self.entries.iter().collect();
        candidates.sort_by_cached_key(|e| {
            std::cmp::Reverse(rizz_persist::autosave::parse_utc_compact(&e.last_used_utc))
        });
        candidates.into_iter().find(|e| e.path.is_file())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str) -> PathBuf {
        let root = if cfg!(windows) { "C:/Songs" } else { "/Songs" };
        Path::new(root).join(format!("{name}.rizz"))
    }

    #[test]
    fn relocation_preserves_pin_and_rejects_transient_replacements() {
        let mut r = Recents::default();
        let old = p("Missing");
        let new = p("Found");
        r.record(&old);
        r.set_pinned(&old, true);
        r.record(&new);
        r.relocate(&old, &std::env::temp_dir().join("transient.rizz"));
        assert_eq!(r.entries[0].path, old);
        r.relocate(&old, &new);
        assert_eq!(r.entries.len(), 1);
        assert_eq!(r.entries[0].path, new);
        assert!(r.entries[0].pinned);
    }

    #[test]
    fn records_and_deduplicates() {
        let mut r = Recents::default();
        r.record(&p("Alpha"));
        r.record(&p("Beta"));
        r.record(&p("Alpha"));
        assert_eq!(r.entries.len(), 2);
        assert!(r.entries[0].path.ends_with("Alpha.rizz"));
    }

    #[test]
    fn rejects_internal_paths() {
        let mut r = Recents::default();
        for bad in [
            p("Rune Backup 2026"),
            p("Song.rizz.rune_ab12_34_cd"),
            p(".rune-save-x"),
            p("autosave-1"),
            p("notes").with_extension("txt"),
        ] {
            r.record(&bad);
        }
        assert!(r.entries.is_empty(), "{:?}", r.entries);
    }

    #[test]
    fn pinned_survives_eviction_and_clear() {
        let mut r = Recents::default();
        let fav = p("Favorite");
        r.record(&fav);
        r.set_pinned(&fav, true);
        for i in 0..20 {
            r.record(&p(&format!("Song{i}")));
        }
        assert!(r.entries.iter().any(|e| e.pinned && e.path == fav));
        assert!(r.entries.len() <= MAX_RECENTS + 1);
        let pinned_count = r.entries.iter().filter(|e| e.pinned).count();
        r.clear();
        assert_eq!(r.entries.len(), pinned_count);
    }

    #[test]
    fn pinned_section_precedes_unpinned() {
        let mut r = Recents::default();
        r.record(&p("Plain"));
        let fav = p("Star");
        r.record(&fav);
        r.set_pinned(&fav, true);
        assert!(r.entries[0].pinned);
        assert!(!r.entries[1].pinned);
    }

    #[cfg(windows)]
    #[test]
    fn case_variant_paths_deduplicate() {
        let mut r = Recents::default();
        r.record(Path::new("C:\\Songs\\Mix.rizz"));
        r.record(Path::new("c:\\songs\\mix.rizz"));
        assert_eq!(r.entries.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn literal_backslash_does_not_replace_or_unpin_another_recovery_source() {
        let nested = p("Album/Mix");
        let literal = p(r"Album\Mix");
        let mut r = Recents::default();
        r.record(&nested);
        r.set_pinned(&nested, true);
        r.record(&literal);
        assert_eq!(r.entries.len(), 2);
        assert_eq!(r.entries[0].path, nested);
        assert!(!r.entries[1].pinned);
        r.remove(&literal);
        assert_eq!(r.entries.len(), 1);
        assert_eq!(r.entries[0].path, nested);
        assert!(r.entries[0].pinned);
    }

    #[cfg(unix)]
    #[test]
    fn unrepresentable_parent_cannot_break_history_or_consume_a_pin() {
        use std::os::unix::ffi::OsStrExt;
        let mut r = Recents::default();
        let old = p("Missing");
        r.record(&old);
        r.set_pinned(&old, true);
        let before = r.entries.clone();
        let path = Path::new(std::ffi::OsStr::from_bytes(b"/Songs/\xff/Mix.rizz"));
        r.relocate(&old, path);
        assert_eq!(r.entries, before);
    }

    #[test]
    fn reopen_last_prefers_recent_work_over_pin_order_and_skips_missing_files()
    -> std::io::Result<()> {
        let dir =
            std::env::temp_dir().join(format!("recent-order-{}", rizz_core::ProjectId::new()));
        std::fs::create_dir(&dir)?;
        let old = dir.join("Pin.rizz");
        let latest = dir.join("Latest.rizz");
        std::fs::File::create_new(&old)?;
        std::fs::File::create_new(&latest)?;
        // Simulate a persisted list: scratch paths would be filtered on record.
        let entry = |path: PathBuf, stamp: &str, pinned| RecentEntry {
            path,
            last_used_utc: stamp.into(),
            pinned,
        };
        let r = Recents {
            entries: vec![
                entry(old.clone(), "20260819T220000000Z", true),
                entry(dir.join("Moved.rizz"), "20260820T030100000Z", false),
                entry(latest.clone(), "20260820T030000000Z", false),
            ],
        };
        assert_eq!(r.last_existing().unwrap().path, latest);
        assert_eq!(r.entries[0].path, old);
        std::fs::remove_file(latest)?;
        assert_eq!(r.last_existing().unwrap().path, old);
        std::fs::remove_file(old)?;
        std::fs::remove_dir(dir)
    }

    #[test]
    fn remove_forgets() {
        let mut r = Recents::default();
        r.record(&p("Gone"));
        r.record(&p("Kept"));
        r.remove(&p("Gone"));
        assert_eq!(r.entries.len(), 1);
        assert!(r.entries[0].path.ends_with("Kept.rizz"));
    }
}
