use super::*;
use crate::motion::division::Feel;

#[test]
fn zero_gate_matches_wide_frame_comparison_and_absolute_sine_bits() {
    let mut p = base_params(Shape::Sine);
    crate::alloc_guard::assert_no_alloc(|| {
        for rate in [44100, 48000, 96000, 192000] {
            for bpm in [20., 120., 137.125, 999.] {
                for feel in [Feel::Straight, Feel::Dotted, Feel::Triplet] {
                    for denominator in [1, 2, 4, 8, 16, 32, 64] {
                        let division = Division::new(denominator, feel).unwrap();
                        p.rate = Rate::Sync(division);
                        let period = division.ticks() as f64;
                        let edge = division.frames(bpm, rate).unwrap();
                        for absolute in [
                            i64::MIN,
                            -1,
                            0,
                            1,
                            edge - 1,
                            edge,
                            edge + 1,
                            (1_i64 << 53) + 1,
                            i64::MAX,
                        ] {
                            let frame = Frame {
                                absolute,
                                sample_rate: rate,
                            };
                            let tick = absolute as f64 * bpm * 960. / (60. * f64::from(rate));
                            let clock = Clock {
                                frame: Some(frame),
                                bpm,
                                ..at(tick)
                            };
                            // Always use the original general grid comparison, even at zero.
                            let depth = if reached_frame(frame, bpm, 0., 1., GridAnchor::default())
                            {
                                1.
                            } else {
                                0.
                            };
                            for phase in [0., 37.25, 270., 360.] {
                                p.phase_deg = phase;
                                let raw = tick / period + phase / 360.;
                                let frac = raw - raw.floor();
                                let expected =
                                    ((std::f64::consts::TAU * frac).sin() * depth) as f32;
                                assert_eq!(Lfo::value(clock, &p).to_bits(), expected.to_bits());
                            }
                        }
                    }
                }
            }
        }
    });
}

#[test]
fn gate_uses_sum_of_anchor_and_delay_only_with_valid_frame_clock() {
    let mut p = base_params(Shape::Square);
    // A constant negative phase exposes both gate polarity and signed zero.
    let mut clock = at(0.);
    clock.pattern = Some(PatternPhase {
        cycle: 9,
        fraction: 0.75,
    });
    clock.bpm = 120.;
    for (origin, anchor, delay, edge) in [
        (Origin::Transport, 47, 0., 0),
        (Origin::Note, -960, 0.25, 0),
        (Origin::Free, -960, 0.25, 0),
        (Origin::Note, 1, 0., 25),
        (Origin::Free, -1, 0., -25),
        (Origin::Transport, 0, 0.25, 24000),
    ] {
        p.origin = origin;
        p.delay_bars = delay;
        clock.seed.note_tick = anchor;
        clock.voice_start = anchor;
        for (absolute, tick, expected) in [(edge - 1, 4096., -0.0_f32), (edge, -4096., -1.)] {
            clock.frame = Some(Frame {
                absolute,
                sample_rate: 48000,
            });
            clock.tick = tick;
            assert_eq!(Lfo::value(clock, &p).to_bits(), expected.to_bits());
        }
    }
    p.origin = Origin::Transport;
    p.delay_bars = 0.;
    clock.tick = -1.;
    for (frame, bpm) in [
        (None, 120.),
        (
            Some(Frame {
                absolute: 0,
                sample_rate: 0,
            }),
            120.,
        ),
        (
            Some(Frame {
                absolute: 0,
                sample_rate: 48000,
            }),
            f64::NAN,
        ),
    ] {
        clock.frame = frame;
        clock.bpm = bpm;
        assert_eq!(Lfo::value(clock, &p).to_bits(), (-0.0_f32).to_bits());
    }
}
