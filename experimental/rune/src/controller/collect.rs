//! Portable copies. Only media paths change; never rebase the live undo stack.
use super::{DocumentController, project};
use anyhow::{Context, Result, bail, ensure};
use rizz_core::{Document, ProjectId};
use rizz_media::import::VerifiedSnapshot;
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
        super::drums::pending(&doc)?.publish()?;
        let source = self.source();
        let ext = self.extensions();
        let limit = project::snapshot_limit(&doc, self.render_rate())?;
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("rune-collect".into())
                .spawn_scoped(scope, move || collect(&doc, source, ext, parent, limit))?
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
                    fs::symlink_metadata(&dir)?.is_dir()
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

fn collect(
    doc: &Document,
    source: &Path,
    ext: &Extensions,
    parent: &Path,
    limit: u64,
) -> Result<PathBuf> {
    let name = project_name(source);
    // Include the entire media table (also samples and frozen sources). Reject
    // missing/changed inputs before allocating any destination names on disk.
    let mut inputs = Vec::new();
    for media in doc.media().values() {
        let path = match resolve_verified_media(media, Some(source))? {
            MediaLocation::Relative(p) | MediaLocation::Absolute(p) => p,
            MediaLocation::Missing => bail!("Missing media: {}", media.path_absolute()),
        };
        inputs.push((media, path));
    }
    let dir = reserve_folder(parent, &name)?;
    let target = dir.join(format!("{name}.rizz"));
    let media_dir = media_dir_for(&target);
    (|| -> Result<()> {
        fs::create_dir(&media_dir)?;
        let mut copy = doc.clone();
        for (media, path) in inputs {
            // Capture again after preflight. Only write the exact verified bytes,
            // never re-encode PCM or reopen a path between the check and the copy.
            let snapshot = VerifiedSnapshot::capture(&path, media, limit)?;
            let mut dest = media_dir.join(media.id().to_string());
            if let Some(suffix) = path.extension() {
                dest.set_extension(suffix);
            }
            ensure!(dest.to_str().is_some(), "Media path must be UTF-8");
            let mut file = File::create_new(&dest)?;
            file.write_all(snapshot.bytes())?;
            file.sync_all()?;
            copy = relocate_media(&copy, media.id(), &dest, Some(&target));
        }
        #[cfg(unix)]
        File::open(&media_dir)?.sync_all()?;

        // Use the same codec and verified writer as Save As. Require strict snapshot
        // equality here as well: even legacy extension merges must not change it.
        let stage = dir.join(format!(".rune-{}.rizz", ProjectId::new()));
        let stage = project::publish(&target, &stage, &copy, ext)?;
        let result = (|| -> Result<()> {
            let loaded = project::read_preserving(&stage)?;
            ensure!(
                *loaded.document == copy,
                "Cannot preserve all project fields in the collected copy"
            );
            for media in loaded.document.media().values() {
                let relative = media
                    .path_relative()
                    .context("Missing portable media path")?;
                let path = dir.join(relative);
                ensure!(
                    path == Path::new(media.path_absolute())
                        && fs::symlink_metadata(&path)?.is_file()
                        && hash_file(&path)? == media.content_hash().as_str(),
                    "Collected media failed verification: {}",
                    path.display()
                );
            }
            fs::hard_link(&stage, &target).context("Publishing collected project")?;
            Ok(())
        })();
        let _ = fs::remove_file(stage);
        result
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
}
