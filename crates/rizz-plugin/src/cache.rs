//! Plugin scan cache (R-PLUG-01).
//!
//! Stored as JSON, by default at `%LOCALAPPDATA%\RizzDAW\plugins\clap-cache.json`.
//! Each entry is keyed by the plugin file's path, size, and modification time
//! ([`FileKey`]). An unchanged file is not probed again. A file that failed
//! (crash, timeout, or error) keeps its reason and is skipped on later scans
//! until the user asks to retry it ([`ScanCache::mark_retry`]) or the file
//! changes on disk.
//!
//! Example document:
//!
//! ```json
//! { "format_version": 1,
//!   "entries": [
//!     { "path": "C:\\...\\Gain.clap", "size": 123456, "mtime_ns": 1765432100000000000,
//!       "status": { "kind": "ok", "plugins": [ { "format": "clap", "id": "...", ... } ] } },
//!     { "path": "C:\\...\\Bad.clap", "size": 999, "mtime_ns": 1765432100000000000,
//!       "status": { "kind": "failed", "reason": "crashed (exit code 0x00000003)", "retry": false } } ] }
//! ```

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::paths::{has_extension, same_path};
use rizz_core::plugin_api::{PluginDescriptor, PluginFormatId};

/// Both formats use the legacy `Clap` carrier. Bind the reserved namespace
/// and feature to the probed module, never to a path supplied by the plugin.
pub(crate) fn descriptor_matches(path: &Path, d: &PluginDescriptor) -> bool {
    if d.format != PluginFormatId::Clap || d.path != path {
        return false;
    }
    if has_extension(path, "clap") {
        return !d
            .id
            .get(..5)
            .is_some_and(|s| s.eq_ignore_ascii_case("vst3:"))
            && !d.features.iter().any(|f| f.eq_ignore_ascii_case("vst3"));
    }
    crate::vst3::binary_path(path)
        && d.features.iter().any(|f| f == "vst3")
        && d.id.strip_prefix("vst3:").is_some_and(|uid| {
            uid.len() == 32
                && uid
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

/// Current cache format version. Version 2 (CR-006): VST3 bus probing was
/// restricted to exactly stereo-in/stereo-out before this version, so older
/// successful VST3 entries under-report usable layouts and are rescanned.
pub const CACHE_FORMAT_VERSION: u32 = 2;

/// File name of the CLAP cache inside the cache folder.
pub const CLAP_CACHE_FILE_NAME: &str = "clap-cache.json";

/// Cache errors.
#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    /// Reading or writing failed.
    #[error("plugin cache I/O error at {path}: {source}")]
    Io {
        /// File involved.
        path: PathBuf,
        /// Underlying error.
        source: std::io::Error,
    },
    /// The file is not a valid cache document.
    #[error("plugin cache {path} is corrupt: {message}")]
    Corrupt {
        /// File involved.
        path: PathBuf,
        /// Parser message.
        message: String,
    },
    /// Written by a newer RizzDAW.
    #[error("plugin cache {path} has unsupported format version {version}")]
    UnsupportedVersion {
        /// File involved.
        path: PathBuf,
        /// Version found.
        version: u32,
    },
}

/// Identity of a plugin file on disk: path + size + modification time.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileKey {
    /// File path as found by the scanner.
    pub path: PathBuf,
    /// Size in bytes.
    pub size: u64,
    /// Modification time, nanoseconds since the Unix epoch (0 if unknown).
    pub mtime_ns: u64,
}

impl FileKey {
    /// Reads size and modification time of `path`.
    ///
    /// # Errors
    /// The file's metadata could not be read.
    pub fn from_file(path: &Path) -> std::io::Result<Self> {
        let meta = std::fs::metadata(path)?;
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
        Ok(Self {
            path: path.to_path_buf(),
            size: meta.len(),
            mtime_ns,
        })
    }

    fn same_path(&self, path: &Path) -> bool {
        same_path(&self.path, path)
    }
}

/// Outcome stored for one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EntryStatus {
    /// Probed successfully; may contain zero or more plugins.
    Ok {
        /// The plugins found in the file.
        plugins: Vec<PluginDescriptor>,
    },
    /// Probing crashed, timed out, or failed.
    Failed {
        /// Human-readable reason, shown in the plugin browser.
        reason: String,
        /// The user clicked "Retry": probe again on the next scan.
        retry: bool,
    },
}

/// One cached file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheEntry {
    /// File identity.
    #[serde(flatten)]
    pub key: FileKey,
    /// Result.
    pub status: EntryStatus,
}

impl CacheEntry {
    fn validate(&mut self) {
        if let EntryStatus::Ok { plugins } = &self.status
            && !plugins
                .iter()
                .all(|d| descriptor_matches(&self.key.path, d))
        {
            self.status = EntryStatus::Failed {
                reason: "Descriptor path, format or reserved VST3 identity does not match module"
                    .into(),
                retry: false,
            };
        }
    }

