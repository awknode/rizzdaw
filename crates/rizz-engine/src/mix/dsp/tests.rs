use super::*;
use crate::alloc_guard;
use rizz_core::TempoBpm;

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;

fn map(bpm: f64, rate: u32) -> ConstantTempoMap {
    ConstantTempoMap::new(TempoBpm::new(bpm).unwrap(), rate).unwrap()
}

fn channel(patch: &Patch) -> Channel {
    Channel::new(patch, &map(120., 48_000))
}

fn point(tick: i64, value: f32) -> Point {
    Point { tick, value }
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.0001, "{actual} vs {expected}");
}

#[test]
fn absolute_positions_hold_ramp_and_wrap_at_single_sample_resolution() {
    // One tick = 25 samples here. Ramp from -10 to +10 dB across 50 samples.
    let mut ch = channel(&Patch {
        volume: vec![point(1, -10.), point(3, 10.)],
        pan: vec![point(1, -1.), point(3, 1.)],
        ..Patch::default()
    });
    let positions = [0, 25, 49, 50, 51, 75, i64::MAX, 0, -1];
    let mut left = [0.25; 9];
    let mut right = [-0.5; 9];
    ch.process(&mut left, &mut right, None, &positions);
    for i in [0, 1, 7] {
        close(left[i], 0.25 * 0.316228);
        assert_eq!(right[i], 0.);
    }
    close(left[2], 0.25 * 0.954993);
    close(right[2], -0.5 * 0.954993 * 0.96);
    assert_eq!((left[3], right[3]), (0.25, -0.5));
    close(left[4], 0.25 * 1.047129 * 0.96);
    close(right[4], -0.5 * 1.047129);
    for i in [5, 6] {
        assert_eq!(left[i], 0.);
        close(right[i], -0.5 * 3.162278);
    }
    assert_eq!((left[8], right[8]), (0.25, -0.5));
}

#[test]
fn wet_echo_keeps_first_stereo_repeat_on_half_beat_then_crosses() {
    let patch = Patch {
        role: Role::Echo,
        ..Patch::default()
    };
    for (bpm, rate, delay) in [(120., 48_000, 12_000), (96., 44_100, 13_781)] {
        let mut ch = Channel::new(&patch, &map(bpm, rate));
        let mut left = vec![0.; delay * 2 + 20];
        let mut right = left.clone();
        left[0] = 1.;
        right[1] = -0.5;
        let positions = vec![0; left.len()];
        ch.process(&mut left, &mut right, None, &positions);
        assert!(
            left[..delay]
                .iter()
                .chain(&right[..delay])
                .all(|x| *x == 0.)
        );
        assert_eq!(left[delay], 1.);
        assert_eq!(right[delay + 1], -0.5);
        let cross = &right[2 * delay..];
        assert!(cross[0] > cross[1] && cross[1] > 0.);
        close(cross.iter().sum(), 0.43);
        close(left[2 * delay..].iter().sum(), -0.175);
    }
}

#[test]
fn room_is_wet_stereo_diffuse_and_decays() {
    let mut ch = channel(&Patch {
        role: Role::Room,
        ..Patch::default()
    });
    let mut l = vec![0.; 60_000];
    let mut r = l.clone();
    l[0] = 1.;
    ch.process(&mut l, &mut r, None, &vec![0; 60_000]);
    assert_ne!(l, r);
    for samples in [&l, &r] {
        assert!(samples[..800].iter().all(|x| *x == 0.));
        let energy = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>();
        let early = energy(&samples[..12_000]);
        assert!(early > 0.01 && early < 1.);
        assert!(
            samples[6000..12000]
                .iter()
                .filter(|x| x.abs() > 1e-6)
                .count()
                > 5000
        );
        assert!(energy(&samples[48_000..]) < early * 1e-5);
    }
}

#[test]
fn duck_is_linked_smooth_and_never_sums_the_key() {
    let patch = Patch {
        duck_from: Some(TrackId::new()),
        duck_db: 12.,
        ..Patch::default()
    };
    let mut ch = channel(&patch);
    let mut l = vec![1.; 2880];
    let mut r = vec![-0.5; 2880];
    let key = vec![-1.; 2880];
    let silence = vec![0.; 2880];
    let pos = vec![0; 2880];
    ch.process(&mut l, &mut r, Some((&silence, &key)), &pos);
    assert!(l[0] > 0.99 && l[0] < 1.);
    // One 6 ms attack constant: ~63% of 12 dB. Ten: near full reduction.
    close(l[287], 0.41758);
    close(l[2879], 0.25119);
    assert!(l.iter().zip(&r).all(|(&a, &b)| a == -2. * b));
    let mut release = vec![1.; 6720];
    ch.process(&mut release, &mut vec![0.; 6720], None, &vec![0; 6720]);
    assert!(release[0] > l[2879] && release[0] < 0.252);
    close(release[6719], 0.60155); // 140 ms release
    l.fill(0.);
    r.fill(0.);
    ch.process(&mut l, &mut r, Some((&key, &key)), &pos);
    assert_eq!((&l, &r), (&silence, &silence));
    ch.reset();
    l.fill(1.);
    ch.process(&mut l, &mut r, None, &pos);
    assert!(l.iter().all(|x| *x == 1.));
}

