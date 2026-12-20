use super::*;

#[test]
fn moving_pitch_hold_expires_at_source_time_and_cannot_revive_silence() {
    let mut h = Hold::new();
    let shoulder = [0., 1., 2.];
    assert!(!h.accept(1, false, &shoulder, 0));
    assert!(h.accept(1, true, &[0., 1., 0.], 0));
    for delta in [344, 343, 337] {
        assert!(h.accept(1, false, &shoulder, delta));
    }
    assert!(!h.accept(1, false, &shoulder, 1));
    for vanished in [[0., 0., 0.], [0., 0.49, 1.]] {
        assert!(h.accept(1, true, &[0., 1., 0.], 190));
        assert!(!h.accept(1, false, &vanished, 190));
        assert!(!h.accept(1, false, &shoulder, 190));
    }
    assert_eq!(h.retained, 3);
}

#[derive(Default, Debug)]
struct Loss {
    shared: usize,
    runs: usize,
    coupled: bool,
    retained: usize,
}

fn observe(input: &Pair, carrier: f64, target: usize, hop: usize, hold: bool) -> (Pair, Loss) {
    let mut loss = Loss::default();
    let pcm = synthesize_trial(input, target, hop, hold, |_, center, link| {
        if !(HALF..=RATE - HALF).contains(&center) {
            return;
        }
        let drift = 32. * (1. - 2. * center as f64 / RATE as f64);
        let owners = [carrier - drift, carrier + drift].map(|hz| {
            let bin = (hz * N as f64 / RATE as f64).round() as usize;
            let &(owner, rotation) = link
                .peaks
                .iter()
                .min_by_key(|(k, _)| k.abs_diff(bin))
                .unwrap();
            assert_eq!(link.rotation[bin], rotation);
            owner
        });
        let shared = owners[0] == owners[1];
        loss.shared += usize::from(shared);
        loss.runs += usize::from(shared && !loss.coupled);
        loss.coupled = shared;
        loss.retained = link.hold.as_ref().map_or(0, |h| h.retained);
    });
    (pcm, loss)
}

// Exclude trace scans and projection from the paired service times. Reverse
// the order for each pair and compare both timed paths with their traces.
fn service(input: &Pair, target: usize, hop: usize, expected: [&Pair; 2]) -> [u128; 2] {
    let mut times = [[0; 4]; 2];
    for pair in 0..4 {
        for side in [pair % 2, 1 - pair % 2] {
            let start = Instant::now();
            let out = synthesize_trial(input, target, hop, side == 1, |_, _, _| {});
            times[side][pair] = start.elapsed().as_nanos();
            assert!(&out == expected[side], "timed output changed");
        }
    }
    times.map(|mut t| {
        t.sort_unstable();
        (t[1] + t[2]) / 2
    })
}

#[test]
#[ignore = "serialized release: 64 paired moving-peak trials"]
fn moving_pitch_hold_paired_glides() {
    let mut totals = [0usize; 4];
    for bin in 0..8 {
        let carrier = (37. + f64::from(bin) / 8.) * RATE as f64 / N as f64;
        for bleed in [0.04, 0.24] {
            let crossing = Crossing { carrier, bleed };
            let a = crossing.glide(0, RATE);
            let b = crossing.glide(1, RATE);
            let input = mix(a.clone(), &b);
            for target in [35729, 65717] {
                let ideal = mix(crossing.glide(0, target), &crossing.glide(1, target));
                for hop in [256, 512] {
                    let (raw, base) = observe(&input, carrier, target, hop, false);
                    let (held, trial) = observe(&input, carrier, target, hop, true);
                    // The independent periodic-Hann trace has exactly one
                    // never-shared pair. At the half-bin offset these hops
                    // straddle the crossing without ever rounding together.
                    let separated = bin == 4 && bleed == 0.04 && target == 65717 && hop == 256;
                    let context = || {
                        format!(
                            "bin={bin} bleed={bleed} target={target} hop={hop} base={base:?} trial={trial:?}"
                        )
                    };
                    assert!(!base.coupled && !trial.coupled, "{}", context());
                    assert!(base.runs > 0 && base.shared >= base.runs, "{}", context());
                    assert_eq!(trial.runs == 0, separated, "{}", context());
                    assert_eq!(trial.shared == 0, separated, "{}", context());
                    if separated {
                        assert_eq!((base.shared, base.runs), (98, 1), "{}", context());
                    }
                    let ns = service(&input, target, hop, [&raw, &held]);
                    totals[0] += base.shared;
                    totals[1] += trial.shared;
                    totals[2] += base.runs;
                    totals[3] += trial.runs;
                    let separate = mix(
                        synthesize_at(&a, target, hop),
                        &synthesize_at(&b, target, hop),
                    );
                    eprintln!(
                        "hold bin={bin} bleed={bleed} target={target} hop={hop} ns={ns:?} base={base:?} trial={trial:?}"
                    );
                    // A fixed window shared by both trials also charges for
                    // phase drift *after* the last apparent recovery.
                    for voice in 0..2 {
                        let metrics = |pcm: &Pair| {
                            measure(crossing, pcm, &ideal, voice, target / 4..3 * target / 4)
                        };
                        let control = metrics(&ideal);
                        assert!(control.0 < 0.001 && control.1 < 1e-8 && control.2 == 0);
                        eprintln!(
                            "voice={voice} rms_Hz_phase_deg_lost_pitch_phase isolated={:?} base={:?} trial={:?}",
                            metrics(&separate),
                            metrics(&raw),
                            metrics(&held)
                        );
                    }
                }
            }
        }
    }
    // Independent periodic-Hann rFFT with absolute expiry timestamps.
    // Fewer coupled frames but *more* switches: no quality inference.
    assert_eq!(totals, [2937, 2058, 146, 189]);
    eprintln!("shared baseline/held, runs baseline/held: {totals:?}");
}
