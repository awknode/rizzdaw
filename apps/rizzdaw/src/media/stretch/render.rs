//! Worker-only, stereo-linked waveform similarity overlap-add.
use rizz_media::{DecodedBuffer, resample_planar};

pub(super) fn process(
    source: &DecodedBuffer,
    offset: usize,
    frames: usize,
    target: usize,
    semitones: i8,
) -> Result<Vec<Vec<f32>>, String> {
    let mut input: Vec<_> = source
        .channels()
        .iter()
        .map(|channel| {
            // Never let a sinc tap or overlap search reach outside the trim.
            let mut samples = channel[offset..(offset + frames).min(channel.len())].to_vec();
            samples.resize(frames, 0.);
            samples
        })
        .collect();
    if semitones != 0 {
        // Change playback speed with the existing antialiased sinc converter,
        // keeping the file's original rate. Then restore the requested length.
        let speed = 2_f64.powf(f64::from(semitones) / 12.);
        input = resample_planar(&input, (speed * 1_000_000.).round() as u32, 1_000_000)
            .map_err(|e| e.to_string())?;
    }
    if input[0].len() == target {
        return Ok(input);
    }
    let n = input[0].len();
    let hop = (source.sample_rate() as usize / 50)
        .min(n / 4)
        .min(target / 4)
        .max(1);
    let mut output = vec![vec![0.; target]; input.len()];
    for (dst, src) in output.iter_mut().zip(&input) {
        dst[..2 * hop].copy_from_slice(&src[..2 * hop]);
    }
    for at in (hop..target - hop).step_by(hop) {
        let size = (target - at).min(2 * hop);
        // Absolute positions avoid accumulating the phase alignment offsets.
        let center = ((at as u64 * n as u64 / target as u64) as usize).min(n - size);
        let from = align(&input, &output, at, center, hop, n - size);
        for (dst, src) in output.iter_mut().zip(&input) {
            let dst = &mut dst[at..at + size];
            let src = &src[from..from + size];
            for i in 0..hop {
                let weight = i as f32 / hop as f32;
                dst[i] += (src[i] - dst[i]) * weight;
            }
            dst[hop..].copy_from_slice(&src[hop..]);
        }
    }
    Ok(output)
}

/// Search ± half a hop for the lowest overlap error. Score both channels
/// together (including anti-phase material), then refine to a single frame.
fn align(
    input: &[Vec<f32>],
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
