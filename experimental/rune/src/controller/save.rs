//! Session-local permission to replace a project. A target may be adopted by
//! New, Save As, or a verified Open whose in-memory document provably matches
//! the file bytes: adoption re-reads the file, compares the parsed document
//! and pins it against outside writers. Interchange input, read-only files
//! and migrated documents fail closed and keep the explicit Save As flow.

use super::Controller;
use anyhow::Result;

#[cfg(any(unix, windows))]
pub use guarded::SaveTarget;

// Stable std does not expose file IDs and hard-link counts everywhere.
#[cfg(not(any(unix, windows)))]
pub struct SaveTarget(());

#[cfg(not(any(unix, windows)))]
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

#[cfg(any(unix, windows))]
mod guarded {
    use std::fs::{self, File, Metadata};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Weak};

    use anyhow::{Context, ensure};
    use rizz_core::{Document, ProjectId};
    use rizz_persist::paths::hash_file;

    use super::super::project;
    use super::{Controller, Result};

    const STALE: &str = "Project changed, moved or linked; use Save As";

    /// Open the target so it stays verifiable for the session.
    ///
    /// Unix pins the inode: an open handle keeps it from being recycled, and
    /// dev/ino plus link count, timestamps and content digest detect any
    /// outside interference after the fact.
    ///
    /// Windows instead *prevents* interference: sharing the file for reading
    /// only means no other open can write it and the name cannot be renamed,
    /// deleted or replaced while the pin is held. NTFS hard links cannot
    /// weaken this because sharing is enforced per file object, not per
    /// name. Filesystems that ignore share modes (some network drives) fall
    /// back to the same detection as Unix through the digest checks.
    #[cfg(unix)]
    fn pin(path: &Path) -> Result<File> {
        Ok(File::open(path)?)
    }

    #[cfg(windows)]
    fn pin(path: &Path) -> Result<File> {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        Ok(fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)?)
    }

    pub struct SaveTarget {
        path: PathBuf,
        // The output device may replace the cache without reopening the song.
        session: Weak<()>,
        saved: Arc<Document>,
        generation: Generation,
        // Dropped only inside the rename critical section; see save().
        #[cfg(windows)]
        pin: Option<File>,
    }

    struct Generation {
        // Pin the inode: deleting and recreating identical bytes must not pass
        // even if the filesystem would otherwise recycle its inode number.
        // Windows prevents writes through the target pin instead, so staged
        // generations only need the metadata and digest.
        #[cfg(unix)]
        file: File,
        stamp: Metadata,
        digest: String,
    }

    impl Generation {
        fn capture(path: &Path, saved: &Arc<Document>) -> Result<Self> {
            ensure!(fs::symlink_metadata(path)?.is_file(), STALE);
            #[cfg(unix)]
            let file = pin(path)?;
            #[cfg(unix)]
            let stamp = file.metadata()?;
            // Generations are pinned through the target's share-pin instead;
            // the staged file is short-lived and verified by digest.
            #[cfg(windows)]
            let stamp = fs::metadata(path)?;
            let digest = hash_file(path)?;
            let generation = Self {
                #[cfg(unix)]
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
                    && !m.permissions().readonly()
                    && m.len() == self.stamp.len()
                    && m.modified()? == self.stamp.modified()?
                    && self.platform_identity(&m)
                    && rizz_persist::paths::canonical_path(path)? == path,
                STALE
            );
            Ok(())
        }

        #[cfg(unix)]
        fn platform_identity(&self, m: &Metadata) -> bool {
            use std::os::unix::fs::MetadataExt;
            m.nlink() == 1
                && m.dev() == self.stamp.dev()
                && m.ino() == self.stamp.ino()
                && m.ctime() == self.stamp.ctime()
                && m.ctime_nsec() == self.stamp.ctime_nsec()
        }

        // The share-pin prevents modification, hard-link aliased or not, so a
        // link count adds nothing; size and mtime remain as defense in depth
        // for filesystems that do not enforce sharing.
        #[cfg(windows)]
        fn platform_identity(&self, _: &Metadata) -> bool {
            true
        }

        fn check(&self, path: &Path) -> Result<()> {
            self.check_identity(path)?;
            ensure!(hash_file(path)? == self.digest, STALE);
            self.check_identity(path)
        }
    }

    impl SaveTarget {
        /// Call only when the in-memory document verifiably matches the file
        /// bytes: after create-new publication or a freshly verified open.
        pub fn adopt(ctl: &Controller) -> Result<Self> {
            let name = ctl
                .source()
                .file_name()
                .and_then(|s| s.to_str())
                .context(STALE)?;
            let name = name.to_ascii_lowercase();
            ensure!(
                !name.contains(".rune_")
                    && !name.starts_with(".rune-")
                    && !name.starts_with("rune backup ")
                    && !name.starts_with("autosave-"),
                STALE
            );
            let opened = ctl.history.opened_digest.as_ref().context(STALE)?;
            let target = Self::adopt_snapshot(ctl, ctl.project().clone())?;
            ensure!(&target.generation.digest == opened, STALE);
            Ok(target)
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
            // On Windows pin before capture so even an equal-size replacement
            // cannot slip between the last digest check and acquiring the pin.
            #[cfg(windows)]
            let pin = Some(pin(path).context(STALE)?);
            Ok(Self {
                path: path.to_owned(),
                session: Arc::downgrade(&ctl.history.save_session),
                generation: Generation::capture(path, &saved).context(STALE)?,
                #[cfg(windows)]
                pin,
                saved,
            })
        }

        pub fn save(&mut self, ctl: &mut Controller) -> Result<()> {
            ctl.commit_plugin_changes()?;
            project::admission(ctl.project(), ctl.render_rate(), ctl.source())?;
            ensure!(
                self.path == ctl.source()
                    && self
                        .session
                        .ptr_eq(&Arc::downgrade(&ctl.history.save_session)),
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
            #[cfg(unix)]
            let dir = File::open(path.parent().context(STALE)?)?;
            #[cfg(unix)]
            dir.sync_all()?;

            // std rename is not compare-and-swap. Keep all slow work outside
            // the final check/rename window. Never unlink an untrusted path on
            // failure: a verified staged copy may remain for recovery.
            ensure!(hash_file(&backup)? == self.generation.digest, STALE);
            let _guard = rizz_persist::save::try_guard_replacement(path, &self.generation.digest)
                .context(STALE)?;
            next.check_identity(&staged)?;
            self.generation.check_identity(path)?;
            #[cfg(windows)]
            {
                // The pin blocks our own replace: renaming over the target and
                // renaming the pinned staged file both need delete sharing.
                // The window is microscopic, the staged content is verified
                // above and the digest is re-verified on the re-pinned target.
                drop(self.pin.take());
                fs::rename(&staged, path)?;
                self.pin = Some(pin(path)?);
                // Rename keeps the staged file's own write time, so refresh the
                // identity stamp before trusting comparisons again.
                next.stamp = fs::metadata(path)?;
                next.check(path).context(STALE)?;
            }
            #[cfg(unix)]
            {
                fs::rename(&staged, path)?;
                dir.sync_all()?;
                // Rename changes ctime. Refresh only from the pinned staged file.
                next.stamp = next.file.metadata()?;
                next.check(path).context(STALE)?;
            }
            self.generation = next;
            self.saved = saved;
            ctl.history.mark_saved();
            Ok(())
        }
    }
}

