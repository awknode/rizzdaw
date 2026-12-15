use super::*;
use crate::alloc_guard::assert_no_alloc;

fn params(mode: Mode) -> FilterParams {
    FilterParams {
        mode,
        cascade: false,
        cutoff_hz: 1000.,
        resonance: 0.,
        drive_db: 0.,
        vowel: 0.,
        negative_feedback: false,
    }
}

fn gain_db(p: FilterParams, hz: f32) -> f32 {
    let mut f = Zdf::prepare(48000);
    let mut power = 0.;
    for n in 0..9600 {
        let y = f.process(
            0.001 * (std::f32::consts::TAU * hz * n as f32 / 48000.).sin(),
            p,
        );
        if n >= 4800 {
            power += y * y;
        }
    }
    10. * (power / 0.0024).log10()
}

#[test]
fn responses() {
    for mode in [Mode::Low, Mode::High] {
        let mut p = params(mode);
        p.cascade = true;
        assert!((gain_db(p, 1000.) + 6.0206).abs() <= 0.5);
        p.cascade = false;
        p.resonance = 0.95;
        let peak = gain_db(p, 1000.);
        assert!(peak > gain_db(p, 500.) + 10. && peak > gain_db(p, 2000.) + 10.);
    }
    assert!(gain_db(params(Mode::Notch), 1000.) < -50.);
    assert!(gain_db(params(Mode::Peak), 1000.) > 2.9);
    assert!(gain_db(params(Mode::Band), 1000.) > gain_db(params(Mode::Band), 100.));
    let mut p = params(Mode::Formant);
    let a = gain_db(p, 730.);
    p.vowel = 0.5;
    assert!(a > gain_db(p, 730.) + 6.);
    assert!(gain_db(p, 270.) > gain_db(p, 730.) + 6.);
}

#[test]
fn comb_echo_polarity_and_limits() {
    for (hz, period) in [(20., 9600), (5000., 38), (20000., 38)] {
        for sign in [-1., 1.] {
            let mut f = Zdf::prepare(192000);
            let mut p = params(Mode::Comb);
            p.cutoff_hz = hz;
            p.negative_feedback = sign < 0.;
            p.resonance = 1.;
            f.process(0.1, p);
            for _ in 1..period {
                assert_eq!(f.process(0., p), 0.);
            }
            assert!(sign * f.process(0., p) > 0.04);
        }
    }
}

#[test]
fn ladder_sustains_in_tune_after_impulse() {
    let mut cases = vec![(44100, 440.), (48000, 1000.), (192000, 4000.)];
    // Include the 48 kHz regressions at 12100 and 16100 Hz and both
    // sides of the short-period locking regions at other rates.
    for rate in [44100, 48000, 54000] {
        for divisor in [4, 3] {
            for offset in [-200., -100., -75., 0., 75., 100., 200.] {
                cases.push((rate, (rate / divisor) as f32 + offset));
            }
        }
    }
    let mut failures = vec![];
    for (rate, hz) in cases {
        let mut f = Zdf::prepare(rate);
        let mut p = params(Mode::Ladder);
        p.cutoff_hz = hz;
        p.resonance = 1.;
        let mut prev = f.process(1., p);
        let mut crossings = 0;
        let mut peak = 0_f32;
        for n in 0..2 * rate {
            let y = f.process(0., p);
            if n >= rate {
                crossings += u32::from(prev <= 0. && y > 0.);
                peak = peak.max(y);
            }
            prev = y;
        }
        let cents = 1200. * (crossings as f32 / hz).log2();
        if !(peak > 0.05 && cents.abs() <= 10.) {
            failures.push((rate, hz, crossings, peak, cents));
        }
    }
    assert!(
        failures.is_empty(),
        "rate, Hz, crossings, peak, cents: {failures:#?}"
    );
}

#[test]
fn guarded_modulation_reset_and_block_invariance() {
    for rate in [44100, 48000, 96000, 192000] {
        for mode in [
            Mode::Low,
            Mode::High,
            Mode::Band,
            Mode::Notch,
            Mode::Peak,
            Mode::Ladder,
            Mode::Comb,
            Mode::Formant,
        ] {
            let mut f = Zdf::prepare(rate);
            let mut reference = vec![];
            for size in [64, 256, 480, 512, 4096] {
                let mut out = vec![0_u32; 20001];
                assert_no_alloc(|| {
                    f.reset();
                    let mut p = params(mode);
                    assert_eq!(f.process(f32::from_bits(1), p), 0.);
                    p.cascade = true;
                    p.drive_db = 36.;
                    let mut n = 0;
                    for chunk in out.chunks_mut(size) {
                        for y in chunk {
                            p.cutoff_hz = if n % 2 == 0 {
                                20.
                            } else if n < 10000 {
                                18000.
                            } else {
                                20000.
                            };
                            p.resonance = (n % 3) as f32 * 0.5;
                            p.vowel = (n % 101) as f32 / 100.;
                            *y = f.process((n as f32 * 0.17).sin(), p).to_bits();
                            n += 1;
                        }
                    }
                    // With resonance removed, even the most stressed bank
                    // must settle without a reset or further excitation.
                    p.cutoff_hz = 1000.;
                    p.resonance = 0.;
                    // Give the lowest formant 100 ms to decay at every rate.
                    for _ in 0..rate / 10 {
                        f.process(0., p);
                    }
                    for _ in 0..128 {
                        assert!(f.process(0., p).abs() < 1e-6);
                    }
                    for x in [f32::MAX, f32::NAN, f32::INFINITY] {
                        p.cutoff_hz = x;
                        p.drive_db = x;
                        p.resonance = x;
                        p.vowel = x;
                        assert!(f.process(x, p).abs() <= 16.);
                    }
                });
                assert!(out.iter().all(|&x| f32::from_bits(x).abs() <= 16.));
                if size == 64 {
                    reference = out;
                } else {
                    assert!(reference == out);
                }
            }
        }
    }
}
