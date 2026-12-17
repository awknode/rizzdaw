//! R-FILE-01..05. Keep the original extensions beside the immutable snapshot,
//! including on recovery, Save As, debug export and Collect and Save.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

use rizz_audio_io::AudioSettings;
use rizz_core::{BuiltinKind, Document, ProjectId, ProjectMeta};
use rizz_persist::autosave::{RecoveryOffer, RecoverySession, format_utc_compact, scan_recovery};
use rizz_persist::paths::{
    MediaLocation, canonical_path, relocate_media, resolve_media, with_relative_paths,
    with_verified_media_paths,
};
use rizz_persist::{
    AutosavePolicy, Extensions, FileFormat, LoadedProject, ParamCodec, SaveOptions,
    collect::collect_and_save_guarded, open_project, save::save_atomic_guarded, save_atomic,
};
use rizz_ui::LayoutState;
use serde::{Deserialize, Serialize};
mod forge;
pub(crate) mod trusted;

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub settings: PathBuf,
    pub local: PathBuf,
}

impl AppPaths {
    pub fn system() -> Result<Self, String> {
        let dirs = directories::BaseDirs::new().ok_or("Cannot find your user data folder")?;
        // The scan cache already respects an explicit absolute %LOCALAPPDATA% for
        // portable profiles (rizz-plugin cache.rs); the known-folder API used by the
        // directories crate cannot be redirected, so apply the same override here.
        // In a normal session the variable matches the known folder exactly.
        let local = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| dirs.data_local_dir().to_owned());
        Ok(Self {
            settings: dirs.config_dir().join("RizzDAW/settings.json"),
            local: local.join("RizzDAW"),
        })
    }

    /// A portable profile, including recovery and caches, for automated journeys.
    pub fn under(root: impl AsRef<Path>) -> Self {
        Self {
            settings: root.as_ref().join("settings.json"),
            local: root.as_ref().to_owned(),
        }
    }

    pub fn recovery(&self) -> PathBuf {
        self.local.join("recovery")
    }

    pub(crate) fn scan(&self) -> std::io::Result<Vec<RecoveryOffer>> {
        let mut out = scan_recovery(&self.recovery(), &DspCodec)?;
        out.reverse(); // the modal takes the last (newest) offer
        Ok(out)
    }
}

/// One editor's recovery lifetime. Clones are held by save workers until
/// publication completes. A dropped dirty editor releases leases but keeps
/// the files; only explicit discard and verified project saves retire them.
#[derive(Clone)]
pub(crate) struct Recovery {
    pub owner: RecoverySession,
    pub restored: Option<RecoveryOffer>,
    // Bind to the version this editor opened/saved. A second editor may
    // have written another project with the same UUID before our autosave.
    pub origin_hash: Option<String>,
    #[cfg(test)]
    after_preflight: Option<fn(&Path)>,
}

impl Recovery {
    pub fn new(paths: &AppPaths, project: ProjectId) -> Self {
        Self {
            owner: RecoverySession::new(&paths.recovery(), project),
            restored: None,
            origin_hash: None,
            #[cfg(test)]
            after_preflight: None,
        }
    }

    pub fn clear(&self) {
        if let Err(e) = self.owner.clear() {
            tracing::warn!("Cannot clear this editor's autosaves: {e}");
        }
        if let Some(offer) = &self.restored
            && let Err(e) = offer.discard()
        {
            tracing::warn!("Cannot retire restored autosave: {e}");
        }
    }

    fn origin_matches(&self, source: &Path) -> bool {
        if let Some(offer) = &self.restored {
            return offer.verified_origin_digest(source, &DspCodec).is_some();
        }
        self.origin_hash.as_ref().is_some_and(|hash| {
            rizz_persist::paths::hash_file(source).is_ok_and(|actual| actual == *hash)
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub layout: LayoutState,
    pub audio: AudioSettings,
    pub autosave_seconds: u64,
    pub plugin_folders: Vec<PathBuf>,
    pub recent: Vec<PathBuf>,
    pub browser_dir: Option<PathBuf>,
    pub sound_favorites: Vec<String>,
    pub sound_recent: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            layout: LayoutState::default(),
            audio: AudioSettings::default(),
            autosave_seconds: 120,
            plugin_folders: Vec::new(),
            recent: Vec::new(),
            browser_dir: None,
            sound_favorites: Vec::new(),
            sound_recent: Vec::new(),
        }
    }
}

impl Settings {
    pub fn policy(&self) -> AutosavePolicy {
        AutosavePolicy::with_interval(Duration::from_secs(self.autosave_seconds))
    }

