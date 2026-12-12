//! CLAP search paths and plugin file discovery (R-PLUG-01).
//!
//! Search order (CLAP specification, Windows): `%COMMONPROGRAMFILES%\CLAP`,
//! `%LOCALAPPDATA%\Programs\Common\CLAP`, every entry of `CLAP_PATH`, then the
//! user-added folders from Settings. Duplicates are removed (case-insensitively
//! on Windows), keeping the first occurrence.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// Maximum folder depth below a search root that is scanned for plugin files
/// (R-PLUG-01). A file directly inside a root is at depth 0.
pub const MAX_SCAN_DEPTH: usize = 8;

/// Builder for the ordered list of plugin search folders (R-PLUG-01).
///
/// Use [`SearchPaths::from_env`] in the app; tests set every input explicitly.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchPaths {
    common_program_files: Option<PathBuf>,
    local_app_data: Option<PathBuf>,
    clap_path: Option<OsString>,
    user_folders: Vec<PathBuf>,
}

impl SearchPaths {
    /// No inputs at all (builds an empty list until inputs are set).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads `COMMONPROGRAMFILES`, `LOCALAPPDATA`, and `CLAP_PATH` from the
    /// process environment.
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            common_program_files: std::env::var_os("COMMONPROGRAMFILES").map(PathBuf::from),
            local_app_data: std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
            clap_path: std::env::var_os("CLAP_PATH"),
            user_folders: Vec::new(),
        }
    }

    /// Sets `%COMMONPROGRAMFILES%`.
    #[must_use]
    pub fn common_program_files(mut self, dir: impl Into<PathBuf>) -> Self {
        self.common_program_files = Some(dir.into());
        self
    }

    /// Sets `%LOCALAPPDATA%`.
    #[must_use]
    pub fn local_app_data(mut self, dir: impl Into<PathBuf>) -> Self {
        self.local_app_data = Some(dir.into());
        self
    }

    /// Sets the raw `CLAP_PATH` value (a platform path list: `;`-separated on
    /// Windows).
    #[must_use]
    pub fn clap_path(mut self, value: impl Into<OsString>) -> Self {
        self.clap_path = Some(value.into());
        self
    }

    /// Adds a user folder (Settings).
    #[must_use]
    pub fn user_folder(mut self, dir: impl Into<PathBuf>) -> Self {
        self.user_folders.push(dir.into());
        self
    }

    /// Adds several user folders.
    #[must_use]
    pub fn user_folders<I, P>(mut self, dirs: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: Into<PathBuf>,
    {
        self.user_folders.extend(dirs.into_iter().map(Into::into));
        self
    }

    /// The ordered, de-duplicated search folders. Folders need not exist.
    #[must_use]
    pub fn build(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        let mut push = |p: PathBuf| {
            if p.as_os_str().is_empty() {
                return;
            }
            if !out.iter().any(|q| same_path(q, &p)) {
                out.push(p);
            }
        };
        if let Some(c) = &self.common_program_files {
            push(c.join("CLAP"));
        }
        if let Some(l) = &self.local_app_data {
            push(l.join("Programs").join("Common").join("CLAP"));
        }
        if let Some(cp) = &self.clap_path {
            for p in std::env::split_paths(cp) {
                push(p);
            }
        }
        for u in &self.user_folders {
            push(u.clone());
        }
        out
    }
}

/// Path equality used for de-duplication: case-insensitive on Windows and
/// ignoring separators style and a trailing separator.
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    normalize(a) == normalize(b)
}

