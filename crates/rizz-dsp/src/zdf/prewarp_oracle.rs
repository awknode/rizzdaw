use super::*;
use crate::alloc_guard::assert_no_alloc;

#[test]
fn shared_prewarp_matches_independent_scalar_voices() {
    let rates = [
        [48000; 2],
        [48000; 2],
        [48000; 2],
        [44100; 2],
        [192000; 2],
        [44100, 96000],
    ];
    let make = || rates.map(|pair| pair.map(Zdf::prepare));
    let mut voices = make();
    let mut scalar = make();
    let modes = [
        Mode::Low,
        Mode::Band,
        Mode::High,
        Mode::Notch,
        Mode::Peak,
        Mode::Comb,
        Mode::Ladder,
        Mode::Formant,
    ];
    assert_no_alloc(|| {
        for i in 0..4096 {
            if i == 1731 {
                voices.swap(0, 2);
                scalar.swap(0, 2);
            }
            let mut shared = Prewarp::default();
            let hz = match i % 128 {
                0 => f32::NAN,
                1 => -0.,
                2 => 24000.,
                3..=16 => 800.,
                _ => 20. + (i * 37 % 19980) as f32,
            };
            for (v, (pair, reference)) in voices.iter_mut().zip(&mut scalar).enumerate() {
                if i < v * 13 {
                    continue;
                }
                if i == 800 + v * 7 {
                    for f in pair.iter_mut().chain(reference.iter_mut()) {
                        f.reset();
                    }
                }
                // Common moving targets, an interrupted ramp, then convergence.
                let cutoff_hz = match (v, i % 128) {
                    (1, 30..=50) => hz.next_up(),
                    (1, 51..=90) => hz * 0.75,
                    _ => hz,
                };
                let p = FilterParams {
                    mode: modes[(i / 512 + v % 2) % modes.len()],
                    cascade: (i / 71 + v).is_multiple_of(2),
                    cutoff_hz,
                    resonance: ((i + v) % 101) as f32 / 100.,
                    drive_db: [0., 12., 36., 12_f32.next_up(), f32::INFINITY][(v + i / 53) % 5],
                    vowel: 0.63,
                    negative_feedback: v % 2 == 1,
                };
                let x = ((i + v * 11) % 73) as f32 / 36. - 1.;
                let input = if i % 97 < 60 { [x; 2] } else { [x, -x] };
                // Scalar Filter::process recomputes the warp per channel; it
                // never consults the stereo or cross-voice coefficient caches.
                let expected: [f32; 2] =
                    std::array::from_fn(|ch| reference[ch].process(input[ch], p));
                let actual = Zdf::process_pair_shared(pair, input, p, &mut shared);
                assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits));
                for (a, b) in pair.iter().zip(reference.iter()) {
                    for (s, t) in a.sections.iter().zip(b.sections) {
                        assert_eq!(s.band.to_bits(), t.band.to_bits());
                        assert_eq!(s.low.to_bits(), t.low.to_bits());
                    }
                }
            }
        }
    });
}