    pub fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(12);
    }

    pub fn load(paths: &AppPaths) -> Self {
        let mut settings: Self = fs::read(&paths.settings)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        settings.layout.sanitize();
        settings.autosave_seconds = settings.policy().interval().as_secs();
        settings
    }

    pub fn write(&self, paths: &AppPaths) -> std::io::Result<()> {
        if let Some(parent) = paths.settings.parent() {
            fs::create_dir_all(parent)?;
        }
        write_json(&paths.settings, self)
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    let temp = path.with_extension(format!("tmp-{}", ProjectId::new()));
    fs::write(&temp, serde_json::to_vec_pretty(value)?)?;
    fs::rename(temp, path)
}

pub(crate) struct DspCodec;
impl ParamCodec for DspCodec {
    fn models_number(&self, ty: &str, key: &str) -> bool {
        BuiltinKind::from_type_str(ty)
            .is_some_and(|kind| rizz_dsp::builtin_params(kind).iter().any(|d| d.key == key))
    }
    fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
        let desc = rizz_dsp::builtin_params(BuiltinKind::from_type_str(ty)?)
            .iter()
            .find(|p| p.key == key)?;
        desc.is_discrete().then_some(desc.choices)
    }
}

pub(crate) fn untitled() -> Arc<Document> {
    let now = format_utc_compact(SystemTime::now());
    let date = format!(
        "{}-{}-{}T{}:{}:{}.{}Z",
        &now[..4],
        &now[4..6],
        &now[6..8],
        &now[9..11],
        &now[11..13],
        &now[13..15],
        &now[15..18]
    );
    Arc::new(Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Untitled",
        date,
        env!("CARGO_PKG_VERSION"),
    )))
}

pub(crate) fn load_revision(
    path: &Path,
    #[cfg(test)] before_read: Option<fn(&Path)>,
) -> Result<(LoadedProject, String), String> {
    #[cfg(test)]
    if let Some(replace) = before_read {
        replace(path);
    }
    let (project, digest) = rizz_persist::project::open_project_with_digest(path, &DspCodec)
        .map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
    log_warnings(&project);
    Ok((project, digest))
}

pub(crate) fn load(path: &Path) -> Result<LoadedProject, String> {
    let project = open_project(path, &DspCodec)
        .map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
    log_warnings(&project);
    Ok(project)
}

fn log_warnings(project: &LoadedProject) {
    // Preserve both candidate paths until the decoder/save worker checks
    // their hashes. Existence alone is not proof of identity.
    for warning in &project.warnings {
        tracing::warn!(?warning);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveKind {
    Project,
    Collect,
    Json,
    Autosave,
}

/// No constructor here defaults the extension map. A save always has a
/// captured document and its owning session's passthrough data.
pub(crate) struct Snapshot {
    pub locations: std::collections::BTreeMap<rizz_core::MediaId, PathBuf>,
    pub doc: Arc<Document>,
    pub ext: Arc<Extensions>,
    pub source: Option<PathBuf>,
}

pub(crate) struct Saved {
    pub path: PathBuf,
    pub origin_hash: Option<String>,
    pub snapshot: Arc<Document>,
    pub kind: SaveKind,
}

// For a new file resolve the parent. Do not replace a dangling link.
fn save_destination(path: &Path) -> std::io::Result<PathBuf> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let Some((dir, name)) = path.parent().zip(path.file_name()) else {
                return Err(e);
            };
            Ok(canonical_path(dir)?.join(name))
        }
        Err(e) => Err(e),
        Ok(_) => canonical_path(path),
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    a == b || matches!((canonical_path(a), canonical_path(b)), (Ok(x), Ok(y)) if x == y)
}

