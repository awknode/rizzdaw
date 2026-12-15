//! A device's input meter belongs to its resolved sidechain edge. The
//! renderer is the only writer; the UI observes a completed stereo span.
use rizz_core::TrackId;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Debug)]
pub(crate) struct KeyPeak {
    source: TrackId,
    release: f32,
    peak: AtomicU32,
}

impl KeyPeak {
    pub(crate) fn new(source: TrackId, sample_rate: u32) -> Self {
        Self {
            source,
            // Instant attack, 20 dB of decay in 300 ms independent of the
            // callback size. Compute the coefficient once during compilation.
            release: 0.1_f32.powf(1. / (0.3 * sample_rate as f32)),
            peak: AtomicU32::new(0),
        }
    }

    pub(crate) fn reset(&self) {
        self.peak.store(0, Ordering::Relaxed);
    }

    pub(crate) fn observe(&self, left: &[f32], right: &[f32]) {
        let mut peak = f32::from_bits(self.peak.load(Ordering::Relaxed));
        for (&l, &r) in left.iter().zip(right) {
            let finite = |x: f32| if x.is_finite() { x.abs() } else { 0. };
            peak = (peak * self.release).max(finite(l)).max(finite(r));
            if peak < 1e-10 {
                peak = 0.;
            }
        }
        self.peak.store(peak.to_bits(), Ordering::Relaxed);
    }

    pub(crate) fn read(&self) -> (TrackId, f32) {
        (
            self.source,
            f32::from_bits(self.peak.load(Ordering::Relaxed)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_peak_falls_twenty_db_in_three_hundred_ms_across_partitions() {
        let id = TrackId::from_u128(12);
        for rate in [44100, 48000, 96000] {
            let silence = vec![0.; rate as usize * 3 / 10];
            let mut readings = Vec::new();
            for block in [64, 480, 512, 4096] {
                let meter = KeyPeak::new(id, rate);
                meter.observe(&[0.25, f32::NAN], &[0., -0.5]);
                assert_eq!(meter.read(), (id, 0.5));
                for span in silence.chunks(block) {
                    meter.observe(span, span);
                }
                let peak = meter.read().1;
                assert!((20. * (peak / 0.5).log10() + 20.).abs() < 0.02);
                readings.push(peak.to_bits());
            }
            assert!(readings.windows(2).all(|w| w[0] == w[1]));
        }
    }
}
