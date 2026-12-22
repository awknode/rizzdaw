//! Plugin scan cache (R-PLUG-01).
//!
//! Stored as JSON, by default at `%LOCALAPPDATA%\RizzDAW\plugins\clap-cache.json`.
//! Each entry is keyed by the plugin file's path, size, and modification time
//! ([`FileKey`]). An unchanged success is reused unless its layout verdict
//! is stale for this host policy. A file that failed
//! (crash, timeout, or error) keeps its reason and is skipped on later scans
//! until the user asks to retry it ([`ScanCache::mark_retry`]) or the file
//! changes on disk.
//!
//! Example document:
//!
//! ```json
//! { "format_version": 2,
//!   "entries": [
//!     { "path": "C:\\...\\Gain.clap", "size": 123456, "mtime_ns": 1765432100000000000,
//!       "status": { "kind": "ok", "plugins": [ { "format": "clap", "id": "...", ... } ] } },
//!     { "path": "C:\\...\\Bad.clap", "size": 999, "mtime_ns": 1765432100000000000,
//!       "status": { "kind": "failed", "reason": "crashed (exit code 0x00000003)", "retry": false } } ] }
//! ```

use std::collections::{BTreeMap, BTreeSet};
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

// Independent of the JSON format. Zero/missing predates policy tracking.
// Match both native adapters exactly; read only on the control side.
// Bump both for mono print discovery. Generation 2 also negotiated VST3
// layouts under main-only, sometimes without leaving an extra-port tag.
const STRICT: u32 = 3;
const MAIN_ONLY: u32 = 4;
const PRODUCTION: u32 = 5;
const CLAP_KEY: &str = "rizz:clap-key";

// Match rizz-plugin-clap's inactive probe. Keep generation 5 for both
// adapters: the CLAP opt-in does not change VST3 bus negotiation.
fn clap_keys_enabled() -> bool {
    std::env::var_os("RIZZ_MAIN_ONLY").is_none()
        && std::env::var_os("RIZZ_CLAP_KEY").as_deref() == Some(std::ffi::OsStr::new("1"))
}

fn key_claim(tag: &str) -> bool {
    tag.trim_start()
        .get(..CLAP_KEY.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(CLAP_KEY))
}

// The native scanner strips plugin-provided rizz: features and appends
// exactly one key tag. Counts alone are not a type or role check.
fn valid_key(d: &PluginDescriptor) -> bool {
    d.is_effect
        && !d.is_instrument
        && !d.id.is_empty()
        && !d.id.chars().any(|c| c.is_whitespace() || c.is_control())
        && has_extension(&d.path, "clap")
        && descriptor_matches(&d.path, d)
        && d.features.iter().any(|f| f == "audio-effect")
        && !d
            .features
            .iter()
            .any(|f| f.eq_ignore_ascii_case("instrument"))
        && d.features
            .iter()
            .filter(|f| {
                f.trim_start()
                    .get(..5)
                    .is_some_and(|s| s.eq_ignore_ascii_case("rizz:"))
            })
            .map(String::as_str)
            .eq([CLAP_KEY])
        && d.audio_ports
            .as_ref()
            .is_some_and(|p| matches!(p.inputs.as_slice(), [2, 1 | 2]) && p.outputs == [2])
}

pub(crate) fn probe_policy() -> u32 {
    match std::env::var("RIZZ_MAIN_ONLY").as_deref() {
        Ok("1") => MAIN_ONLY,
        Ok("0") => STRICT,
        _ => PRODUCTION,
    }
}

