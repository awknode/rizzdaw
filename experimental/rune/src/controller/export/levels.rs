//! Offline WAV encoder input. No audio history, second pass or per-frame allocation.
use rizz_core::TrackId;

/// Linear amplitudes, left then right. `clipped` counts channel samples strictly
/// above full scale in magnitude, even for float files which preserve overs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StereoLevels {
    pub frames: u64,
    pub peak: [f32; 2],
    pub rms: [f64; 2],
    pub clipped: [u64; 2],
}

impl StereoLevels {
    pub fn silent(&self) -> bool {
        self.peak == [0.; 2]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StemLevels {
    pub track: TrackId,
    pub name: String,
    pub levels: StereoLevels,
}

#[derive(Default)]
pub(super) struct Meter {
    peak: [f32; 2],
    squares: [f64; 2],
    clipped: [u64; 2],
    frames: u64,
}

impl Meter {
    // Feed the original pair only after the encoder has accepted both finite
    // samples. Widen before squaring: even the smallest nonzero f32 matters.
    pub(super) fn observe(&mut self, pair: [f32; 2]) {
        for (ch, sample) in pair.into_iter().enumerate() {
            let level = sample.abs();
            self.peak[ch] = self.peak[ch].max(level);
            self.clipped[ch] += u64::from(level > 1.);
            let x = f64::from(sample);
            self.squares[ch] += x * x;
        }
        self.frames += 1;
    }

    pub(super) fn finish(self, expected: usize) -> anyhow::Result<StereoLevels> {
        anyhow::ensure!(
            self.frames != 0 && self.frames == expected as u64,
            "WAV frame count mismatch"
        );
        Ok(StereoLevels {
            frames: self.frames,
            peak: self.peak,
            rms: self.squares.map(|sum| (sum / self.frames as f64).sqrt()),
            clipped: self.clipped,
        })
    }
}

#[test]
fn stereo_meter_counts_channel_overs_and_keeps_quiet_nonzero_samples() -> anyhow::Result<()> {
    let mut meter = Meter::default();
    for pair in [[0., 0.], [1., -1.], [-2., 0.5], [2., 0.]] {
        meter.observe(pair);
    }
    let levels = meter.finish(4)?;
    assert_eq!(levels.peak, [2., 1.]);
    assert_eq!(levels.clipped, [2, 0]);
    assert_eq!(levels.rms, [1.5, 0.3125_f64.sqrt()]);
    let mut meter = Meter::default();
    meter.observe([0., f32::MIN_POSITIVE]);
    let quiet = meter.finish(1)?;
    assert!(!quiet.silent());
    assert_eq!(quiet.rms, [0., f64::from(f32::MIN_POSITIVE)]);
    Ok(())
}
