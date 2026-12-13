//! ITU-R BS.1770-5 Annex 1, front channels only (unit weights).

#[derive(Clone, Copy)]
struct Filter {
    b: [f64; 3],
    a: [f64; 2],
    state: [f64; 2],
}

impl Filter {
    fn new(rate: u32, numerator: [f64; 3], denominator: [f64; 3]) -> Self {
        // Retune the 48 kHz tables by bilinear substitution. For one delay
        // d in the original transfer function, substitute (k+d)/(1+k*d).
        let k = (48000. - f64::from(rate)) / (48000. + f64::from(rate));
        let remap = |[a, b, c]: [f64; 3]| {
            [
                a + b * k + c * k * k,
                2. * k * (a + c) + b * (1. + k * k),
                a * k * k + b * k + c,
            ]
        };
        let [a0, a1, a2] = remap(denominator);
        Self {
            b: remap(numerator).map(|v| v / a0),
            a: [a1 / a0, a2 / a0],
            state: [0.; 2],
        }
    }

    fn apply(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.state[0];
        self.state[0] = self.b[1] * x - self.a[0] * y + self.state[1];
        self.state[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

pub(super) struct Meter {
    filters: [[Filter; 2]; 2],
    rate: u64,
    next: u64,
    hops: u64,
    energy: [f64; 4],
    start: [u64; 4],
    // One scalar per complete block above the absolute gate, never PCM.
    blocks: Vec<f64>,
    absolute_gate: f64,
}

impl Meter {
    pub fn new(rate: u32) -> Self {
        let shelf = Filter::new(
            rate,
            [1.53512485958697, -2.69169618940638, 1.19839281085285],
            [1., -1.69065929318241, 0.73248077421585],
        );
        let high_pass = Filter::new(
            rate,
            [1., -2., 1.],
            [1., -1.99004745483398, 0.99007225036621],
        );
        Self {
            filters: [[shelf, high_pass]; 2],
            rate: u64::from(rate),
            next: u64::from(rate + 5) / 10,
            hops: 0,
            energy: [0.; 4],
            start: [0; 4],
            blocks: vec![],
            absolute_gate: 10_f64.powf((-70. + 0.691) / 10.),
        }
    }

    pub fn push(&mut self, frame: &[f64], frames: u64) -> Option<f64> {
        let slot = self.hops as usize % 4;
        for (&x, [shelf, hp]) in frame.iter().zip(&mut self.filters) {
            let y = hp.apply(shelf.apply(x));
            self.energy[slot] += y * y;
        }
        if frames == self.next {
            // Round each 100 ms boundary independently to prevent drift.
            self.hops += 1;
            self.next = ((self.hops + 1) * self.rate + 5) / 10;
            let oldest = self.hops as usize % 4;
            if self.hops >= 4 {
                let power = self.energy.iter().sum::<f64>() / (frames - self.start[oldest]) as f64;
                if power > self.absolute_gate {
                    self.blocks.push(power);
                }
            }
            self.energy[oldest] = 0.;
            self.start[oldest] = frames;
            return Some(self.energy[slot]);
        }
        None
    }

    pub fn integrated(self) -> Option<f64> {
        if self.blocks.is_empty() {
            return None;
        }
        // -10 LU relative to the absolute-gated arithmetic mean power.
        let relative = self.blocks.iter().sum::<f64>() / self.blocks.len() as f64 * 0.1;
        let mut sum = 0.;
        let mut count = 0;
        for power in self.blocks {
            if power > relative {
                sum += power;
                count += 1;
            }
        }
        Some(-0.691 + 10. * (sum / f64::from(count)).log10())
    }
}
