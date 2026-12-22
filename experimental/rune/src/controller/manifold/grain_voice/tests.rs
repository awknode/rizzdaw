use super::*;

#[path = "tests/replay.rs"]
mod replay;

fn voice() -> GrainVoice {
    let pcm = (0..4096)
        .flat_map(|i| {
            let sample = (i % 64) as f32 / 256. - 0.125;
            [sample, -sample * 0.5]
        })
        .collect();
    GrainVoice::prepare(pcm, 48_000, 48_000).unwrap()
}

#[test]
fn rejects_invalid_media_and_checks_length_after_conversion() {
    for (pcm, native, target) in [
        (vec![0.; 7], 48_000, 48_000),
        (vec![0.; 8], 96_000, 48_000),
        (vec![0.; 8], 0, 48_000),
        (vec![0.; 8], 48_000, 384_000),
        (vec![f32::NAN; 8], 48_000, 48_000),
        (vec![f32::MAX; 8], 48_000, 48_000),
    ] {
        assert!(GrainVoice::prepare(pcm, native, target).is_err());
    }
    assert!(GrainVoice::prepare(vec![0.; 4], 24_000, 48_000).is_ok());
    assert!(GrainVoice::prepare(vec![0.; 8], 48_000, 48_000).is_ok());
}

#[test]
fn real_preloaded_grain_obeys_density_pitch_velocity_and_stereo_order() {
    // Rectangular, ten ms, 100 Hz: first grain on frame 479, no overlap.
    // +12 semitones advances two input frames per output sample.
    let mut v = voice();
    for (id, value) in [(0, 10.), (1, 100.), (2, 0.), (4, 0.), (7, 4.)] {
        assert!(v.set_parameter(id, value));
    }
    v.note_on(72, 0.5);
    let (mut l, mut r) = ([1.; 600], [1.; 600]);
    v.render(&mut l, &mut r);
    assert_eq!(l[..479], [0.; 479]);
    for i in 0..32 {
        let expected = (i as f32 * 2. / 256. - 0.125) * 0.25;
        assert_eq!(l[479 + i], expected);
        assert_eq!(r[479 + i], -0.5 * expected);
    }
}

#[test]
fn attacks_release_and_disable_ramp_without_losing_held_notes() {
    let mut v = GrainVoice::prepare(vec![0.5; 128], 48_000, 48_000).unwrap();
    for (id, value) in [(0, 10.), (1, 100.), (7, 4.)] {
        v.set_parameter(id, value);
    }
    let (mut l, mut r) = ([0.; 512], [0.; 512]);
    v.note_on(60, 1.);
    v.render(&mut l, &mut r);
    assert_eq!(l[511], 0.25);
    v.note_on(67, 0.5);
    v.render(&mut l, &mut r);
    assert!(l[0] < 0.25 && l[0] > 0.24);
    assert_eq!(l[239], 0.125);
    v.note_off(67);
    v.render(&mut l, &mut r);
    // The +7 st grain is still reading at fractional positions. Cubic
    // interpolation of a constant can round one ULP away from the source.
    assert!((l[239] - 0.25).abs() < 1e-6);
    v.set_parameter(8, 0.);
    v.render(&mut l, &mut r);
    assert!(l[0] > 0.24 && l[238] > 0.);
    assert!(l[239..].iter().all(|&x| x == 0.));
    v.set_parameter(8, 1.);
    v.render(&mut l, &mut r);
    assert_eq!(l[511], 0.25);
    v.note_off(60);
    let (mut l, mut r) = ([0.; 4000], [0.; 4000]);
    v.render(&mut l, &mut r);
    assert!(l[0] > 0.24 && l[3838] > 0.);
    assert!(l[3839..].iter().all(|&x| x == 0.));
}

