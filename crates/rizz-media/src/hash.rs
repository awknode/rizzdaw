//! BLAKE3 content identity (R-MEDIA-02).

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use rizz_core::document::Blake3Hex;

/// Hashes a file's contents with BLAKE3, reporting progress in `0..=1`
/// through `progress` as bytes are read.
///
/// # Errors
/// I/O errors opening or reading the file.
pub fn hash_file_with_progress(
    path: &Path,
    progress: &mut dyn FnMut(f32),
) -> io::Result<blake3::Hash> {
    let mut file = File::open(path)?;
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        done += n as u64;
        if total > 0 {
            progress((done as f64 / total as f64).min(1.0) as f32);
        }
    }
    progress(1.0);
    Ok(hasher.finalize())
}

/// Hashes a file's contents with BLAKE3.
///
/// # Errors
/// I/O errors opening or reading the file.
pub fn hash_file(path: &Path) -> io::Result<blake3::Hash> {
    hash_file_with_progress(path, &mut |_| {})
}

/// Converts a BLAKE3 digest to the document's [`Blake3Hex`] form.
#[must_use]
pub fn to_hex(hash: &blake3::Hash) -> Blake3Hex {
    // A BLAKE3 hex digest is always 64 lowercase hex digits.
    Blake3Hex::new(hash.to_hex().as_str()).unwrap_or_else(|_| unreachable!("blake3 hex is valid"))
}

/// Parses a [`Blake3Hex`] back into raw digest bytes.
#[must_use]
pub fn from_hex(hex: &Blake3Hex) -> Option<blake3::Hash> {
    blake3::Hash::from_hex(hex.as_str()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vector_and_round_trip() {
        let dir = std::env::temp_dir().join(format!("rizz-media-hash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("abc.bin");
        std::fs::write(&p, b"abc").unwrap();
        let h = hash_file(&p).unwrap();
        // Published BLAKE3 digest of "abc".
        assert_eq!(
            h.to_hex().as_str(),
            "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
        );
        let hex = to_hex(&h);
        assert_eq!(from_hex(&hex), Some(h));
        let _ = std::fs::remove_dir_all(dir);
    }
}
