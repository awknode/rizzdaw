//! The delay rounds a duration. The automation lane rounds absolute points.
//! On a fractional clock these can differ by a frame even at a tick boundary.
use super::*;
use crate::{DspProcessorFactory, EngineConfig, NoPlugins, OfflineRenderer, compile};
use rizz_core::{MediaRef, document::Blake3Hex};

struct Clock {
    rate: u32,
    bpm: u32,
}

impl Clock {
    // Exact rational half-up reference at 960 PPQ, integer tempos only.
    fn frame(&self, tick: usize) -> usize {
        let den = self.bpm as usize * 16;
        (tick * self.rate as usize + den / 2) / den
    }

    fn db(&self, tick: usize, frame: usize, from: f64, to: f64) -> f64 {
        let (a, b) = (self.frame(tick), self.frame(tick + 4));
        assert!((a..b).contains(&frame));
        from + (to - from) * (frame - a) as f64 / (b - a) as f64
    }

    fn plan(&self, score: &Fixture) -> RenderPlan {
        let plan = compile(
            &score.doc,
            score,
            &DspProcessorFactory,
            &NoPlugins,
            EngineConfig::new(self.rate, BLOCK),
        )
        .unwrap();
        assert!(plan.report().is_clean(), "{:?}", plan.report());
        assert_eq!(plan.output_latency(), 256);
        plan
    }

    fn score(&self, cut: usize, pre: usize, shaped: bool, following: bool) -> Fixture {
        let mut f = parallel(false, false);
        let mut tracks = f.doc.tracks().to_vec();
        let media = tracks[2].clips()[0].media();
        let mut source = Patch::read(&tracks[2]).unwrap();
        source.sends[pre].tap = Tap::PreFader;
        // Both taps follow channel automation. Only post follows the
        // additional track volume and pan. Each return has its own opposite ramp.
        let ramp = |tick, from, to| {
            vec![
                Point { tick, value: from },
                Point {
                    tick: tick + 4,
                    value: to,
                },
            ]
        };
        if shaped {
            source.volume = ramp(255, -16., -4.);
            for (index, points) in [(1usize, ramp(495, -18., -2.)), (0, ramp(735, -3., -23.))] {
                let mut bus = Patch::read(&tracks[index]).unwrap();
                bus.volume = points;
                tracks[index] = Arc::new(bus.apply(&tracks[index]).unwrap());
            }
        }
        let clip = Clip::new(ClipId::new(), media, Ticks(0), Ticks(800)).unwrap();
        tracks[2] = Arc::new(
            source
                .apply(&tracks[2])
                .unwrap()
                .with_clips(vec![Arc::new(clip)])
                .with_volume_db(rizz_core::Db::new(if shaped { -6. } else { 0. }).unwrap())
                .unwrap(),
        );
        let file = MediaRef::new(
            media,
            "clock.wav",
            Blake3Hex::new("27".repeat(32)).unwrap(),
            2,
            self.rate,
            u64::from(self.rate),
        )
        .unwrap();
        f.doc = f
            .doc
            .with_media(Arc::new(file))
            .with_tracks(tracks)
            .with_tempo(TempoBpm::new(f64::from(self.bpm)).unwrap());
        let mut left = vec![0.; self.rate as usize];
        let mut right = left.clone();
        left[cut - 1] = 0.25;
        right[cut - 1] = -0.125;
        if following {
            left[cut] = -0.375;
            right[cut + 1] = 0.25;
        }
        f.pcm = Arc::new(VecMediaBuffer::new(vec![left, right]));
        f
    }
}

// Move the right return's transparent limiter to the common source.
// The left return and dry path should lose 128 frames of compensation,
// and the source lane must now read the delayed position history.
fn upstream(score: &Fixture) -> Fixture {
    let mut tracks = score.doc.tracks().to_vec();
    let mut devices = tracks[0].devices().to_vec();
    let limiter = devices.pop().unwrap();
    assert_eq!(devices.len(), 1);
    assert!(tracks[2].devices().is_empty());
    tracks[0] = Arc::new(tracks[0].as_ref().clone().with_devices(devices));
    tracks[2] = Arc::new(tracks[2].as_ref().clone().with_devices(vec![limiter]));
    Fixture {
        doc: score.doc.clone().with_tracks(tracks),
        pcm: score.pcm.clone(),
    }
}