// Save As can be called directly, without a file dialog. Never replace an
// input recording (even if the user picked a symlink or a moved project).
fn protect_inputs(doc: &Document, target: &Path, source: Option<&Path>) -> Result<(), String> {
    let target = match fs::canonicalize(target) {
        Ok(path) => path,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("Cannot verify save destination: {e}")),
    };
    for media in doc.media().values() {
        let absolute = Path::new(media.path_absolute());
        let relative = source
            .and_then(Path::parent)
            .zip(media.path_relative())
            .map(|(dir, path)| dir.join(path));
        if Some(absolute)
            .into_iter()
            .chain(relative.as_deref())
            .any(|path| fs::canonicalize(path).is_ok_and(|p| p == target))
        {
            return Err(format!("Cannot replace source audio: {}", target.display()));
        }
    }
    Ok(())
}

impl Snapshot {
    /// Rebase the *copy* for an isolated render. Unlike Save As, the base is
    /// private scratch space; never resolve a relative path inside it.
    pub(crate) fn write_export(self, target: &Path) -> Result<(), String> {
        let mut doc = self.doc.as_ref().clone();
        let required = rizzdaw_cli::export_media_ids(&doc);
        let embedded = forge::embedded(&doc);
        for media in self.doc.media().values() {
            if !required.contains(&media.id()) {
                if embedded.contains(&media.id()) {
                    // The original pattern media is identity/rate metadata,
                    // not a second playable clip. It may be offline.
                    let original = self
                        .locations
                        .get(&media.id())
                        .cloned()
                        .or_else(|| match resolve_media(media, self.source.as_deref()) {
                            MediaLocation::Absolute(p) | MediaLocation::Relative(p) => Some(p),
                            MediaLocation::Missing => None,
                        })
                        .unwrap_or_else(|| PathBuf::from(media.path_absolute()));
                    doc = relocate_media(&doc, media.id(), &original, None);
                } else {
                    doc = doc.without_media(media.id());
                }
                continue;
            }
            let path = if let Some(path) = self.locations.get(&media.id()) {
                path.clone()
            } else {
                match resolve_media(media, self.source.as_deref()) {
                    MediaLocation::Relative(p) | MediaLocation::Absolute(p) => p,
                    MediaLocation::Missing => {
                        return Err(format!("Missing media: {}", media.path_absolute()));
                    }
                }
            };
            let path = canonical_path(&path).map_err(|e| e.to_string())?;
            doc = relocate_media(&doc, media.id(), &path, None);
        }
        let dsp = rizz_engine::DspProcessorFactory::new();
        let codec = forge::Writer::new(&doc, target, &dsp);
        save_atomic(target, &doc, &self.ext, &codec, &SaveOptions::default())
            .map(|_| ())
            .map_err(|e| format!("Cannot prepare export snapshot: {e}"))
    }

