//! Test-only prepared taps for moving wavetable positions. The scalar
//! control reads the canonical table at each seam even during a bank swap.
use super::*;
use crate::forge::tables::MorphCache;

type Frame = [[[f32; 2]; 2]; LEVELS];

struct Moving<'a> {
    bank: &'a Tables,
    taps: Box<[Frame]>,
}

impl<'a> Moving<'a> {
    fn prepare(bank: &'a Tables) -> Self {
        let taps = (0..bank.trial_frames())
            .map(|frame| {
                std::array::from_fn(|level| {
                    [[CYCLE - 1, 1], [CYCLE / 2 - 1, CYCLE / 2 + 1]]
                        .map(|cells| cells.map(|cell| bank.trial_cell(frame, level, cell)))
                })
            })
            .collect();
        Self { bank, taps }
    }

    #[inline]
    fn derivative(&self, mip: Mip, morph: Morph, seam: usize) -> f64 {
        let (_, _, level, bits) = mip.coordinates();
        let level = usize::from(level);
        let mix = f32::from_bits(bits);
        let (frame, weight) = morph.frame_pair();
        let blend =
            |a: [f32; 2], b: [f32; 2], t: f32| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
        let read = |i: usize| {
            let row = &self.taps[i];
            let a = row[level][seam];
            if mix == 0. {
                a
            } else {
                blend(a, row[level + 1][seam], mix)
            }
        };
        let a = read(frame);
        let pair = if weight == 0. {
            a
        } else {
            blend(a, read(frame + 1), weight)
        };
        let [before, after] = pair.map(|x| if x.is_normal() { f64::from(x) } else { 0. });
        (after - before) * (CYCLE / 2) as f64
    }

    #[inline]
    fn sample(&self, lane: &mut Lane<'_>, p: Point, morph: Morph) -> f32 {
        if !std::ptr::eq(self.bank, lane.bank) {
            return lane.at_morph::<true>(p, morph);
        }
        let raw = lane.at_morph::<false>(p, morph);
        correct(lane, p, raw, |mip, seam| self.derivative(mip, morph, seam))
    }
}

fn bank(count: usize, offset: usize) -> std::sync::Arc<Tables> {
    let frames: Vec<_> = (0..count)
        .map(|i| {
            std::array::from_fn(|j| {
                let phase = (j * (i + 1) + i * 53 + offset) % CYCLE;
                phase as f32 / 1024. - 1.
            })
        })
        .collect();
    Tables::build(&frames).unwrap()
}

#[test]
fn moving_pwm_morph_seams_match_across_bank_and_geometry_changes() {
    let kernel = Residual::prepare();
    // 3 frames use cubic coefficients, 14 use cycles. Two equal-sized
    // banks deliberately share every position key but no actual waveform.
    let banks = [bank(3, 0), bank(14, 61), bank(14, 1021)];
    let taps = banks.each_ref().map(|b| Moving::prepare(b));
    assert_eq!(std::mem::size_of::<Frame>(), 176);
    assert_eq!(std::mem::size_of_val(&*taps[1].taps), 2464);
    let lane = || Lane {
        bank: &banks[0],
        kernel: &kernel,
        rate: 0.,
        previous_width: 0.5,
        mip: Mip::default(),
    };
    let mut scalar = lane();
    let mut fast = lane();
    let mut position = MorphCache::default();
    let mut phase = 0.;
    let mut mixed = 0;
    assert_no_alloc(|| {
        for i in 0..65_536usize {
            let owner = (i / 127) % 3;
            let cache = &taps[if i % 11 == 0 { (owner + 1) % 3 } else { owner }];
            let current = taps[owner].bank;
            let edge = (i % 14) as f32 / 13.;
            let pos = match i % 19 {
                0 => f32::NAN,
                1 => f32::INFINITY,
                2 => -0.5,
                3 => edge.next_up(),
                4 => edge.next_down(),
                5 => edge,
                _ => (i / 7 % 521) as f32 / 520.,
            };
            let morph = position.resolve(current, pos);
            let amount = (i % 197) as f64 / 196.;
            let width = 0.5 - 0.49 * amount;
            let speed = width * 0.51 / (1usize << (i % LEVELS)) as f64;
            let rate = if i / 43 % 2 == 0 { speed } else { -speed };
            phase = match i % 7 {
                0 => 0.,
                1 => width,
                2 => 1.,
                _ => advance_phase(phase, rate),
            };
            fast.bank = current;
            scalar.bank = current;
            fast.rate = rate;
            scalar.rate = rate;
            let p = Point { phase, amount };
            let expected = scalar.at_morph::<true>(p, morph);
            let actual = cache.sample(&mut fast, p, morph);
            assert_eq!(expected.to_bits(), actual.to_bits(), "sample {i}");
            assert_eq!(fast.previous_width, scalar.previous_width);
            assert_eq!(fast.mip.coordinates(), scalar.mip.coordinates());
            if morph.frame_pair().1 != 0. && fast.mip.coordinates().3 != 0 {
                mixed += 1;
            }
        }
    });
    assert!(mixed > 30_000);
}

