use super::{Signal, Tap, review};
use crate::{DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins, compile};
use rizz_core::{Document, MediaRef, ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId};
use std::{f64::consts::TAU, sync::Arc};

const A: TrackId = TrackId::from_u128(1);
const B: TrackId = TrackId::from_u128(2);
const REV: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct NoMedia;
impl MediaProvider for NoMedia {
    fn decoded(&self, _: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
        None
    }
}

fn project() -> Document {
    Document::new(ProjectMeta::new(
        ProjectId::from_u128(3),
        "Test",
        "2026-01-01T00:00:00Z",
        "1",
    ))
    .with_track(Arc::new(Track::new(A, "a", Rgb::new(1, 2, 3))))
    .with_track(Arc::new(Track::new(B, "b", Rgb::new(4, 5, 6))))
}

fn tone(frames: usize, hz: f64, gain: f64) -> Vec<f32> {
    (0..frames)
        .map(|i| (gain * (TAU * i as f64 * hz / 48000.).sin()) as f32)
        .collect()
}

#[test]
fn coincident_tones_survive_polarity_but_alternation_is_not_overlap() {
    let doc = project();
    let plan = compile(
        &doc,
        &NoMedia,
        &DspProcessorFactory,
        &NoPlugins,
        EngineConfig::default(),
    )
    .unwrap();
    // 6,400 frames, 25 frames/tick, 9 complete windows; bin 40 = 937.5 Hz.
    let mut a = tone(6400, 937.5, 0.5);
    let mut b = a.clone();
    let compare = |a: &[f32], b: &[f32]| {
        let opposite: Vec<_> = a.iter().map(|v| -v).collect();
        let signals = [
            Signal {
                tap: Tap::IndependentDry(A),
                left: a,
                right: Some(&opposite),
            },
            Signal {
                tap: Tap::IndependentDry(B),
                left: b,
                right: None,
            },
        ];
        let r = review(
            REV,
            &doc,
            &plan,
            Ticks(960)..Ticks(1216),
            &signals,
            &[],
            || false,
        )
        .unwrap();
        assert_eq!(r.spectral.windows, 9);
        assert_eq!(r.spectral.covered_frames, 6144);
        r.spectral.pairs.into_iter().next().unwrap()
    };
    let pair = compare(&a, &b);
    assert_eq!(pair.shared_windows, 9);
    let band = &pair.strongest[0];
    assert_eq!(band.hz, 937.5);
    // A periodic Hann puts 2/3 of sine power in the central bin. Stereo sums.
    assert!((band.power_a - 1. / 6.).abs() < 1e-7);
    assert!((band.power_b - 1. / 12.).abs() < 1e-7);
    assert!((24000..=28096).contains(&band.start_frame));
    assert_eq!(compare(&a, &tone(6400, 3000., 0.5)).shared_windows, 0);
    a[3200..].fill(0.);
    b[..3200].fill(0.);
    let separated = compare(&a, &b);
    assert_eq!(separated.coincident_windows, 0);
    assert!(separated.strongest.is_empty());
}

fn plan(doc: &Document) -> crate::RenderPlan {
    compile(
        doc,
        &NoMedia,
        &DspProcessorFactory,
        &NoPlugins,
        EngineConfig::default(),
    )
    .unwrap()
}