    fn write(
        self,
        kind: SaveKind,
        target: PathBuf,
        policy: AutosavePolicy,
        recovery: Recovery,
    ) -> Result<Saved, String> {
        let Self {
            doc: snapshot,
            ext,
            source,
            locations,
        } = self;
        let target = if kind == SaveKind::Autosave {
            target
        } else {
            let resolved = save_destination(&target).map_err(|e| e.to_string())?;
            if source.as_ref() == Some(&target) && resolved != target {
                return Err("The original project changed or is unavailable. Use Save As.".into());
            }
            let target = resolved;
            if kind == SaveKind::Json && source.as_ref() == Some(&target) {
                return Err("Export to a different file".into());
            }
            target
        };
        let mut doc = snapshot;
        for (id, path) in locations {
            // The initial playback candidate might have failed its hash
            // check. Leave both original links available in that case.
            if let Some(media) = doc.media().get(&id)
                && matches!(resolve_media(media, source.as_deref()), MediaLocation::Relative(ref p) | MediaLocation::Absolute(ref p) if same_path(p, &path))
            {
                continue;
            }
            doc = Arc::new(relocate_media(&doc, id, &path, source.as_deref()));
        }
        if kind != SaveKind::Autosave {
            protect_inputs(&doc, &target, source.as_deref())?;
        }
        let same_origin = matches!(kind, SaveKind::Project | SaveKind::Collect)
            && source.as_ref() == Some(&target);
        if same_origin && !recovery.origin_matches(&target) {
            return Err("The original project changed or is unavailable. Use Save As.".into());
        }
        #[cfg(test)]
        if kind != SaveKind::Autosave
            && let Some(after_preflight) = recovery.after_preflight
        {
            after_preflight(&target);
        }
        let dsp = rizz_engine::DspProcessorFactory::new();
        let codec = forge::Writer::new(&doc, &target, &dsp);
        let mut origin_hash = None;
        // The early check avoids unnecessary copying; only the check under
        // the commit lock authorizes replacing this editor's original file.
        // Explicit Save As still participates in the lock without requiring
        // the destination to match the source.
        let check = |digest| {
            if matches!(kind, SaveKind::Project | SaveKind::Collect) {
                origin_hash = Some(digest);
            }
            !same_origin
                || (canonical_path(&target).is_ok_and(|p| p == target)
                    && recovery.origin_matches(&target))
        };
        let path = match kind {
            SaveKind::Project | SaveKind::Json => {
                let format = if kind == SaveKind::Json {
                    FileFormat::Json
                } else {
                    FileFormat::Rizz
                };
                let verified = with_verified_media_paths(&doc, source.as_deref());
                doc = Arc::new(with_relative_paths(&verified, &target));
                save_atomic_guarded(
                    &target,
                    &doc,
                    &ext,
                    &codec,
                    &SaveOptions::with_format(format),
                    check,
                )
                .map_err(|e| e.to_string())?
                .path
            }
            SaveKind::Collect => {
                let (updated, report) = collect_and_save_guarded(
                    &doc,
                    &ext,
                    &codec,
                    &target,
                    source.as_deref(),
                    &SaveOptions::with_format(FileFormat::Rizz),
                    check,
                )
                .map_err(|e| e.to_string())?;
                doc = updated;
                report.saved.path
            }
            SaveKind::Autosave => {
                // A detached restore has no project-relative base. Include
                // the verified absolute fallback in the saved generation.
                doc = Arc::new(with_verified_media_paths(&doc, source.as_deref()));
                // Recovery chooses its own generation path. Never resolve a
                // native backing relative to an unrelated recovery directory.
                for id in forge::backings(&doc) {
                    let media = doc.media().get(&id).ok_or("Missing native backing")?;
                    doc = Arc::new(relocate_media(
                        &doc,
                        id,
                        Path::new(media.path_absolute()),
                        None,
                    ));
                }
                // Pass the revision this editor owns. Only persistence can
                // compare it with the exact bytes used to bind the generation.
                let source = source.as_deref().and_then(|path| {
                    let digest = match &recovery.restored {
                        Some(offer) => offer.verified_origin_digest(path, &DspCodec),
                        None => recovery.origin_hash.as_deref(),
                    }?;
                    Some((path, digest))
                });
                #[cfg(test)]
                if let (Some(after_preflight), Some((path, _))) = (recovery.after_preflight, source)
                {
                    after_preflight(path);
                }
                recovery
                    .owner
                    .write_autosave_guarded(&doc, &ext, &codec, &policy, SystemTime::now(), source)
                    .map_err(|e| e.to_string())?
            }
        };
        if matches!(kind, SaveKind::Project | SaveKind::Collect) {
            recovery.clear();
        }
        Ok(Saved {
            path,
            origin_hash,
            snapshot: doc,
            kind,
        })
    }

