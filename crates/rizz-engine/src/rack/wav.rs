//! The general decoder can salvage a prefix at EOF. Slicing that prefix would
//! move all sixteen boundaries, so first check the WAV's declared extent.

use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;

/// Return the native frame count for uncompressed RIFF/WAVE. Other formats
/// still use the media decoder's own duration and format handling.
pub(super) fn declared_frames(path: &Path, file_len: u64) -> io::Result<Option<u64>> {
    let mut input = BufReader::new(File::open(path)?);
    let mut header = [0; 12];
    input.read_exact(&mut header)?;
    if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
        return Ok(None);
    }
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Incomplete or invalid WAV");
    let size = |h: &[u8]| u64::from(u32::from_le_bytes([h[4], h[5], h[6], h[7]]));
    let end = 8 + size(&header);
    if end > file_len {
        return Err(invalid());
    }
    let mut pos = 12;
    let mut frame_bytes = None;
    while pos + 8 <= end {
        let mut chunk = [0; 8];
        input.read_exact(&mut chunk)?;
        pos += 8;
        let len = size(&chunk);
        if pos + len > end {
            return Err(invalid());
        }
        let mut consumed = 0;
        match &chunk[..4] {
            b"fmt " => {
                if len < 16 {
                    return Err(invalid());
                }
                let mut fmt = [0; 16];
                input.read_exact(&mut fmt)?;
                consumed = 16;
                // PCM, IEEE float and WAVE_FORMAT_EXTENSIBLE.
                if matches!(u16::from_le_bytes([fmt[0], fmt[1]]), 1 | 3 | 0xfffe) {
                    frame_bytes = Some(u64::from(u16::from_le_bytes([fmt[12], fmt[13]])));
                }
            }
            b"data" => {
                let Some(stride) = frame_bytes else {
                    return Ok(None);
                };
                if stride == 0 || !len.is_multiple_of(stride) {
                    return Err(invalid());
                }
                return Ok(Some(len / stride));
            }
            _ => {}
        }
        // RIFF chunk sizes exclude the optional pad byte.
        let padded = len + len % 2;
        input.seek_relative((padded - consumed) as i64)?;
        pos += padded;
    }
    Err(invalid())
}
