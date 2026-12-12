//! Minimal FLAC encoder for test fixtures (R-MEDIA-01 verification, T-11).
//!
//! Written from the public FLAC format specification. It produces valid,
//! uncompressed FLAC streams: one `STREAMINFO` metadata block followed by
//! fixed-blocksize frames whose subframes are all `VERBATIM`. The MD5
//! signature is left as zero ("unknown"), which the format allows. This is
//! sufficient to exercise a decoder end to end; it is not a general encoder.

use std::io::{self, Write};
use std::path::Path;

use crate::audio::quantize;

/// Samples per channel in each frame (the last frame may be shorter).
pub const BLOCK_SIZE: usize = 4096;

/// MSB-first bit writer.
struct BitWriter {
    bytes: Vec<u8>,
    acc: u64,
    nbits: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            acc: 0,
            nbits: 0,
        }
    }

    /// Appends the low `n` bits of `value` (n ≤ 32).
    fn put(&mut self, n: u32, value: u64) {
        debug_assert!(n <= 32);
        if n == 0 {
            return;
        }
        let mask = (1u64 << n) - 1;
        self.acc = (self.acc << n) | (value & mask);
        self.nbits += n;
        while self.nbits >= 8 {
            self.nbits -= 8;
            self.bytes.push((self.acc >> self.nbits) as u8);
        }
        self.acc &= (1u64 << self.nbits) - 1;
    }

    /// Pads with zero bits up to the next byte boundary.
    fn align(&mut self) {
        if self.nbits > 0 {
            self.put(8 - self.nbits, 0);
        }
    }

    fn into_bytes(mut self) -> Vec<u8> {
        self.align();
        self.bytes
    }
}

