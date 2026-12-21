//! Linked, length-preserving preview envelopes. Exact is the untouched
//! master oracle. Taper applies only to the private worker result.
pub(super) enum Cut {
    Exact,
    Taper,
}

// Five milliseconds rounded to the nearest frame, capped at 192 kHz.
fn intervals(rate: u32) -> usize {
    ((rate.min(192_000) + 100) / 200).max(1) as usize
}

// Cubic smoothstep has zero slope at both ends. Evaluate from the quiet
// edge, avoiding subtraction of nearly equal floats at release.
fn gain(distance: usize, span: usize) -> f32 {
    let t = distance as f32 / span.max(1) as f32;
    t * t * (3. - 2. * t)
}

pub(super) fn taper(samples: &mut [Vec<f32>; 2], rate: u32) {
    let spans = spans(samples[0].len().min(samples[1].len()), rate, [0, 0]);
    apply(samples, spans);
}

// Default to the usual private preview fade on an exposed edge. If an
// audible margin exists, reach unity at the protected boundary, even for
// sub-five-ms margins. Keep the baseline non-overlap cap for short cues.
pub(super) fn spans(length: usize, rate: u32, margins: [usize; 2]) -> [usize; 2] {
    let full = intervals(rate).min(length.saturating_sub(1) / 2);
    margins.map(|n| if n == 0 { full } else { full.min(n) })
}

pub(super) fn apply(samples: &mut [Vec<f32>; 2], [attack, release]: [usize; 2]) {
    let [l, r] = samples;
    let n = l.len().min(r.len());
    if n < 3 {
        // Both samples are cuts. Do not invent a longer audible selection.
        l[..n].fill(0.);
        r[..n].fill(0.);
        return;
    }
    for i in 0..attack {
        let scale = gain(i, attack);
        l[i] *= scale;
        r[i] *= scale;
    }
    for i in 0..release {
        let scale = gain(i, release);
        let j = n - 1 - i;
        l[j] *= scale;
        r[j] *= scale;
    }
}

#[derive(Clone, Copy)]
pub(super) struct Release {
    pub(super) stop: usize,
    span: usize,
}

impl Release {
    pub(super) fn new(at: usize, length: usize, rate: u32) -> Self {
        let span = intervals(rate).min(length.saturating_sub(at).saturating_sub(1));
        Self {
            stop: at.saturating_add(span + 1).min(length),
            span,
        }
    }

    pub(super) fn apply(self, at: usize, left: &mut [f32], right: &mut [f32]) {
        let remaining = self.stop.saturating_sub(at).saturating_sub(1);
        for (i, (l, r)) in left.iter_mut().zip(right).enumerate() {
            let scale = gain(remaining.saturating_sub(i), self.span);
            *l *= scale;
            *r *= scale;
        }
    }
}

#[test]
fn selected_mix_cue_context_tapers_protect_each_interior_transient() {
    // 44.1 kHz / 120 BPM. The two sides of this short pass have
    // independently rounded margins, one tick before and two ticks after.
    let lengths = spans(115, 44_100, [23, 46]);
    assert_eq!(lengths, [23, 46]);
    let mut samples = [vec![1.; 115], vec![-0.5; 115]];
    apply(&mut samples, lengths);
    let [left, right] = samples;
    assert_eq!((left[0], left[114]), (0., 0.));
    assert!(left[22] < 1. && left[69] < 1.);
    assert!(left[23..69].iter().all(|&v| v == 1.));
    assert_eq!(left[91], 0.5);
    assert!(left.iter().zip(right).all(|(l, r)| -0.5 * l == r));
    assert_eq!(spans(4000, 48_000, [0, 25]), [240, 25]);
    assert_eq!(spans(4000, 48_000, [25, 0]), [25, 240]);
}

#[test]
fn selected_mix_cue_edges_leave_a_sustained_tone_in_phase() {
    for (rate, span) in [
        (44_100, 221usize),
        (48_000, 240),
        (96_000, 480),
        (192_000, 960),
    ] {
        let n = rate as usize;
        let raw: Vec<_> = (0..n)
            .map(|i| (std::f64::consts::TAU * 440. * i as f64 / f64::from(rate)).cos() as f32)
            .collect();
        let mut pair = [raw.clone(), raw.iter().map(|x| -0.5 * x).collect()];
        taper(&mut pair, rate);
        let [l, r] = pair;
        assert_eq!((l[0], l[n - 1]), (0., 0.));
        assert_eq!(&l[span..n - span], &raw[span..n - span]);
        assert!(l.iter().zip(&r).all(|(&a, &b)| -0.5 * a == b));
        let crossings = |x: &[f32]| {
            x.windows(2)
                .enumerate()
                .filter(|(_, p)| p[0] < 0. && p[1] >= 0.)
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        };
        assert_eq!(crossings(&l).len(), 440);
        assert_eq!(crossings(&l), crossings(&raw));
        let mut held = [vec![1.; n], vec![-1.; n]];
        taper(&mut held, rate);
        let max_step = held[0]
            .windows(2)
            .map(|p| (p[1] - p[0]).abs())
            .fold(0f32, f32::max);
        assert!(max_step < 0.007);
        assert!(held[0][span..n - span].iter().all(|&x| x == 1.));
    }
    for n in 1..=483 {
        let mut pair = [vec![1.; n], vec![-1.; n]];
        taper(&mut pair, 48_000);
        let [l, r] = pair;
        assert_eq!((l.len(), r.len()), (n, n));
        assert!(l.iter().eq(l.iter().rev()));
        assert!(
            l.iter()
                .zip(r)
                .all(|(&a, b)| a == -b && (0.0..=1.).contains(&a))
        );
        assert_eq!(l[0], 0.);
        assert_eq!(l[n / 2], if n < 3 { 0. } else { 1. });
    }
}
