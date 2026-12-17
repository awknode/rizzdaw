//! `File → Collect and Save` (R-FILE-05): copy every referenced media file
//! into `<ProjectName> Media/` next to the project, rewrite the references,
//! and save atomically.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rizz_core::{Document, MediaId};

use crate::mapping::{Extensions, ParamCodec};
use crate::paths::{
    MediaCheckError, MediaLocation, hash_file, project_dir, resolve_verified_media, verify_media,
};
use crate::save::{
    SaveError, SaveErrorKind, SaveOptions, SaveOutcome, SaveStep, save_atomic_checked,
};

/// Collect and Save failures. Media are checked before anything is copied,
/// and the project file is only written after every copy succeeded.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CollectError {
    /// Neither link points to the bytes originally imported.
    #[error("media {id} content hash mismatch at {path}: expected {expected}, found {found}")]
    HashMismatch {
        /// The media id.
        id: MediaId,
        /// The file checked.
        path: PathBuf,
        /// Recorded BLAKE3 digest.
        expected: String,
        /// Actual BLAKE3 digest.
        found: String,
    },
    /// A referenced file is missing at both its relative and absolute paths.
    #[error("media {id} is missing (last known at {path})")]
    MissingMedia {
        /// The media id.
        id: MediaId,
        /// Its absolute path.
        path: String,
    },
    /// Copying or creating the media folder failed.
    #[error("could not collect {path}: {message}")]
    Io {
        /// The path involved.
        path: String,
        /// The I/O error.
        message: String,
    },
    /// The final atomic save failed.
    #[error(transparent)]
    Save(#[from] SaveError),
}

/// What Collect and Save did.
#[derive(Debug, Clone)]
pub struct CollectReport {
    /// The media folder.
    pub media_dir: PathBuf,
    /// Media copied into the folder (id → new path).
    pub copied: BTreeMap<MediaId, PathBuf>,
    /// Media already present in the folder with identical content.
    pub already_present: BTreeMap<MediaId, PathBuf>,
    /// Compatibility field. Always empty: mismatches now fail the operation.
    pub hash_mismatches: Vec<MediaId>,
    /// The save result.
    pub saved: SaveOutcome,
}

/// The project name used for the media folder: the file name without
/// `.rizz.json` / `.rizz`.
#[must_use]
pub fn project_name(project_file: &Path) -> String {
    let name = project_file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Untitled".into());
    let lower = name.to_ascii_lowercase();
    for ext in [".rizz.json", ".rizz"] {
        if lower.ends_with(ext) && name.len() > ext.len() {
            return name[..name.len() - ext.len()].to_owned();
        }
    }
    name
}

/// `<project dir>/<ProjectName> Media`.
#[must_use]
pub fn media_dir_for(project_file: &Path) -> PathBuf {
    project_dir(project_file).join(format!("{} Media", project_name(project_file)))
}

fn io_err(path: &Path, e: &std::io::Error) -> CollectError {
    CollectError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// Picks a destination in `dir` for `src`: reuses an existing file with the
/// same content, else the first free name `stem.ext`, `stem (2).ext`, ...
/// Returns `(path, already_present)`.
fn pick_destination(
    dir: &Path,
    src: &Path,
    src_hash: &str,
) -> Result<(PathBuf, bool), CollectError> {
    let file_name = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "media".into());
    let (stem, ext) = match file_name.rfind('.') {
        Some(i) if i > 0 => (file_name[..i].to_owned(), file_name[i..].to_owned()),
        _ => (file_name.clone(), String::new()),
    };
    for n in 1.. {
        let name = if n == 1 {
            file_name.clone()
        } else {
            format!("{stem} ({n}){ext}")
        };
        let candidate = dir.join(&name);
        let meta = match fs::symlink_metadata(&candidate) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((candidate, false)),
            Err(e) => return Err(io_err(&candidate, &e)),
            Ok(meta) => meta,
        };
        if meta.is_file() && hash_file(&candidate).map_err(|e| io_err(&candidate, &e))? == src_hash
        {
            return Ok((candidate, true));
        }
    }
    unreachable!("an unbounded name search always returns")
}

/// Copies all media referenced by `doc` into `<ProjectName> Media/` next to
/// `project_file`, rewrites each media reference (relative path
/// `<ProjectName> Media/<file>` and the new absolute path), and saves the
/// result atomically to `project_file` (R-FILE-05).
///
/// `source_project_file` is where the document was loaded from (used to
/// resolve existing relative paths); pass `None` for never-saved projects.
///
/// Returns the rewritten document snapshot and a report.
///
/// # Errors
/// [`CollectError`]; on error the project file is not written. Files already
/// copied into the media folder are left in place (they are harmless copies).
pub fn collect_and_save(
    doc: &Document,
    ext: &Extensions,
    codec: &dyn ParamCodec,
    project_file: &Path,
    source_project_file: Option<&Path>,
    options: &SaveOptions,
) -> Result<(Arc<Document>, CollectReport), CollectError> {
    collect_checked(
        doc,
        ext,
        codec,
        project_file,
        source_project_file,
        options,
        |_| Ok(()),
    )
}

