//! Squash: stereo-linked three-band upward and downward compression.

use crate::multiband::dynamics::{Svf, Tuning};
use std::f64::consts::SQRT_2;

#[derive(Default)]
struct Split(Svf, Svf);

impl Split {
    fn tick(&mut self, x: f64, t: Tuning) -> (f64, f64) {
        // At Butterworth Q, LP4 + HP4 = AP2. Subtract the cascaded
        // low-pass from that all-pass instead of running a third section.
        let (lp, bp, _) = self.0.tick(x, t);
        let low = self.1.tick(lp, t).0;
        (low, x - 2. * bp - low)
    }
}

#[derive(Default)]
struct Bank([(Split, Split, Svf); 2]);

impl Bank {
    fn split(&mut self, input: [f64; 2], [a, b]: [Tuning; 2]) -> [[f64; 3]; 2] {
        std::array::from_fn(|i| {
            let (bottom, top, align) = &mut self.0[i];
            let (low, rest) = bottom.tick(input[i], a);
            let (mid, high) = top.tick(rest, b);
            // Rotate the low branch by the second split's all-pass too.
            [low - 2. * align.tick(low, b).1, mid, high]
        })
    }
}

#[cfg(test)]
mod crossover_tests {
    use super::*;
    use crate::alloc_guard::assert_no_alloc;

    #[test]
    fn lr4_impulse_sum_and_half_amplitude_splits() {
        for (low, high) in [(120., 2500.), (800., 1000.)] {
            let mut bank = Bank::default();
            let tuning = [low, high].map(|hz| Tuning::default().at(hz, SQRT_2, 48000));
            let mut ir = vec![[0.; 3]; 8192];
            assert_no_alloc(|| {
                for (i, frame) in ir.iter_mut().enumerate() {
                    let [a, b] = bank.split([if i == 0 { 1. } else { 0. }, 0.], tuning);
                    assert_eq!(b, [0.; 3]);
                    *frame = a;
                }
            });
            for hz in (0..=24000)
                .step_by(100)
                .map(f64::from)
                .chain([low.into(), high.into()])
            {
                let mut response = [[0.; 2]; 3];
                for (i, frame) in ir.iter().enumerate() {
                    let (s, c) = (std::f64::consts::TAU * hz * i as f64 / 48000.).sin_cos();
                    for ([re, im], x) in response.iter_mut().zip(frame) {
                        *re += x * c;
                        *im += x * s;
                    }
                }
                let [re, im] = response
                    .iter()
                    .fold([0., 0.], |[a, b], [x, y]| [a + x, b + y]);
                assert!((20. * re.hypot(im).log10()).abs() <= 0.1, "{hz}");
                if hz == f64::from(low) || (low == 120. && hz == f64::from(high)) {
                    let [x, y] = response[if hz == f64::from(low) { 0 } else { 2 }];
                    assert!((x.hypot(y) - 0.5).abs() < 0.0001);
                }
            }
        }
    }
}