    pub fn spawn(
        self,
        kind: SaveKind,
        target: PathBuf,
        policy: AutosavePolicy,
        recovery: Recovery,
    ) -> Result<JoinHandle<Result<Saved, String>>, String> {
        thread::Builder::new()
            .name("rizz-save".into())
            .spawn(move || self.write(kind, target, policy, recovery))
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::document::{Blake3Hex, Rgb};
    use rizz_core::{Clip, ClipId, MediaId, MediaRef, Ticks, Track, TrackId};
    use rizz_persist::project::{decode_json_value, to_json_value};
    use rizzdaw_cli::Staging;

    fn save_sibling(target: &Path) {
        let loaded = load(target).unwrap();
        let doc = (*loaded.document)
            .clone()
            .with_tempo(rizz_core::TempoBpm::new(150.).unwrap());
        save_atomic(
            target,
            &doc,
            &loaded.extensions,
            &DspCodec,
            &SaveOptions::default(),
        )
        .unwrap();
        fs::copy(target, target.with_extension("winner")).unwrap();
    }

    #[test]
    fn open_origin_matches_decoded_revision_after_sibling_save() {
        let scratch = Staging::new(&std::env::temp_dir()).unwrap();
        let song = canonical_path(scratch.path()).unwrap().join("song.rizz");
        save_atomic(
            &song,
            &untitled(),
            &Extensions::default(),
            &DspCodec,
            &SaveOptions::default(),
        )
        .unwrap();
        let original = fs::read(&song).unwrap();
        let (opened, digest) = load_revision(&song, Some(save_sibling)).unwrap();
        assert_eq!(opened.document.tempo().get(), 150.);
        let mut recovery =
            Recovery::new(&AppPaths::under(scratch.path()), opened.document.meta().id);
        recovery.origin_hash = Some(digest);
        assert!(recovery.origin_matches(&song), "wrong revision at open");
        fs::write(&song, original).unwrap();
        assert!(!recovery.origin_matches(&song), "stale revision authorized");
    }

    fn sibling_save_after_preflight(kind: SaveKind) {
        let scratch = Staging::new(&std::env::temp_dir()).unwrap();
        let root = canonical_path(scratch.path()).unwrap();
        let paths = AppPaths::under(&root);
        let song = root.join("song.rizz");
        let initial = untitled();
        let ext = Arc::new(Extensions::default());
        save_atomic(&song, &initial, &ext, &DspCodec, &SaveOptions::default()).unwrap();
        let mut recovery = Recovery::new(&paths, initial.meta().id);
        recovery.origin_hash = Some(rizz_persist::paths::hash_file(&song).unwrap());
        let snapshot = || Snapshot {
            doc: Arc::new(
                (*initial)
                    .clone()
                    .with_tempo(rizz_core::TempoBpm::new(130.).unwrap()),
            ),
            ext: ext.clone(),
            source: Some(song.clone()),
            locations: Default::default(),
        };
        let policy = AutosavePolicy::default();
        let autosave = snapshot()
            .write(
                SaveKind::Autosave,
                paths.recovery(),
                policy,
                recovery.clone(),
            )
            .unwrap();
        // Run a second writer to completion inside the first writer's
        // preflight-to-publication window, with the very same project UUID.
        recovery.after_preflight = Some(save_sibling);
        let result = snapshot().write(kind, song.clone(), policy, recovery);
        assert_eq!(
            fs::read(&song).unwrap(),
            fs::read(song.with_extension("winner")).unwrap()
        );
        assert!(matches!(result, Err(message) if message.contains("Save As")));
        assert_eq!(load(&autosave.path).unwrap().document.tempo().get(), 130.);
        assert!(fs::read_dir(&root).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("song.rizz.")
        }));
    }

    #[test]
    fn project_rejects_sibling_save_after_preflight() {
        sibling_save_after_preflight(SaveKind::Project);
    }

    #[test]
    fn collect_rejects_sibling_save_after_preflight() {
        sibling_save_after_preflight(SaveKind::Collect);
    }

    #[test]
    fn autosave_detaches_sibling_save_after_preflight_even_after_restore() {
        for (restored, race) in [(false, true), (true, true), (true, false)] {
            let scratch = Staging::new(&std::env::temp_dir()).unwrap();
            let root = canonical_path(scratch.path()).unwrap();
            let paths = AppPaths::under(&root);
            let song = root.join("song.rizz");
            let initial = untitled();
            let ext = Arc::new(Extensions::default());
            save_atomic(&song, &initial, &ext, &DspCodec, &SaveOptions::default()).unwrap();
            // Always exercise the overwrite-path check, regardless of clock resolution.
            let backdate = |path: &Path| {
                fs::File::options()
                    .write(true)
                    .open(path)
                    .unwrap()
                    .set_modified(SystemTime::UNIX_EPOCH)
                    .unwrap();
            };
            backdate(&song);
            let autosave = |recovery, tempo| {
                Snapshot {
                    doc: Arc::new(
                        (*initial)
                            .clone()
                            .with_tempo(rizz_core::TempoBpm::new(tempo).unwrap()),
                    ),
                    ext: ext.clone(),
                    source: Some(song.clone()),
                    locations: Default::default(),
                }
                .write(
                    SaveKind::Autosave,
                    paths.recovery(),
                    AutosavePolicy::default(),
                    recovery,
                )
                .unwrap()
            };
            let mut recovery = Recovery::new(&paths, initial.meta().id);
            recovery.origin_hash = Some(rizz_persist::paths::hash_file(&song).unwrap());
            if restored {
                autosave(recovery, 125.);
                let offer = paths.scan().unwrap().pop().unwrap();
                assert_eq!(offer.restore(&DspCodec).unwrap().1.as_ref(), Some(&song));
                recovery = Recovery::new(&paths, initial.meta().id);
                recovery.restored = Some(offer);
            }
            if race {
                recovery.after_preflight = Some(save_sibling);
            }
            let saved = autosave(recovery, 130.);
            backdate(&song);
            let offer = paths
                .scan()
                .unwrap()
                .into_iter()
                .find(|o| o.candidate().autosave.path == saved.path)
                .unwrap();
            let (loaded, source) = offer.restore(&DspCodec).unwrap();
            assert_eq!(loaded.document.tempo().get(), 130.);
            if race {
                assert_eq!(source, None, "restored={restored}");
                assert_eq!(
                    fs::read(&song).unwrap(),
                    fs::read(song.with_extension("winner")).unwrap()
                );
            } else {
                assert_eq!(source, Some(song));
            }
        }
    }

    #[test]
    fn export_rebases_relative_and_located_media_and_keeps_extension_data() {
        let source = Staging::new(&std::env::temp_dir()).unwrap();
        let scratch = Staging::new(source.path()).unwrap();
        let song = source.path().join("song.rizz");
        let preferred = source.path().join("preferred.wav");
        let fallback = source.path().join("old.wav");
        let located = source.path().join("located.wav");
        for path in [&preferred, &fallback, &located] {
            fs::write(path, b"source").unwrap();
        }
        let relative_id = MediaId::new();
        let located_id = MediaId::new();
        let obsolete_id = MediaId::new();
        let obsolete = source.path().join("obsolete.wav");
        let mut doc = untitled().as_ref().clone();
        for (id, path) in [
            (relative_id, &fallback),
            (located_id, &fallback),
            (obsolete_id, &obsolete),
        ] {
            let media = MediaRef::new(
                id,
                path.to_string_lossy().into_owned(),
                Blake3Hex::new("ab".repeat(32)).unwrap(),
                1,
                48000,
                1,
            )
            .unwrap();
            let media = if id == obsolete_id {
                media
            } else {
                let clip = Clip::new(ClipId::new(), id, Ticks::ZERO, Ticks(960)).unwrap();
                let track = Track::new(TrackId::new(), "Active", Rgb::new(1, 2, 3));
                doc = doc.with_track(Arc::new(track.with_clip(Arc::new(clip))));
                media.with_path_relative(Some("preferred.wav".into()))
            };
            doc = doc.with_media(Arc::new(media));
        }
        let mut seed = to_json_value(&doc, &Extensions::default(), &DspCodec).unwrap();
        seed["future_export_metadata"] = serde_json::json!([true, 42]);
        let loaded = decode_json_value(seed, &DspCodec).unwrap();
        let target = scratch.path().join("snapshot.rizz");
        Snapshot {
            doc: loaded.document.clone(),
            ext: Arc::new(loaded.extensions.clone()),
            locations: [(located_id, located.clone())].into(),
            source: Some(song),
        }
        .write_export(&target)
        .unwrap();
        let snapshot = open_project(&target, &DspCodec).unwrap();
        assert_eq!(snapshot.extensions, loaded.extensions);
        assert!(!snapshot.document.media().contains_key(&obsolete_id));
        assert!(loaded.document.media().contains_key(&obsolete_id));
        for (id, expected) in [(relative_id, preferred), (located_id, located)] {
            let media = &snapshot.document.media()[&id];
            assert_eq!(media.path_relative(), None);
            assert_eq!(Path::new(media.path_absolute()), expected);
            assert_eq!(
                Path::new(loaded.document.media()[&id].path_absolute()),
                fallback
            );
        }
    }
}