#[test]
fn dc_offset_does_not_connect_alternating_half_windows() {
    // Three 2048-frame windows, starting every 512 frames. Each voice has
    // the same DC bias throughout, including the other voice's half-window.
    for hz in [937.5, 440.25] {
        let x = tone(3072, hz, 0.5);
        let part = |half| {
            x.iter()
                .enumerate()
                .map(|(i, &v)| 0.002 + if i / 1024 % 2 == half { v } else { 0. })
                .collect::<Vec<f32>>()
        };
        let a = part(0);
        let b = part(1);
        let compare = |other: &[f32]| {
            let tracks = [
                (
                    A,
                    Signal {
                        tap: Tap::IndependentDry(A),
                        left: &a,
                        right: None,
                    },
                ),
                (
                    B,
                    Signal {
                        tap: Tap::IndependentDry(B),
                        left: other,
                        right: None,
                    },
                ),
            ];
            super::spectral::compare(&tracks, 48000, &(0..3072), &mut || false)
                .unwrap()
                .pairs
                .remove(0)
        };
        let pair = compare(&b);
        assert_eq!((pair.active_windows_a, pair.active_windows_b), (3, 3));
        assert_eq!(pair.coincident_windows, 0, "{hz} Hz");
        assert_eq!(pair.shared_windows, 0);
        assert_eq!(compare(&a).shared_windows, 3);
    }
}

#[test]
fn tick_cutoff_precedes_frame_distance_for_trimmed_attacks() {
    use rizz_core::{Passthrough, Samples, TempoBpm};
    use serde_json::json;
    let doc = score(125., 0);
    let track = |id, trim, starts: &[i64]| {
        let source = doc.track(id).unwrap().as_ref().clone();
        let notes = starts
            .iter()
            .map(|start| json!({"start":start,"duration":24,"key":60,"velocity":90}))
            .collect::<Vec<_>>();
        let data = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
            "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":notes
        }}});
        let clip = source.clips()[0]
            .as_ref()
            .clone()
            .with_start(Ticks(0))
            .unwrap()
            .with_source_offset(Samples(trim))
            .unwrap()
            .with_passthrough(Passthrough::from_json(data.to_string()));
        Arc::new(source.with_clips(vec![Arc::new(clip)]))
    };
    // At 24 frames/tick, A=23051 (960 ticks). B=11509 (480 ticks)
    // and 34573 (1441 ticks). The closer B is one tick outside the gate.
    let tracks = vec![track(A, 13, &[961]), track(B, 11, &[480, 1441])];
    let doc = doc
        .with_tempo(TempoBpm::new(125.).unwrap())
        .with_tracks(tracks);
    let summary =
        super::notes::summarize(&doc, &plan(&doc), &(0..46080), &[A, B], &mut || false).unwrap();
    let delta = &summary.timing[0];
    assert_eq!(delta.compared, 1);
    assert_eq!(delta.mean_delta_ticks, Some(-480.));
    assert_eq!(delta.mean_delta_ms, Some(-11542. / 48.));
}

#[test]
fn levels_preserve_nulls_timing_and_sample_units() {
    let doc = project();
    let plan = plan(&doc);
    let measure = |left: &[f32], right: Option<&[f32]>| {
        let input = Signal {
            tap: Tap::Master,
            left,
            right,
        };
        review(
            REV,
            &doc,
            &plan,
            Ticks(10)..Ticks(10 + left.len() as i64 / 25),
            &[input],
            &[],
            || false,
        )
        .unwrap()
    };
    let zero = vec![0.; 19200];
    let silent = measure(&zero, None);
    let json = serde_json::to_value(&silent).unwrap();
    assert_eq!(json["version"], 1);
    assert_eq!(json["snapshot_id"], REV);
    assert_eq!(json["frames"]["start"], 250);
    assert_eq!(json["ticks"]["end"], 778);
    assert_eq!(json["audio"][0]["tap"]["source"], "master");
    for field in [
        "integrated_lufs",
        "rms_dbfs",
        "sample_peak_dbfs",
        "stereo_correlation",
    ] {
        assert!(json["audio"][0].get(field).unwrap().is_null());
    }
    assert!(json["audio"][0].get("advice").is_none());
    assert_eq!(silent.audio[0].momentary[0].lufs, None);
    assert_eq!(silent.spectral.unavailable, Some("need_two_tracks"));
    let quiet = measure(&tone(19200, 1000., 1e-5), None);
    assert!(
        quiet.audio[0]
            .unavailable
            .contains(&"integrated_fully_gated")
    );
    assert!(quiet.audio[0].momentary[0].lufs.is_some());
    let mut rail = [0.; 25];
    rail[3] = -1.25;
    rail[4] = 1.;
    let short = measure(&rail, Some(&rail));
    let l = &short.audio[0];
    assert_eq!(l.sample_peak, 1.25);
    assert_eq!(l.clipped_samples, 4);
    assert!(l.unavailable.contains(&"lufs_under_400ms"));
    assert!(l.warnings.contains(&"samples_at_or_beyond_full_scale"));
    let full = tone(19200, 1000., 1.);
    let pan = measure(&full, Some(&zero));
    assert_eq!(pan.audio[0].stereo_correlation, None);
    assert!((pan.audio[0].rms_dbfs.unwrap() + 6.0206).abs() < 0.0001);
    let inverted = measure(&full, Some(&tone(19200, 1000., -1.)));
    let l = &inverted.audio[0];
    assert!((l.stereo_correlation.unwrap() + 1.).abs() < 1e-12);
    assert!(l.integrated_lufs.unwrap().abs() < 0.1);
    assert!(l.momentary[0].lufs.unwrap().abs() < 0.1);
    assert_eq!(
        (l.momentary[0].start_frame, l.momentary[0].end_frame),
        (250, 19450)
    );
}

