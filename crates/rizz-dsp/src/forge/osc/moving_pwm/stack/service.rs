//! Fixed morph (frame zero) only. Prepare the two taps flanking each seam
//! for every mip, once per immutable bank. The corrected scalar reader is
//! the control; the uncorrected reader remains a separate timing baseline.
use super::*;
mod morph;

const LEVELS: usize = CYCLE.ilog2() as usize;
type Frame = [[[f32; 2]; 2]; LEVELS];

// Keep raw integer cells. A subnormal can contribute to a normal blend,
// and two normal cells can cancel into a subnormal.
fn prepare_frame(bank: &Tables, frame: usize) -> Frame {
    std::array::from_fn(|level| {
        [[CYCLE - 1, 1], [CYCLE / 2 - 1, CYCLE / 2 + 1]]
            .map(|cells| cells.map(|cell| bank.trial_cell(frame, level, cell)))
    })
}

#[inline]
fn slope(pair: [f32; 2]) -> f64 {
    let [before, after] = pair.map(|x| if x.is_normal() { f64::from(x) } else { 0. });
    (after - before) * (CYCLE / 2) as f64
}

struct Seams<'a> {
    bank: &'a Tables,
    // [level][wrap or moving junction][before or after]
    taps: Frame,
}

impl<'a> Seams<'a> {
    fn prepare(bank: &'a Tables) -> Self {
        let taps = prepare_frame(bank, 0);
        Self { bank, taps }
    }

    #[inline]
    fn derivative(&self, mip: Mip, seam: usize) -> f64 {
        let (_, _, level, mix) = mip.coordinates();
        let k = usize::from(level);
        let weight = f32::from_bits(mix);
        // Blending two precomputed slopes instead would round in a
        // different order. Interpolate each f32 tap, then subtract in f64.
        let [a, b] = self.taps[k][seam];
        let pair = if weight == 0. {
            [a, b]
        } else {
            let [c, d] = self.taps[k + 1][seam];
            [a + weight * (c - a), b + weight * (d - b)]
        };
        slope(pair)
    }

    #[inline]
    fn sample(&self, lane: &mut Lane<'_>, p: Point) -> f32 {
        if !std::ptr::eq(self.bank, lane.bank) {
            return lane.sample::<true>(p);
        }
        let raw = lane.sample::<false>(p);
        correct(lane, p, raw, |mip, seam| self.derivative(mip, seam))
    }
}

#[inline]
fn correct(lane: &mut Lane<'_>, p: Point, raw: f32, derivative: impl Fn(Mip, usize) -> f64) -> f32 {
    let width = 0.5 - 0.49 * p.amount;
    let motion = width - lane.previous_width;
    lane.previous_width = width;
    let wrap = p.phase.min(1. - p.phase);
    let junction = (p.phase - width).abs();
    let rate = lane.rate.abs();
    let relative = (lane.rate - motion).abs();
    let at_wrap = wrap < RADIUS * rate;
    let at_junction = junction < RADIUS * relative;
    if !at_wrap && !at_junction {
        return raw;
    }
    let jump = 0.5 / width - 0.5 / (1. - width);
    let mut y = f64::from(raw);
    if at_wrap {
        y += derivative(lane.mip, 0) * jump * rate * lane.kernel.value(wrap / rate);
    }
    if at_junction {
        y += derivative(lane.mip, 1) * -jump * relative * lane.kernel.value(junction / relative);
    }
    y as f32
}

#[test]
fn moving_pwm_service_flushes_only_after_the_final_blend() {
    // The second harmonic contributes ~1.23e-38 at cell 1 in level 1.
    // Half of that must flush, but adding the first harmonic's ~9.2e-39
    // before blending must leave a nonzero derivative at the wrap.
    let h = 1. / CYCLE as f64;
    let rate = 0.25 / 2_f64.sqrt();
    for low in [0., 3e-36] {
        let wave = std::array::from_fn(|i| {
            let x = std::f64::consts::TAU * i as f64 * h;
            (low * x.sin() + 2e-36 * (2. * x).sin()) as f32
        });
        let bank = Tables::build(&[wave]).unwrap();
        let cache = Seams::prepare(&bank);
        let mut mip = Mip::default();
        let before = bank.read(1. - h, Morph::default(), rate, &mut mip);
        let after = bank.sample(h, 0., rate);
        let expected = (f64::from(after) - f64::from(before)) * (CYCLE / 2) as f64;
        assert_eq!(expected == 0., low == 0.);
        assert_eq!(cache.derivative(mip, 0).to_bits(), expected.to_bits());
    }
}