#[cfg(all(test, any(unix, windows)))]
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
    fn reopened_original_respects_busy_writer_then_saves_and_reopens() -> Result<()> {
        let folder = Folder::new()?;
        let path = Controller::create(&folder.0.join("song.rizz"))?;
        let original = fs::read(&path)?;
        let mut ctl = Controller::open_preserving(&path, true)?;
        let mut target = SaveTarget::adopt(&ctl)?;
        ctl.set_pan(ctl.project().tracks()[0].id(), 0.5)?;
        let digest = rizz_persist::paths::hash_file(&path)?;
        let writer = rizz_persist::save::try_guard_replacement(&path, &digest)?;
        assert!(target.save(&mut ctl).is_err(), "overrode the active writer");
        assert!(ctl.undo_stack().is_dirty());
        assert_eq!(fs::read(&path)?, original);
        drop(writer);
        target.save(&mut ctl)?;
        assert!(!ctl.undo_stack().is_dirty());
        assert_eq!(Controller::open(&path, true)?.project(), ctl.project());
        assert!(ctl.save_as(&path).is_err());
        Ok(())
    }

    #[test]
    fn reopened_recovery_and_backup_inputs_are_never_save_targets() -> Result<()> {
        let folder = Folder::new()?;
        let path = Controller::create(&folder.0.join("song.rizz"))?;
        let id = ProjectId::new();
        for name in [
            format!("song.rizz.rune_{id}_172800_{id}.rizz"),
            format!("Rune Backup {id}.rizz"),
            format!(".rune-save-{id}.rizz"),
            "autosave-20261217T201500000Z.rizz".into(),
        ] {
            let copy = folder.0.join(&name);
            fs::copy(&path, &copy)?;
            let ctl = Controller::open_preserving(&copy, true)?;
            assert!(SaveTarget::adopt(&ctl).is_err(), "adopted {name}");
        }
        Ok(())
    }

    #[test]
    fn reopened_equal_document_different_bytes_does_not_gain_permission() -> Result<()> {
        let folder = Folder::new()?;
        let path = Controller::create(&folder.0.join("song.rizz"))?;
        let original = fs::read(&path)?;
        let ctl = Controller::open(&path, true)?;
        let json = rizz_persist::project::to_json_bytes(
            ctl.project(),
            ctl.extensions(),
            &super::super::project::Builtins,
            true,
        )?;
        fs::write(&path, json)?;
        let changed = Controller::open_preserving(&path, true)?;
        assert_eq!(changed.project(), ctl.project());
        assert!(SaveTarget::adopt(&ctl).is_err(), "adopted different bytes");
        fs::write(&path, original)?;
        assert!(SaveTarget::adopt(&changed).is_err());
        Ok(())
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

    #[cfg(unix)]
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

    // The share-pin prevents the outside write itself, so the save goes
    // through: nothing about the file ever changed.
    #[cfg(windows)]
    #[test]
    fn pinned_target_blocks_external_edit_and_save_proceeds() -> Result<()> {
        let folder = Folder::new()?;
        let path = Controller::create(&folder.0.join("new.rizz"))?;
        let mut ctl = Controller::open(&path, true)?;
        let mut target = SaveTarget::adopt(&ctl)?;
        ctl.set_pan(ctl.project().tracks()[0].id(), 0.25)?;
        assert!(fs::write(&path, b"corrupted").is_err());
        assert!(fs::rename(&path, path.with_file_name("moved.rizz")).is_err());
        assert!(fs::remove_file(&path).is_err());
        target.save(&mut ctl)?;
        assert!(!ctl.undo_stack().is_dirty());
        assert_eq!(super::super::project::load(&path)?.document, *ctl.project());
        Ok(())
    }

    #[test]
    fn guarded_save_survives_output_clock_replacement_but_not_reopen() -> Result<()> {
        use rizz_audio_io::fake::{FakeBackend, FakeDevice};
        let folder = Folder::new()?;
        let path = Controller::create(&folder.0.join("session.rizz"))?;
        let mut ctl = Controller::open_preserving(&path, true)?;
        let mut target = SaveTarget::adopt(&ctl)?;
        assert_eq!(ctl.render_rate(), 48_000);
        let old = std::sync::Arc::downgrade(&ctl.audio.cache);
        let backend = FakeBackend::new();
        backend.add_device(FakeDevice::new("usb", "USB"));
        backend.set_default(Some("usb"));
        backend.set_device_rate("usb", 44_100);
        ctl.replace_output(
            Some(rizz_audio_io::AudioSettings {
                sample_rate: Some(44_100),
                ..Default::default()
            }),
            Box::new(backend),
        )?;
        assert_eq!(ctl.render_rate(), 44_100);
        assert!(!old.ptr_eq(&std::sync::Arc::downgrade(&ctl.audio.cache)));
        let id = ctl.project().tracks()[0].id();
        ctl.set_pan(id, 0.25)?;
        assert!(ctl.undo()? && ctl.redo()?);
        target.save(&mut ctl)?;
        assert!(!ctl.undo_stack().is_dirty());
        let mut reopened = Controller::open_preserving(&path, true)?;
        assert_eq!(reopened.project().track(id).unwrap().pan(), 0.25);
        reopened.set_pan(id, -0.5)?;
        assert!(target.save(&mut reopened).is_err());
        assert!(reopened.undo_stack().is_dirty());
        assert_eq!(Controller::open(&path, true)?.project(), ctl.project());
        Ok(())
    }

    #[test]
    fn reject_reopened_session_and_dirty_adoption() -> Result<()> {
        let folder = Folder::new()?;
        let path = Controller::create(&folder.0.join("new.rizz"))?;
        let mut ctl = Controller::open(&path, true)?;
        let mut target = SaveTarget::adopt(&ctl)?;
        let mut reopened = Controller::open(&path, true)?;
        assert!(target.save(&mut reopened).is_err());
        ctl.set_pan(ctl.project().tracks()[0].id(), -0.5)?;
        assert!(SaveTarget::adopt(&ctl).is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn reject_missing_alias_and_replacement() -> Result<()> {
        let folder = Folder::new()?;
        let path = Controller::create(&folder.0.join("new.rizz"))?;
        let mut ctl = Controller::open(&path, true)?;
        let mut target = SaveTarget::adopt(&ctl)?;
        // A refused save must preserve a real pending change. Adopting a new
        // document starts clean and the filesystem operations below aren't edits.
        assert!(!ctl.undo_stack().is_dirty());
        ctl.set_pan(ctl.project().tracks()[0].id(), 0.25)?;
        assert!(ctl.undo_stack().is_dirty());
        let edited = ctl.project().clone();
        let moved = path.with_file_name("moved.rizz");
        fs::rename(&path, &moved)?;
        assert!(target.save(&mut ctl).is_err());
        assert!(ctl.undo_stack().is_dirty());
        assert!(!path.exists());
        std::os::unix::fs::symlink(&moved, &path)?;
        assert!(target.save(&mut ctl).is_err());
        assert!(ctl.undo_stack().is_dirty());
        fs::remove_file(&path)?;
        fs::hard_link(&moved, &path)?;
        assert!(target.save(&mut ctl).is_err());
        assert!(ctl.undo_stack().is_dirty());
        fs::remove_file(&path)?;
        fs::copy(&moved, &path)?;
        assert!(target.save(&mut ctl).is_err());
        assert_eq!(fs::read(&path)?, fs::read(moved)?);
        assert!(std::sync::Arc::ptr_eq(ctl.project(), &edited));
        assert!(ctl.undo_stack().is_dirty());
        Ok(())
    }
}
