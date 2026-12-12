//! WAV output for offline renders (R-ENG-06).

use std::path::Path;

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

/// Writes stereo audio as 32-bit float WAV (default) or 24-bit PCM WAV with
/// TPDF dither (`pcm24`) using `hound`.
pub fn write_wav(
    path: &Path,
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
    pcm24: bool,
) -> Result<(), String> {
    if left.len() != right.len() {
        return Err(format!(
            "channel lengths differ ({} left, {} right)",
            left.len(),
            right.len()
        ));
    }
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate,
        bits_per_sample: if pcm24 { 24 } else { 32 },
        sample_format: if pcm24 {
            hound::SampleFormat::Int
        } else {
            hound::SampleFormat::Float
        },
    };
    let mut writer = hound::WavWriter::create(path, spec)
        .map_err(|error| format!("could not create the WAV file: {error}"))?;
    let mut dither = TpdfDither::new();
    for index in 0..left.len() {
        for sample in [left[index], right[index]] {
            if pcm24 {
                writer
                    .write_sample(quantize_24_with_tpdf(sample, &mut dither))
                    .map_err(|error| format!("could not write PCM samples: {error}"))?;
            } else {
                writer
                    .write_sample(sample)
                    .map_err(|error| format!("could not write float samples: {error}"))?;
            }
        }
    }
    writer
        .finalize()
        .map_err(|error| format!("could not finalize the WAV file: {error}"))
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