    /// A successful scan of this exact absolute binary with no redirects,
    /// cross-format descriptors or changes since scanning. Performs file I/O.
    #[must_use]
    pub fn is_current(&self) -> bool {
        let path = &self.key.path;
        matches!(&self.status, EntryStatus::Ok { plugins } if !plugins.is_empty()
            && plugins.iter().all(|d| descriptor_matches(path, d)))
            && path.is_absolute()
            && path.is_file()
            && FileKey::from_file(path).is_ok_and(|current| current == self.key)
    }

    /// Whether this entry is a failure.
    #[must_use]
    pub fn is_failed(&self) -> bool {
        matches!(self.status, EntryStatus::Failed { .. })
    }
}

/// The scan cache document (R-PLUG-01).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanCache {
    /// [`CACHE_FORMAT_VERSION`].
    pub format_version: u32,
    /// One entry per plugin file.
    pub entries: Vec<CacheEntry>,
}

impl Default for ScanCache {
    fn default() -> Self {
        Self {
            format_version: CACHE_FORMAT_VERSION,
            entries: Vec::new(),
        }
    }
}

impl ScanCache {
    /// Resolve a unique instrument solely from successful local scanner results.
    /// Recheck both the descriptor's provenance and the file fingerprint before
    /// each load. A project supplies an ID only, never a filesystem path.
    ///
    /// # Errors
    /// Missing, ambiguous, redirected or changed binaries need a fresh scan.
    pub fn trusted_instrument(&self, id: &str) -> Result<&FileKey, String> {
        let mut matches = self.entries.iter().flat_map(|entry| {
            let descriptors = match &entry.status {
                EntryStatus::Ok { plugins } => plugins.as_slice(),
                _ => &[],
            };
            descriptors
                .iter()
                .filter(move |d| d.id == id)
                .map(move |d| (entry, d))
        });
        let (entry, descriptor) = matches
            .next()
            .ok_or("Instrument not in the local scan cache")?;
        if matches.next().is_some() {
            return Err(
                "Ambiguous instrument ID; remove duplicate installations and rescan".into(),
            );
        }
        if !descriptor.is_instrument
            || !descriptor
                .audio_ports
                .as_ref()
                .is_some_and(|p| p.is_host_instrument())
        {
            return Err("Expected an instrument with a stereo main output".into());
        }
        if !entry.is_current() {
            return Err("Instrument cache entry changed or invalid; rescan plugins".into());
        }
        Ok(&entry.key)
    }

