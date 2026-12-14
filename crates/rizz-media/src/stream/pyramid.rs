//! Assemble native base bins a page at a time. PeakLevel construction is
//! private; use the validated v1 interchange in peaks.rs to publish them.
use super::Error;
use crate::peaks::{
    BASE_SAMPLES_PER_PAIR, PEAKS_MAGIC, PEAKS_VERSION, PeakPyramid, PeaksKey, level_pair_counts,
    quantize_peak,
};

pub(super) struct Builder {
    channels: usize,
    frames: u64,
    counts: Vec<u64>,
    bytes: Vec<u8>,
}

impl Builder {
    pub fn new(channels: usize, frames: u64) -> Self {
        let counts = level_pair_counts(frames);
        let capacity = 54
            + counts
                .iter()
                .map(|&n| 8 + n as usize * channels * 4)
                .sum::<usize>();
        let mut bytes = Vec::with_capacity(capacity);
        bytes.extend(PEAKS_MAGIC);
        bytes.extend(PEAKS_VERSION.to_le_bytes());
        bytes.extend([0; 32]); // filled after hashing the trailer
        bytes.extend((channels as u16).to_le_bytes());
        bytes.extend(BASE_SAMPLES_PER_PAIR.to_le_bytes());
        bytes.extend((counts.len() as u32).to_le_bytes());
        bytes.extend(counts[0].to_le_bytes());
        Self {
            channels,
            frames,
            counts,
            bytes,
        }
    }

    pub fn push(&mut self, planes: &[Vec<f32>; 2], frames: usize) {
        const BASE: usize = BASE_SAMPLES_PER_PAIR as usize;
        const _: () = assert!(super::PAGE_FRAMES.is_multiple_of(BASE));
        for start in (0..frames).step_by(BASE) {
            for plane in &planes[..self.channels] {
                let bin = &plane[start..frames.min(start + BASE)];
                let lo = bin.iter().copied().fold(f32::INFINITY, f32::min);
                let hi = bin.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                self.bytes.extend(quantize_peak(lo).to_le_bytes());
                self.bytes.extend(quantize_peak(hi).to_le_bytes());
            }
        }
    }

    pub fn finish(mut self, hash: blake3::Hash) -> Result<PeakPyramid, Error> {
        self.bytes[12..44].copy_from_slice(hash.as_bytes());
        let stride = self.channels * 4;
        for counts in self.counts.windows(2) {
            let prev = counts[0] as usize;
            let base = self.bytes.len() - prev * stride;
            self.bytes.extend(counts[1].to_le_bytes());
            for i in (0..prev).step_by(2) {
                for ch in 0..self.channels {
                    let read = |pair, offset| {
                        let p: usize = base + pair * stride + ch * 4 + offset;
                        i16::from_le_bytes([self.bytes[p], self.bytes[p + 1]])
                    };
                    let j = (i + 1).min(prev - 1);
                    let lo = read(i, 0).min(read(j, 0));
                    let hi = read(i, 2).max(read(j, 2));
                    self.bytes.extend(lo.to_le_bytes());
                    self.bytes.extend(hi.to_le_bytes());
                }
            }
        }
        let key = PeaksKey {
            hash,
            channels: self.channels as u16,
            frames: Some(self.frames),
        };
        PeakPyramid::from_bytes(&self.bytes, &key).map_err(|_| Error::Invalid("peak layout"))
    }
}
