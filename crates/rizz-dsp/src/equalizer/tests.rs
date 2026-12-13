use super::*;

use crate::alloc_guard;

fn set(p: &ParamBlock, key: &str, value: f32) {
    p.set(params().iter().position(|d| d.key == key).unwrap(), value);
}

#[test]
fn descriptors_and_exact_flat_default() {
    let mut keys = std::collections::HashSet::new();
    assert_eq!(params().len(), 48);
    for d in params() {
        assert_eq!(d.check(), Ok(()));
        assert!(keys.insert(d.key));
    }
    let mut eq = create();
    assert_eq!(eq.params(), params());
    assert_eq!(eq.latency_samples(), 0);
    let p = ParamBlock::from_descs(params());
    let mut l = [0.5, 0.3, 0.0, -0.99];
    let mut r = [-0.5, 0.2, 0.7, 0.0];
    let expected = (l, r);
    eq.process(&mut l, &mut r, 4, &p);
    assert_eq!((l, r), expected);
}

fn measured_db(p: &ParamBlock, hz: f32) -> f32 {
    let mut eq = create();
    let mut l: Vec<_> = (0..9600)
        .map(|n| (2.0 * PI * f64::from(hz) * n as f64 / 48000.0).sin() as f32)
        .collect();
    let mut r = vec![0.0; l.len()];
    for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
        eq.process(a, b, a.len(), p);
    }
    assert!(r.iter().all(|&v| v == 0.0));
    let energy = l[4800..].iter().map(|v| v * v).sum::<f32>();
    10.0 * (energy / 2400.0).log10()
}

fn compare(p: &ParamBlock, hz: f32, expected: f32) {
    let db = measured_db(p, hz);
    assert!((db - expected).abs() < 0.1, "{hz} Hz measured {db} dB");
    let response = Response::new(&bands(|i, _| p.try_get(i)), 48_000);
    assert!((response.magnitude_db(hz) - db).abs() < 0.01);
}

#[test]
fn sine_response_and_bypass() {
    let p = ParamBlock::from_descs(params());
    set(&p, "band5_gain_db", 6.0);
    compare(&p, 1000.0, 6.0);
    set(&p, "band5_enabled", 0.0);
    compare(&p, 1000.0, 0.0);
    set(&p, "band5_enabled", 1.0);
    for (mode, hz, db) in [
        (1.0, 100.0, 6.0),
        (2.0, 10000.0, 6.0),
        (4.0, 1000.0, -3.01),
        (5.0, 1000.0, -3.01),
    ] {
        set(&p, "band5_mode", mode);
        compare(&p, hz, db);
    }
    set(&p, "band5_mode", 3.0);
    assert!(measured_db(&p, 1000.0) < -90.0);
}

#[test]
fn solo_auditions_dry_regions_and_combines_their_phases() {
    let p = ParamBlock::from_descs(params());
    set(&p, "band5_solo", 1.0);
    set(&p, "band5_gain_db", -12.0);
    set(&p, "band5_q", 4.0);
    compare(&p, 1000.0, 0.0);
    assert!(measured_db(&p, 100.0) < -30.0);
    set(&p, "band4_solo", 1.0);
    let response = Response::new(&bands(|i, _| p.try_get(i)), 48_000);
    assert!((response.magnitude_db(800.0) - measured_db(&p, 800.0)).abs() < 0.01);
    set(&p, "band4_enabled", 0.0);
    compare(&p, 1000.0, 0.0);
}

#[test]
fn ramp_times_and_geometric_frequency_midpoint() {
    let mut eq = Equalizer::new(48_000);
    let p = ParamBlock::from_descs(params());
    let mut l = [0.; 720];
    let mut r = l;
    eq.process(&mut l, &mut r, 1, &p);
    set(&p, "band5_gain_db", 12.);
    set(&p, "band5_freq_hz", 4000.);
    set(&p, "band5_q", 3.);
    set(&p, "band5_enabled", 0.);
    eq.process(&mut l, &mut r, 120, &p);
    assert_eq!(eq.stages[4].wet.current(), 0.5);
    eq.process(&mut l, &mut r, 600, &p);
    assert_eq!(eq.stages[4].wet.current(), 0.0);
    assert_eq!(eq.stages[4].gain.current(), 9.);
    assert!((eq.stages[4].freq.current() - 2000.).abs() < 0.01);
    eq.process(&mut l, &mut r, 240, &p);
    assert_eq!(eq.stages[4].gain.current(), 12.);
    assert_eq!(eq.stages[4].q.current(), 3.);
    eq.process(&mut l, &mut r, 480, &p);
    assert!((eq.stages[4].freq.current() - 4000.).abs() < 0.01);
}

#[test]
fn sweeps_mode_changes_and_reset_are_realtime_and_partition_independent() {
    let mut eq = create();
    eq.set_sample_rate(44_100, 4096);
    let mut render = |block| {
        let p = ParamBlock::from_descs(params());
        let mut l: Vec<_> = (0..12288).map(|n| (n as f32 * 0.17).sin()).collect();
        let mut r = l.clone();
        alloc_guard::assert_no_alloc(|| {
            eq.reset();
            for (n, (a, b)) in l.chunks_mut(4096).zip(r.chunks_mut(4096)).enumerate() {
                p.set(26, [20., 20000., 900.][n]);
                p.set(27, [-18., 18., 0.][n]);
                p.set(28, 18.);
                p.set(25, [0., 3., 1.][n]);
                p.set(29, [0., 1., 0.][n]);
                for (x, y) in a.chunks_mut(block).zip(b.chunks_mut(block)) {
                    eq.process(x, y, x.len(), &p);
                }
            }
        });
        assert!(l.iter().all(|x| x.is_finite()));
        assert_eq!(l, r);
        l
    };
    let reference = render(4096);
    for size in [512, 64, 37] {
        assert_eq!(reference, render(size));
    }
}
