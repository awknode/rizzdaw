//! Media path helpers (R-FILE-05, R-MEDIA-02): relative paths are relative
//! to the folder containing the project file and are stored with `/`
//! separators so projects move between machines.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use rizz_core::Document;
use rizz_core::document::MediaRef;

/// Folder containing `project_file` (or `.` if it has none).
#[must_use]
pub fn project_dir(project_file: &Path) -> PathBuf {
    match project_file.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

fn normalize(path: &Path) -> Vec<Component<'_>> {
    let mut out: Vec<Component<'_>> = Vec::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.last(), Some(Component::Normal(_))) {
                    out.pop();
                } else {
                    out.push(c);
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn eq_component(a: &Component<'_>, b: &Component<'_>) -> bool {
    if cfg!(windows) {
        a.as_os_str().to_string_lossy().to_lowercase()
            == b.as_os_str().to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

/// `target` relative to directory `base`, joined with `/`; `None` if they do
/// not share a root (for example different drives).
#[must_use]
pub fn relative_path(target: &Path, base: &Path) -> Option<String> {
    let t = normalize(target);
    let b = normalize(base);
    let root = |v: &[Component<'_>]| {
        v.iter()
            .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
            .count()
    };
    let (rt, rb) = (root(&t), root(&b));
    if rt != rb
        || !t[..rt]
            .iter()
            .zip(&b[..rb])
            .all(|(x, y)| eq_component(x, y))
    {
        return None;
    }
    let common = t
        .iter()
        .zip(&b)
        .take_while(|(x, y)| eq_component(x, y))
        .count();
    let mut parts: Vec<String> = Vec::new();
    for _ in common..b.len() {
        parts.push("..".into());
    }
    for c in &t[common..] {
        parts.push(c.as_os_str().to_string_lossy().into_owned());
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

/// Returns a copy of `doc` whose media `rel_path`s are recomputed against
/// `project_file` (call before saving to a new location, R-FILE-05).
/// Media on another drive get `rel_path = None`.
#[must_use]
pub fn with_relative_paths(doc: &Document, project_file: &Path) -> Document {
    let dir = project_dir(project_file);
    let mut out = doc.clone();
    for m in doc.media().values() {
        let rel = relative_path(Path::new(m.path_absolute()), &dir);
        if rel.as_deref() != m.path_relative() {
            out = out.with_media(Arc::new((**m).clone().with_path_relative(rel)));
        }
    }
    out
}

/// Where a media file was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaLocation {
    /// Found via the relative path (preferred: the project moved with its media).
    Relative(PathBuf),
    /// Found via the absolute path.
    Absolute(PathBuf),
    /// Missing at both paths: show "Locate missing media" (R-MEDIA-02).
    Missing,
}

/// Resolves a media reference: the relative path (against the project
/// folder) first, then the absolute path (R-MEDIA-02).
#[must_use]
pub fn resolve_media(media: &MediaRef, project_file: Option<&Path>) -> MediaLocation {
    if let (Some(rel), Some(pf)) = (media.path_relative(), project_file) {
        let p = project_dir(pf).join(rel);
        if p.is_file() {
            return MediaLocation::Relative(p);
        }
    }
    let abs = PathBuf::from(media.path_absolute());
    if abs.is_file() {
        MediaLocation::Absolute(abs)
    } else {
        MediaLocation::Missing
    }
}

/// BLAKE3 of a file as lowercase hex (streams the file).
///
/// # Errors
/// I/O errors.
pub fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut hasher = blake3::Hasher::new();
    let mut f = std::fs::File::open(path)?;
    std::io::copy(&mut f, &mut hasher)?;
    Ok(hasher.finalize().to_hex().to_string())
}

/// Outcome of [`check_relocated`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelocateCheck {
    /// The candidate's hash matches `content_hash`: accept.
    Match,
    /// Different content: accept only after user confirmation (R-MEDIA-02).
    Mismatch {
        /// The candidate's hash.
        found: String,
    },
}

/// Checks a user-located replacement file against the media's hash (R-MEDIA-02).
///
/// # Errors
/// I/O errors reading the candidate.
pub fn check_relocated(media: &MediaRef, candidate: &Path) -> std::io::Result<RelocateCheck> {
    let found = hash_file(candidate)?;
    Ok(if found == media.content_hash().as_str() {
        RelocateCheck::Match
    } else {
        RelocateCheck::Mismatch { found }
    })
}

/// Returns a copy of `doc` with media `id` pointing at `new_path` (absolute
/// path updated, relative path recomputed against `project_file`).
#[must_use]
pub fn relocate_media(
    doc: &Document,
    id: rizz_core::MediaId,
    new_path: &Path,
    project_file: Option<&Path>,
) -> Document {
    let Some(m) = doc.media().get(&id) else {
        return doc.clone();
    };
    let rel = project_file.and_then(|pf| relative_path(new_path, &project_dir(pf)));
    let m = (**m)
        .clone()
        .with_path_absolute(new_path.to_string_lossy().into_owned())
        .with_path_relative(rel);
    doc.clone().with_media(Arc::new(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths() {
        let (a, b) = if cfg!(windows) {
            (r"C:\music\proj\kick.wav", r"C:\music\proj")
        } else {
            ("/music/proj/kick.wav", "/music/proj")
        };
        assert_eq!(
            relative_path(Path::new(a), Path::new(b)).unwrap(),
            "kick.wav"
        );
        let (a, b) = if cfg!(windows) {
            (r"C:\music\samples\snare.wav", r"C:\music\proj\sub")
        } else {
            ("/music/samples/snare.wav", "/music/proj/sub")
        };
        assert_eq!(
            relative_path(Path::new(a), Path::new(b)).unwrap(),
            "../../samples/snare.wav"
        );
        if cfg!(windows) {
            assert_eq!(
                relative_path(Path::new(r"D:\x.wav"), Path::new(r"C:\proj")),
                None
            );
            assert_eq!(
                relative_path(Path::new(r"c:\Proj\x.wav"), Path::new(r"C:\proj")).unwrap(),
                "x.wav"
            );
        }
    }
}
