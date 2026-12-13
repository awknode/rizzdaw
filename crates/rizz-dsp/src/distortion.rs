//! Stereo distortion with four antialiased drive curves.

use rizz_core::params::ParamDesc;
use rizz_core::processor::Processor;

use crate::saturation::{drive_params, drive_stage};

static PARAMS: [ParamDesc; 5] =
    drive_params(&["overdrive", "clip", "fuzz", "fold"], 48.0, 18.0, -9.0);

/// Stable parameter slots and mode tokens for Distortion.
#[must_use]
pub fn params() -> &'static [ParamDesc] {
    &PARAMS
}

/// Creates a stereo distortion processor off the audio thread.
#[must_use]
pub fn create() -> Box<dyn Processor> {
    drive_stage(&PARAMS, [overdrive, clip, fuzz, fold])
}

// Each curve is paired with its continuous integral for the shared
// antiderivative antialiasing stage in saturation.rs.
fn overdrive(x: f64) -> (f64, f64) {
    let a = x.abs();
    (x / (1.0 + a), a - a.ln_1p())
}

fn clip(x: f64) -> (f64, f64) {
    if x.abs() < 1.0 {
        (x, x * x * 0.5)
    } else {
        (x.signum(), x.abs() - 0.5)
    }
}

// A crossover dead band gives notes a gated decay; the steep shoulders
// above it push louder signals towards a square wave.
fn fuzz(x: f64) -> (f64, f64) {
    let a = (x.abs() - 0.08).max(0.0);
    if a < 0.25 {
        (x.signum() * 4.0 * a, 2.0 * a * a)
    } else {
        (x.signum(), a - 0.125)
    }
}

// Reflect repeatedly at ±1. The integral has zero net change per period,
// so wrapping to [-2, 2] works even for jumps spanning many folds.
fn fold(x: f64) -> (f64, f64) {
    let t = x - 4.0 * (x * 0.25).round();
    if t.abs() <= 1.0 {
        (t, 0.5 * t * t)
    } else {
        let y = 2.0 * t.signum() - t;
        (y, 1.0 - 0.5 * y * y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::processor::ParamBlock;

    #[test]
    fn drive_modes_have_distinct_knees_and_folding() {
        // The second of two equal samples probes the transfer directly,
        // apart from a small, bounded correction from the DC blocker.
        let mut p = create();
        let block = ParamBlock::from_descs(params());
        block.set(1, 0.0);
        block.set(4, 0.0);
        for (mode, quiet, loud) in [
            (0.0, 1.0 / 21.0, 2.5 / 3.5),
            (1.0, 0.05, 1.0),
            (2.0, 0.0, 1.0),
            (3.0, 0.05, -0.5),
        ] {
            p.reset();
            block.set(0, mode);
            let mut l = [0.05; 2];
            let mut r = [2.5; 2];
            p.process(&mut l, &mut r, 2, &block);
            assert!((l[1] - quiet).abs() < 0.0002);
            assert!((r[1] - loud).abs() < 0.003);
        }
    }
}
