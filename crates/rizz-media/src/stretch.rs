//! Worker-only, stereo-linked waveform similarity overlap-add.
use crate::{DecodedBuffer, resample_planar};

mod estimate;
pub use estimate::{Estimate, estimate};
#[cfg(test)]
mod beatcut;
#[cfg(test)]
mod experiment;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    Beats,
    #[default]
    Balanced,
    Tonal,
}

/// Positions in thousandths of the (possibly reversed) trim and output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marker {
    pub source: u16,
    pub destination: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transform {
    pub semitones: i8,
    pub cents: i8,
    pub reverse: bool,
    pub mode: Mode,
    pub markers: Vec<Marker>,
}

impl Transform {
    pub fn validate(&self) -> Result<(), String> {
        if self.semitones.unsigned_abs() > 12 || self.cents.unsigned_abs() > 99 {
            return Err("Use ±12 semitones and ±99 cents.".into());
        }
        let (mut a, mut b) = (0, 0);
        if self.markers.len() > 8
            || self.markers.iter().any(|m| {
                let invalid = m.source <= a
                    || m.destination <= b
                    || m.source >= 1000
                    || m.destination >= 1000;
                (a, b) = (m.source, m.destination);
                invalid
            })
        {
            return Err(
                "Use up to eight strictly increasing interior markers on both axes.".into(),
            );
        }
        Ok(())
    }

    pub fn pitch_cents(&self) -> i16 {
        i16::from(self.semitones) * 100 + i16::from(self.cents)
    }
}

/// Render only the requested trim (including any trailing silence), returning
/// exactly `target` native-rate frames. Never call on the audio thread.
pub fn process(
    source: &DecodedBuffer,
    offset: usize,
    frames: usize,
    target: usize,
    settings: &Transform,
) -> Result<Vec<Vec<f32>>, String> {
    settings.validate()?;
    if !(16..=16_000_000).contains(&frames)
        || !(16..=16_000_000).contains(&target)
        || offset >= source.frames()
        || source.num_channels() > 2
    {
        return Err("Use a mono or stereo trim of 16–16 million frames.".into());
    }
    let mut input: Vec<_> = source
        .channels()
        .iter()
        .map(|channel| {
            // Never let a sinc tap or overlap search reach outside the trim.
            let mut samples = channel[offset..(offset + frames).min(channel.len())].to_vec();
            samples.resize(frames, 0.);
            if settings.reverse {
                samples.reverse();
            }
            samples
        })
        .collect();
    if input.iter().flatten().any(|s| !s.is_finite()) {
        return Err("Non-finite source samples.".into());
    }
    if settings.pitch_cents() != 0 {
        // Change playback speed with the existing antialiased sinc converter,
        // keeping the file's original rate. Then restore the requested length.
        let speed = 2_f64.powf(f64::from(settings.pitch_cents()) / 1200.);
        input = resample_planar(&input, (speed * 1_000_000.).round() as u32, 1_000_000)
            .map_err(|e| e.to_string())?;
    }
    let hop_ms = match settings.mode {
        Mode::Beats => 8,
        Mode::Balanced => 20,
        Mode::Tonal => 36,
    };
    let hop = source.sample_rate().min(384000) as usize * hop_ms / 1000;
    let mut output = vec![Vec::with_capacity(target); input.len()];
    let mut start = 0;
    let end = Marker {
        source: 1000,
        destination: 1000,
    };
    for m in settings.markers.iter().chain([&end]) {
        let position = |p: u16, n: usize| ((u64::from(p) * n as u64 + 500) / 1000) as usize;
        let stop = position(m.source, input[0].len());
        let until = position(m.destination, target);
        let count = until - output[0].len();
        if stop - start < 4 || count < 4 {
            return Err("Warp markers are too close for this clip.".into());
        }
        let slices: Vec<_> = input.iter().map(|ch| &ch[start..stop]).collect();
        segment(&slices, &mut output, count, hop);
        start = stop;
    }
    if output.iter().flatten().any(|s| !s.is_finite()) {
        return Err("Stretch produced non-finite audio.".into());
    }
    Ok(output)
}

fn segment(input: &[&[f32]], output: &mut [Vec<f32>], target: usize, hop: usize) {
    segment_while(input, output, target, hop, || true);
}

// The worker trial owns disposable output. Only that caller may stop partway
// through a segment; the ordinary print above always runs to completion.
fn segment_while(
    input: &[&[f32]],
    output: &mut [Vec<f32>],
    target: usize,
    hop: usize,
    mut proceed: impl FnMut() -> bool,
) -> bool {
    let n = input[0].len();
    if n == target {
        for (dst, src) in output.iter_mut().zip(input) {
            dst.extend_from_slice(src);
        }
        return true;
    }
    let hop = hop.min(n / 4).min(target / 4).max(1);
    let base = output[0].len();
    for (dst, src) in output.iter_mut().zip(input) {
        dst.extend_from_slice(&src[..2 * hop]);
        dst.resize(base + target, 0.);
    }
    for at in (hop..target - hop).step_by(hop) {
        if !proceed() {
            return false;
        }
        let size = (target - at).min(2 * hop);
        // Absolute positions avoid accumulating the phase alignment offsets.
        let center = ((at as u64 * n as u64 / target as u64) as usize).min(n - size);
        let from = align(input, output, base + at, center, hop, n - size);
        for (dst, src) in output.iter_mut().zip(input) {
            let dst = &mut dst[base + at..base + at + size];
            let src = &src[from..from + size];
            for i in 0..hop {
                let weight = i as f32 / hop as f32;
                dst[i] += (src[i] - dst[i]) * weight;
            }
            dst[hop..].copy_from_slice(&src[hop..]);
        }
    }
    // Pin both sides of the next marker; a similarity search alone can
    // skip the last transient or leave a discontinuity between segments.
    for (dst, src) in output.iter_mut().zip(input) {
        for i in 0..hop {
            let x = &mut dst[base + target - hop + i];
            let weight = (i + 1) as f32 / hop as f32;
            // Interpolate the difference, preserving identical samples exactly.
            let end = src[n - hop + i];
            *x = if i + 1 == hop {
                end
            } else {
                *x + (end - *x) * weight
            };
        }
    }
    true
}

/// Search ± half a hop for the lowest overlap error. Score both channels
/// together (including anti-phase material), then refine to a single frame.
fn align(
    input: &[&[f32]],
    output: &[Vec<f32>],
    at: usize,
    center: usize,
    hop: usize,
    last: usize,
) -> usize {
    let lo = center.saturating_sub(hop / 2);
    let hi = (center + hop / 2).min(last);
    let score = |pos: usize, stride: usize| {
        let mut cost = 0.;
        for (src, dst) in input.iter().zip(output) {
            for i in (0..hop).step_by(stride) {
                let d = src[pos + i] - dst[at + i];
                cost += d * d;
            }
        }
        cost
    };
    let step = (hop / 160).max(1);
    let mut best = center;
    let mut error = score(center, step);
    for pos in (lo..=hi).step_by(step) {
        let cost = score(pos, step);
        if cost < error {
            best = pos;
            error = cost;
        }
    }
    error = score(best, 1);
    for pos in best.saturating_sub(step).max(lo)..=(best + step).min(hi) {
        let cost = score(pos, 1);
        if cost < error {
            best = pos;
            error = cost;
        }
    }
    best
}