/// CRC-8, polynomial x^8 + x^2 + x + 1 (0x07), initial value 0.
fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in data {
        crc ^= b;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// CRC-16, polynomial x^16 + x^15 + x^2 + 1 (0x8005), initial value 0.
fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x8005
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// "UTF-8"-style coded frame number (up to 36 bits).
fn utf8_number(n: u64, out: &mut Vec<u8>) {
    if n < 0x80 {
        out.push(n as u8);
        return;
    }
    // Number of continuation bytes needed.
    let mut extra = 1;
    while extra < 6 && n >= 1u64 << (6 + 5 * extra) {
        extra += 1;
    }
    let lead_bits = 6 - extra; // payload bits in the lead byte
    let lead_prefix: u8 = !(0xFFu8 >> (extra + 1));
    let lead = lead_prefix | ((n >> (6 * extra)) as u8 & ((1u8 << lead_bits) - 1));
    out.push(lead);
    for i in (0..extra).rev() {
        out.push(0x80 | ((n >> (6 * i)) as u8 & 0x3F));
    }
}

/// Encodes planar audio as a FLAC stream in memory.
///
/// `bits_per_sample` must be 8, 16, or 24. Channel count 1..=8.
///
/// # Errors
/// Invalid input (no channels, unequal lengths, unsupported bit depth or channel
/// count, or a sample rate outside 1..=655350 Hz).
pub fn flac_bytes(
    channels: &[Vec<f32>],
    sample_rate: u32,
    bits_per_sample: u16,
) -> io::Result<Vec<u8>> {
    let invalid = |m: &str| io::Error::new(io::ErrorKind::InvalidInput, m.to_owned());
    let Some(first) = channels.first() else {
        return Err(invalid("no channels"));
    };
    let frames = first.len();
    if channels.iter().any(|c| c.len() != frames) {
        return Err(invalid("channels have different lengths"));
    }
    if channels.len() > 8 {
        return Err(invalid("FLAC supports at most 8 channels"));
    }
    let sample_size_code: u64 = match bits_per_sample {
        8 => 0b001,
        16 => 0b100,
        24 => 0b110,
        _ => return Err(invalid("bits_per_sample must be 8, 16 or 24")),
    };
    if sample_rate == 0 || sample_rate > 655_350 {
        return Err(invalid("sample rate out of range"));
    }
    let nch = channels.len() as u64;
    let bps = u32::from(bits_per_sample);

    let mut out = Vec::new();
    out.extend_from_slice(b"fLaC");

    // STREAMINFO (last metadata block, type 0, 34 bytes).
    let mut si = BitWriter::new();
    si.put(1, 1);
    si.put(7, 0);
    si.put(24, 34);
    // Fixed-blocksize stream: min == max == the nominal block size (the last
    // frame may be shorter). A stream shorter than one block uses its own
    // length (at least 16, the format minimum) as the nominal size.
    let nominal = frames.clamp(16, BLOCK_SIZE);
    si.put(16, nominal as u64);
    si.put(16, nominal as u64);
    si.put(24, 0); // min frame size unknown
    si.put(24, 0); // max frame size unknown
    si.put(20, u64::from(sample_rate));
    si.put(3, nch - 1);
    si.put(5, u64::from(bps - 1));
    let total = frames as u64;
    si.put(4, total >> 32);
    si.put(32, total & 0xFFFF_FFFF);
    for _ in 0..4 {
        si.put(32, 0); // MD5 unknown
    }
    out.extend_from_slice(&si.into_bytes());

    for (frame_no, start) in (0..frames).step_by(BLOCK_SIZE).enumerate() {
        let len = (frames - start).min(BLOCK_SIZE);
        let mut header = BitWriter::new();
        header.put(14, 0b11_1111_1111_1110);
        header.put(1, 0); // reserved
        header.put(1, 0); // fixed blocksize
        header.put(4, 0b0111); // blocksize-1 as 16 bits at end of header
        header.put(4, 0b0000); // sample rate from STREAMINFO
        header.put(4, nch - 1); // independent channels
        header.put(3, sample_size_code);
        header.put(1, 0); // reserved
        let mut h = header.into_bytes();
        utf8_number(frame_no as u64, &mut h);
        h.extend_from_slice(&((len - 1) as u16).to_be_bytes());
        h.push(crc8(&h));

        let mut body = BitWriter::new();
        for ch in channels {
            body.put(1, 0); // zero pad
            body.put(6, 0b000001); // VERBATIM
            body.put(1, 0); // no wasted bits
            for &s in &ch[start..start + len] {
                let q = quantize(s, bits_per_sample);
                body.put(bps, (q as u32 as u64) & ((1u64 << bps) - 1));
            }
        }
        let mut frame = h;
        frame.extend_from_slice(&body.into_bytes());
        let crc = crc16(&frame);
        frame.extend_from_slice(&crc.to_be_bytes());
        out.extend_from_slice(&frame);
    }
    Ok(out)
}

/// Writes planar audio as a FLAC file at `path`.
///
/// # Errors
/// See [`flac_bytes`]; plus file I/O errors.
pub fn write_flac(
    path: &Path,
    channels: &[Vec<f32>],
    sample_rate: u32,
    bits_per_sample: u16,
) -> io::Result<()> {
    let bytes = flac_bytes(channels, sample_rate, bits_per_sample)?;
    let mut f = std::fs::File::create(path)?;
    f.write_all(&bytes)?;
    f.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_check_values() {
        // Standard check values for the ASCII string "123456789".
        assert_eq!(crc8(b"123456789"), 0xF4);
        assert_eq!(crc16(b"123456789"), 0xFEE8);
    }

    #[test]
    fn utf8_numbers() {
        let enc = |n| {
            let mut v = Vec::new();
            utf8_number(n, &mut v);
            v
        };
        assert_eq!(enc(0), vec![0x00]);
        assert_eq!(enc(0x7F), vec![0x7F]);
        assert_eq!(enc(0x80), vec![0xC2, 0x80]);
        assert_eq!(enc(0x7FF), vec![0xDF, 0xBF]);
        assert_eq!(enc(0x800), vec![0xE0, 0xA0, 0x80]);
        assert_eq!(enc(0xFFFF), vec![0xEF, 0xBF, 0xBF]);
        assert_eq!(enc(0x10000), vec![0xF0, 0x90, 0x80, 0x80]);
    }

    #[test]
    fn stream_layout() {
        let ch = vec![vec![0.0f32; 5000]];
        let b = flac_bytes(&ch, 44_100, 16).unwrap();
        assert_eq!(&b[0..4], b"fLaC");
        assert_eq!(b[4], 0x80); // last block, STREAMINFO
        assert_eq!(&b[5..8], &[0, 0, 34]);
        // First frame sync code right after STREAMINFO.
        assert_eq!(b[42], 0xFF);
        assert_eq!(b[43] & 0xFE, 0xF8);
        assert!(flac_bytes(&ch, 44_100, 12).is_err());
        assert!(flac_bytes(&[], 44_100, 16).is_err());
    }
}
