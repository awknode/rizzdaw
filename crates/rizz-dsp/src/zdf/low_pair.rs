use super::{Filter, FilterParams, Mode, Svf, Zdf, bounded, flush};

/// Fixed patch controls for one noncascaded low-pass stage. Only cutoff
/// varies across samples and voices. No channel state belongs to the patch.
pub struct PreparedLow {
    params: FilterParams,
    damping: f32,
    db: f32,
    gain: f32,
}

impl PreparedLow {
    #[must_use]
    pub fn prepare(params: FilterParams) -> Option<Self> {
        if params.cascade || !matches!(params.mode, Mode::Low) {
            return None;
        }
        let r = flush(params.resonance).clamp(0., 1.);
        let db = flush(params.drive_db).clamp(0., 36.);
        Some(Self {
            params,
            damping: std::f32::consts::SQRT_2 * (1. - 0.95 * r),
            db,
            gain: if db == 0. { 1. } else { 10_f32.powf(db / 20.) },
        })
    }

    /// Bind scratch to one damping value. Zero cannot match a valid cutoff.
    #[inline]
    #[must_use]
    pub fn frame(&self) -> LowFrame<'_> {
        LowFrame {
            stage: self,
            hz: 0.,
            rate: 0.,
            g: 0.,
            denominator: 0.,
        }
    }
}

/// Scratch shared by voice pairs within one sample, never across stages.
pub struct LowFrame<'a> {
    stage: &'a PreparedLow,
    hz: f32,
    rate: f32,
    g: f32,
    denominator: f32,
}

impl LowFrame<'_> {
    /// Use each pair's actual smoothed cutoff, not the common ramp target.
    #[inline]
    pub fn process(
        &mut self,
        [left, right]: &mut [Zdf; 2],
        input: [f32; 2],
        cutoff_hz: f32,
    ) -> [f32; 2] {
        if left.rate != right.rate {
            let p = FilterParams {
                cutoff_hz,
                ..self.stage.params
            };
            return [left.process(input[0], p), right.process(input[1], p)];
        }
        let hz = flush(cutoff_hz).clamp(20., 20000.);
        if hz != self.hz || left.rate != self.rate {
            self.hz = hz;
            self.rate = left.rate;
            self.g = if left.pair_hz == hz {
                left.pair_g
            } else {
                left.warp(hz)
            };
            self.denominator = 1. + self.g * (self.g + self.stage.damping);
        }
        // Keep the generic pair's local cache coherent even on a shared hit.
        left.pair_hz = hz;
        left.pair_g = self.g;
        left.pair_db = self.stage.db;
        left.pair_gain = self.stage.gain;
        let same = input[0].to_bits() == input[1].to_bits()
            && left.sections[0].band.to_bits() == right.sections[0].band.to_bits()
            && left.sections[0].low.to_bits() == right.sections[0].low.to_bits();
        let tick = |s: &mut Svf, x: f32| {
            let x = (bounded(x) * self.stage.gain).tanh();
            let band = (s.band + self.g * (x - s.low)) / self.denominator;
            let low = s.low + self.g * band;
            s.band = bounded(2. * band - s.band);
            s.low = bounded(2. * low - s.low);
            bounded(low)
        };
        let l = tick(&mut left.sections[0], input[0]);
        if same {
            right.sections[0] = left.sections[0];
            [l, l]
        } else {
            [l, tick(&mut right.sections[0], input[1])]
        }
    }
}