#[test]
fn activity_and_share_thresholds_reject_weak_and_leaking_bins() {
    let doc = project();
    let plan = plan(&doc);
    let a = tone(3200, 937.5, 0.5);
    let shared = |b: &[f32]| {
        let taps = [
            Signal {
                tap: Tap::PreMaster(A),
                left: &a,
                right: None,
            },
            Signal {
                tap: Tap::PreMaster(B),
                left: b,
                right: None,
            },
        ];
        let r = review(REV, &doc, &plan, Ticks(0)..Ticks(128), &taps, &[], || false).unwrap();
        r.spectral.pairs[0].shared_windows
    };
    // Mono sine power = A²/2; bracket 10^-6.
    assert_eq!(shared(&tone(3200, 937.5, 0.0014)), 0);
    assert_eq!(shared(&tone(3200, 937.5, 0.0015)), 3);
    let combined = |gain| {
        tone(3200, 937.5, gain)
            .iter()
            .zip(tone(3200, 3000., 0.5))
            .map(|(x, y)| x + y)
            .collect::<Vec<_>>()
    };
    // Central-bin fractions: (2/3)*A²/(A²+0.25), 0.66% then 1.28%.
    assert_eq!(shared(&combined(0.05)), 0);
    assert_eq!(shared(&combined(0.07)), 3);
    assert_eq!(shared(&tone(3200, 1880.7, 0.75)), 0);
}

fn score(bpm: f64, shift: i64) -> Document {
    use rizz_core::{Clip, ClipId, MediaId, Passthrough, Samples, TempoBpm, document::Blake3Hex};
    use serde_json::json;
    let media_id = MediaId::from_u128(7);
    let media = MediaRef::new(
        media_id,
        "fixture.wav",
        Blake3Hex::new(REV).unwrap(),
        1,
        48000,
        192000,
    )
    .unwrap();
    let track = |id, n, delay| {
        // One trimmed attack, then a repeated phrase with committed swing
        // (+96 on eighth offbeats) and a groove velocity change on repeat.
        let mut notes = vec![json!({"start":0,"duration":150,"key":42,"velocity":1})];
        for j in 0_i64..2 {
            for (k, t) in [0, 240, 576, 720].into_iter().enumerate() {
                notes.push(json!({"start":100 + j * 960 + t + delay, "duration":90, "key":60+k,"velocity":50+k as i64*10+j}));
            }
        }
        // Exactly at the right edge of the requested interval.
        notes.push(json!({"start":2020, "duration":90, "key":68, "velocity":127}));
        let data = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
            "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":notes
        }}});
        let clip = Clip::new(ClipId::from_u128(n), media_id, Ticks(200), Ticks(2400))
            .unwrap()
            .with_source_offset(Samples(if bpm == 120. { 2500 } else { 5000 }))
            .unwrap()
            .with_passthrough(Passthrough::from_json(data.to_string()));
        Arc::new(Track::new(id, "synth", Rgb::new(1, 2, 3)).with_clip(Arc::new(clip)))
    };
    project()
        .with_media(Arc::new(media))
        .with_tempo(TempoBpm::new(bpm).unwrap())
        .with_tracks(vec![track(A, 100, 0), track(B, 101, shift)])
}

