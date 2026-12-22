//! A candidate is a native frame boundary, never a downmixed sample.
use std::ops::Range;

pub const RADIUS: usize = 128;

fn nearest(at: usize, clip: Range<usize>, mut crosses: impl FnMut(usize) -> bool) -> Option<usize> {
    let first = at.saturating_sub(RADIUS).max(clip.start.saturating_add(1));
    let last = at.saturating_add(RADIUS).min(clip.end.checked_sub(1)?);
    // Earlier boundary wins a tie. At most 257 candidates per endpoint.
    (first..=last)
        .filter(|&i| crosses(i))
        .min_by_key(|&i| at.abs_diff(i))
}

pub fn find(channels: &[Box<[f32]>], clip: Range<usize>, at: usize) -> Option<usize> {
    if !(1..=2).contains(&channels.len()) || channels.iter().any(|c| c.len() < clip.end) {
        return None;
    }
    let end = clip.end;
    nearest(at, clip, |i| {
        channels.iter().all(|channel| {
            let a = channel[i - 1];
            let mut b = channel[i];
            // Count an isolated zero at its own index only if the signal passes
            // through it. Silence, touching zero and non-finite PCM don't count.
            if b == 0. && i + 1 < end {
                b = channel[i + 1];
            }
            a.is_finite() && b.is_finite() && ((a < 0. && b > 0.) || (a > 0. && b < 0.))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dc_silence_and_touching_zero_are_not_crossings() {
        for value in [0., 0.2, -0.2, f32::MIN_POSITIVE] {
            assert_eq!(find(&[vec![value; 400].into()], 0..400, 200), None);
        }
        let pcm = [vec![0.1, 0., 0.2, f32::NAN, -0.1, f32::INFINITY, -0.2].into()];
        assert_eq!(find(&pcm, 0..7, 3), None);
    }

    #[test]
    fn opposition_cannot_fake_a_crossing_but_both_polarities_can_cross() {
        let pcm = [
            vec![0.1, 0.3, -0.1, -0.1, 0.1].into(),
            vec![-0.3, -0.1, -0.1, 0.1, -0.1].into(),
        ];
        // Mean crosses at 1; left alone at 2; right alone at 3.
        assert_eq!(find(&pcm, 0..4, 1), None);
        assert_eq!(find(&pcm, 0..5, 1), Some(4));
    }

    #[test]
    fn respects_trim_edges_exact_zero_ties_and_radius() {
        let pcm = [vec![-0.1, 0.1, 0., -0.1, 0.1].into()];
        assert_eq!(find(&pcm, 0..5, 3), Some(2));
        assert_eq!(find(&pcm, 1..3, 2), None);
        assert_eq!(find(&pcm, 1..4, 4), Some(2));
        let mut samples = vec![0.1; 300];
        samples[0] = -0.1;
        let pcm = [samples.into()];
        assert_eq!(find(&pcm, 0..300, 129), Some(1));
        assert_eq!(find(&pcm, 0..300, 130), None);
    }

    #[test]
    fn huge_clip_work_is_bounded_even_near_address_limit() {
        let mut count = 0;
        assert_eq!(
            nearest(usize::MAX / 2, 0..usize::MAX, |_| {
                count += 1;
                false
            }),
            None
        );
        assert_eq!(count, 257);
        assert_eq!(
            nearest(usize::MAX, 0..usize::MAX, |_| true),
            Some(usize::MAX - 1)
        );
        assert_eq!(nearest(0, 0..usize::MAX, |_| true), Some(1));
    }
}