/// Normalized string form of a path for comparisons and cache keys.
pub(crate) fn normalize(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\");
    let s = s.trim_end_matches('\\').to_string();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// Finds plugin files with extension `ext` (e.g. `"clap"`) under `roots`,
/// recursing at most [`MAX_SCAN_DEPTH`] folders deep (R-PLUG-01).
///
/// - A root that is itself a matching file is returned as is.
/// - A matching *directory* (a macOS-style bundle) is returned and not entered.
/// - Symbolic-link directories are not followed (avoids cycles).
/// - Unreadable folders are skipped silently. Missing roots are ignored.
///
/// The result is sorted and de-duplicated.
#[must_use]
pub fn find_plugin_files(roots: &[PathBuf], ext: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for root in roots {
        let Ok(meta) = std::fs::metadata(root) else {
            continue;
        };
        if meta.is_file() {
            if has_extension(root, ext) {
                out.push(root.clone());
            }
        } else if meta.is_dir() {
            walk(root, 0, ext, &mut out);
        }
    }
    out.sort();
    out.dedup_by(|a, b| same_path(a, b));
    out
}

fn walk(dir: &Path, depth: usize, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            // Follow symlinked files, never symlinked folders.
            if std::fs::metadata(&path).is_ok_and(|m| m.is_file()) && has_extension(&path, ext) {
                out.push(path);
            }
            continue;
        }
        if has_extension(&path, ext) && (ft.is_file() || ft.is_dir()) {
            out.push(path);
        } else if ft.is_dir() && depth < MAX_SCAN_DEPTH {
            walk(&path, depth + 1, ext, out);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "rizz-plugin-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn search_paths_order_and_dedup() {
        let [common, local, plugins, mine] = if cfg!(windows) {
            [r"C:\CPF", r"C:\Users\u\AppData\Local", r"D:\", r"E:\mine"]
        } else {
            ["/cpf", "/local", "/plugins", "/mine"]
        }
        .map(Path::new);
        let clap_path = std::env::join_paths([
            plugins.join("a"),
            plugins.join("b"),
            PathBuf::new(),
            common.join("CLAP"),
        ])
        .unwrap();
        let paths = SearchPaths::new()
            .common_program_files(common)
            .local_app_data(local)
            .clap_path(clap_path)
            .user_folder(mine)
            .user_folder(plugins.join("A"))
            .build();
        let mut expected = vec![
            common.join("CLAP"),
            local.join("Programs").join("Common").join("CLAP"),
            plugins.join("a"),
            plugins.join("b"),
            mine.to_path_buf(),
        ];
        if !cfg!(windows) {
            // Case-sensitive elsewhere: "A" is distinct from "a".
            expected.push(plugins.join("A"));
        }
        assert_eq!(paths, expected);
    }

    #[test]
    fn empty_inputs_give_no_paths() {
        assert!(SearchPaths::new().build().is_empty());
    }

    #[test]
    fn finds_clap_files_up_to_depth_8() {
        let root = temp_dir("depth");
        // One plugin at each folder depth 0..=9 below the root.
        let mut dir = root.clone();
        for depth in 0..=9 {
            std::fs::write(dir.join(format!("p{depth}.clap")), b"x").unwrap();
            std::fs::write(dir.join(format!("not{depth}.dll")), b"x").unwrap();
            dir = dir.join(format!("d{}", depth + 1));
            std::fs::create_dir_all(&dir).unwrap();
        }
        let found = find_plugin_files(std::slice::from_ref(&root), "clap");
        let names: Vec<String> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        for depth in 0..=8 {
            assert!(names.contains(&format!("p{depth}.clap")), "depth {depth}");
        }
        assert!(!names.contains(&"p9.clap".to_string()));
        assert_eq!(found.len(), 9);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn file_roots_bundles_and_missing_roots() {
        let root = temp_dir("roots");
        let file = root.join("Single.CLAP");
        std::fs::write(&file, b"x").unwrap();
        let bundle = root.join("sub").join("Bundle.clap");
        std::fs::create_dir_all(bundle.join("Contents")).unwrap();
        std::fs::write(bundle.join("Contents").join("inner.clap"), b"x").unwrap();
        let found = find_plugin_files(
            &[file.clone(), root.join("sub"), root.join("missing")],
            "clap",
        );
        assert_eq!(found, vec![file, bundle]);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