#[test]
fn release_replacement_continues_from_current_level_and_finishes_heap_free() {
    use rizz_engine::alloc_guard;
    assert!(alloc_guard::is_installed());
    let mut v = GrainVoice::prepare([0.5, -0.25].repeat(257), 48_000, 48_000).unwrap();
    let (mut l, mut r) = ([0.; 4096], [0.; 4096]);
    alloc_guard::assert_no_alloc(|| {
        // Rectangular grains tile the signal after the initial 10 ms wait.
        for (id, value) in [(0, 10.), (1, 100.), (4, 0.), (7, 4.)] {
            assert!(v.set_parameter(id, value));
        }
        v.note_on(60, 1.);
        v.render(&mut l[..1], &mut r[..1]);
        assert!((v.gain - 1. / 240.).abs() < 1e-7);
        v.render(&mut l[..238], &mut r[..238]);
        assert!(v.gain < 1.);
        v.render(&mut l[..1], &mut r[..1]);
        assert_eq!(v.gain, 1.);
        v.render(&mut l, &mut r);
        assert!(l[4095] > 0. && r[4095] < 0.);

        v.note_off(60);
        v.render(&mut l[..1920], &mut r[..1920]);
        let halfway = v.gain;
        assert!((halfway - 0.5).abs() < 0.0001);
        v.note_on(67, 0.75);
        v.render(&mut l[..1], &mut r[..1]);
        // No new density wait or discontinuous gain reset during release.
        assert!((v.gain - (halfway + (0.75 - halfway) / 240.)).abs() < 1e-6);
        assert!((l[0] - 0.25 * v.gain).abs() < 1e-6);
        assert!((r[0] + 0.125 * v.gain).abs() < 1e-6);
        v.render(&mut l[..239], &mut r[..239]);
        assert_eq!(v.gain, 0.75);

        // A duplicate strike is counted. Releasing the top key restores the
        // previous held pitch, then the final release lasts exactly 80 ms.
        v.note_on(72, 0.5);
        v.note_on(72, 0.25);
        v.note_off(72);
        assert_eq!(v.pitch(), 12.);
        v.note_on(72, 0.);
        assert_eq!(v.pitch(), 7.);
        v.note_off(67);
        v.render(&mut l[..3839], &mut r[..3839]);
        assert!(!v.idle() && v.gain > 0.);
        v.render(&mut l, &mut r);
        assert!(v.idle());
        assert!(l.iter().chain(&r).all(|&x| x == 0.));
    });
}

#[test]
fn partition_invariance_with_resampling_and_moving_controls() {
    fn run(block: usize) -> Vec<f32> {
        let pcm = (0..1001).flat_map(|i| [i as f32 / 2000., -0.2]).collect();
        let mut v = GrainVoice::prepare(pcm, 44_100, 48_000).unwrap();
        v.note_on(60, 0.75);
        let mut l = vec![0.; 20_000];
        let mut r = vec![0.; l.len()];
        for (start, end) in [(0, 3001), (3001, 8900), (8900, 13200), (13200, 20000)] {
            match start {
                3001 => {
                    v.set_parameter(2, 0.95);
                    v.set_parameter(1, 77.);
                    v.note_on(67, 0.6);
                }
                8900 => {
                    v.note_off(67);
                    v.set_parameter(7, 2.);
                }
                13200 => v.note_off(60),
                _ => (),
            }
            for (a, b) in l[start..end]
                .chunks_mut(block)
                .zip(r[start..end].chunks_mut(block))
            {
                v.render(a, b);
            }
        }
        assert!(l.iter().any(|x| *x > 0.01) && r.iter().any(|x| *x < -0.01));
        l.extend(r);
        l
    }
    assert_eq!(run(1), run(511));
}

#[test]
fn controls_and_all_event_paths_are_heap_free_and_panic_is_immediate() {
    use rizz_engine::alloc_guard;
    assert!(alloc_guard::is_installed());
    let mut v = voice();
    let (mut l, mut r) = ([1.; 4096], [1.; 4096]);
    alloc_guard::assert_no_alloc(|| {
        v.note_on(255, 1.);
        v.note_on(60, f32::NAN);
        assert!(!v.set_parameter(3, f32::INFINITY));
        assert!(!v.set_parameter(6, 1.));
        assert!(!v.set_parameter(u32::MAX, 0.));
        v.render(&mut l, &mut r);
        assert!(l.iter().all(|x| *x == 0.));
        for midi in 0..128 {
            v.note_on(midi, 1.);
        }
        v.note_on(60, 0.4);
        v.note_off(60);
        assert_eq!(v.keys, 128);
        v.note_on(60, 0.);
        assert_eq!(v.keys, 127);
        v.render(&mut l, &mut r);
        assert!(l.iter().any(|x| *x != 0.));
        for id in [0, 1, 2, 3, 4, 5, 7, 8, 9, 10] {
            assert!(v.set_parameter(id, f32::MAX));
        }
        v.render(&mut l, &mut r);
        assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() <= 1.));
        v.panic();
        v.render(&mut l, &mut r);
        assert!(l.iter().chain(&r).all(|x| *x == 0.));
    });
}
