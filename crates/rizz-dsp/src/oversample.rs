//! X0: streaming, linear-phase oversampling. Use one instance per channel.
//! The transition is 0.45–0.55 times the lower sample rate at each stage.

/// Fixed rate chosen at plan construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Factor {
    X2,
    X4,
}

// 161-tap half-band FIR, centre at 80. The even phase is a pure delay.
// Odd interpolation weights, outside to centre: for d = 79,77,...,1,
// w = sin(pi*d/2)/d * I0(11*sqrt(1-(d/80)^2)) (Kaiser window).
// Divide by twice the sum for unity DC after mirroring. Decimation uses
// half the interpolation coefficients, including the centre tap.
#[rustfmt::skip]
const ODD: [f64; 40] = [
    -2.106344739465e-06, 5.465790688445e-06, -1.135076735483e-05, 2.091370359894e-05,
    -3.564019743126e-05, 5.740347232188e-05, -8.852046301193e-05, 0.0001318085546709,
    -0.0001906420307525, 0.0002690074150885, -0.0003715571456752, 0.000503661417815,
    -0.0006714586148957, 0.0008819055470649, -0.001142829796532, 0.001462987900892,
    -0.001852135006248, 0.002321114160508, -0.002881976855222, 0.003548151168974,
    -0.004334680561773, 0.005258566057176, -0.006339258931578, 0.00759937296333,
    -0.009065719674354, 0.0107708254502, -0.01275518162174, 0.01507063700786,
    -0.01778562473389, 0.02099343947014, -0.02482580246214, 0.02947605457826,
    -0.03524094440113, 0.04260101228601, -0.05238866171024, 0.06618028183873,
    -0.08736047497062, 0.1247402179796, -0.2106472192193, 0.6360989587456,
];

fn odd(history: &[f64; 80]) -> f64 {
    let mut sum = 0.0;
    for (i, weight) in ODD.iter().enumerate() {
        sum += weight * (history[i] + history[79 - i]);
    }
    sum
}

struct Stage {
    input: [f64; 80],
    even: [f64; 40],
    odd: [f64; 80],
}

impl Stage {
    const fn new() -> Self {
        Self {
            input: [0.0; 80],
            even: [0.0; 40],
            odd: [0.0; 80],
        }
    }

    fn up(&mut self, x: f64) -> [f64; 2] {
        self.input.rotate_right(1);
        self.input[0] = x;
        [self.input[40], odd(&self.input)]
    }

    fn down(&mut self, [a, b]: [f64; 2]) -> f64 {
        // Keep time 2n: the newest odd sample used is at 2n-1.
        let y = 0.5 * (self.even[39] + odd(&self.odd));
        self.even.rotate_right(1);
        self.even[0] = a;
        self.odd.rotate_right(1);
        self.odd[0] = b;
        y
    }
}

/// Mono converter with persistent interpolation and decimation histories.
pub struct Oversampler {
    factor: Factor,
    outer: Stage,
    inner: Stage,
}

impl Oversampler {
    #[must_use]
    pub const fn new(factor: Factor) -> Self {
        Self {
            factor,
            outer: Stage::new(),
            inner: Stage::new(),
        }
    }

