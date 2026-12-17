//! A generation is committed by renaming its verified `.rizz` file last.
//! Its unique sidecar is synced first, never shared with a previous save.
//! Session handles keep sidecars locked; process death releases the locks.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use rizz_core::{Document, ProjectId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{
    AutosavePolicy, RecoveryCandidate, list_autosaves, project_dirs, recovery_dir, regular_dir,
    remove_empty, reserve, save_error,
};
use crate::save::save_atomic_checked;
use crate::{
    Extensions, FileFormat, LoadedProject, ParamCodec, SaveError, SaveOptions, decode_any,
    decode_rizz,
};

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid or changed recovery generation",
    )
}

fn regular_file(path: &Path) -> io::Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(invalid());
    }
    Ok(meta)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Origin {
    path: PathBuf,
    digest: String,
}

impl Origin {
    // Even a different copy with the same project UUID must not silently
    // become the next Ctrl+S target. Bind to the bytes as well as the path.
    fn read(
        path: &Path,
        project: ProjectId,
        codec: &dyn ParamCodec,
        expected_digest: Option<&str>,
    ) -> Option<(Self, SystemTime)> {
        if !path.is_absolute() || path.to_str().is_none() {
            return None;
        }
        let modified = regular_file(path).ok()?.modified().ok()?;
        let bytes = fs::read(path).ok()?;
        // Check the very bytes whose digest goes into the sidecar. A sibling
        // editor can replace the path after any earlier verification.
        let digest = blake3::hash(&bytes).to_string();
        if expected_digest.is_some_and(|expected| expected != digest) {
            return None;
        }
        let loaded = decode_any(&bytes, codec).ok()?;
        if loaded.document.meta().id != project || loaded.read_only {
            return None;
        }
        Some((
            Self {
                path: path.to_owned(),
                digest,
            },
            modified,
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    owner: Uuid,
    project: ProjectId,
    generation: String,
    digest: String,
    origin: Option<Origin>,
}

impl Record {
    // Checksum the whole association, not just the project. A damaged
    // owner, path or digest must never authorize an overwrite or deletion.
    fn checksum(&self) -> io::Result<String> {
        Ok(blake3::hash(&serde_json::to_vec(self)?).to_string())
    }
}

#[derive(Clone, Debug)]
struct Generation {
    candidate: RecoveryCandidate,
    digest: blake3::Hash,
    record: Option<Record>,
}

impl Generation {
    fn load(
        candidate: &RecoveryCandidate,
        codec: &dyn ParamCodec,
    ) -> io::Result<(Self, LoadedProject)> {
        let entry = &candidate.autosave;
        regular_dir(entry.path.parent().ok_or_else(invalid)?)?;
        regular_file(&entry.path)?;
        let bytes = fs::read(&entry.path)?;
        let digest = blake3::hash(&bytes);
        let record = if entry.legacy() {
            // A project-wide legacy origin.json is never evidence of origin
            // for a particular autosave. Recover it as an untitled copy.
            None
        } else {
            let path = entry.sidecar();
            regular_file(&path)?;
            let file = File::open(path)?;
            file.try_lock()?; // never offer a live editor's autosaves
            let mut json = Vec::new();
            (&file).take(128 * 1024).read_to_end(&mut json)?;
            let (record, checksum): (Record, String) = serde_json::from_slice(&json)?;
            if record.checksum()? != checksum
                || record.project != candidate.project
                || record.generation != entry.path.file_name().unwrap_or_default().to_string_lossy()
                || record.digest != digest.to_string()
            {
                return Err(invalid());
            }
            Some(record)
        };
        let loaded = decode_rizz(&bytes, codec).map_err(|_| invalid())?;
        if loaded.document.meta().id != candidate.project || loaded.read_only {
            return Err(invalid());
        }
        Ok((
            Self {
                candidate: candidate.clone(),
                digest,
                record,
            },
            loaded,
        ))
    }

    fn reload(&self, codec: &dyn ParamCodec) -> io::Result<LoadedProject> {
        let (current, loaded) = Self::load(&self.candidate, codec)?;
        if current.record != self.record || current.digest != self.digest {
            return Err(invalid());
        }
        Ok(loaded)
    }

    fn remove(&self) -> io::Result<()> {
        // Never operate on a stale path alone (e.g. a different writer has
        // since reused a timestamp while a recovery prompt was open).
        self.reload(&crate::NoCodec)?;
        let entry = &self.candidate.autosave;
        fs::remove_file(&entry.path)?;
        if self.record.is_some() {
            fs::remove_file(entry.sidecar())?;
        }
        Ok(())
    }

    fn origin(&self) -> Option<&Origin> {
        self.record.as_ref()?.origin.as_ref()
    }

    fn verified_origin(&self, codec: &dyn ParamCodec) -> Option<(&Path, SystemTime)> {
        let origin = self.origin()?;
        let (_, modified) = Origin::read(
            &origin.path,
            self.candidate.project,
            codec,
            Some(&origin.digest),
        )?;
        Some((&origin.path, modified))
    }
}

/// One owner per editor/project lifetime, including across Save As. Clone
/// into save workers. Dropping the last clone releases the leases; it never
/// erases recovery data. Call [`Self::clear`] only after a clean close.
#[derive(Clone, Debug)]
pub struct RecoverySession {
    dir: PathBuf,
    project: ProjectId,
    owner: Uuid,
    owned: Arc<Mutex<Vec<(Generation, File)>>>,
    #[cfg(test)]
    after_sidecar_sync: Option<fn()>,
}

impl RecoverySession {
    /// Does not create files until the first autosave.
    #[must_use]
    pub fn new(root: &Path, project: ProjectId) -> Self {
        Self {
            dir: recovery_dir(root, project),
            project,
            owner: Uuid::new_v4(),
            owned: Arc::default(),
            #[cfg(test)]
            after_sidecar_sync: None,
        }
    }

    /// Atomically publish a generation and retain the newest five of *this*
    /// session only. Pass the absolute current project path or `None` for an
    /// unsaved document. Unverifiable origins recover as untitled copies.
    /// Use [`Self::write_autosave_guarded`] if another editor can save the file.
    /// Call on a worker; holds no audio-thread resources.
    ///
    /// # Errors
    /// A wrong project, a sidecar failure or the underlying verified save error.
    pub fn write_autosave(
        &self,
        doc: &Document,
        ext: &Extensions,
        codec: &dyn ParamCodec,
        policy: &AutosavePolicy,
        now: SystemTime,
        source: Option<&Path>,
    ) -> Result<PathBuf, SaveError> {
        self.publish(doc, ext, codec, policy, now, source.map(|p| (p, None)))
    }

    /// Like [`Self::write_autosave`], but bind the source only if it matches
    /// the BLAKE3 hex digest of the revision opened or saved by this editor.
    /// Missing or mismatched origins still publish a recoverable untitled copy.
    ///
    /// # Errors
    /// As for [`Self::write_autosave`].
    pub fn write_autosave_guarded(
        &self,
        doc: &Document,
        ext: &Extensions,
        codec: &dyn ParamCodec,
        policy: &AutosavePolicy,
        now: SystemTime,
        source: Option<(&Path, &str)>,
    ) -> Result<PathBuf, SaveError> {
        let source = source.map(|(path, digest)| (path, Some(digest)));
        self.publish(doc, ext, codec, policy, now, source)
    }

    fn publish(
        &self,
        doc: &Document,
        ext: &Extensions,
        codec: &dyn ParamCodec,
        policy: &AutosavePolicy,
        now: SystemTime,
        source: Option<(&Path, Option<&str>)>,
    ) -> Result<PathBuf, SaveError> {
        if doc.meta().id != self.project {
            return Err(save_error(invalid()));
        }
        let mut owned = self.owned.lock().unwrap_or_else(|e| e.into_inner());
        let origin = source
            .and_then(|(path, digest)| Origin::read(path, self.project, codec, digest))
            .map(|(origin, _)| origin);
        let (entry, mut lease) = reserve(&self.dir, now).map_err(save_error)?;
        let mut generation = None;
        let result = save_atomic_checked(
            &entry.path,
            doc,
            ext,
            codec,
            &SaveOptions::with_format(FileFormat::Rizz),
            |bytes| {
                let digest = blake3::hash(bytes);
                let record = Record {
                    project: self.project,
                    owner: self.owner,
                    generation: entry
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    digest: digest.to_string(),
                    origin,
                };
                let checksum = record.checksum().map_err(save_error)?;
                let json =
                    serde_json::to_vec(&(&record, checksum)).map_err(|e| save_error(e.into()))?;
                lease
                    .write_all(&json)
                    .and_then(|()| lease.sync_all())
                    .map_err(save_error)?;
                lease.try_lock().map_err(|e| save_error(e.into()))?;
                #[cfg(test)]
                if let Some(pause) = self.after_sidecar_sync {
                    pause();
                }
                generation = Some(Generation {
                    candidate: RecoveryCandidate {
                        project: self.project,
                        autosave: entry.clone(),
                    },
                    digest,
                    record: Some(record),
                });
                Ok(())
            },
        );
        if let Err(error) = result {
            drop(lease);
            let _ = fs::remove_file(entry.sidecar());
            return Err(error);
        }
        if let Some(generation) = generation {
            owned.push((generation, lease));
        }
        if owned.len() > policy.retention() {
            let (old, lease) = owned.remove(0);
            drop(lease);
            let _ = old.remove();
        }
        Ok(entry.path)
    }

    /// Remove only verified generations published through this handle and
    /// its clones, then remove the project directory only if empty.
    ///
    /// # Errors
    /// An owned file changed, became inaccessible, or could not be removed.
    pub fn clear(&self) -> io::Result<()> {
        let mut owned = self.owned.lock().unwrap_or_else(|e| e.into_inner());
        if owned.is_empty() {
            return Ok(());
        }
        while let Some((generation, lease)) = owned.pop() {
            drop(lease);
            generation.remove()?;
        }
        remove_empty(&self.dir)
    }
}

/// A validated recovery prompt, bounded to the exact generations observed
/// during discovery. Keep it after restore until the recovered edits have
/// been safely saved or explicitly discarded.
#[derive(Clone, Debug)]
pub struct RecoveryOffer {
    latest: Generation,
    older: Vec<Generation>,
}

impl RecoveryOffer {
    /// Path and timestamp to display. Use [`Self::restore`] to actually open it.
    #[must_use]
    pub fn candidate(&self) -> &RecoveryCandidate {
        &self.latest.candidate
    }

    /// Revalidate the generation and its origin, returning the exact loaded
    /// snapshot and a verified save destination. `None` means require Save As.
    ///
    /// # Errors
    /// The autosave was removed, replaced or damaged after discovery.
    pub fn restore(&self, codec: &dyn ParamCodec) -> io::Result<(LoadedProject, Option<PathBuf>)> {
        let loaded = self.latest.reload(codec)?;
        let source = self
            .latest
            .verified_origin(codec)
            .filter(|(_, modified)| *modified < self.candidate().autosave.saved_at)
            .map(|(path, _)| path.to_owned());
        Ok((loaded, source))
    }

    /// Revalidate as for [`Self::restore`] and return the recorded revision
    /// for a subsequent guarded autosave, never a fresh hash of the path.
    #[must_use]
    pub fn verified_origin_digest(&self, path: &Path, codec: &dyn ParamCodec) -> Option<&str> {
        let (_, source) = self.restore(codec).ok()?;
        if source.as_deref() != Some(path) {
            return None;
        }
        Some(&self.latest.origin()?.digest)
    }

    /// Discard exactly the offered session/origin and its older verified
    /// generations. For legacy files with no owner only the displayed file
    /// is removed. Never follows a project-wide `origin.json`.
    ///
    /// # Errors
    /// A file changed or could not be removed.
    pub fn discard(&self) -> io::Result<()> {
        self.latest.remove()?;
        for old in &self.older {
            old.remove()?;
        }
        remove_empty(
            self.candidate()
                .autosave
                .path
                .parent()
                .ok_or_else(invalid)?,
        )
    }
}

/// Discover the newest valid inactive generation per project/session/origin,
/// newest first. A damaged entry or inaccessible subdirectory cannot mask
/// another candidate. Legacy files are offered without an overwrite path.
///
/// # Errors
/// The recovery root itself could not be listed. A missing root is empty.
pub fn scan_recovery(root: &Path, codec: &dyn ParamCodec) -> io::Result<Vec<RecoveryOffer>> {
    let mut offers = Vec::new();
    for project in project_dirs(root)? {
        let Ok(entries) = list_autosaves(root, project) else {
            continue;
        };
        let mut groups = BTreeMap::new();
        for autosave in entries.into_iter().rev() {
            let candidate = RecoveryCandidate { project, autosave };
            let Ok((generation, _)) = Generation::load(&candidate, codec) else {
                continue;
            };
            let owner = generation.record.as_ref().map(|r| r.owner);
            let key = (owner, generation.origin().map(|o| o.path.clone()));
            let group = groups.entry(key).or_insert_with(Vec::new);
            if owner.is_some() || group.is_empty() {
                group.push(generation);
            }
        }
        for mut generations in groups.into_values() {
            let latest = generations.remove(0);
            if latest
                .verified_origin(codec)
                .is_some_and(|(_, modified)| latest.candidate.autosave.saved_at <= modified)
            {
                continue;
            }
            offers.push(RecoveryOffer {
                latest,
                older: generations,
            });
        }
    }
    offers.sort_by_key(|offer| std::cmp::Reverse(offer.candidate().autosave.saved_at));
    Ok(offers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NoCodec, save_atomic};
    use rizz_core::ProjectMeta;
    use std::process::Command;
    use std::time::{Duration, Instant};

    #[test]
    fn kill_between_sidecar_and_publication() {
        const CHILD: &str = "RIZZ_TEST_GENERATION_CHILD";
        let base = std::env::temp_dir().join("rizz-persist-tests");
        if let Ok(token) = std::env::var(CHILD) {
            let id = Uuid::parse_str(&token).unwrap();
            let dir = base.join(id.to_string());
            assert_eq!(
                dir.canonicalize().unwrap(),
                std::env::current_dir().unwrap().canonicalize().unwrap()
            );
            let project = ProjectId::new();
            let doc = Document::new(ProjectMeta::new(
                project,
                "Copy",
                "2026-12-11T10:00:00Z",
                "0.1.0",
            ));
            let mut owner = RecoverySession::new(&dir, project);
            let ext = Extensions::default();
            for (n, name) in ["A.rizz", "B.rizz"].into_iter().enumerate() {
                let path = dir.join(name);
                save_atomic(&path, &doc, &ext, &NoCodec, &SaveOptions::default()).unwrap();
                if n == 1 {
                    owner.after_sidecar_sync = Some(|| {
                        fs::write("ready", []).unwrap();
                        std::thread::sleep(Duration::from_secs(30));
                    });
                }
                owner
                    .write_autosave(
                        &doc,
                        &ext,
                        &NoCodec,
                        &AutosavePolicy::default(),
                        SystemTime::now() + Duration::from_secs(60),
                        Some(&path),
                    )
                    .unwrap();
            }
            panic!("writer was not killed");
        }
        let token = Uuid::new_v4().to_string();
        let dir = base.join(&token);
        fs::create_dir_all(&dir).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("autosave::session::tests::kill_between_sidecar_and_publication")
            .current_dir(&dir)
            .env(CHILD, token)
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while !dir.join("ready").exists() {
            assert!(child.try_wait().unwrap().is_none());
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("writer failed to reach the sidecar sync");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let originals = ["A.rizz", "B.rizz"].map(|name| fs::read(dir.join(name)).unwrap());
        let active = scan_recovery(&dir, &NoCodec).unwrap();
        // Cleanup in a second process must not disturb this live writer,
        // even though the complete staged bytes have already been synced.
        let project_dir = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .find(|e| e.path().is_dir())
            .unwrap()
            .path();
        let staged = fs::read_dir(&project_dir)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .unwrap()
            .path();
        let name = staged.file_name().unwrap().to_string_lossy();
        let target = project_dir.join(name.split_once(".tmp-").unwrap().0);
        let active_removed = crate::save::cleanup_temp_files(&target).unwrap();
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());
        assert!(active.is_empty());
        assert_eq!(active_removed, 0);
        assert!(staged.is_file());
        assert_eq!(crate::save::cleanup_temp_files(&target).unwrap(), 1);
        assert!(!staged.exists());
        let offers = scan_recovery(&dir, &NoCodec).unwrap();
        assert_eq!(offers.len(), 1);
        assert_eq!(
            offers[0].restore(&NoCodec).unwrap().1,
            Some(dir.join("A.rizz"))
        );
        assert_eq!(
            ["A.rizz", "B.rizz"].map(|name| fs::read(dir.join(name)).unwrap()),
            originals
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