/// Like [`collect_and_save`], with the same final origin check and commit
/// lock as [`crate::save::save_atomic_guarded`], held through media verification.
///
/// # Errors
/// As for [`collect_and_save`], including a busy destination or stale origin.
pub fn collect_and_save_guarded(
    doc: &Document,
    ext: &Extensions,
    codec: &dyn ParamCodec,
    project_file: &Path,
    source_project_file: Option<&Path>,
    options: &SaveOptions,
    check: impl FnOnce(String) -> bool,
) -> Result<(Arc<Document>, CollectReport), CollectError> {
    collect_checked(
        doc,
        ext,
        codec,
        project_file,
        source_project_file,
        options,
        |bytes| crate::save::guard_commit(project_file, bytes, check),
    )
}

fn collect_checked<G>(
    doc: &Document,
    ext: &Extensions,
    codec: &dyn ParamCodec,
    project_file: &Path,
    source_project_file: Option<&Path>,
    options: &SaveOptions,
    before_replace: impl FnOnce(&[u8]) -> Result<G, SaveError>,
) -> Result<(Arc<Document>, CollectReport), CollectError> {
    // Preflight every source before creating anything. Neither an existing
    // but stale absolute path nor a changed relative one is authoritative.
    let mut sources = Vec::with_capacity(doc.media().len());
    for m in doc.media().values() {
        match resolve_verified_media(m, source_project_file) {
            Ok(MediaLocation::Relative(p) | MediaLocation::Absolute(p)) => {
                if same_file(&p, project_file) {
                    return Err(io_err(
                        project_file,
                        &std::io::Error::other("target is source media"),
                    ));
                }
                sources.push((m, p));
            }
            Err(MediaCheckError::HashMismatch {
                path,
                expected,
                found,
            }) => {
                return Err(CollectError::HashMismatch {
                    id: m.id(),
                    path,
                    expected,
                    found,
                });
            }
            Err(MediaCheckError::Io { path, source }) => return Err(io_err(&path, &source)),
            Ok(MediaLocation::Missing) => {
                return Err(CollectError::MissingMedia {
                    id: m.id(),
                    path: m.path_absolute().to_owned(),
                });
            }
        }
    }

    let media_dir = media_dir_for(project_file);
    fs::create_dir_all(&media_dir).map_err(|e| io_err(&media_dir, &e))?;
    if !fs::symlink_metadata(&media_dir)
        .map_err(|e| io_err(&media_dir, &e))?
        .is_dir()
    {
        return Err(io_err(
            &media_dir,
            &std::io::Error::other("expected a local media folder"),
        ));
    }
    let media_dir_abs =
        crate::paths::canonical_path(&media_dir).map_err(|e| io_err(&media_dir, &e))?;
    let folder_name = format!("{} Media", project_name(project_file));

    let mut out = doc.clone();
    let mut copied = BTreeMap::new();
    let mut already_present = BTreeMap::new();
    for (m, src) in sources {
        let (dest, present) = pick_destination(&media_dir_abs, &src, m.content_hash().as_str())?;
        if present {
            already_present.insert(m.id(), dest.clone());
        } else {
            // Avoid fs::copy: a competing writer or a dangling link must
            // never cause us to truncate an existing file.
            let mut input = fs::File::open(&src).map_err(|e| io_err(&src, &e))?;
            let mut output = fs::File::create_new(&dest).map_err(|e| io_err(&dest, &e))?;
            std::io::copy(&mut input, &mut output)
                .and_then(|_| output.sync_all())
                .map_err(|e| io_err(&dest, &e))?;
            copied.insert(m.id(), dest.clone());
        }
        let file = dest
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let rewritten = (**m)
            .clone()
            .with_path_absolute(
                dest.to_str()
                    .ok_or_else(|| io_err(&dest, &std::io::Error::other("path is not UTF-8")))?
                    .to_owned(),
            )
            .with_path_relative(Some(format!("{folder_name}/{file}")));
        out = out.with_media(Arc::new(rewritten));
    }

    let out = Arc::new(out);
    let saved = save_atomic_checked(project_file, &out, ext, codec, options, |bytes| {
        // Acquiring the guard can wait for another writer. Check the actual
        // destinations, including reused files, only after that wait.
        let guard = before_replace(bytes)?;
        for m in out.media().values() {
            verify_media(m, Path::new(m.path_absolute())).map_err(|e| SaveError {
                step: SaveStep::Verify,
                kind: SaveErrorKind::Io(format!("media {}: {e}", m.id())),
                cleanup_error: None,
            })?;
        }
        Ok(guard)
    })?;
    Ok((
        out,
        CollectReport {
            media_dir: media_dir_abs,
            copied,
            already_present,
            hash_mismatches: Vec::new(),
            saved,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(project_name(Path::new("dir/My Song.rizz")), "My Song");
        assert_eq!(project_name(Path::new("My Song.rizz.json")), "My Song");
        assert_eq!(project_name(Path::new("x.RIZZ")), "x");
        assert_eq!(project_name(Path::new("other.bin")), "other.bin");
        assert_eq!(
            media_dir_for(Path::new("dir/My Song.rizz")),
            Path::new("dir").join("My Song Media")
        );
    }
}