/// Per-class scan verdict. Neither successful verdict grants load permission
/// or predicts whether activation will succeed at a particular block size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutStatus<'a> {
    /// The complete audio layout fits the stereo path.
    FullyRouted,
    /// The stereo path is usable but extra ports are not routed.
    MainOnly,
    /// Layout known but unsuitable for live use.
    Unsupported(&'a str),
    /// No usable result from the class probe (distinct from a failed file).
    ProbeFailed(&'a str),
}

/// Decode the native scanners' reserved tags and legacy port inventories.
#[must_use]
pub fn layout_status(d: &PluginDescriptor) -> LayoutStatus<'_> {
    for feature in &d.features {
        if let Some(reason) = feature.strip_prefix("rizz:probe-failed:") {
            return LayoutStatus::ProbeFailed(reason);
        }
        if let Some(reason) = feature.strip_prefix("rizz:unsupported:") {
            return LayoutStatus::Unsupported(reason);
        }
    }
    let Some(ports) = &d.audio_ports else {
        return LayoutStatus::ProbeFailed("No layout result");
    };
    if d.features.iter().any(|tag| key_claim(tag)) {
        return if clap_keys_enabled() && valid_key(d) {
            LayoutStatus::FullyRouted
        } else {
            LayoutStatus::Unsupported("Invalid or disabled CLAP auxiliary input")
        };
    }
    // Released VST3 descriptors record physical buses. The experimental
    // adapters instead project stereo mains and tag the hidden auxiliaries.
    if d.id.starts_with("vst3:") && d.is_supported() {
        let stereo_only = if d.is_instrument {
            ports.inputs.is_empty() && ports.outputs == [2]
        } else {
            ports.is_stereo_effect()
        };
        if !stereo_only {
            return LayoutStatus::MainOnly;
        }
    }
    if d.is_instrument {
        if !d.id.starts_with("vst3:") && ports.inputs.is_empty() && ports.outputs == [1] {
            return LayoutStatus::Unsupported("Mono instrument · Print only");
        }
        if !ports.inputs.is_empty() || ports.outputs != [2] {
            return LayoutStatus::Unsupported("Requires stereo output and no main audio input");
        }
    } else if !d.is_effect || !ports.is_stereo_effect() {
        return LayoutStatus::Unsupported("Requires a stereo effect");
    }
    if d.features.iter().any(|f| f == "rizz:main-only") {
        LayoutStatus::MainOnly
    } else {
        LayoutStatus::FullyRouted
    }
}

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
    // Generation 5 predates the opt-in. A strict probe would have rejected
    // the second input before recording its width or native port type.
    fn rejected_clap_key(&self) -> bool {
        has_extension(&self.key.path, "clap")
            && matches!(&self.status, EntryStatus::Ok { plugins } if plugins.iter().any(|d|
                d.is_effect && !d.is_instrument && d.features.iter().any(|f|
                    f == "rizz:unsupported:CLAP layout: Extra(Input, 1)")))
    }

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

    // Print selection also reads entries directly, bypassing the registry.
    // Disable stale effective layouts at ingress, keeping class identity for
    // duplicate detection. A canceled scan may save this projection, so it
    // must not inherit the generation that produced the old capability.
    fn project(&mut self, generation: Option<u32>, policy: u32) -> bool {
        self.validate();
        let EntryStatus::Ok { plugins } = &mut self.status else {
            return false;
        };
        let mut valid = true;
        for d in plugins {
            // A negative verdict must never carry an insertable layout into
            // legacy consumers which check only channel counts.
            if d.features
                .iter()
                .any(|f| f.starts_with("rizz:unsupported:") || f.starts_with("rizz:probe-failed:"))
                && d.audio_ports
                    .as_ref()
                    .is_some_and(|p| !p.inputs.is_empty() || !p.outputs.is_empty())
            {
                d.audio_ports = None;
            }
            let stale_tag = d.features.iter().any(|f| f == "rizz:main-only")
                && (generation != Some(MAIN_ONLY) || policy != MAIN_ONLY);
            // Even an apparently stereo VST3 layout can be the result of a
            // policy-specific negotiation. Released v2 caches lack generation
            // metadata and are valid only under the CR-006 default.
            let incompatible = if d.features.iter().any(|tag| key_claim(tag)) {
                generation != Some(PRODUCTION)
                    || policy != PRODUCTION
                    || !clap_keys_enabled()
                    || !valid_key(d)
            } else if d.id.starts_with("vst3:") {
                generation.unwrap_or(PRODUCTION) != policy && d.audio_ports.is_some()
            } else {
                // Never grant physical CLAP extras via CR-006's VST3 gate.
                d.audio_ports.as_ref().is_some_and(|ports| {
                    d.is_supported()
                        && if d.is_instrument {
                            !ports.inputs.is_empty() || ports.outputs != [2]
                        } else {
                            !ports.is_stereo_effect()
                        }
                })
            };
            if stale_tag || incompatible {
                d.features
                    .retain(|f| f != "rizz:main-only" && !key_claim(f));
                d.features
                    .push("rizz:unsupported:Layout policy changed; rescan plugins".into());
                d.audio_ports = None;
                valid = false;
            }
        }
        valid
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
#[serde(from = "CacheDocument")]
pub struct ScanCache {
    /// [`CACHE_FORMAT_VERSION`].
    pub format_version: u32,
    /// One entry per plugin file.
    pub entries: Vec<CacheEntry>,
    // Per successful module, not a global stamp: canceled scans and mixed
    // old/new caches must never promote entries which were not examined.
    probe_generations: BTreeMap<PathBuf, u32>,
    // Only a warm-cache hint for negative results; never grants capability.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    clap_key_rejections: BTreeSet<PathBuf>,
}

#[derive(Deserialize)]
struct CacheDocument {
    format_version: u32,
    entries: Vec<CacheEntry>,
    #[serde(default)]
    probe_generations: BTreeMap<PathBuf, u32>,
    #[serde(default)]
    clap_key_rejections: BTreeSet<PathBuf>,
}

impl From<CacheDocument> for ScanCache {
    fn from(mut doc: CacheDocument) -> Self {
        let policy = probe_policy();
        let mut clap_key_rejections = BTreeSet::new();
        for entry in &mut doc.entries {
            let generation = doc
                .probe_generations
                .get(&entry.key.path)
                .copied()
                .filter(|_| doc.format_version == CACHE_FORMAT_VERSION);
            if !entry.project(generation, policy) {
                doc.probe_generations.remove(&entry.key.path);
            } else if generation == Some(PRODUCTION)
                && doc.clap_key_rejections.contains(&entry.key.path)
                && entry.rejected_clap_key()
            {
                clap_key_rejections.insert(entry.key.path.clone());
            }
        }
        Self {
            format_version: doc.format_version,
            entries: doc.entries,
            probe_generations: doc.probe_generations,
            clap_key_rejections,
        }
    }
}

impl Default for ScanCache {
    fn default() -> Self {
        Self {
            format_version: CACHE_FORMAT_VERSION,
            entries: Vec::new(),
            probe_generations: BTreeMap::new(),
            clap_key_rejections: BTreeSet::new(),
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
        // CacheDocument conversion validates identities before migration.
        if cache.format_version < 2 {
            // CR-006: successful VST3 entries were probed with stereo-only
            // validation. Drop them so they rescan with bus negotiation;
            // CLAP entries and failure records remain valid.
            cache.entries.retain(|entry| {
                if crate::vst3::binary_path(&entry.key.path) && !entry.is_failed() {
                    cache.probe_generations.remove(&entry.key.path);
                    return false;
                }
                true
            });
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

    /// New, changed, explicitly retried or stale layout on a requested scan.
    /// Never lift a failed file's quarantine due to a policy change.
    #[must_use]
    pub fn needs_probe(&self, key: &FileKey) -> bool {
        self.needs_probe_for_scan(key, true)
    }

    pub(crate) fn needs_probe_for_scan(&self, key: &FileKey, refresh_policy: bool) -> bool {
        let Some(entry) = self.lookup(key) else {
            return true;
        };
        match &entry.status {
            EntryStatus::Failed { retry, .. } => *retry,
            // Counts alone cannot establish CLAP main/type/note validity or
            // how a VST3 layout was negotiated. Refresh the entire module.
            EntryStatus::Ok { .. } => {
                refresh_policy
                    && (self.probe_generations.get(&entry.key.path).copied()
                        != Some(probe_policy())
                        || (entry.rejected_clap_key()
                            && clap_keys_enabled()
                            && !self.clap_key_rejections.contains(&entry.key.path)))
            }
        }
    }

    /// Records a fresh probe under the current policy for `entry.key.path`.
    pub fn upsert(&mut self, mut entry: CacheEntry) {
        let policy = probe_policy();
        let valid = entry.project(Some(policy), policy);
        if valid && entry.rejected_clap_key() && clap_keys_enabled() {
            self.clap_key_rejections.insert(entry.key.path.clone());
        } else {
            self.clap_key_rejections.remove(&entry.key.path);
        }
        if valid {
            self.probe_generations
                .insert(entry.key.path.clone(), policy);
        } else {
            self.probe_generations.remove(&entry.key.path);
        }
        if let Some(e) = self
            .entries
            .iter_mut()
            .find(|e| e.key.same_path(&entry.key.path))
        {
            if e.key.path != entry.key.path {
                self.probe_generations.remove(&e.key.path);
                self.clap_key_rejections.remove(&e.key.path);
            }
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
        self.entries.retain(|e| {
            let keep = present.iter().any(|p| e.key.same_path(p));
            if !keep {
                self.probe_generations.remove(&e.key.path);
                self.clap_key_rejections.remove(&e.key.path);
            }
            keep
        });
    }

    /// All plugins from successful entries, in entry order.
    pub fn plugins(&self) -> impl Iterator<Item = &PluginDescriptor> {
        // `entries` is public. Never promote a manually inserted or modified
        // key claim bypassing project(), including one without a probe stamp.
        self.entries.iter().flat_map(move |e| match &e.status {
            EntryStatus::Ok { plugins }
                if plugins.iter().all(|d| {
                    descriptor_matches(&e.key.path, d)
                        && (!d.features.iter().any(|tag| key_claim(tag))
                            || (self.probe_generations.get(&e.key.path) == Some(&PRODUCTION)
                                && clap_keys_enabled()
                                && valid_key(d)))
                }) =>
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