#[test]
fn carry_keeps_only_compatible_state_and_applies_new_settings() {
    let mut patch = Patch {
        role: Role::Echo,
        ..Patch::default()
    };
    let mut old = channel(&patch);
    old.process(&mut [1.], &mut [0.], None, &[0]);
    patch.volume.push(point(0, -20.));
    let mut changed = Channel::new(&patch, &map(60., 48_000));
    changed.carry(&mut old);
    let mut same = channel(&patch);
    same.carry(&mut old);
    for (mut ch, expected) in [(changed, 0.), (same, 0.1)] {
        let mut l = vec![0.; 24_000];
        ch.process(&mut l, &mut vec![0.; 24_000], None, &vec![0; 24_000]);
        close(l[11_999], expected);
        close(l[23_999], 0.);
    }

    let mut patch = Patch {
        duck_from: Some(TrackId::new()),
        ..Patch::default()
    };
    let mut old = channel(&patch);
    old.process(
        &mut [0.; 2880],
        &mut [0.; 2880],
        Some((&[1.; 2880], &[0.; 2880])),
        &[0; 2880],
    );
    patch.duck_db = 20.;
    let same = channel(&patch);
    patch.duck_from = Some(TrackId::new());
    for (mut ch, expected) in [(channel(&patch), 1.), (same, 0.1)] {
        ch.carry(&mut old);
        let mut l = [1.];
        ch.process(&mut l, &mut [0.], None, &[0]);
        close(l[0], expected);
    }
}

#[test]
fn guarded_split_blocks_swaps_and_resets_match_contiguous_render() {
    assert!(alloc_guard::is_installed());
    const N: usize = 26_001;
    let pos: Vec<_> = (0..N).map(|i| (i % 7999) as i64).collect();
    let input: Vec<_> = (0..N).map(|i| (0.013 * i as f32).sin()).collect();
    let key: Vec<_> = (0..N)
        .map(|i| if i % 3000 < 80 { 1. } else { 0. })
        .collect();
    for role in [Role::Track, Role::Group, Role::Echo, Role::Room] {
        let patch = Patch {
            role,
            duck_from: Some(TrackId::new()),
            volume: vec![point(0, -18.), point(240, 4.)],
            pan: vec![point(5, -1.), point(300, 0.75)],
            ..Patch::default()
        };
        let mut reference = channel(&patch);
        let (mut a, mut b) = (input.clone(), key.clone());
        reference.process(&mut a, &mut b, Some((&key, &key)), &pos);
        let (mut l, mut r) = (input.clone(), key.clone());
        let mut old = channel(&patch);
        let mut new = channel(&patch);
        alloc_guard::assert_no_alloc(|| {
            for start in (0..N).step_by(113) {
                let span = start..(start + 113).min(N);
                if (13_000..13_113).contains(&start) {
                    new.carry(&mut old);
                }
                let ch = if start < 13_000 { &mut old } else { &mut new };
                let k = &key[span.clone()];
                ch.process(
                    &mut l[span.clone()],
                    &mut r[span.clone()],
                    Some((k, k)),
                    &pos[span],
                );
            }
            new.reset();
        });
        assert_eq!((&l, &r), (&a, &b));
        l.fill(0.);
        r.fill(0.);
        new.process(&mut l, &mut r, None, &pos);
        assert!(l.iter().chain(&r).all(|x| *x == 0.));
    }
}

#[test]
fn nonfinite_inputs_and_overflow_do_not_poison_feedback_or_detector() {
    for role in [Role::Track, Role::Echo, Role::Room] {
        let mut ch = channel(&Patch {
            role,
            duck_from: Some(TrackId::new()),
            volume: vec![point(1, 12.)],
            ..Patch::default()
        });
        let mut l = vec![0.; 50_000];
        l[..4].copy_from_slice(&[f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX]);
        let mut r = l.clone();
        let key = l.clone();
        ch.process(&mut l, &mut r, Some((&key, &key)), &vec![0; 50_000]);
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    }
}
