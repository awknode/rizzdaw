//! The recipe controls only a single portable filename, never a directory.

use std::fs::{File, Metadata};
use std::io::Read;
use std::path::{Path, PathBuf};

use super::{catalog, message};

fn reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|suffix| suffix.chars().count() == 1 && "0123456789¹²³".contains(suffix))
}

pub(super) fn read(
    project: &Path,
    name: &str,
    remaining: u64,
) -> Result<(PathBuf, Vec<u8>), String> {
    if name.len() > 255
        || name.starts_with([' ', '.', '-'])
        || name.contains("..")
        || name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        || name.chars().any(char::is_control)
        || !name.to_ascii_lowercase().ends_with(".wav")
        || reserved(name)
    {
        return Err("file: expected a bare, portable .wav filename".into());
    }
    let dir = rizz_persist::paths::project_dir(project)
        .canonicalize()
        .map_err(message)?;
    let path = dir.join(name);
    let before = path.symlink_metadata().map_err(message)?;
    if !before.is_file() {
        return Err("file: expected a regular WAV, not a link or directory".into());
    }
    let file = open_single(&path, &before)?;
    let len = file.metadata().map_err(message)?.len();
    if len > catalog::WAV_LIMIT || len > remaining {
        return Err("file: audio exceeds 16 MiB per WAV or 64 MiB per recipe".into());
    }
    let mut bytes = Vec::with_capacity(len as usize + 1);
    file.take(len + 1)
        .read_to_end(&mut bytes)
        .map_err(message)?;
    if bytes.len() as u64 != len {
        return Err("file: WAV changed while reading".into());
    }
    Ok((path, bytes))
}

#[cfg(unix)]
fn open_single(path: &Path, before: &Metadata) -> Result<File, String> {
    use std::os::unix::fs::MetadataExt;

    if before.nlink() != 1 {
        return Err("file: linked WAV".into());
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Linux fcntl.h: O_NOFOLLOW differs by architecture. O_NONBLOCK
        // also avoids blocking on a FIFO substituted after the lstat.
        let no_follow = if cfg!(target_arch = "aarch64") {
            0x8000
        } else {
            0x20000
        };
        options.custom_flags(no_follow | 0x800);
    }
    #[cfg(target_os = "macos")]
    {
        // Darwin flag values differ from Linux. Reject substituted symlinks
        // and prevent a swapped FIFO from stalling the control thread.
        use std::os::unix::fs::OpenOptionsExt;
        // Darwin <sys/fcntl.h>, identical on arm64 and x86_64.
        const O_NOFOLLOW: i32 = 0x100;
        const O_NONBLOCK: i32 = 0x4;
        options.custom_flags(O_NOFOLLOW | O_NONBLOCK);
    }
    let file = options.open(path).map_err(message)?;
    let meta = file.metadata().map_err(message)?;
    if !meta.is_file()
        || meta.nlink() != 1
        || (meta.dev(), meta.ino()) != (before.dev(), before.ino())
    {
        return Err("file: linked or changed WAV".into());
    }
    Ok(file)
}

#[cfg(windows)]
fn open_single(path: &Path, before: &Metadata) -> Result<File, String> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;

    const REPARSE_POINT: u32 = 0x400;
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    if before.file_attributes() & REPARSE_POINT != 0 {
        return Err("file: linked WAV".into());
    }
    let file = File::options()
        .read(true)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)
        .map_err(message)?;
    let meta = file.metadata().map_err(message)?;
    if !meta.is_file() || meta.file_attributes() & REPARSE_POINT != 0 {
        return Err("file: expected an ordinary WAV".into());
    }

    // MetadataExt::number_of_links is unstable. Ask for FILE_STANDARD_INFO
    // on the same open handle instead of following a path a second time.
    #[repr(C)]
    #[derive(Default)]
    struct StandardInfo {
        allocation: i64,
        end: i64,
        links: u32,
        deleting: u8,
        directory: u8,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            handle: std::os::windows::io::RawHandle,
            class: i32,
            info: *mut StandardInfo,
            size: u32,
        ) -> i32;
    }
    let mut info = StandardInfo::default();
    // SAFETY: file owns a live handle; class 1 (FileStandardInfo) writes a
    // FILE_STANDARD_INFO into the supplied C-layout buffer during this call.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            1,
            &mut info,
            size_of::<StandardInfo>() as u32,
        )
    };
    if ok == 0 || info.links != 1 {
        return Err("file: linked WAV or unknown link count".into());
    }
    Ok(file)
}

#[cfg(not(any(unix, windows)))]
fn open_single(_: &Path, _: &Metadata) -> Result<File, String> {
    Err("file: cannot verify WAV links on this platform".into())
}
