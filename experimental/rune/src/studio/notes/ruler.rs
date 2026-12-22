//! Label cadence in absolute beats. Subdivision lines and hit targets never
//! depend on how many labels fit. Also used by the whole-clip inspector.
pub(crate) struct Ruler {
    pub stride: u64,
    pub width: f32,
    pub inset: f32,
}

impl Ruler {
    pub fn new(bars: u64, beat_width: f32, scale: f32, subdivisions: bool) -> Self {
        // Allow a full digit per 9pt plus the decimal point and beat digit.
        let digits = bars.max(1).ilog10() + 1;
        let width = (9. * digits as f32 + 15.) * scale;
        let pitch = width + 8. * scale;
        let mut stride = if subdivisions { 1_u64 } else { 4 };
        while beat_width * (stride as f32) < pitch && stride < (1 << 62) {
            stride = if stride == 1 { 4 } else { 2 * stride };
        }
        Self {
            stride,
            width,
            inset: 3. * scale,
        }
    }

    pub fn fits(&self, beat: u64, remaining: f32) -> bool {
        beat.is_multiple_of(self.stride) && remaining >= self.width + self.inset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midi_parity_1080p_whole_clip_labels_span_the_song_without_touching() {
        let u = 1080. / 860.;
        for width in [760. * u, 1170., 1920.] {
            let area = width - 283. * u;
            let beat = area / 256.;
            let r = Ruler::new(64, beat, u, false);
            let labels: Vec<_> = (0..256)
                .filter(|&i| r.fits(i, area - i as f32 * beat))
                .collect();
            assert_eq!(labels[0], 0);
            assert!(*labels.last().unwrap() >= 48 * 4);
            assert!(
                labels
                    .windows(2)
                    .all(|pair| (pair[1] - pair[0]) as f32 * beat >= 41. * u)
            );
            assert!([76, 80, 84].iter().filter(|i| labels.contains(i)).count() <= 1);
        }
    }

    #[test]
    fn midi_parity_panned_roll_uses_absolute_beats_and_reserves_right_edge() {
        let r = Ruler::new(64, 25., 1., true);
        assert!(!r.fits(79, 150.));
        assert!(r.fits(80, 125.));
        assert!(!r.fits(84, 25.));
        let r = Ruler::new(64, 60., 1., true);
        assert!(r.fits(255, 60.));
    }
}
