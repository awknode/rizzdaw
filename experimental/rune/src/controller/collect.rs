//! Portable copies. Only media paths change; never rebase the live undo stack.
use super::{DocumentController, generated, project};
use anyhow::{Context, Result, bail, ensure};
use rizz_core::{Document, ProjectId};
use rizz_media::{ImportOptions, import::VerifiedSnapshot};
use rizz_persist::{
    Extensions,
    collect::{media_dir_for, project_name},
    paths::{MediaLocation, canonical_path, hash_file, relocate_media, resolve_verified_media},
};
use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

impl DocumentController {
    /// Blocking copy of the current snapshot, including unsaved edits. The user
    /// chooses the parent, never a directory whose contents we can overwrite.
    pub fn collect_copy(&self, parent: &Path) -> Result<PathBuf> {
        ensure!(
            !self.plugin_changes_pending(),
            "Wait for pending plugin changes before collecting"
        );
        let doc = self.captured_project()?;
        let source = self.source();
        let ext = self.extensions();
        let rate = self.render_rate();
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("rune-collect".into())
                .spawn_scoped(scope, move || collect(&doc, source, ext, parent, rate))?
                .join()
                .map_err(|_| anyhow::anyhow!("Collect worker failed"))?
        })
    }
}

// The project link is published last. Skip folders without it (including
// interrupted attempts), but never reuse their contents or bypass a finished copy.
fn reserve_folder(parent: &Path, name: &str) -> Result<PathBuf> {
    let parent = canonical_path(parent)?;
    ensure!(parent.to_str().is_some(), "Collect path must be UTF-8");
    for n in 1..=1000 {
        let dir = parent.join(if n == 1 {
            format!("{name} Collected")
        } else {
            format!("{name} Collected {n}")
        });
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                ensure!(
                    plain_directory(&dir)?
                        && matches!(fs::symlink_metadata(dir.join(format!("{name}.rizz"))),
                            Err(e) if e.kind() == ErrorKind::NotFound),
                    "Destination already exists: {}",
                    dir.display()
                );
            }
            Err(e) => {
                return Err(e).with_context(|| format!("Cannot create new {}", dir.display()));
            }
        }
    }
    bail!("Too many incomplete copies · choose another parent folder")
}

fn plain_directory(path: &Path) -> Result<bool> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Ok(false); // junction or other reparse point
        }
    }
    Ok(meta.is_dir() && canonical_path(path)? == path)
}

fn independent_file(path: &Path) -> Result<bool> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // A hard link to the input passes a hash comparison but editing the
        // input later would also edit the supposedly independent copy.
        if meta.nlink() != 1 {
            return Ok(false);
        }
    }
    Ok(generated::regular(&meta))
}

// The staged pathname may have been replaced during verification. Only link
// or clean up the regular file whose bytes we actually decoded.
struct Stage {
    path: PathBuf,
    pin: File,
    digest: String,
    #[cfg(windows)]
    creator: Option<File>,
}

impl Stage {
    fn prepare(target: &Path, copy: &Document, ext: &Extensions) -> Result<Self> {
        let stage = Self::write_generation(target, copy, ext)?;
        stage.verify(copy, ext)?;
        Ok(stage)
    }