#[test]
fn tailcut_send_pdc_switches_only_audio_still_upstream_of_the_tap() {
    use super::bypass::{append, exchange};
    assert!(alloc_guard::is_installed());
    for (rate, bpm) in [(44_100, 137), (48_000, 120), (96_000, 137)] {
        let clock = Clock { rate, bpm };
        let cut = clock.frame(257);
        let tail = clock.frame(480) + 137;
        let frames = cut + 256 + tail;
        for pre in [0, 1] {
            let running = upstream(&clock.score(cut, pre, true, true));
            let switch = |f: &Fixture| {
                let mut tracks = f.doc.tracks().to_vec();
                let mut patch = Patch::read(&tracks[2]).unwrap();
                patch.sends[0].tap = if pre == 0 {
                    Tap::PostFader
                } else {
                    Tap::PreFader
                };
                tracks[2] = Arc::new(patch.apply(&tracks[2]).unwrap());
                Fixture {
                    doc: f.doc.clone().with_tracks(tracks),
                    pcm: f.pcm.clone(),
                }
            };
            let switched = switch(&running);
            let before = clock.plan(&running);
            let after = clock.plan(&switched);
            let reference = upstream(&clock.score(cut, pre, true, false));
            let print = |f: &Fixture| {
                OfflineRenderer::new(Arc::new(clock.plan(f)), BLOCK)
                    .unwrap()
                    .render(frames)
            };
            let old = print(&reference);
            let new = print(&switch(&reference));
            let echo = cut - 1 + 256 + clock.frame(240);
            assert_eq!(old.1, new.1);
            assert!(old.1[cut - 1 + 256 + clock.frame(480)].abs() > 1e-4);
            let db = 20. * f64::from(new.0[echo] / old.0[echo]).log10();
            // Post reads the channel after both -6 dB trim and equal-power
            // centre pan. Pre reads the unpanned plane before either gain.
            let post_db = -6. + 20. * std::f64::consts::FRAC_1_SQRT_2.log10();
            let expected_db = if pre == 0 { post_db } else { -post_db };
            assert!((db - expected_db).abs() < 0.001);
            // The final sample exits the source at cut+127. A switch at
            // that exact frame affects it; one frame later the delay owns
            // it. A still later switch must not erase either waiting echo.
            for swap in [cut + 127, cut + 128, cut + 997] {
                let mut a = Drain::new(&running, &before, cut as i64, tail).unwrap();
                let mut b = Drain::new(&switched, &after, cut as i64, tail).unwrap();
                let mut out = [vec![0.; frames], vec![0.; frames]];
                append(&mut a, swap, &mut out, &[127, 1, 193]);
                exchange(&mut a, &mut b);
                append(&mut b, frames, &mut out, &[1, 31, 255]);
                exact(
                    &out[0],
                    &out[1],
                    if swap == cut + 127 { &new } else { &old },
                );
            }
        }
    }
}

