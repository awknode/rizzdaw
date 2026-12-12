//! WAV output for offline renders (R-ENG-06).

use std::fs::File;
use std::io::{BufWriter, Seek};

/// Deterministic TPDF dither source. Dither must not depend on system randomness:
/// two identical CLI renders are required to be bit-identical (R-ENG-06).
struct TpdfDither {
    state: u64,
}

impl TpdfDither {
    fn new() -> Self {
        Self {
            state: 0x5DEE_CE66_2B58_1D01,
        }
    }

    fn next_u64(&mut self) -> u64 {
        // xorshift64*; deterministic and adequate for uncorrelated audio dither.
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// One uniform variate in `[-0.5, 0.5)` LSB.
    fn uniform_half_lsb(&mut self) -> f64 {
        const TWO_POW_53: f64 = 9_007_199_254_740_992.0;
        let unit = ((self.next_u64() >> 11) as f64) / TWO_POW_53;
        unit - 0.5
    }

    /// One triangular variate in `(-1, 1)` LSB, the sum of two uniforms.
    fn next_lsb(&mut self) -> f64 {
        self.uniform_half_lsb() + self.uniform_half_lsb()
    }
}

/// Quantizes one sample to signed 24-bit PCM with deterministic TPDF dither.
fn quantize_24_with_tpdf(sample: f32, dither: &mut TpdfDither) -> i32 {
    const SCALE: f64 = 8_388_608.0; // 2^23
    const MIN: f64 = -8_388_608.0;
    const MAX: f64 = 8_388_607.0;
    let x = f64::from(sample).clamp(-1.0, 1.0);
    (x * SCALE + dither.next_lsb()).round().clamp(MIN, MAX) as i32
}

/// A single dither stream across all blocks. Only the non-RT driver writes.
pub struct Wav<'a> {
    writer: hound::WavWriter<BufWriter<&'a mut File>>,
    dither: Option<TpdfDither>,
}

impl<'a> Wav<'a> {
    pub fn new(file: &'a mut File, rate: u32, pcm24: bool) -> hound::Result<Self> {
        // A CLAP restart re-renders from frame zero into the same private file.
        file.rewind()?;
        file.set_len(0)?;
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: if pcm24 { 24 } else { 32 },
            sample_format: if pcm24 {
                hound::SampleFormat::Int
            } else {
                hound::SampleFormat::Float
            },
        };
        Ok(Self {
            writer: hound::WavWriter::new(BufWriter::new(file), spec)?,
            dither: pcm24.then(TpdfDither::new),
        })
    }

    pub fn write(&mut self, left: &[f32], right: &[f32]) -> hound::Result<()> {
        for (&l, &r) in left.iter().zip(right) {
            for sample in [l, r] {
                if let Some(dither) = &mut self.dither {
                    self.writer
                        .write_sample(quantize_24_with_tpdf(sample, dither))?;
                } else {
                    self.writer.write_sample(sample)?;
                }
            }
        }
        Ok(())
    }

    pub fn finish(self) -> hound::Result<()> {
        self.writer.finalize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm24_dither_is_deterministic() {
        let mut a = TpdfDither::new();
        let mut b = TpdfDither::new();
        for x in [0.0, 0.1, -0.1, 0.5, -0.5, 1.0, -1.0] {
            assert_eq!(
                quantize_24_with_tpdf(x, &mut a),
                quantize_24_with_tpdf(x, &mut b)
            );
        }
    }
}