#[test]
#[ignore = "serialized release: moving table, pulse width and stereo detune"]
fn moving_pwm_morph_paired_service() {
    let kernel = Residual::prepare();
    let case = Case {
        bin: 137,
        modulation: 31,
        third: 0.2,
        origin: 0.137,
    };
    let control: Vec<_> = (0..N)
        .map(|i| {
            let pos = (0.5 + 0.5 * (TAU * 11. * i as f64 / N as f64).sin()) as f32;
            (pos, (0.5 - case.coordinate(i as f64).1) / 0.49)
        })
        .collect();
    for frames in [3, 14] {
        let bank = bank(frames, 23);
        let cache = Moving::prepare(&bank);
        for n in [3, 7] {
            let mut stack = voices(&bank, &kernel, n, case, 0.9);
            let mut outputs = [empty(), empty()];
            let mut costs = [[0u128; 12]; 2];
            for run in 0..14 {
                for side in [run % 2, 1 - run % 2] {
                    for v in &mut stack {
                        v.phase = v.case.origin;
                        v.lane.previous_width = v.case.coordinate(-1.).1;
                        v.lane.mip = Mip::default();
                    }
                    let mut position = MorphCache::default();
                    let out = &mut outputs[side];
                    let start = Instant::now();
                    assert_no_alloc(|| {
                        for (i, &(pos, amount)) in control.iter().enumerate() {
                            let morph = position.resolve(&bank, pos);
                            let mut mix = [0_f32; 2];
                            for v in &mut stack {
                                let p = Point {
                                    phase: v.phase,
                                    amount,
                                };
                                let y = if side == 0 {
                                    v.lane.at_morph::<true>(p, morph)
                                } else {
                                    cache.sample(&mut v.lane, p, morph)
                                };
                                v.phase = advance_phase(v.phase, v.lane.rate);
                                for (sum, pan) in mix.iter_mut().zip(v.pan) {
                                    *sum += pan * y;
                                }
                            }
                            for (channel, y) in out.iter_mut().zip(mix) {
                                channel[i] = f64::from(y);
                            }
                        }
                    });
                    black_box(out);
                    if run >= 2 {
                        costs[side][run - 2] = start.elapsed().as_nanos();
                    }
                }
                assert!(
                    outputs[0]
                        .iter()
                        .flatten()
                        .zip(outputs[1].iter().flatten())
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
            }
            let wins = costs[1]
                .iter()
                .zip(costs[0])
                .filter(|(a, b)| **a < *b)
                .count();
            let median = costs.map(|mut v| {
                v.sort_unstable();
                (v[5] + v[6]) as f64 / (2. * N as f64)
            });
            let bytes = std::mem::size_of_val(&*cache.taps);
            eprintln!(
                "moving_pwm_morph frames={frames} taps={bytes} voices={n} scalar/prepared ns/frame={median:?} wins={wins}/12"
            );
        }
    }
}