#[test]
fn actual_trimmed_schedule_swing_groove_and_tempo() {
    for (tempo, shift, expected_ms, frames_per_tick) in [
        (120., 0, 0., 25),
        (120., 24, 12.5, 25),
        (60., -24, -25., 50),
    ] {
        let doc = score(tempo, shift);
        let plan = Arc::new(plan(&doc));
        let mut render = crate::OfflineRenderer::new(Arc::clone(&plan), 256).unwrap();
        let (left, right) = render.render(2120 * frames_per_tick);
        let taps = [Signal {
            tap: Tap::Master,
            left: &left[200 * frames_per_tick..],
            right: Some(&right[200 * frames_per_tick..]),
        }];
        let report = review(
            REV,
            &doc,
            &plan,
            Ticks(200)..Ticks(2120),
            &taps,
            &[A, B],
            || false,
        )
        .unwrap();
        assert!(report.audio[0].sample_peak > 0.01);
        let a = &report.symbolic.tracks[0];
        assert_eq!(a.onsets, 8);
        assert_eq!(a.onsets_per_second, 8. * tempo / 120.);
        assert_eq!((a.velocity_min, a.velocity_max), (Some(50), Some(81)));
        let motif = &a.repeated_phrases[0];
        assert_eq!(motif.first_frame, (200 * frames_per_tick) as i64);
        assert_eq!(motif.keys, [60, 61, 62, 63]);
        assert_eq!(motif.relative_ticks, [0, 240, 576, 720]);
        assert_eq!(motif.occurrences, 2);
        let delta = &report.symbolic.timing[0];
        // The first B event at -24 was removed by the trim. Its nearest
        // remaining B is +216 ticks later; exclude it in this signed test.
        if shift < 0 {
            assert_eq!(report.symbolic.tracks[1].onsets, 7);
            let reversed = review(
                REV,
                &doc,
                &plan,
                Ticks(200)..Ticks(2120),
                &taps,
                &[B, A],
                || false,
            )
            .unwrap();
            let delta = &reversed.symbolic.timing[0];
            assert_eq!(delta.compared, 7);
            assert_eq!(delta.mean_delta_ticks, Some(24.));
            assert_eq!(delta.mean_delta_ms, Some(-expected_ms));
        } else {
            assert_eq!(delta.compared, 8);
            assert_eq!(delta.mean_delta_ticks, Some(shift as f64));
            assert_eq!(delta.mean_delta_ms, Some(expected_ms));
            assert_eq!(delta.aligned_frames, if shift == 0 { 8 } else { 0 });
        }
    }
}

#[test]
fn silent_later_pattern_masks_one_attack_and_mute_suppresses_another_track() {
    let doc = score(120., 0);
    let a = doc.track(A).unwrap().as_ref().clone();
    let b = doc.track(B).unwrap().as_ref().clone().with_mute(true);
    // The later clip starts at 430. Its next attack is at 530, after its
    // 40-tick extent; the earlier clip's tick 440 is overwritten by silence.
    let mask = a.clips()[0]
        .as_ref()
        .clone()
        .with_id(rizz_core::ClipId::from_u128(102))
        .with_start(Ticks(430))
        .unwrap()
        .with_length(Ticks(40))
        .unwrap()
        .with_source_offset(rizz_core::Samples(1))
        .unwrap();
    let doc = doc.with_tracks(vec![Arc::new(a.with_clip(Arc::new(mask))), Arc::new(b)]);
    let plan = plan(&doc);
    let input = Signal {
        tap: Tap::Master,
        left: &vec![0.; 48000],
        right: None,
    };
    let report = review(
        REV,
        &doc,
        &plan,
        Ticks(200)..Ticks(2120),
        &[input],
        &[A, B],
        || false,
    )
    .unwrap();
    assert_eq!(report.symbolic.tracks[0].onsets, 7);
    assert_eq!(
        report.symbolic.tracks[1].unavailable,
        Some("inactive_track")
    );
    assert_eq!(report.symbolic.timing[0].mean_delta_ticks, None);
}

