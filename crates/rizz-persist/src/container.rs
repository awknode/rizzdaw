//! The `.rizz` binary container, format_version 1 (SPEC §5.2, R-FILE-01).
//!
//! ```text
//! offset  size  field
//! 0       8     magic   = ASCII "RIZZPROJ"
//! 8       4     format_version (u32 LE) = 1
//! 12      4     flags (u32 LE): bit0 = zstd-compressed payload (always 1 in v1)
//! 16      32    payload BLAKE3 hash (of the uncompressed JSON bytes)
//! 48      8     uncompressed length (u64 LE)
//! 56      ...   payload: zstd frame (level 9 default) containing UTF-8 JSON
//! ```
//!
//! [`decode`] verifies magic, version, flags, uncompressed length and hash and
//! returns the JSON bytes only if every check passes; a failure names the
//! check ([`ContainerError`]). Nothing is ever partially decoded.

use std::io::Read;

/// File magic (§5.2).
pub const MAGIC: [u8; 8] = *b"RIZZPROJ";
/// The container version this build reads and writes (§5.2).
pub const FORMAT_VERSION: u32 = 1;
/// Flag bit 0: the payload is a zstd frame (always set in v1).
pub const FLAG_ZSTD: u32 = 1;
/// Header size in bytes.
pub const HEADER_LEN: usize = 56;
/// Default zstd compression level (§5.2).
pub const ZSTD_LEVEL: i32 = 9;
/// Upper bound accepted for the declared uncompressed length (1 GiB); guards
/// against hostile headers requesting huge allocations.
pub const MAX_UNCOMPRESSED_LEN: u64 = 1 << 30;

/// "Invalid or damaged project" errors; each variant names the failed check
/// (§5.2).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ContainerError {
    /// The file is shorter than the 56-byte header.
    #[error("Invalid or damaged project: file too short for the header ({0} bytes)")]
    Truncated(usize),
    /// The first 8 bytes are not `RIZZPROJ`.
    #[error("Invalid or damaged project: bad magic (not a RizzDAW project)")]
    BadMagic,
    /// `format_version` is not supported by this build.
    #[error("Invalid or damaged project: unsupported container format_version {0}")]
    UnsupportedVersion(u32),
    /// Unknown flag bits, or the zstd bit is clear.
    #[error("Invalid or damaged project: unsupported flags {0:#010x}")]
    UnsupportedFlags(u32),
    /// The declared uncompressed length exceeds [`MAX_UNCOMPRESSED_LEN`].
    #[error("Invalid or damaged project: declared length {0} is too large")]
    LengthTooLarge(u64),
    /// The payload is not a valid zstd frame.
    #[error("Invalid or damaged project: payload decompression failed ({0})")]
    Decompress(String),
    /// The decompressed payload length differs from the header.
    #[error(
        "Invalid or damaged project: length mismatch (header says {expected} bytes, payload has {actual})"
    )]
    LengthMismatch {
        /// Length declared in the header.
        expected: u64,
        /// Actual decompressed length (`expected + 1` if the payload is longer).
        actual: u64,
    },
    /// The BLAKE3 hash of the decompressed payload differs from the header.
    #[error("Invalid or damaged project: content hash mismatch")]
    HashMismatch,
}

/// Parsed container header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// `format_version`.
    pub format_version: u32,
    /// Flags.
    pub flags: u32,
    /// BLAKE3 of the uncompressed JSON.
    pub hash: [u8; 32],
    /// Uncompressed JSON length.
    pub uncompressed_len: u64,
}

/// Wraps JSON bytes in a v1 container at the given zstd level.
///
/// # Errors
/// I/O errors from the zstd encoder (practically only out-of-memory).
pub fn encode_with_level(json: &[u8], level: i32) -> std::io::Result<Vec<u8>> {
    let compressed = zstd::stream::encode_all(json, level)?;
    let mut out = Vec::with_capacity(HEADER_LEN + compressed.len());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&FLAG_ZSTD.to_le_bytes());
    out.extend_from_slice(blake3::hash(json).as_bytes());
    out.extend_from_slice(&(json.len() as u64).to_le_bytes());
    out.extend_from_slice(&compressed);
    Ok(out)
}

/// Wraps JSON bytes in a v1 container at zstd level 9 (§5.2).
///
/// # Errors
/// See [`encode_with_level`].
pub fn encode(json: &[u8]) -> std::io::Result<Vec<u8>> {
    encode_with_level(json, ZSTD_LEVEL)
}

/// Parses and checks the fixed header (magic, size, version, flags, length bound).
///
/// # Errors
/// The first failed check.
pub fn read_header(bytes: &[u8]) -> Result<Header, ContainerError> {
    if bytes.len() < MAGIC.len() {
        return Err(if MAGIC.starts_with(bytes) {
            ContainerError::Truncated(bytes.len())
        } else {
            ContainerError::BadMagic
        });
    }
    if bytes[..MAGIC.len()] != MAGIC {
        return Err(ContainerError::BadMagic);
    }
    if bytes.len() < HEADER_LEN {
        return Err(ContainerError::Truncated(bytes.len()));
    }
    let mut w4 = [0u8; 4];
    w4.copy_from_slice(&bytes[8..12]);
    let format_version = u32::from_le_bytes(w4);
    if format_version != FORMAT_VERSION {
        return Err(ContainerError::UnsupportedVersion(format_version));
    }
    w4.copy_from_slice(&bytes[12..16]);
    let flags = u32::from_le_bytes(w4);
    if flags != FLAG_ZSTD {
        return Err(ContainerError::UnsupportedFlags(flags));
    }
    let mut hash = [0u8; 32];
    hash.copy_from_slice(&bytes[16..48]);
    let mut w8 = [0u8; 8];
    w8.copy_from_slice(&bytes[48..56]);
    let uncompressed_len = u64::from_le_bytes(w8);
    if uncompressed_len > MAX_UNCOMPRESSED_LEN {
        return Err(ContainerError::LengthTooLarge(uncompressed_len));
    }
    Ok(Header {
        format_version,
        flags,
        hash,
        uncompressed_len,
    })
}