    fn write_generation(target: &Path, copy: &Document, ext: &Extensions) -> Result<Self> {
        // publish_generation returns a name and digest, but opening that name
        // afterwards could pin somebody else's byte-identical replacement.
        // Pin the file at exclusive creation, before any readback by name.
        let processors = rizz_engine::DspProcessorFactory::new();
        let forge = rizzdaw_cli::forge::ProjectForge::new(target, &project::Builtins, &processors);
        let bytes = rizz_persist::encode_rizz(copy, ext, &forge)?;
        let digest = blake3::hash(&bytes).to_string();
        let dir = target.parent().context("Missing collection folder")?;
        ensure!(plain_directory(dir)?, "Collection folder redirected");
        let path = dir.join(format!(".rune-{}.rizz", ProjectId::new()));
        let mut options = File::options();
        #[cfg(windows)]
        {
            // Scratch has no dev/ino on Windows. Deny delete sharing so an
            // equal-length replacement cannot inherit the old creation time.
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0x1 | 0x2); // FILE_SHARE_READ | FILE_SHARE_WRITE
        }
        let mut creator = options.write(true).create_new(true).open(&path)?;
        creator.write_all(&bytes)?;
        creator.sync_all()?;
        #[cfg(windows)]
        let pin = {
            let pin = File::open(&path)?;
            generated::Scratch::verify_file(&creator, &path)?;
            pin
        };
        #[cfg(not(windows))]
        let pin = creator;
        Ok(Self {
            path,
            pin,
            digest,
            #[cfg(windows)]
            creator: Some(creator),
        })
    }

    fn verify(&self, copy: &Document, ext: &Extensions) -> Result<()> {
        generated::Scratch::verify_file(&self.pin, &self.path)?;
        let (loaded, observed) = project::read_session(&self.path, true)?;
        ensure!(
            observed.as_ref() == Some(&self.digest),
            "Collected project replaced before verification"
        );
        // Retain save_atomic's wire round-trip check as well as Collect's
        // stricter snapshot equality. Opaque fields must survive on their own.
        let processors = rizz_engine::DspProcessorFactory::new();
        let forge =
            rizzdaw_cli::forge::ProjectForge::new(&self.path, &project::Builtins, &processors);
        let reencoded =
            rizz_persist::project::to_json_value(&loaded.document, &Extensions::default(), &forge)?;
        ensure!(
            *loaded.document == *copy
                && reencoded == rizz_persist::project::to_json_value(copy, ext, &forge)?,
            "Cannot preserve all project fields in the collected copy"
        );
        generated::Scratch::verify_file(&self.pin, &self.path)
    }

    fn check(&mut self) -> Result<()> {
        generated::Scratch::verify_file(&self.pin, &self.path)?;
        ensure!(
            hash_file(&self.path)? == self.digest,
            "Collected project changed during verification"
        );
        // Only release delete sharing for our own link/unlink, after the
        // slow digest check. The overlapping read pin stays open throughout.
        #[cfg(windows)]
        drop(self.creator.take());
        generated::Scratch::verify_file(&self.pin, &self.path)
    }

    fn publish(mut self, target: &Path, copy: &Document) -> Result<()> {
        let dir = target.parent().context("Missing collection folder")?;
        let media_dir = media_dir_for(target);
        ensure!(
            plain_directory(dir)? && plain_directory(&media_dir)?,
            "Collection folder redirected"
        );
        // Recheck all bytes after the last decode. Never permit absolute-path
        // fallback to hide a missing or redirected member of the portable set.
        for media in copy.media().values() {
            let relative = media
                .path_relative()
                .context("Missing portable media path")?;
            let path = dir.join(relative);
            ensure!(
                Path::new(relative).is_relative()
                    && path.parent() == Some(media_dir.as_path())
                    && path == Path::new(media.path_absolute())
                    && independent_file(&path)?
                    && hash_file(&path)? == media.content_hash().as_str(),
                "Collected media failed verification: {}",
                path.display()
            );
        }
        self.check()?;
        ensure!(
            plain_directory(dir)? && plain_directory(&media_dir)? && independent_file(&self.path)?,
            "Collection folder or project redirected during verification"
        );
        generated::Scratch::verify_file(&self.pin, &self.path)?;
        fs::hard_link(&self.path, target).context("Publishing collected project")?;
        generated::Scratch::verify_file(&self.pin, target)
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if self.check().is_ok() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn collect(
    doc: &Document,
    source: &Path,
    ext: &Extensions,
    parent: &Path,
    rate: u32,
) -> Result<PathBuf> {
    let name = project_name(source);
    // Admission verifies the complete table, accounting for session-owned
    // deferred prints without publishing them on an invalid request.
    let limit = project::admission(doc, rate, source)?;
    let dir = reserve_folder(parent, &name)?;
    let target = dir.join(format!("{name}.rizz"));
    let media_dir = media_dir_for(&target);
    (|| -> Result<()> {
        ensure!(plain_directory(&dir)?, "Collection folder redirected");
        fs::create_dir(&media_dir)?;
        super::drums::pending(doc)?.publish()?;
        let mut copy = doc.clone();
        for media in doc.media().values() {
            let path = match resolve_verified_media(media, Some(source))? {
                MediaLocation::Relative(p) | MediaLocation::Absolute(p) => p,
                MediaLocation::Missing => bail!("Missing media: {}", media.path_absolute()),
            };
            // Capture again after preflight. Only write the exact verified bytes,
            // never re-encode PCM or reopen a path between the check and the copy.
            let snapshot = VerifiedSnapshot::capture(&path, media, limit)?;
            let mut dest = media_dir.join(media.id().to_string());
            if let Some(suffix) = path.extension() {
                dest.set_extension(suffix);
            }
            ensure!(dest.to_str().is_some(), "Media path must be UTF-8");
            ensure!(
                plain_directory(&media_dir)?,
                "Collection media folder redirected"
            );
            let mut file = File::create_new(&dest)?;
            file.write_all(snapshot.bytes())?;
            file.sync_all()?;
            drop(snapshot);
            generated::Scratch::verify_file(&file, &dest)?;
            // A matching hash alone does not prove the saved frame count,
            // channels or rate can be reopened. Exercise the real import path
            // one member at a time, without populating a second project cache.
            VerifiedSnapshot::capture(&dest, media, limit)?
                .import(ImportOptions {
                    engine_rate: Some(rate),
                    ..Default::default()
                })
                .with_context(|| format!("Cannot reopen collected audio: {}", dest.display()))?;
            copy = relocate_media(&copy, media.id(), &dest, Some(&target));
        }
        #[cfg(unix)]
        File::open(&media_dir)?.sync_all()?;

        ensure!(plain_directory(&dir)?, "Collection folder redirected");
        Stage::prepare(&target, &copy, ext)?.publish(&target, &copy)
    })()
    .with_context(|| {
        format!(
            "Incomplete copy in {} · retry to use a new folder",
            dir.display()
        )
    })?;
    #[cfg(unix)]
    for folder in [dir.as_path(), parent] {
        let _ = File::open(folder).and_then(|f| f.sync_all());
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::sync::Arc;

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture() -> Result<(Folder, DocumentController)> {
        let folder = Folder(std::env::temp_dir().join(format!("collect-{}", ProjectId::new())));
        fs::create_dir(&folder.0)?;
        let mut file: Value = serde_json::from_str(include_str!(
            "../../../../examples/afterglow/Afterglow.rizz.json"
        ))?;
        let p = &mut file["project"];
        p["media"] = json!([p["media"][0]]);
        p["tracks"] = json!([p["tracks"][0]]);
        p["extensions"]["future"] = json!({"draft":[9007199254740993_u64]});
        p["media"][0]["extra"] = json!([true, null, "keep"]);
        p["media"][0]["abs_path"] = json!(folder.0.join("break.wav"));
        p["tracks"][0]["clips"][0]["unknown"] = json!({"key":"value"});
        fs::write(
            folder.0.join("break.wav"),
            include_bytes!("../../../../examples/afterglow/break.wav"),
        )?;
        let path = folder.0.join("song.rizz.json");
        fs::write(&path, serde_json::to_vec(&file)?)?;
        let ctl = DocumentController::open(path, true)?;
        Ok((folder, ctl))
    }

    #[test]
    fn independent_movable_copy_keeps_unsaved_mix_and_opaque_data() -> Result<()> {
        let (folder, mut ctl) = fixture()?;
        let original = fs::read(ctl.source())?;
        let track = ctl.project().tracks()[0].id();
        ctl.set_pan(track, 0.25)?;
        let before = ctl.project().clone();
        let target = ctl.collect_copy(&folder.0)?;
        assert!(Arc::ptr_eq(ctl.project(), &before));
        assert!(ctl.undo_stack().is_dirty());
        assert!(ctl.undo()?);
        assert_eq!(fs::read(ctl.source())?, original);
        let bytes = fs::read(&target)?;
        assert!(ctl.collect_copy(&folder.0).is_err());
        assert_eq!(fs::read(&target)?, bytes);

        let moved = folder.0.join("moved");
        fs::rename(target.parent().unwrap(), &moved)?;
        fs::write(folder.0.join("break.wav"), b"changed original")?;
        let reopened = DocumentController::open(moved.join("song.rizz"), true)?;
        assert_eq!(reopened.extensions(), ctl.extensions());
        assert_eq!(reopened.project().tracks(), before.tracks());
        for (id, media) in reopened.project().media() {
            let path = moved.join(media.path_relative().unwrap());
            assert!(path.starts_with(moved.join("song Media")));
            assert_eq!(
                hash_file(&path)?,
                before.media()[id].content_hash().as_str()
            );
        }
        Ok(())
    }

    #[test]
    fn refuses_stale_or_missing_audio_despite_resident_pcm() -> Result<()> {
        let (folder, ctl) = fixture()?;
        let path = folder.0.join("break.wav");
        let mut bytes = fs::read(&path)?;
        bytes[100] ^= 1;
        fs::write(&path, bytes)?;
        assert!(ctl.collect_copy(&folder.0).is_err());
        fs::remove_file(path)?;
        assert!(ctl.collect_copy(&folder.0).is_err());
        assert!(!folder.0.join("song Collected").exists());
        Ok(())
    }

    #[test]
    fn retry_skips_partial_folder_and_preserves_its_contents() -> Result<()> {
        let (folder, mut ctl) = fixture()?;
        ctl.extensions.project.insert("stale".into(), json!(true));
        let error = ctl.collect_copy(&folder.0).unwrap_err();
        assert!(error.to_string().contains("song Collected"));
        let partial = folder.0.join("song Collected");
        let unrelated = partial.join("notes.txt");
        fs::write(&unrelated, b"keep")?;
        ctl.extensions.project.remove("stale");
        let target = ctl.collect_copy(&folder.0)?;
        assert!(target.ends_with("song Collected 2/song.rizz"));
        DocumentController::open(target, true)?;
        assert_eq!(fs::read(unrelated)?, b"keep");
        assert!(!partial.join("song.rizz").exists());
        assert!(ctl.collect_copy(&folder.0).is_err());
        Ok(())
    }

    #[test]
    fn refuses_extension_merge_that_would_change_snapshot() -> Result<()> {
        let (folder, mut ctl) = fixture()?;
        ctl.extensions.project.insert("stale".into(), json!(true));
        assert!(ctl.collect_copy(&folder.0).is_err());
        assert!(!folder.0.join("song Collected/song.rizz").exists());
        Ok(())
    }

    #[test]
    fn matching_hash_with_wrong_geometry_leaves_only_an_incomplete_copy() -> Result<()> {
        let (folder, ctl) = fixture()?;
        let source = ctl.project().media().values().next().unwrap();
        let mismatch = rizz_core::MediaRef::new(
            source.id(),
            source.path_absolute(),
            source.content_hash().clone(),
            source.channels(),
            source.native_rate(),
            source.length_frames() + 1,
        )?;
        let draft = ctl.project().as_ref().clone().with_media(mismatch.into());
        let err = collect(
            &draft,
            ctl.source(),
            ctl.extensions(),
            &folder.0,
            ctl.render_rate(),
        )
        .unwrap_err();
        assert!(
            format!("{err:#}").contains("Cannot reopen collected audio"),
            "{err:#}"
        );
        let partial = folder.0.join("song Collected");
        assert!(!partial.join("song.rizz").exists());
        let member = fs::read_dir(partial.join("song Media"))?
            .next()
            .unwrap()?
            .path();
        assert_eq!(hash_file(&member)?, source.content_hash().as_str());
        let retry = ctl.collect_copy(&folder.0)?;
        assert!(retry.ends_with("song Collected 2/song.rizz"));
        DocumentController::open(retry, true)?;
        assert_eq!(hash_file(&member)?, source.content_hash().as_str());
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn identical_hard_link_substitution_cannot_publish_a_portable_copy() -> Result<()> {
        let (folder, ctl) = fixture()?;
        let input = folder.0.join("break.wav");
        let original = fs::read(&input)?;
        let dir = reserve_folder(&folder.0, "song")?;
        let target = dir.join("song.rizz");
        let media_dir = media_dir_for(&target);
        fs::create_dir(&media_dir)?;
        let member = media_dir.join("break.wav");
        fs::copy(&input, &member)?;
        let id = ctl.project().media().values().next().unwrap().id();
        let copy = relocate_media(ctl.project(), id, &member, Some(&target));
        let stage = Stage::prepare(&target, &copy, ctl.extensions())?;
        fs::rename(&member, dir.join("displaced.wav"))?;
        fs::hard_link(&input, &member)?;
        assert!(stage.publish(&target, &copy).is_err());
        assert!(!target.exists());
        assert_eq!(fs::read(&input)?, original);
        assert_eq!(fs::read(&member)?, original);
        let retry = ctl.collect_copy(&folder.0)?;
        assert!(retry.ends_with("song Collected 2/song.rizz"));
        DocumentController::open(retry, true)?;
        Ok(())
    }

    #[test]
    fn valid_replacement_before_stage_readback_is_not_owned_or_deleted() -> Result<()> {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let source = DocumentController::create(&folder.path().join("Song.rizz"))?;
        let ctl = DocumentController::open(source, true)?;
        let dir = reserve_folder(folder.path(), "Song")?;
        let target = dir.join("Song.rizz");
        let stage = Stage::write_generation(&target, ctl.project(), ctl.extensions())?;
        let path = stage.path.clone();
        let digest = stage.digest.clone();
        let displaced = dir.join("displaced.rizz");
        let replacement = DocumentController::create(&dir.join("Other.rizz"))?;
        let other = fs::read(&replacement)?;
        #[cfg(not(windows))]
        {
            fs::rename(&path, &displaced)?;
            fs::rename(replacement, &path)?;
        }
        #[cfg(windows)]
        {
            assert!(fs::rename(&path, &displaced).is_err());
            fs::write(&displaced, fs::read(&path)?)?;
            fs::write(&path, &other)?;
        }
        assert!(stage.verify(ctl.project(), ctl.extensions()).is_err());
        drop(stage);
        assert_eq!(fs::read(&path)?, other);
        assert_eq!(hash_file(&displaced)?, digest);
        assert!(!target.exists());
        let retry = ctl.collect_copy(folder.path())?;
        assert!(retry.ends_with("Song Collected 2/Song.rizz"));
        assert_eq!(fs::read(path)?, other);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn identical_independent_replacement_is_never_adopted_linked_or_deleted() -> Result<()> {
        use std::os::unix::fs::MetadataExt;

        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let source = DocumentController::create(&folder.path().join("Song.rizz"))?;
        let ctl = DocumentController::open(source, true)?;
        for before_readback in [true, false] {
            let dir = reserve_folder(folder.path(), "Song")?;
            let target = dir.join("Song.rizz");
            fs::create_dir(media_dir_for(&target))?;
            let stage = if before_readback {
                Stage::write_generation(&target, ctl.project(), ctl.extensions())?
            } else {
                Stage::prepare(&target, ctl.project(), ctl.extensions())?
            };
            let path = stage.path.clone();
            let displaced = dir.join("displaced.rizz");
            fs::rename(&path, &displaced)?;
            fs::copy(&displaced, &path)?;
            // Every check except the creator's identity would admit this file.
            let replacement = fs::metadata(&path)?;
            assert_ne!(replacement.ino(), fs::metadata(&displaced)?.ino());
            assert!(independent_file(&path)?);
            let (loaded, observed) = project::read_session(&path, true)?;
            assert_eq!(&loaded.document, ctl.project());
            assert_eq!(observed.as_ref(), Some(&stage.digest));
            if before_readback {
                assert!(stage.verify(ctl.project(), ctl.extensions()).is_err());
                drop(stage);
            } else {
                assert!(stage.publish(&target, ctl.project()).is_err());
            }
            assert!(!target.exists());
            assert_eq!(fs::metadata(&path)?.ino(), replacement.ino());
            assert_eq!(fs::read(&path)?, fs::read(&displaced)?);
        }
        let retry = ctl.collect_copy(folder.path())?;
        assert!(retry.ends_with("Song Collected 3/Song.rizz"));
        DocumentController::open(retry, true)?;
        Ok(())
    }

    #[test]
    fn same_file_and_document_with_different_generation_fails_readback() -> Result<()> {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let source = DocumentController::create(&folder.path().join("Song.rizz"))?;
        let ctl = DocumentController::open(source, true)?;
        let target = reserve_folder(folder.path(), "Song")?.join("Song.rizz");
        let stage = Stage::write_generation(&target, ctl.project(), ctl.extensions())?;
        let path = stage.path.clone();
        let mut json = rizz_persist::container::decode(&fs::read(&path)?)?;
        json.push(b' ');
        let changed = rizz_persist::container::encode(&json)?;
        fs::write(&path, &changed)?;
        generated::Scratch::verify_file(&stage.pin, &path)?;
        let (loaded, observed) = project::read_session(&path, true)?;
        assert_eq!(&loaded.document, ctl.project());
        assert_ne!(observed.as_ref(), Some(&stage.digest));
        assert!(stage.verify(ctl.project(), ctl.extensions()).is_err());
        drop(stage);
        assert_eq!(fs::read(path)?, changed);
        assert!(!target.exists());
        Ok(())
    }

    #[test]
    fn interrupted_collection_drops_only_its_private_project() -> Result<()> {
        let (folder, ctl) = fixture()?;
        let dir = reserve_folder(&folder.0, "song")?;
        let target = dir.join("song.rizz");
        let media_dir = media_dir_for(&target);
        fs::create_dir(&media_dir)?;
        let member = media_dir.join("break.wav");
        fs::copy(folder.0.join("break.wav"), &member)?;
        let media = ctl.project().media().values().next().unwrap();
        let copy = relocate_media(ctl.project(), media.id(), &member, Some(&target));
        let stage = Stage::prepare(&target, &copy, ctl.extensions())?;
        let private = stage.path.clone();
        drop(stage);
        assert!(!private.exists() && !target.exists());
        assert_eq!(hash_file(&member)?, media.content_hash().as_str());
        assert!(
            ctl.collect_copy(&folder.0)?
                .ends_with("song Collected 2/song.rizz")
        );
        assert_eq!(hash_file(&member)?, media.content_hash().as_str());
        Ok(())
    }

    #[test]
    fn changed_stage_is_neither_published_nor_removed_on_retry() -> Result<()> {
        let folder = Folder(std::env::temp_dir().join(format!("collect-{}", ProjectId::new())));
        fs::create_dir(&folder.0)?;
        let source = DocumentController::create(&folder.0.join("Empty.rizz"))?;
        let ctl = DocumentController::open(source, true)?;
        let dir = reserve_folder(&folder.0, "Empty")?;
        let target = dir.join("Empty.rizz");
        fs::create_dir(media_dir_for(&target))?;
        let stage = Stage::prepare(&target, ctl.project(), ctl.extensions())?;
        let path = stage.path.clone();
        // Same file identity and length, different bytes after project readback.
        let mut changed = fs::read(&path)?;
        changed[0] ^= 1;
        fs::write(&path, &changed)?;
        assert!(stage.publish(&target, ctl.project()).is_err());
        assert!(!target.exists());
        let retry = ctl.collect_copy(&folder.0)?;
        assert!(retry.ends_with("Empty Collected 2/Empty.rizz"));
        DocumentController::open(retry, true)?;
        assert_eq!(fs::read(path)?, changed);
        Ok(())
    }

    #[test]
    fn pending_drum_print_retries_moves_and_reopens_alongside_imported_audio() -> Result<()> {
        let (folder, mut ctl) = fixture()?;
        let original = fs::read(ctl.source())?;
        let imported = folder.0.join("break.wav");
        let imported_bytes = fs::read(&imported)?;
        let beat = ctl.add_drum_track()?;
        let protected = ctl.save_copy_to(folder.0.join("Protected.rizz"))?;
        let protected_bytes = fs::read(&protected)?;
        let previous = ctl.project().tracks().last().unwrap().clips()[0].media();
        let protected_wave = PathBuf::from(ctl.project().media()[&previous].path_absolute());
        let previous_bytes = fs::read(&protected_wave)?;
        ctl.set_drum_step(beat, 0, 0, 55)?;
        let before = ctl.project().clone();
        let revision = ctl.document_revision();
        let print = before.tracks().last().unwrap().clips()[0].media();
        assert_ne!(print, previous);
        let pending = Path::new(before.media()[&print].path_absolute());
        assert!(!pending.exists());

        // Refusing a completed destination must not flush deferred audio.
        let occupied = folder.0.join("occupied/song Collected");
        fs::create_dir_all(&occupied)?;
        let other = occupied.join("song.rizz");
        fs::write(&other, b"keep this project")?;
        assert!(ctl.collect_copy(occupied.parent().unwrap()).is_err());
        assert!(!pending.exists());
        assert_eq!(fs::read(&other)?, b"keep this project");

        let partial = folder.0.join("song Collected/song Media");
        fs::create_dir_all(&partial)?;
        let interrupted = partial.join(format!("{print}.wav"));
        fs::write(&interrupted, b"incomplete")?;
        let target = ctl.collect_copy(&folder.0)?;
        assert!(target.ends_with("song Collected 2/song.rizz"));
        assert_eq!(fs::read(&interrupted)?, b"incomplete");
        assert!(Arc::ptr_eq(ctl.project(), &before));
        assert_eq!(ctl.document_revision(), revision);
        assert!(ctl.undo_stack().is_dirty());
        let native = ctl.native_audio(print).context("Missing generated PCM")?;
        let moved = folder.0.join("Portable 曲");
        fs::rename(target.parent().unwrap(), &moved)?;
        let portable = moved.join("song.rizz");
        let reopened = DocumentController::open(&portable, true)?;
        assert_eq!(reopened.project().tracks(), before.tracks());
        // Newly authored rack metadata also enters the compatibility map on
        // load. Compare the original opaque project and media entries directly.
        assert_eq!(
            reopened.extensions().extensions,
            ctl.extensions().extensions
        );
        assert_eq!(reopened.extensions().media, ctl.extensions().media);
        assert_eq!(reopened.drum_rack(beat)?.pads[0].steps[0], 55);
        assert_eq!(reopened.project().media().len(), before.media().len());
        for (id, media) in reopened.project().media() {
            assert!(!Path::new(media.path_absolute()).exists());
            let MediaLocation::Relative(path) = resolve_verified_media(media, Some(&portable))?
            else {
                bail!("Relocated member did not resolve relatively");
            };
            assert_eq!(path.parent(), Some(moved.join("song Media").as_path()));
            assert_eq!(
                hash_file(&path)?,
                before.media()[id].content_hash().as_str()
            );
        }
        let decoded = reopened
            .native_audio(print)
            .context("Missing relocated PCM")?;
        for channel in 0..2 {
            assert_eq!(decoded.channel(channel), native.channel(channel));
        }
        assert_eq!(fs::read(ctl.source())?, original);
        assert_eq!(fs::read(imported)?, imported_bytes);
        assert_eq!(fs::read(protected)?, protected_bytes);
        assert_eq!(fs::read(protected_wave)?, previous_bytes);
        Ok(())
    }
}
