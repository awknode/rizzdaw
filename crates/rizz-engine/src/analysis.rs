//! Offline, single-pass mono/stereo measurements. Never called from the engine callback.

pub mod key;
mod loudness;
pub mod lowend;
mod peak;
pub use peak::true_peak_estimate;
pub mod review;
pub mod rhythm;
pub mod spectral;
#[cfg(test)]
mod tests;
pub mod wobble;

#[derive(Debug, serde::Serialize)]
pub struct Analysis {
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub duration_seconds: f64,
    /// Largest absolute sample across channels, including float overs. No interpolation.
    pub sample_peak: f64,
    pub sample_peak_dbfs: Option<f64>,
    /// Whole-file mean square across all samples, expressed in dBFS.
    pub rms_dbfs: Option<f64>,
    /// Individual samples touching either PCM rail or at/beyond ±1 in float.
    /// A warning sign, not proof of distortion.
    pub clipped_samples: u64,
    pub first_clip_seconds: Option<f64>,
    /// Normalized L/R dot product; absent for mono or a silent channel.
    pub stereo_correlation: Option<f64>,
    /// Absent if no complete 400 ms window passes the absolute gate.
    pub integrated_lufs: Option<f64>,
    pub advice: Vec<String>,
}

/// Consume interleaved samples at their native rate and scale. Pass the valid
/// PCM bit depth for integer samples, or `None` for normalized float samples.
pub fn analyze<S: Into<f64>, E: std::fmt::Display>(
    sample_rate: u32,
    channels: u16,
    pcm_bits: Option<u16>,
    samples: impl Iterator<Item = Result<S, E>>,
) -> Result<Analysis, String> {
    analyze_with_hops(sample_rate, channels, pcm_bits, samples, |_, _| {})
}

/// As [`analyze`], also reporting each complete 100 ms hop's end frame
/// (exclusive) and sum of squared K-weighted samples across channels. These
/// are ungated so callers can build momentary and short-term histories.
pub fn analyze_with_hops<S: Into<f64>, E: std::fmt::Display>(
    sample_rate: u32,
    channels: u16,
    pcm_bits: Option<u16>,
    samples: impl Iterator<Item = Result<S, E>>,
    mut hop: impl FnMut(u64, f64),
) -> Result<Analysis, String> {
    if !matches!(channels, 1 | 2) {
        return Err("Choose a mono or stereo WAV.".into());
    }
    if !(8000..=384_000).contains(&sample_rate) {
        return Err("Choose a sample rate between 8000 and 384000 Hz.".into());
    }
    let (scale, positive_limit) = match pcm_bits {
        Some(bits @ (8 | 16 | 24 | 32)) => {
            let scale = f64::from(1_u32 << (bits - 1));
            (scale, scale - 1.)
        }
        Some(_) => return Err("Unsupported PCM bit depth.".into()),
        None => (1., 1.),
    };
    let mut loudness = loudness::Meter::new(sample_rate);
    let mut power = [0.; 2];
    let mut peak = 0_f64;
    let mut cross = 0.;
    let mut clipped_samples = 0;
    let mut first_clip = None;
    let mut frames = 0_u64;
    let mut frame = [0.; 2];
    let mut channel = 0;
    for sample in samples {
        let raw = sample.map_err(|e| e.to_string())?.into();
        if !raw.is_finite() || raw.abs() > f64::from(f32::MAX) {
            return Err(format!("Invalid audio sample at frame {frames}."));
        }
        if raw <= -scale || raw >= positive_limit {
            clipped_samples += 1;
            first_clip.get_or_insert(frames);
        }
        let x = raw / scale;
        peak = peak.max(x.abs());
        power[channel] += x * x;
        frame[channel] = x;
        channel += 1;
        if channel == usize::from(channels) {
            cross += frame[0] * frame[1];
            frames += 1;
            if let Some(energy) = loudness.push(&frame[..channel], frames) {
                hop(frames, energy);
            }
            channel = 0;
        }
    }
    if frames == 0 || channel != 0 {
        return Err("Empty or incomplete WAV audio.".into());
    }
    let seconds = |n: u64| n as f64 / f64::from(sample_rate);
    let mean = (power[0] + power[1]) / (frames as f64 * f64::from(channels));
    let norm = (power[0] * power[1]).sqrt();
    let mut result = Analysis {
        sample_rate,
        channels,
        frames,
        duration_seconds: seconds(frames),
        sample_peak: peak,
        sample_peak_dbfs: (peak > 0.).then(|| 20. * peak.log10()),
        rms_dbfs: (mean > 0.).then(|| 10. * mean.log10()),
        clipped_samples,
        first_clip_seconds: first_clip.map(seconds),
        stereo_correlation: (norm > 0.).then(|| (cross / norm).clamp(-1., 1.)),
        integrated_lufs: loudness.integrated(),
        advice: vec![],
    };
    result.advise();
    Ok(result)
}

impl Analysis {
    fn advise(&mut self) {
        let Some(db) = self.sample_peak_dbfs else {
            self.advice.push(
                "This file is silent. Check muted tracks, missing audio and the master volume."
                    .into(),
            );
            return;
        };
        if let Some(at) = self.first_clip_seconds {
            self.advice.push(format!(
                "Clipping risk at {at:.3} s. Try lowering the master by {:.1} dB, then export again and check the peaks.",
                db + 1.
            ));
        } else if db > -1. {
            self.advice.push("Peaks are close to the limit. Lower the master by 1 dB to leave room for encoding.".into());
        } else if db < -60. {
            self.advice.push("Very quiet file. Check track levels and the master volume before turning up your speakers.".into());
        }
        if self.channels == 2 {
            match self.stereo_correlation {
                Some(c) if c < -0.1 => self.advice.push("Left and right may cancel in mono. Listen in mono and check track polarity or stereo widening.".into()),
                None => self.advice.push("One channel is silent. Check the pan controls and stereo routing.".into()),
                _ => {}
            }
        }
        if self.integrated_lufs.is_none() {
            self.advice.push(if self.duration_seconds < 0.4 {
                "Use at least 0.4 seconds of audio to measure loudness.".into()
            } else {
                "No loudness reading: no complete 0.4 second section passed the loudness gate."
                    .into()
            });
        }
        if self.advice.is_empty() {
            self.advice.push(
                "No samples hit the limit. Compare with a reference at the same listening volume."
                    .into(),
            );
        }
    }
}