    /// Empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The default cache file under `RizzDAW/plugins` in the app's local
    /// data directory. Respect an explicit `LOCALAPPDATA` for portable CLI
    /// profiles; on Linux otherwise match the GUI's XDG data directory.
    #[must_use]
    pub fn default_path(file_name: &str) -> Option<PathBuf> {
        let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        #[cfg(target_os = "linux")]
        let root = root
            .filter(|p| p.is_absolute())
            .or_else(|| {
                std::env::var_os("XDG_DATA_HOME")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
            })
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .map(|p| p.join(".local/share"))
            });
        root.map(|d| d.join("RizzDAW").join("plugins").join(file_name))
    }

    /// Parses a cache document.
    ///
    /// # Errors
    /// [`CacheError::Corrupt`] or [`CacheError::UnsupportedVersion`].
    pub fn from_json(json: &str, path_for_errors: &Path) -> Result<Self, CacheError> {
        let mut cache: Self = serde_json::from_str(json).map_err(|e| CacheError::Corrupt {
            path: path_for_errors.to_path_buf(),
            message: e.to_string(),
        })?;
        if cache.format_version > CACHE_FORMAT_VERSION {
            return Err(CacheError::UnsupportedVersion {
                path: path_for_errors.to_path_buf(),
                version: cache.format_version,
            });
        }
        // Older CLAP-only caches predate the reserved VST3 namespace.
        for entry in &mut cache.entries {
            entry.validate();
        }
        if cache.format_version < 2 {
            // CR-006: successful VST3 entries were probed with stereo-only
            // validation. Drop them so they rescan with bus negotiation;
            // CLAP entries and failure records remain valid.
            cache
                .entries
                .retain(|entry| !crate::vst3::binary_path(&entry.key.path) || entry.is_failed());
        }
        cache.format_version = CACHE_FORMAT_VERSION;
        Ok(cache)
    }

    /// Loads a cache file. A missing file is an empty cache.
    ///
    /// # Errors
    /// I/O errors other than "not found", or a corrupt/unsupported document.
    /// Callers usually fall back to an empty cache (forcing a full rescan).
    pub fn load(path: &Path) -> Result<Self, CacheError> {
        match std::fs::read_to_string(path) {
            Ok(s) => Self::from_json(&s, path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::new()),
            Err(source) => Err(CacheError::Io {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    /// Saves atomically (write a temporary sibling, then rename), creating
    /// parent folders as needed.
    ///
    /// # Errors
    /// [`CacheError::Io`].
    pub fn save(&self, path: &Path) -> Result<(), CacheError> {
        let io = |source| CacheError::Io {
            path: path.to_path_buf(),
            source,
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| CacheError::Corrupt {
            path: path.to_path_buf(),
            message: e.to_string(),
        })?;
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        std::fs::write(&tmp, json).map_err(io)?;
        std::fs::rename(&tmp, path).map_err(io)
    }

    /// The entry for this file path (any size/mtime).
    #[must_use]
    pub fn entry_for_path(&self, path: &Path) -> Option<&CacheEntry> {
        self.entries.iter().find(|e| e.key.same_path(path))
    }

    /// The entry matching path, size, and modification time exactly.
    #[must_use]
    pub fn lookup(&self, key: &FileKey) -> Option<&CacheEntry> {
        self.entry_for_path(&key.path)
            .filter(|e| e.key.size == key.size && e.key.mtime_ns == key.mtime_ns)
    }

    /// Whether the file must be probed: it is new or changed, or it failed and
    /// the user asked to retry. Unchanged files that succeeded or failed
    /// without a retry request are skipped (R-PLUG-01).
    #[must_use]
    pub fn needs_probe(&self, key: &FileKey) -> bool {
        match self.lookup(key) {
            None => true,
            Some(e) => matches!(e.status, EntryStatus::Failed { retry: true, .. }),
        }
    }

    /// Inserts or replaces the entry for `entry.key.path`.
    pub fn upsert(&mut self, mut entry: CacheEntry) {
        entry.validate();
        if let Some(e) = self
            .entries
            .iter_mut()
            .find(|e| e.key.same_path(&entry.key.path))
        {
            *e = entry;
        } else {
            self.entries.push(entry);
        }
    }

    /// Flags a failed file for re-probing on the next scan (the "Retry"
    /// button). Returns `false` if no failed entry exists for the path.
    pub fn mark_retry(&mut self, path: &Path) -> bool {
        match self.entries.iter_mut().find(|e| e.key.same_path(path)) {
            Some(CacheEntry {
                status: EntryStatus::Failed { retry, .. },
                ..
            }) => {
                *retry = true;
                true
            }
            _ => false,
        }
    }

    /// Flags every failed file for re-probing. Returns how many were flagged.
    pub fn mark_all_failed_for_retry(&mut self) -> usize {
        let mut n = 0;
        for e in &mut self.entries {
            if let EntryStatus::Failed { retry, .. } = &mut e.status {
                *retry = true;
                n += 1;
            }
        }
        n
    }

    /// Drops entries whose path is not in `present` (files that disappeared).
    pub fn retain_paths(&mut self, present: &[PathBuf]) {
        self.entries
            .retain(|e| present.iter().any(|p| e.key.same_path(p)));
    }

    /// All plugins from successful entries, in entry order.
    pub fn plugins(&self) -> impl Iterator<Item = &PluginDescriptor> {
        self.entries.iter().flat_map(|e| match &e.status {
            EntryStatus::Ok { plugins }
                if plugins.iter().all(|d| descriptor_matches(&e.key.path, d)) =>
            {
                plugins.as_slice()
            }
            _ => &[],
        })
    }

    /// All failed entries.
    pub fn failed(&self) -> impl Iterator<Item = &CacheEntry> {
        self.entries.iter().filter(|e| e.is_failed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::tests::temp_dir;
    use rizz_core::plugin_api::PluginFormatId;

    fn desc(id: &str, path: &str) -> PluginDescriptor {
        PluginDescriptor {
            format: PluginFormatId::Clap,
            id: id.into(),
            name: id.into(),
            vendor: "v".into(),
            version: "1".into(),
            path: path.into(),
            features: vec!["audio-effect".into()],
            is_instrument: false,
            is_effect: true,
            audio_ports: None,
        }
    }

    fn key(path: &str, size: u64, mtime_ns: u64) -> FileKey {
        FileKey {
            path: path.into(),
            size,
            mtime_ns,
        }
    }

    #[test]
    fn legacy_clap_cache_cannot_claim_vst3_identity_or_redirect_modules() {
        let mut tagged = desc("org.vendor.effect", "tagged.clap");
        tagged.features.push("vst3".into());
        let mut legacy = ScanCache::new();
        for (file, plugin) in [
            ("real.clap", desc("org.vendor.real", "real.clap")),
            ("tagged.clap", tagged),
            (
                "spoof.clap",
                desc("vst3:0123456789abcdef0123456789abcdef", "spoof.clap"),
            ),
            (
                "redirect.clap",
                desc("org.vendor.redirect", "unrelated.clap"),
            ),
            ("invalid.vst3", desc("org.vendor.effect", "invalid.vst3")),
        ] {
            legacy.entries.push(CacheEntry {
                key: key(file, 1, 2),
                status: EntryStatus::Ok {
                    plugins: vec![plugin],
                },
            });
        }
        assert_eq!(legacy.plugins().count(), 1);
        let json = serde_json::to_string(&legacy).unwrap();
        let cache = ScanCache::from_json(&json, Path::new(CLAP_CACHE_FILE_NAME)).unwrap();
        assert_eq!(cache.failed().count(), 4);
        assert_eq!(cache.plugins().next().unwrap().id, "org.vendor.real");
    }

    #[test]
    fn keyed_by_path_size_and_mtime() {
        let mut c = ScanCache::new();
        c.upsert(CacheEntry {
            key: key("a.clap", 10, 100),
            status: EntryStatus::Ok {
                plugins: vec![desc("x", "a.clap")],
            },
        });
        assert!(!c.needs_probe(&key("a.clap", 10, 100)));
        assert!(c.needs_probe(&key("a.clap", 11, 100)), "size changed");
        assert!(c.needs_probe(&key("a.clap", 10, 101)), "mtime changed");
        assert!(c.needs_probe(&key("b.clap", 10, 100)), "new file");
        if cfg!(windows) {
            assert!(!c.needs_probe(&key("A.CLAP", 10, 100)), "case-insensitive");
        } else {
            assert!(c.needs_probe(&key("A.clap", 10, 100)));
            assert!(!same_path(Path::new(r"a\b.clap"), Path::new("a/b.clap")));
        }
        assert_eq!(c.plugins().count(), 1);
    }

    #[test]
    fn failed_entries_skipped_until_retry() {
        let mut c = ScanCache::new();
        let k = key("bad.clap", 5, 7);
        c.upsert(CacheEntry {
            key: k.clone(),
            status: EntryStatus::Failed {
                reason: "crashed".into(),
                retry: false,
            },
        });
        assert!(!c.needs_probe(&k));
        assert_eq!(c.failed().count(), 1);
        assert!(c.mark_retry(Path::new("bad.clap")));
        assert!(c.needs_probe(&k));
        assert!(!c.mark_retry(Path::new("missing.clap")));
        // A changed file is probed again even without retry.
        c.upsert(CacheEntry {
            key: k.clone(),
            status: EntryStatus::Failed {
                reason: "crashed".into(),
                retry: false,
            },
        });
        assert!(c.needs_probe(&key("bad.clap", 6, 7)));
        assert_eq!(c.mark_all_failed_for_retry(), 1);
        assert_eq!(c.entries.len(), 1, "upsert replaces by path");
    }

    #[test]
    fn json_round_trip_and_atomic_save() {
        let dir = temp_dir("cache");
        let path = dir.join("nested").join(CLAP_CACHE_FILE_NAME);
        assert_eq!(ScanCache::load(&path).unwrap(), ScanCache::new());
        let mut c = ScanCache::new();
        c.upsert(CacheEntry {
            key: key("a.clap", 1, 2),
            status: EntryStatus::Ok {
                plugins: vec![desc("x", "a.clap")],
            },
        });
        c.upsert(CacheEntry {
            key: key("b.clap", 3, 4),
            status: EntryStatus::Failed {
                reason: "timed out after 20 s".into(),
                retry: false,
            },
        });
        c.save(&path).unwrap();
        let json = std::fs::read_to_string(&path).unwrap();
        assert!(json.contains("\"kind\": \"failed\""));
        assert!(json.contains("\"mtime_ns\": 4"));
        assert!(json.contains("\"retry\": false"));
        assert_eq!(ScanCache::load(&path).unwrap(), c);
        c.retain_paths(&[PathBuf::from("b.clap")]);
        assert_eq!(c.entries.len(), 1);
        std::fs::write(&path, "{ nope").unwrap();
        assert!(matches!(
            ScanCache::load(&path),
            Err(CacheError::Corrupt { .. })
        ));
        std::fs::write(&path, r#"{"format_version":99,"entries":[]}"#).unwrap();
        assert!(matches!(
            ScanCache::load(&path),
            Err(CacheError::UnsupportedVersion { version: 99, .. })
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_key_reads_metadata() {
        let dir = temp_dir("key");
        let f = dir.join("x.clap");
        std::fs::write(&f, b"12345").unwrap();
        let k = FileKey::from_file(&f).unwrap();
        assert_eq!(k.size, 5);
        assert!(k.mtime_ns > 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
