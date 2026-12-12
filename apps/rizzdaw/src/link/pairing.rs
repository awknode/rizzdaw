//! Pair only in the application's per-user local data folder, with a new
//! filename every time. Never follow an existing file, replace it, or try
//! to delete someone else's file at that path later.
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::AppPaths;

const PRIVATE: &str =
    "Could not prepare a private Link folder. Check your local app data permissions.";

pub(super) fn directory(paths: &AppPaths) -> Result<PathBuf, &'static str> {
    let dir = paths.local.join("Link");
    if !dir.is_absolute() {
        return Err(PRIVATE);
    }
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&dir).map_err(|_| PRIVATE)?;
    let metadata = dir.symlink_metadata().map_err(|_| PRIVATE)?;
    if !metadata.is_dir() {
        return Err(PRIVATE);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.mode() & 0o077 != 0 {
            return Err(PRIVATE);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Refuse reparse points, including junctions.
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(PRIVATE);
        }
    }
    Ok(dir)
}

pub(super) fn save(
    paths: &AppPaths,
    path: &Path,
    port: u16,
    token: &str,
) -> Result<(), &'static str> {
    let dir = directory(paths)?;
    if path.parent() != Some(&dir)
        || path.extension().is_none_or(|e| e != "json")
        || path
            .file_name()
            .is_none_or(|n| n.to_string_lossy().contains(':'))
    {
        return Err("Keep the new .json file in the suggested private Link folder.");
    }
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "Choose a fresh filename. Link never replaces an existing file.")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = file.metadata().map_err(|_| PRIVATE)?;
        if metadata.uid() != dir.symlink_metadata().map_err(|_| PRIVATE)?.uid()
            || metadata.mode() & 0o077 != 0
        {
            return Err(PRIVATE);
        }
    }
    let data = serde_json::json!({"version":1, "port":port, "token":token});
    writeln!(file, "{data}").map_err(|_| "Could not write pairing file. Check free space.")
}