#[test]
fn refuses_misaligned_invalid_and_cancelled_inputs_and_caps_pairs() {
    let doc = project().with_tracks(
        (1..=9)
            .map(|i| Arc::new(Track::new(TrackId::from_u128(i), "t", Rgb::new(1, 2, 3))))
            .collect(),
    );
    let plan = plan(&doc);
    let floats = tone(3200, 937.5, 0.25);
    let mut taps = doc
        .tracks()
        .iter()
        .map(|t| Signal {
            tap: Tap::PreMaster(t.id()),
            left: &floats,
            right: None,
        })
        .collect::<Vec<_>>();
    let measure =
        |input: &[Signal<'_>]| review(REV, &doc, &plan, Ticks(0)..Ticks(128), input, &[], || false);
    assert!(measure(&taps).is_err());
    taps.pop();
    let r = measure(&taps).unwrap();
    assert_eq!(r.spectral.pairs.len(), 28);
    assert!(r.spectral.pairs.iter().all(|p| p.strongest.len() <= 3));
    assert!(measure(&[taps[0], taps[0]]).is_err());
    assert!(
        measure(&[Signal {
            right: Some(&floats[..3100]),
            ..taps[0]
        }])
        .is_err()
    );
    assert!(
        measure(&[Signal {
            left: &[f32::NAN; 3200],
            ..taps[0]
        }])
        .is_err()
    );
    assert!(
        review("bad", &doc, &plan, Ticks(0)..Ticks(128), &taps, &[], || {
            false
        })
        .is_err()
    );
    assert!(
        review(
            REV,
            &doc,
            &plan,
            Ticks(0)..Ticks(i64::MAX),
            &taps,
            &[],
            || false
        )
        .is_err()
    );
    let mut polls = 0;
    let stopped = review(REV, &doc, &plan, Ticks(0)..Ticks(128), &taps, &[], || {
        polls += 1;
        polls > 9
    });
    assert_eq!(stopped.unwrap_err(), "Review cancelled");
}

#[test]
fn bounded_history_and_same_input_cost_probe() {
    use std::time::Instant;
    let doc = project();
    let plan = plan(&doc);
    let x = tone(384000, 937.5, 0.5);
    let taps = [A, B].map(|id| Signal {
        tap: Tap::IndependentDry(id),
        left: &x,
        right: Some(&x),
    });
    let now = Instant::now();
    for _ in 0..2 {
        let l = crate::analysis::analyze(
            48000,
            2,
            None,
            x.iter().flat_map(|&v| [Ok::<_, String>(v), Ok(v)]),
        )
        .unwrap();
        assert!(l.integrated_lufs.is_some());
    }
    let baseline = now.elapsed();
    let now = Instant::now();
    let report = review(REV, &doc, &plan, Ticks(0)..Ticks(15360), &taps, &[], || {
        false
    })
    .unwrap();
    let elapsed = now.elapsed();
    let bytes = serde_json::to_vec(&report).unwrap().len();
    eprintln!("8s dual stereo: level-only={baseline:?} review={elapsed:?} JSON={bytes} bytes");
    let levels = &report.audio[0];
    assert_eq!(levels.momentary_window_count, 77);
    assert_eq!(levels.momentary.len(), 64);
    assert_eq!(levels.momentary.last().unwrap().end_frame, 384000);
    assert_eq!(report.spectral.pairs[0].shared_windows, 747);
    assert!(bytes < 65536);
}