#[test]
fn tailcut_send_pdc_tracks_source_automation_when_latency_moves_before_the_taps() {
    assert!(alloc_guard::is_installed());
    for (rate, bpm, edge, short, long) in [
        (44_100, 137, 5170, 4828, 9657),
        (48_000, 113, 6823, 6372, 12743),
        (96_000, 137, 11255, 10511, 21022),
    ] {
        let clock = Clock { rate, bpm };
        for (pre, cut) in [(0, edge), (1, edge + 1)] {
            let reference = clock.score(cut, pre, true, false);
            let before = clock.plan(&reference);
            let moved = upstream(&reference);
            let after = clock.plan(&moved);
            let source = reference.doc.tracks()[2].id();
            assert_eq!(
                before.tracks[before.find_track(source).unwrap()].departure,
                0
            );
            assert_eq!(
                after.tracks[after.find_track(source).unwrap()].departure,
                128
            );
            let dry = cut - 1 + 256;
            let frames = dry + long + 139;
            let render = |plan| {
                OfflineRenderer::new(Arc::new(plan), BLOCK)
                    .unwrap()
                    .render(frames)
            };
            let original = render(before);
            let shifted = render(after);
            for (plane, at) in [
                (&original.0, dry),
                (&original.1, dry),
                (&original.0, dry + short),
                (&original.1, dry + long),
            ] {
                assert_eq!(plane[at - 1], 0.);
                assert!(plane[at].abs() > 1e-4);
            }
            assert_eq!(original.0, shifted.0, "left {rate} pre={pre}");
            assert_eq!(original.1, shifted.1, "right {rate} pre={pre}");
            // Impulses at cut and cut+1 are real and would leak into both
            // the dry output and repeats if a late source read were allowed.
            let running = upstream(&clock.score(cut, pre, true, true));
            let plan = clock.plan(&running);
            compare_cut(&running, &plan, &original, cut);
        }
    }
}

#[test]
fn tailcut_return_clock_uses_audible_points_and_independent_echo_lengths() {
    assert!(alloc_guard::is_installed());
    // At 44.1 kHz the short echo crosses tick 497 one frame late at 120
    // BPM and one early at 137 BPM. Other rates include the exact control.
    for (rate, bpm, edge, short, long) in [
        (44_100, 120, 5903, 5513, 11025),
        (44_100, 137, 5170, 4828, 9657),
        (48_000, 120, 6425, 6000, 12000),
        (48_000, 113, 6823, 6372, 12743),
        (96_000, 137, 11255, 10511, 21022),
    ] {
        let clock = Clock { rate, bpm };
        assert_eq!(
            [edge, short, long],
            [clock.frame(257), clock.frame(240), clock.frame(480)]
        );
        for (pre, cut) in [(0, edge), (1, edge + 1)] {
            let score = clock.score(cut, pre, true, true);
            let plan = clock.plan(&score);
            let dry = cut - 1 + 256;
            let frames = dry + long + 37;
            let oracle = |shaped, following| {
                let control = clock.score(cut, pre, shaped, following);
                OfflineRenderer::new(Arc::new(clock.plan(&control)), BLOCK)
                    .unwrap()
                    .render(frames)
            };
            let silent = oracle(true, false);
            let flat = oracle(false, false);
            let uncut = oracle(true, true);
            assert!(uncut.0[dry + 1] < -0.001 && uncut.1[dry + 2] > 0.001);
            assert_eq!((silent.0[dry + 1], silent.1[dry + 2]), (0., 0.));
            let source = clock.db(255, cut - 1, -16., -4.);
            let check = |actual: &[f32], unit: &[f32], delay: usize, expected: f64| {
                let at = dry + delay;
                assert_eq!(unit[at - 1], 0.);
                assert!(unit[at].abs() > 0.001);
                let db = 20. * f64::from(actual[at] / unit[at]).log10();
                assert!(
                    (db - expected).abs() < 0.001,
                    "{rate}/{bpm} {pre} frame {at}: {db} vs {expected}"
                );
            };
            check(&silent.0, &flat.0, 0, source - 6.);
            for (i, delay, wet) in [
                (0, short, clock.db(495, cut - 1 + short, -18., -2.)),
                (1, long, clock.db(735, cut - 1 + long, -3., -23.)),
            ] {
                let (actual, unit) = if i == 0 {
                    (&silent.0, &flat.0)
                } else {
                    (&silent.1, &flat.1)
                };
                check(
                    actual,
                    unit,
                    delay,
                    source + wet - if i == pre { 0. } else { 6. },
                );
            }
            assert!(Drain::new(&score, &plan, cut as i64, rate as usize * 30 + 1).is_none());
            let mut stale = clock.score(cut, pre, true, true);
            stale.doc = score.doc.clone().with_tempo(TempoBpm::new(114.).unwrap());
            assert!(Drain::new(&stale, &plan, cut as i64, 37).is_none());
            compare_cut(&score, &plan, &silent, cut);
        }
    }
}