    /// Round-trip delay in original frames: 2*(80/2) plus 2*(80/4) at 4×.
    #[must_use]
    pub const fn latency_samples(&self) -> u32 {
        match self.factor {
            Factor::X2 => 80,
            Factor::X4 => 120,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new(self.factor);
    }

    /// Run `effect` at the high rate, in time order. Its own delay, if
    /// any, is additional. Keep callback state across blocks too.
    #[must_use]
    pub fn process(&mut self, input: f32, mut effect: impl FnMut(f64) -> f64) -> f32 {
        let input = if input.is_finite() {
            f64::from(input)
        } else {
            0.0
        };
        let mut apply = |x| {
            let y = effect(x);
            if y.is_finite() {
                y.clamp(f32::MIN as f64, f32::MAX as f64)
            } else {
                0.0
            }
        };
        let pair = self.outer.up(input);
        let wet = match self.factor {
            Factor::X2 => pair.map(apply),
            Factor::X4 => pair.map(|x| {
                let high = self.inner.up(x).map(&mut apply);
                self.inner.down(high)
            }),
        };
        self.outer.down(wet).clamp(f32::MIN as f64, f32::MAX as f64) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloc_guard::assert_no_alloc;
    use std::f64::consts::TAU;

    // DTFT of measured impulse responses. Frequencies in original fs.
    fn measure(name: &str, impulse: &[f64], rate: usize) {
        let (mut low, mut high, mut stop) = (1.0_f64, 1.0_f64, 0.0_f64);
        for k in 0..=2000 * rate {
            let f = k as f64 / 4000.0;
            let (s, c) = (TAU * f / rate as f64).sin_cos();
            let (mut re, mut im) = (0.0, 0.0);
            for &x in impulse.iter().rev() {
                (re, im) = (x + c * re - s * im, s * re + c * im);
            }
            let a = re.hypot(im);
            assert!(a.is_finite());
            if f <= 0.45 {
                low = low.min(a);
                high = high.max(a);
            } else if f >= 0.55 {
                stop = stop.max(a);
            }
        }
        let ripple = 20.0 * (high / low).log10();
        println!("{name} ripple {ripple:.7} dB");
        assert!(ripple <= 0.1);
        if rate > 1 {
            let attenuation = -20.0 * stop.log10();
            println!("{name} attenuation {attenuation:.3} dB");
            assert!(attenuation >= 90.0);
        }
    }

    #[test]
    fn x0_passband_stopband_and_impulse_delay() {
        for (factor, rate, delay) in [(Factor::X2, 2, 80), (Factor::X4, 4, 120)] {
            let mut os = Oversampler::new(factor);
            let mut up = Vec::new();
            let mut round = Vec::new();
            for n in 0..256 {
                let y = os.process(if n == 0 { 1.0 } else { 0.0 }, |x| {
                    up.push(x / rate as f64);
                    x
                });
                round.push(f64::from(y));
            }
            assert_eq!(up.len(), 256 * rate);
            let peak = round
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .unwrap()
                .0;
            println!("{factor:?} peak {peak} frames");
            assert_eq!(peak, delay);
            assert_eq!(os.latency_samples() as usize, peak);
            measure("round trip", &round, 1);
            measure("interpolator", &up, rate);

            // Probe every input phase separately: y_p[n] = h[n*rate-p].
            let mut down = vec![0.0; 256 * rate];
            for phase in 0..rate {
                os.reset();
                let mut t = 0;
                for n in 0..256 {
                    let y = os.process(0.0, |_| {
                        t += 1;
                        if t == phase + 1 { 1.0 } else { 0.0 }
                    });
                    if n * rate >= phase {
                        down[n * rate - phase] = f64::from(y);
                    }
                }
            }
            measure("decimator", &down, rate);
        }
    }

    #[test]
    fn r_rt_01_r_eng_06_partition_reset_and_nonlinearity() {
        for factor in [Factor::X2, Factor::X4] {
            let mut os = Oversampler::new(factor);
            let mut render = |size| {
                let mut samples: Vec<_> = (0..8197).map(|i| (i as f32 * 0.17).sin()).collect();
                assert_no_alloc(|| {
                    os.reset();
                    for block in samples.chunks_mut(size) {
                        for x in block {
                            *x = os.process(*x, |v| (v * 3.0).tanh());
                        }
                    }
                });
                samples.into_iter().map(f32::to_bits).collect::<Vec<_>>()
            };
            let expected = render(8197);
            for size in [64, 256, 480, 512, 4096] {
                assert_eq!(render(size), expected);
            }
        }
    }
}
