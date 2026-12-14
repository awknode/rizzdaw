//! Session-local permission to replace a project. Only explicit New and Save As
//! may adopt a target; opening a path (even the same path) grants no permission.

use super::Controller;
use anyhow::Result;

#[cfg(unix)]
pub use guarded::SaveTarget;

// Stable std does not expose file IDs and hard-link counts everywhere.
#[cfg(not(unix))]
pub struct SaveTarget(());

#[cfg(not(unix))]
impl SaveTarget {
    pub(super) fn adopt_snapshot(
        ctl: &Controller,
        _: std::sync::Arc<rizz_core::Document>,
    ) -> Result<Self> {
        Self::adopt(ctl)
    }
    pub fn adopt(_: &Controller) -> Result<Self> {
        anyhow::bail!("Cannot verify file identity here; use Save As")
    }

    pub fn save(&mut self, _: &mut Controller) -> Result<()> {
        anyhow::bail!("Use Save As")
    }
}

#[cfg(unix)]
mod guarded {
    use std::fs::{self, File, Metadata};
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Weak};

    use anyhow::{Context, ensure};
    use rizz_core::{Document, ProjectId};
    use rizz_media::MediaCache;
    use rizz_persist::paths::hash_file;

    use super::super::project;
    use super::{Controller, Result};

    const STALE: &str = "Project changed, moved or linked; use Save As";

    pub struct SaveTarget {
        path: PathBuf,
        // Each Open creates a distinct cache, even for an identical document.
        session: Weak<MediaCache>,
        saved: Arc<Document>,
        generation: Generation,
    }

    struct Generation {
        // Pin the inode: deleting and recreating identical bytes must not pass
        // even if the filesystem would otherwise recycle its inode number.
        file: File,
        stamp: Metadata,
        digest: String,
    }

    impl Generation {
        fn capture(path: &Path, saved: &Arc<Document>) -> Result<Self> {
            ensure!(fs::symlink_metadata(path)?.is_file(), STALE);
            let file = File::open(path)?;
            let stamp = file.metadata()?;
            let digest = hash_file(path)?;
            let generation = Self {
                file,
                stamp,
                digest,
            };
            ensure!(project::read_preserving(path)?.document == *saved, STALE);
            generation.check(path)?;
            Ok(generation)
        }

        fn check_identity(&self, path: &Path) -> Result<()> {
            let m = fs::symlink_metadata(path)?;
            ensure!(
                m.is_file()
                    && m.nlink() == 1
                    && !m.permissions().readonly()
                    && m.dev() == self.stamp.dev()
                    && m.ino() == self.stamp.ino()
                    && m.len() == self.stamp.len()
                    && m.modified()? == self.stamp.modified()?
                    && m.ctime() == self.stamp.ctime()
                    && m.ctime_nsec() == self.stamp.ctime_nsec()
                    && rizz_persist::paths::canonical_path(path)? == path,
                STALE
            );
            Ok(())
        }

        fn check(&self, path: &Path) -> Result<()> {
            self.check_identity(path)?;
            ensure!(hash_file(path)? == self.digest, STALE);
            self.check_identity(path)
        }
    }

    impl SaveTarget {
        /// Call only after successful create-new publication, never on Open.
        pub fn adopt(ctl: &Controller) -> Result<Self> {
            Self::adopt_snapshot(ctl, ctl.project().clone())
        }
        pub(in crate::controller) fn adopt_snapshot(
            ctl: &Controller,
            saved: Arc<Document>,
        ) -> Result<Self> {
            let path = ctl.source();
            ensure!(
                !ctl.undo_stack().is_dirty()
                    && path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("rizz")),
                STALE
            );
            Ok(Self {
                path: path.to_owned(),
                session: Arc::downgrade(&ctl.audio.cache),
                generation: Generation::capture(path, &saved).context(STALE)?,
                saved,
            })
        }

        pub fn save(&mut self, ctl: &mut Controller) -> Result<()> {
            ctl.commit_plugin_changes()?;
            project::admission(ctl.project(), ctl.render_rate(), ctl.source())?;
            ensure!(
                self.path == ctl.source() && self.session.ptr_eq(&Arc::downgrade(&ctl.audio.cache)),
                STALE
            );
            let path = &self.path;
            self.generation.check(path).context(STALE)?;
            let saved = ctl.captured_project()?;
            if !ctl.undo_stack().is_dirty() && saved == self.saved {
                return Ok(());
            }

            // Both generations go through the shipping verified atomic writer
            // and create-new publication. Keep backups as independent siblings
            // so relative media still resolves and old file handles cannot edit them.
            let backup = path.with_file_name(format!("Rune Backup {}.rizz", ProjectId::new()));
            project::publish(path, &backup, &self.saved, ctl.extensions())?;
            let staged = ctl.publish_snapshot(
                &path.with_file_name(format!(".rune-save-{}.rizz", ProjectId::new())),
                &saved,
            )?;
            let mut next = Generation::capture(&staged, &saved)?;
            let dir = File::open(path.parent().context(STALE)?)?;
            dir.sync_all()?;

            // std rename is not compare-and-swap. Keep all slow work outside
            // the final check/rename window. Never unlink an untrusted path on
            // failure: a verified staged copy may remain for recovery.
            ensure!(hash_file(&backup)? == self.generation.digest, STALE);
            self.generation.check(path).context(STALE)?;
            next.check_identity(&staged)?;
            self.generation.check_identity(path)?;
            fs::rename(&staged, path)?;
            dir.sync_all()?;
            // Rename changes ctime. Refresh only from the pinned staged file.
            next.stamp = next.file.metadata()?;
            next.check(path).context(STALE)?;
            self.generation = next;
            self.saved = saved;
            ctl.history.mark_saved();
            Ok(())
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use rizz_core::ProjectId;
    use std::fs;
    use std::path::PathBuf;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Result<Self> {
            let dir = std::env::temp_dir().join(format!("rune-save-{}", ProjectId::new()));
            fs::create_dir(&dir)?;
            Ok(Self(dir))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn save_as_keeps_original_and_independent_backup_and_advances_history() -> Result<()> {
        let folder = Folder::new()?;
        let original = Controller::create(&folder.0.join("original.rizz"))?;
        let before = fs::read(&original)?;
        let mut ctl = Controller::open(&original, true)?;
        ctl.save_as(&folder.0.join("working.rizz"))?;
        let mut target = SaveTarget::adopt(&ctl)?;
        ctl.set_pan(ctl.project().tracks()[0].id(), 0.5)?;
        target.save(&mut ctl)?;
        assert!(!ctl.undo_stack().is_dirty());
        assert_eq!(
            super::super::project::load(ctl.source())?.document,
            *ctl.project()
        );
        let backup = fs::read_dir(&folder.0)?
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with("Rune Backup "))
            .unwrap();
        assert_eq!(fs::read(backup.path())?, before);
        assert!(ctl.undo()? && ctl.undo_stack().is_dirty());
        target.save(&mut ctl)?;
        assert_eq!(fs::read(ctl.source())?, before);
        assert_eq!(fs::read(original)?, before);
        Ok(())
    }

    #[test]
    fn same_length_external_edit_keeps_disk_and_dirty_history() -> Result<()> {
        let folder = Folder::new()?;
        let path = Controller::create(&folder.0.join("new.rizz"))?;
        let mut ctl = Controller::open(&path, true)?;
        let mut target = SaveTarget::adopt(&ctl)?;
        ctl.set_pan(ctl.project().tracks()[0].id(), 0.25)?;
        let mut changed = fs::read(&path)?;
        changed[0] ^= 1;
        fs::write(&path, &changed)?;
        assert!(target.save(&mut ctl).is_err());
        assert!(ctl.undo_stack().is_dirty());
        assert_eq!(fs::read(&path)?, changed);
        Ok(())
    }

    #[test]
    fn reject_reopened_session_missing_alias_and_replacement() -> Result<()> {
        let folder = Folder::new()?;
        let path = Controller::create(&folder.0.join("new.rizz"))?;
        let mut ctl = Controller::open(&path, true)?;
        let mut target = SaveTarget::adopt(&ctl)?;
        let mut reopened = Controller::open(&path, true)?;
        assert!(target.save(&mut reopened).is_err());
        ctl.set_pan(ctl.project().tracks()[0].id(), -0.5)?;
        assert!(SaveTarget::adopt(&ctl).is_err());
        let moved = path.with_file_name("moved.rizz");
        fs::rename(&path, &moved)?;
        assert!(target.save(&mut ctl).is_err());
        assert!(!path.exists());
        std::os::unix::fs::symlink(&moved, &path)?;
        assert!(target.save(&mut ctl).is_err());
        fs::remove_file(&path)?;
        fs::hard_link(&moved, &path)?;
        assert!(target.save(&mut ctl).is_err());
        fs::remove_file(&path)?;
        fs::copy(&moved, &path)?;
        assert!(target.save(&mut ctl).is_err());
        assert_eq!(fs::read(&path)?, fs::read(moved)?);
        assert!(ctl.undo_stack().is_dirty());
        Ok(())
    }
}
