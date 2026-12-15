//! Keep the file behind a verified name alive until the editor installs or
//! rejects a print. Hashing is worker-only. Never remove an unrecognized file.
use super::{MediaLocation, MediaRef, invalid};
use std::{
    fs::{self, File, Metadata},
    io,
    path::{Path, PathBuf},
};

struct Pinned {
    path: PathBuf,
    snapshot: Metadata,
    // Pin the inode on Unix; deny write/delete sharing on Windows.
    handle: File,
}

impl Pinned {
    fn open(path: PathBuf, expected: &str) -> io::Result<Self> {
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1); // FILE_SHARE_READ
        }
        let mut handle = options.open(&path)?;
        let snapshot = handle.metadata()?;
        if !snapshot.is_file() || snapshot.len() > (2_u64 << 30) + 16384 {
            return Err(invalid("Invalid Forge file"));
        }
        let mut digest = blake3::Hasher::new();
        io::copy(&mut handle, &mut digest)?;
        let pin = Self {
            path,
            snapshot,
            handle,
        };
        if digest.finalize().to_hex().as_str() != expected || !pin.current() {
            return Err(invalid("Forge file changed during verification"));
        }
        Ok(pin)
    }

    fn current(&self) -> bool {
        let Ok(now) = self.path.symlink_metadata() else {
            return false;
        };
        let initial = &self.snapshot;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if (now.dev(), now.ino(), now.ctime(), now.ctime_nsec())
                != (
                    initial.dev(),
                    initial.ino(),
                    initial.ctime(),
                    initial.ctime_nsec(),
                )
            {
                return false;
            }
        }
        now.is_file()
            && now.len() == initial.len()
            && now
                .modified()
                .is_ok_and(|t| initial.modified().ok() == Some(t))
    }
}

/// A worker-owned new WAV. Dropping a stale edit releases only its own print.
#[must_use]
pub struct PendingPrint {
    output: Option<Pinned>,
    input: Option<Pinned>,
}

impl PendingPrint {
    pub(super) fn new(path: PathBuf, expected: &str) -> io::Result<Self> {
        Ok(Self {
            output: Some(Pinned::open(path, expected)?),
            input: None,
        })
    }

    pub(super) fn check_input(&mut self, media: &MediaRef, project: &Path) -> io::Result<()> {
        let path = match rizz_persist::paths::resolve_verified_media(media, Some(project))
            .map_err(|_| invalid("Forge source changed while rendering"))?
        {
            MediaLocation::Relative(p) | MediaLocation::Absolute(p) => p,
            MediaLocation::Missing => return Err(invalid("Missing Forge source")),
        };
        self.input = Some(Pinned::open(path, media.content_hash().as_str())?);
        Ok(())
    }

    /// Metadata only, immediately before installing an already decoded result.
    pub fn current(&self) -> bool {
        self.output.as_ref().is_some_and(Pinned::current)
            && self.input.as_ref().is_none_or(Pinned::current)
    }

    /// The new document has taken ownership of the verified print.
    pub fn keep(mut self) {
        self.output = None;
    }
}

impl Drop for PendingPrint {
    fn drop(&mut self) {
        if let Some(file) = self.output.take()
            && file.current()
        {
            drop(file.handle);
            let _ = fs::remove_file(file.path);
        }
    }
}
