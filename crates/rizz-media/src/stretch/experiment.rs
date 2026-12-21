//! Segment-level experiment, after trim/reverse/sinc and inside marker bounds.
//! Background: normalized SOLA (doi:10.1007/s10772-009-9019-7) and transient
//! skipping/doubling in Driedger & Müller (doi:10.3390/app6020057).

mod measurements;

/// Cosine of the two overlaps, treating channels as one concatenated vector.
/// Summing waveforms instead would make opposite-polarity material disappear.
fn correlation(
    input: &[&[f32]],
    output: &[Vec<f32>],
    pos: usize,
    at: usize,
    hop: usize,
    stride: usize,
) -> f64 {
    let (mut dot, mut xx, mut yy) = (0., 0., 0.);
    for (src, dst) in input.iter().zip(output) {
        for i in (0..hop).step_by(stride) {
            let x = f64::from(src[pos + i]);
            let y = f64::from(dst[at + i]);
            dot += x * y;
            xx += x * x;
            yy += y * y;
        }
    }
    if xx == 0. || yy == 0. {
        0.
    } else {
        dot / (xx * yy).sqrt()
    }
}

// Only the destination norm is independent of the candidate offset. Compute
// it once per search, in the same channel and sample order as correlation.
// The coarse stride can miss an impulse, so refine with a fresh full norm
// even when the coarse pass returned the nominal seed on silence.
fn aligned<const REUSE: bool>(
    input: &[&[f32]],
    output: &[Vec<f32>],
    at: usize,
    center: usize,
    hop: usize,
    last: usize,
) -> usize {
    // Same search budget as production. Start at the nominal position so
    // silence doesn't bias the result toward the beginning of the search.
    let lo = center.saturating_sub(hop / 2);
    let hi = (center + hop / 2).min(last);
    let step = (hop / 160).max(1);
    let search = |seed, from, to, stride| {
        let mut yy = 0.;
        if REUSE {
            for dst in output.iter().take(input.len()) {
                for &y in dst[at..at + hop].iter().step_by(stride) {
                    let y = f64::from(y);
                    yy += y * y;
                }
            }
            if yy == 0. {
                return seed;
            }
        }
        let score_at = |pos: usize| {
            if !REUSE {
                return correlation(input, output, pos, at, hop, stride);
            }
            let (mut dot, mut xx) = (0., 0.);
            for (src, dst) in input.iter().zip(output) {
                let pairs = src[pos..pos + hop].iter().zip(&dst[at..at + hop]);
                for (&x, &y) in pairs.step_by(stride) {
                    let x = f64::from(x);
                    dot += x * f64::from(y);
                    xx += x * x;
                }
            }
            if xx == 0. { 0. } else { dot / (xx * yy).sqrt() }
        };
        let mut best = seed;
        let mut score = score_at(seed);
        for pos in (from..=to).step_by(stride) {
            let next = score_at(pos);
            if next > score {
                (best, score) = (pos, next);
            }
        }
        best
    };
    let coarse = search(center, lo, hi, step);
    search(
        coarse,
        coarse.saturating_sub(step).max(lo),
        (coarse + step).min(hi),
        1,
    )
}

/// Match the reference grain envelope and pinned endpoints. Keeping this
/// private copy here avoids inserting a test selector into the print path.
fn gap<const REUSE: bool>(input: &[&[f32]], output: &mut [Vec<f32>], target: usize, hop: usize) {
    let n = input[0].len();
    if n == target {
        return super::segment(input, output, target, hop);
    }
    let hop = hop.min(n / 4).min(target / 4).max(1);
    let base = output[0].len();
    for (dst, src) in output.iter_mut().zip(input) {
        dst.extend_from_slice(&src[..2 * hop]);
        dst.resize(base + target, 0.);
    }
    for at in (hop..target - hop).step_by(hop) {
        let size = (target - at).min(2 * hop);
        let center = ((at as u64 * n as u64 / target as u64) as usize).min(n - size);
        let pos = aligned::<REUSE>(input, output, base + at, center, hop, n - size);
        for (dst, src) in output.iter_mut().zip(input) {
            let dst = &mut dst[base + at..base + at + size];
            for (i, x) in dst[..hop].iter_mut().enumerate() {
                *x += (src[pos + i] - *x) * (i as f32 / hop as f32);
            }
            dst[hop..].copy_from_slice(&src[pos + hop..pos + size]);
        }
    }
    for (dst, src) in output.iter_mut().zip(input) {
        for (i, x) in dst[base + target - hop..].iter_mut().enumerate() {
            *x += (src[n - hop + i] - *x) * ((i + 1) as f32 / hop as f32);
        }
        dst[base + target - 1] = src[n - 1];
    }
}

/// Protect short attacks at unit speed. The adjacent searches cannot reach
/// inside a protected interval, so they can't echo it on expansion. Distribute
/// the time change over the intervening material, using absolute anchor times.
fn candidate<const REUSE: bool>(
    input: &[&[f32]],
    output: &mut [Vec<f32>],
    target: usize,
    hop: usize,
    rate: usize,
) {
    let n = input[0].len();
    if n == target {
        return super::segment(input, output, target, hop);
    }
    let ms = (rate / 1000).max(1);
    // Protect a marker-straddling impulse on both sides of the join. Leave
    // at least four frames for the shortest legal intervening WSOLA grain.
    let edge = ms.min(n.min(target).saturating_sub(4) / 2);
    for (out, ch) in output.iter_mut().zip(input) {
        out.extend_from_slice(&ch[..edge]);
    }
    let mut history = [0.; 8];
    let (mut src, mut dst) = (edge, edge);
    for (bin, at) in (ms..n).step_by(ms).enumerate() {
        if at + 9 * ms + 4 > n - edge {
            break;
        }
        // First differences emphasize attacks over a sustained bass bed.
        let power = input
            .iter()
            .flat_map(|ch| ch[at - 1..at + ms].windows(2))
            .map(|w| (f64::from(w[1]) - f64::from(w[0])).powi(2))
            .sum::<f64>();
        let floor = history.iter().sum::<f64>() / history.len() as f64;
        history[bin % 8] = power;
        // An abrupt decay can trip the detector just before a real hit.
        // Reserve only the pre-roll and minimum grain, independently on
        // both clocks. A fixed refractory interval loses close pairs.
        if at < src + ms + 4 || power <= 16. * floor.max(1e-10 * ms as f64) {
            continue;
        }
        let mapped = ((at as u64 * target as u64 + n as u64 / 2) / n as u64) as usize;
        if mapped < dst + ms + 4 || mapped + 9 * ms + 4 > target - edge {
            continue;
        }
        // One millisecond of pre-roll accounts for the detector resolution.
        let before: Vec<_> = input.iter().map(|ch| &ch[src..at - ms]).collect();
        gap::<REUSE>(&before, output, mapped - ms - dst, hop);
        for (out, ch) in output.iter_mut().zip(input) {
            out.extend_from_slice(&ch[at - ms..at + 9 * ms]);
        }
        (src, dst) = (at + 9 * ms, mapped + 9 * ms);
    }
    let tail: Vec<_> = input.iter().map(|ch| &ch[src..n - edge]).collect();
    gap::<REUSE>(&tail, output, target - edge - dst, hop);
    for (out, ch) in output.iter_mut().zip(input) {
        out.extend_from_slice(&ch[n - edge..]);
    }
}