/// Verifies a container and returns the uncompressed JSON bytes.
///
/// Checks, in order: magic, header size, format_version, flags, length
/// bound, zstd frame, uncompressed length, BLAKE3 hash.
///
/// # Errors
/// The first failed check ([`ContainerError`]).
pub fn decode(bytes: &[u8]) -> Result<Vec<u8>, ContainerError> {
    let header = read_header(bytes)?;
    let payload = &bytes[HEADER_LEN..];
    let decoder = zstd::stream::Decoder::new(payload)
        .map_err(|e| ContainerError::Decompress(e.to_string()))?;
    // Read at most one byte more than declared, so an oversized payload is
    // detected without unbounded allocation.
    let mut json = Vec::with_capacity(usize::try_from(header.uncompressed_len).unwrap_or(0));
    decoder
        .take(header.uncompressed_len + 1)
        .read_to_end(&mut json)
        .map_err(|e| ContainerError::Decompress(e.to_string()))?;
    if json.len() as u64 != header.uncompressed_len {
        return Err(ContainerError::LengthMismatch {
            expected: header.uncompressed_len,
            actual: json.len() as u64,
        });
    }
    if blake3::hash(&json).as_bytes() != &header.hash {
        return Err(ContainerError::HashMismatch);
    }
    Ok(json)
}

/// Whether `bytes` start with the `.rizz` container magic (used to tell a
/// container from a `.rizz.json` debug export regardless of extension).
#[must_use]
pub fn has_magic(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC)
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &[u8] = br#"{"rizz":"project","schema_version":1}"#;

    #[test]
    fn header_layout_matches_spec() {
        let c = encode(JSON).unwrap();
        assert_eq!(&c[0..8], b"RIZZPROJ");
        assert_eq!(u32::from_le_bytes(c[8..12].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(c[12..16].try_into().unwrap()), 1);
        assert_eq!(&c[16..48], blake3::hash(JSON).as_bytes());
        assert_eq!(
            u64::from_le_bytes(c[48..56].try_into().unwrap()),
            JSON.len() as u64
        );
        // Payload is a zstd frame (magic 0xFD2FB528, little endian).
        assert_eq!(&c[56..60], &[0x28, 0xB5, 0x2F, 0xFD]);
        assert_eq!(decode(&c).unwrap(), JSON);
        assert!(has_magic(&c));
    }

    #[test]
    fn damaged_magic() {
        let mut c = encode(JSON).unwrap();
        c[0] = b'X';
        assert_eq!(decode(&c), Err(ContainerError::BadMagic));
        assert_eq!(decode(b"hello world"), Err(ContainerError::BadMagic));
        assert_eq!(decode(b"{}"), Err(ContainerError::BadMagic));
    }

    #[test]
    fn truncated_header() {
        let c = encode(JSON).unwrap();
        assert_eq!(decode(&c[..20]), Err(ContainerError::Truncated(20)));
        assert_eq!(decode(&c[..4]), Err(ContainerError::Truncated(4)));
        assert_eq!(decode(&c[..55]), Err(ContainerError::Truncated(55)));
    }

    #[test]
    fn damaged_version_and_flags() {
        let mut c = encode(JSON).unwrap();
        c[8] = 2;
        assert_eq!(decode(&c), Err(ContainerError::UnsupportedVersion(2)));
        let mut c = encode(JSON).unwrap();
        c[12] = 0;
        assert_eq!(decode(&c), Err(ContainerError::UnsupportedFlags(0)));
        let mut c = encode(JSON).unwrap();
        c[13] = 1;
        assert_eq!(decode(&c), Err(ContainerError::UnsupportedFlags(0x101)));
    }

    #[test]
    fn damaged_hash() {
        let mut c = encode(JSON).unwrap();
        c[20] ^= 0xFF;
        assert_eq!(decode(&c), Err(ContainerError::HashMismatch));
    }

    #[test]
    fn damaged_length() {
        let n = JSON.len() as u64;
        let mut c = encode(JSON).unwrap();
        c[48] += 1;
        assert_eq!(
            decode(&c),
            Err(ContainerError::LengthMismatch {
                expected: n + 1,
                actual: n
            })
        );
        let mut c = encode(JSON).unwrap();
        c[48] -= 1;
        assert_eq!(
            decode(&c),
            Err(ContainerError::LengthMismatch {
                expected: n - 1,
                actual: n
            })
        );
        let mut c = encode(JSON).unwrap();
        c[48..56].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(decode(&c), Err(ContainerError::LengthTooLarge(u64::MAX)));
    }

    #[test]
    fn damaged_payload() {
        let mut c = encode(JSON).unwrap();
        c.truncate(c.len() - 3);
        assert!(matches!(decode(&c), Err(ContainerError::Decompress(_))));
        let mut c = encode(JSON).unwrap();
        c[57] ^= 0xFF; // corrupt the zstd frame magic
        assert!(matches!(decode(&c), Err(ContainerError::Decompress(_))));
    }
}