#[test]
fn moving_pwm_service_tracks_rate_reversals_width_jumps_and_bank_changes() {
    let kernel = Residual::prepare();
    // Deliberately bright and asymmetric so wrong levels, slopes or tap
    // identities survive f32 rounding. Exercise both bank storage layouts.
    let ramp = std::array::from_fn(|i| i as f32 / 1024. - 1.);
    let pulse = ramp.map(|x| if x < 0. { -0.75 } else { 0.5 });
    let small = Tables::build(&[ramp]).unwrap();
    let large = Tables::build(&vec![pulse; 13]).unwrap();
    let caches = [Seams::prepare(&small), Seams::prepare(&large)];
    let lane = || Lane {
        bank: &small,
        kernel: &kernel,
        rate: 0.,
        previous_width: 0.5,
        mip: Mip::default(),
    };
    let mut scalar = lane();
    let mut fast = lane();
    let mut phase = 0.;
    let mut hits = [0_usize; 4];
    let mut levels = [false; LEVELS];
    assert_no_alloc(|| {
        for i in 0..65536usize {
            let bank = (i / 257) % 2;
            let cache = &caches[if i % 29 == 0 { 1 - bank } else { bank }];
            let amount = match i % 31 {
                0 => 0.,
                1 => 1.,
                _ => f64::from((i % 197) as f32 / 196.),
            };
            let width = 0.5 - 0.49 * amount;
            let edge = 0.25 / (1usize << (i / 13 % LEVELS)) as f64;
            let magnitude = match i % 13 {
                0 => 0.,
                1 => 0.5,
                2 => edge * 2. * width,
                3 => edge.next_up() * 2. * width,
                4 => edge.next_down() * 2. * width,
                _ => 0.00001 + 0.075 * (i % 997) as f64 / 997.,
            };
            let rate = if i / 89 % 2 == 0 {
                magnitude
            } else {
                -magnitude
            };
            scalar.rate = rate;
            fast.rate = rate;
            scalar.bank = caches[bank].bank;
            fast.bank = caches[bank].bank;
            phase = match i % 23 {
                0 => 0.,
                1 => 1.,
                2 => width,
                3 => (RADIUS * magnitude).min(1.),
                _ => advance_phase(phase, rate),
            };
            let wrap = phase.min(1. - phase) < RADIUS * magnitude;
            let junction =
                (phase - width).abs() < RADIUS * (rate - (width - scalar.previous_width)).abs();
            hits[usize::from(wrap) + 2 * usize::from(junction)] += 1;
            let p = Point { phase, amount };
            let expected = scalar.sample::<true>(p);
            let actual = cache.sample(&mut fast, p);
            assert_eq!(actual.to_bits(), expected.to_bits(), "sample {i}");
            assert_eq!(fast.previous_width, scalar.previous_width);
            assert_eq!(fast.mip.coordinates(), scalar.mip.coordinates());
            levels[usize::from(fast.mip.coordinates().2)] = true;
        }
    });
    assert!(levels.into_iter().all(|seen| seen));
    assert!(hits.iter().all(|&n| n > 0));
    eprintln!(
        "moving_pwm_service none/wrap/junction/both {hits:?} tap bytes={}",
        std::mem::size_of_val(&caches[0].taps)
    );
}

#[test]
#[ignore = "serialized release: raw, corrected, and prepared fixed-morph stack costs"]
fn moving_pwm_service_paired_stereo() {
    let kernel = Residual::prepare();
    for (bin, modulation, third) in [(19, 0, 0.), (137, 31, 0.2), (-137, 31, 0.), (293, 31, 0.)] {
        let case = Case {
            bin,
            third,
            origin: 0.137,
            modulation,
        };
        let bank = Tables::build(&[std::array::from_fn(|i| {
            case.wave(TAU * i as f64 / CYCLE as f64) as f32
        })])
        .unwrap();
        let cache = Seams::prepare(&bank);
        let amounts: Vec<_> = (0..N)
            .map(|i| ((0.5 - case.coordinate(i as f64).1) / 0.49) as f32)
            .collect();
        for (n, spread) in [(3, 0.4), (7, 0.9)] {
            let mut stack = voices(&bank, &kernel, n, case, spread);
            let mut outputs = [empty(), empty(), empty()];
            let mut costs = [[0u128; 12]; 3];
            // All six execution orders, twice after warm-up.
            for run in 0..15usize {
                for step in 0..3 {
                    let side = (run + if run % 2 == 0 { step } else { 2 * step }) % 3;
                    for v in &mut stack {
                        v.phase = v.case.origin;
                        v.lane.previous_width = 0.5 - 0.49 * f64::from(amounts[N - 1]);
                        v.lane.mip = Mip::default();
                    }
                    let out = &mut outputs[side];
                    let start = Instant::now();
                    assert_no_alloc(|| match side {
                        0 => render::<false>(&mut stack, &amounts, out),
                        1 => render::<true>(&mut stack, &amounts, out),
                        _ => {
                            render_using(&mut stack, &amounts, out, |lane, p| cache.sample(lane, p))
                        }
                    });
                    black_box(out);
                    if run >= 3 {
                        costs[side][run - 3] = start.elapsed().as_nanos();
                    }
                }
                assert!(
                    outputs[1]
                        .iter()
                        .flatten()
                        .zip(outputs[2].iter().flatten())
                        .all(|(x, y)| x.to_bits() == y.to_bits())
                );
            }
            let wins = costs[2]
                .iter()
                .zip(costs[1])
                .filter(|(x, y)| **x < *y)
                .count();
            let median = costs.map(|mut c| {
                c.sort_unstable();
                (c[5] + c[6]) as f64 / (2. * N as f64)
            });
            eprintln!(
                "moving_pwm_service {case:?} voices={n} raw/scalar/prepared ns/frame={median:?} prepared wins={wins}/12"
            );
        }
    }
}
