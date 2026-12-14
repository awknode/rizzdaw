use super::*;
use rizz_engine::alloc_guard::{self, assert_no_alloc};

mod punch {
    //! Q7 recording acceptance: punch bars 3–7 at 120 BPM / 48 kHz, four passes,
    //! with count-in Off / 1 / 2 bars, clean silence sidecar, and one explicit gap.
    use super::*;

    const BAR_FRAMES: usize = 96_000;
    const PASS_FRAMES: usize = 384_000;
    const PASSES: usize = 4;
    const TAKE_FRAMES: usize = PASS_FRAMES * PASSES;
    const PUNCH: (i64, i64) = (7_680, 23_040);
    const DESTINATION_TICK: i64 = 7_680;
    const GAP_START: usize = 192_000;
    const GAP_LEN: usize = 37;

    fn punch_plan(count_bars: u8) -> Plan {
        let mut prefs = Preferences {
            punch: Some(PUNCH),
            extra_passes: (PASSES - 1) as u16,
            ..Default::default()
        };
        prefs.click.count_bars = count_bars;
        let plan = Plan::new(&prefs, 48_000, 120., 0).unwrap();
        assert_eq!(plan.at, DESTINATION_TICK);
        assert_eq!(plan.ticks, DESTINATION_TICK);
        assert_eq!(plan.spec.sample_rate, 48_000);
        assert_eq!(plan.skip, 0);
        assert_eq!(plan.bars, 0);
        assert_eq!(plan.lengths, vec![PASS_FRAMES as u32; PASSES]);
        assert_eq!(plan.frames as usize, TAKE_FRAMES);
        assert_eq!(
            plan.count_in.frames as usize,
            usize::from(count_bars) * BAR_FRAMES
        );
        assert_eq!(
            plan.map.ticks_to_samples(Ticks(DESTINATION_TICK)).0,
            192_000
        );
        plan
    }

    fn check_files(files: &[Saved], ticks: i64, map: ConstantTempoMap) {
        assert_eq!(files.len(), PASSES);
        assert_eq!(map.ticks_to_samples(Ticks(ticks)).0, 192_000);
        for (i, file) in files.iter().enumerate() {
            assert_eq!(file.pass, i + 1);
            assert_eq!(file.passes, PASSES);
            assert_eq!(file.status, TakeStatus::Saved);
            assert_eq!(file.frames as usize, PASS_FRAMES);
            assert_eq!(file.spec.sample_rate, 48_000);
            assert_eq!(file.ticks, DESTINATION_TICK);
            assert_eq!(file.part.offset, 0);
            assert_eq!(file.part.capture_ns, None);
        }
    }

    #[test]
    fn punch_bars_three_to_seven_clean_count_ins_have_no_sidecar() {
        let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48_000).unwrap();
        for count_bars in [0, 1, 2] {
            let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
            let plan = punch_plan(count_bars);
            let lead = plan.count_in.frames as usize;
            assert_eq!(lead, usize::from(count_bars) * BAR_FRAMES);
            let (mut tap, mut sink) = fixture(dir.path(), plan, BAR_FRAMES + 100);
            let mut chunk = vec![0f32; BAR_FRAMES];
            let mut pos = 0;
            while pos < lead + TAKE_FRAMES {
                let n = (lead + TAKE_FRAMES - pos).min(BAR_FRAMES);
                for (j, sample) in chunk[..n].iter_mut().enumerate() {
                    let at = pos + j;
                    *sample = if at < lead {
                        -((at + 1) as f32)
                    } else {
                        ((at - lead + 1) as f32)
                    };
                }
                let ns = pos as u64 * 1_000_000_000 / 48_000;
                assert_no_alloc(|| tap.packet(&chunk[..n], 1, ns, Some(0)));
                sink.drain().unwrap();
                pos += n;
            }
            assert!(tap.live.stop.load(Relaxed));
            assert_eq!(tap.live.frames.load(Relaxed) as usize, TAKE_FRAMES);
            let batch = finish(tap, sink).unwrap();
            assert!(batch.fault.is_none());
            check_files(&batch.files, batch.delivery().unwrap().1, map);
            for file in &batch.files {
                assert!(file.part.silence.is_empty());
                let sidecar = file.path.with_extension("take.json");
                assert!(!sidecar.exists(), "{sidecar:?}");
            }
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), PASSES);
            let wav = samples(&batch.files);
            assert_eq!(wav.len(), TAKE_FRAMES);
            for (i, &value) in wav.iter().enumerate() {
                assert_eq!(value, (i + 1) as f32, "count-in {count_bars}, frame {i}");
            }
        }
    }

    #[test]
    fn punch_faulted_explicit_gap_matches_sidecar_and_samples() {
        let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48_000).unwrap();
        for count_bars in [0, 1, 2] {
            let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
            let plan = punch_plan(count_bars);
            let lead = plan.count_in.frames as usize;
            let (mut tap, mut sink) = fixture(dir.path(), plan, BAR_FRAMES + 100);
            let mut chunk = vec![0f32; BAR_FRAMES];
            let before = lead + GAP_START;
            let mut pos = 0;
            while pos < before {
                let n = (before - pos).min(BAR_FRAMES);
                for (j, sample) in chunk[..n].iter_mut().enumerate() {
                    let at = pos + j;
                    *sample = if at < lead {
                        -((at + 1) as f32)
                    } else {
                        ((at - lead + 1) as f32)
                    };
                }
                let ns = pos as u64 * 1_000_000_000 / 48_000;
                assert_no_alloc(|| tap.packet(&chunk[..n], 1, ns, Some(0)));
                sink.drain().unwrap();
                pos += n;
            }
            let suffix = TAKE_FRAMES - GAP_START - GAP_LEN;
            let mut done = 0;
            while done < suffix {
                let n = (suffix - done).min(BAR_FRAMES);
                for (j, sample) in chunk[..n].iter_mut().enumerate() {
                    let at = GAP_START + GAP_LEN + done + j;
                    *sample = (at + 1) as f32;
                }
                let lost = if done == 0 { GAP_LEN as u64 } else { 0 };
                let ns = (pos + done) as u64 * 1_000_000_000 / 48_000;
                assert_no_alloc(|| tap.packet(&chunk[..n], 1, ns, Some(lost)));
                sink.drain().unwrap();
                done += n;
            }
            let warning = tap.live.warning().unwrap();
            assert!(
                warning.contains("Input loss at take frame 192000"),
                "{warning}"
            );
            assert!(tap.live.stop.load(Relaxed));
            let batch = finish(tap, sink).unwrap();
            assert!(batch.fault.is_none());
            check_files(&batch.files, batch.delivery().unwrap().1, map);
            assert_eq!(
                batch.files[0].part.silence,
                [(GAP_START as u32, GAP_LEN as u32)]
            );
            for file in &batch.files[1..] {
                assert!(file.part.silence.is_empty());
            }
            let sidecar = batch.files[0].path.with_extension("take.json");
            let report: serde_json::Value =
                serde_json::from_slice(&fs::read(&sidecar).unwrap()).unwrap();
            let entries = report.as_array().unwrap();
            assert_eq!(entries.len(), PASSES);
            assert_eq!(
                entries[0]["part"]["silence"],
                serde_json::json!([[GAP_START, GAP_LEN]])
            );
            assert_eq!(entries[0]["pass"], 1);
            assert_eq!(entries[0]["tick"], DESTINATION_TICK);
            assert_eq!(entries[0]["rate"], 48_000);
            assert_eq!(entries[0]["frames"], PASS_FRAMES);
            for (entry, file) in entries[1..].iter().zip(&batch.files[1..]) {
                assert_eq!(entry["part"]["silence"], serde_json::json!([]));
                assert_eq!(entry["pass"], file.pass);
                assert_eq!(entry["tick"], DESTINATION_TICK);
                assert_eq!(entry["frames"], PASS_FRAMES);
            }
            let wav = samples(&batch.files);
            assert_eq!(wav.len(), TAKE_FRAMES);
            let gap = GAP_START..GAP_START + GAP_LEN;
            for (i, &value) in wav.iter().enumerate() {
                let want = if gap.contains(&i) {
                    0.0
                } else {
                    (i + 1) as f32
                };
                assert_eq!(value, want, "count-in {count_bars}, frame {i}");
            }
        }
    }
}

fn samples(files: &[Saved]) -> Vec<f32> {
    files
        .iter()
        .flat_map(|s| {
            hound::WavReader::open(&s.path)
                .unwrap()
                .into_samples::<f32>()
                .map(Result::unwrap)
        })
        .collect()
}

fn fixture(folder: &Path, plan: Plan, capacity: usize) -> (Tap, FileSink) {
    let live = Arc::new(Live::default());
    live.armed.store(true, Relaxed);
    live.rate.store(plan.spec.sample_rate, Relaxed);
    let (disk, queue) = RingBuffer::new(capacity);
    let sink = FileSink::open(folder, &plan, queue).unwrap();
    let tap = Tap {
        live,
        disk,
        monitor: None,
        first: 0,
        stereo: plan.spec.channels == 2,
        count_in: plan.count_in,
        skip: plan.skip,
        remaining: plan.frames,
        previous: None,
    };
    (tap, sink)
}

fn finish(tap: Tap, mut sink: FileSink) -> Result<Batch, String> {
    sink.total = tap.live.frames.load(Relaxed);
    sink.finish(completion_fault(&tap.live, None), Ok(()))
}

#[test]
fn overflow_fills_middle_and_tail_across_riff_without_sliding_stereo_audio() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let prefs = Preferences {
        stereo: true,
        ..Default::default()
    };
    let mut plan = Plan::new(&prefs, 48000, 120., 960).unwrap();
    plan.limit = 3;
    let (mut tap, mut sink) = fixture(dir.path(), plan, 2);
    assert_no_alloc(|| tap.capture(&[1., -1., 2., -2., 3., -3., 4., -4.], 2, 0));
    assert!(!tap.live.stop.load(Relaxed));
    assert!(tap.live.warning().unwrap().contains("frame 2"));
    sink.drain().unwrap();
    assert_no_alloc(|| tap.capture(&[5., -5., 6., -6., 7., -7., 8., -8., 9., -9.], 2, 83333));
    let batch = finish(tap, sink).unwrap();
    assert!(batch.fault.is_none());
    assert_eq!(batch.files.len(), 3);
    assert_eq!(
        samples(&batch.files),
        [
            1., -1., 2., -2., 0., 0., 0., 0., 5., -5., 6., -6., 0., 0., 0., 0., 0., 0.
        ]
    );
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(batch.files[0].path.with_extension("take.json")).unwrap())
            .unwrap();
    assert_eq!(report[0]["part"]["silence"], serde_json::json!([[2, 1]]));
    assert_eq!(report[1]["part"]["silence"], serde_json::json!([[0, 1]]));
    assert_eq!(report[2]["part"]["silence"], serde_json::json!([[0, 3]]));
    assert_eq!(report[2]["part"]["offset"], 6);
}

#[test]
fn count_off_one_two_lost_startup_and_crossing_gate_keep_exact_punch_edges() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    for (count_bars, lead) in [(0, 0), (1, 96000), (2, 192000)] {
        let mut prefs = Preferences {
            punch: Some((3840, 7680)),
            ..Default::default()
        };
        prefs.click.count_bars = count_bars;
        for missing in [0, 3] {
            let plan = Plan::new(&prefs, 48000, 120., 0).unwrap();
            assert_eq!(plan.count_in.frames, lead as u64);
            let (mut tap, sink) = fixture(dir.path(), plan, 96100);
            let start = if missing == 0 { 0 } else { lead + missing };
            let data: Vec<_> = (start..lead + 96001).map(|n| n as f32).collect();
            assert_no_alloc(|| tap.packet(&data, 1, 123, Some(start as u64)));
            assert!(tap.live.stop.load(Relaxed));
            let batch = finish(tap, sink).unwrap();
            assert_eq!(batch.delivery().unwrap().1, 3840);
            assert_eq!(batch.files[0].frames, 96000);
            if missing > 0 {
                assert_eq!(batch.files[0].part.silence, [(0, 3)]);
            }
            for (i, v) in samples(&batch.files).into_iter().enumerate() {
                assert_eq!(v, if i < missing { 0. } else { (lead + i) as f32 });
            }
        }
    }
}

#[test]
fn count_in_only_xrun_warns_but_does_not_mark_clean_wav_as_split() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut prefs = Preferences::default();
    prefs.click.count_bars = 1;
    let plan = Plan::new(&prefs, 48000, 120., 960).unwrap();
    let (mut tap, sink) = fixture(dir.path(), plan, 64);
    let lead = vec![1f32; 95952];
    assert_no_alloc(|| {
        tap.capture(&[1f32; 24], 1, 0);
        tap.live.input_xruns.store(1, Relaxed);
        tap.capture(&lead, 1, 1_000_000);
        tap.capture(&[2f32; 3], 1, 2_000_000_000);
    });
    assert!(tap.live.warning().is_some());
    let batch = finish(tap, sink).unwrap();
    assert_eq!(batch.delivery().unwrap().1, 960);
    assert_eq!(samples(&batch.files), [2.; 3]);
}

#[test]
fn exact_dropout_straddles_pass_boundary_without_moving_following_impulse() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let prefs = Preferences {
        punch: Some((960, 961)),
        extra_passes: 1,
        ..Default::default()
    };
    let plan = Plan::new(&prefs, 48000, 120., 0).unwrap();
    assert_eq!(plan.lengths, [25, 25]);
    let (mut tap, mut sink) = fixture(dir.path(), plan, 23);
    assert_no_alloc(|| tap.capture(&[1f32; 28], 1, 0));
    sink.drain().unwrap();
    assert_no_alloc(|| tap.capture(&[2f32; 30], 1, 583333));
    assert!(tap.live.stop.load(Relaxed));
    let batch = finish(tap, sink).unwrap();
    assert!(batch.delivery().is_ok());
    assert_eq!(batch.files.len(), 2);
    assert_eq!(batch.files[0].part.silence, [(23, 2)]);
    assert_eq!(batch.files[1].part.silence, [(0, 3)]);
    assert_eq!(
        samples(&batch.files),
        [&[1.; 23][..], &[0.; 5], &[2.; 22]].concat()
    );
}

#[test]
fn startup_and_mid_take_xrun_use_packet_anchor_or_stop_in_strict_mode() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    for startup in [false, true] {
        for strict in [false, true] {
            let plan = Plan::new(&Preferences::default(), 48000, 120., 3840).unwrap();
            let (mut tap, sink) = fixture(dir.path(), plan, 64);
            tap.live.strict.store(strict, Relaxed);
            let (mut report, _retired) =
                device::errors(tap.live.failed.clone(), Some(tap.live.input_xruns.clone()));
            assert_no_alloc(|| {
                if !startup {
                    tap.capture(&[1f32; 24], 1, 1000000);
                }
                report(cpal::Error::new(cpal::ErrorKind::Xrun));
                tap.capture(&[2f32; 12], 1, 3500000);
            });
            assert_eq!(tap.live.stop.load(Relaxed), strict);
            assert!(tap.live.warning().is_some());
            let result = finish(tap, sink);
            if startup && strict {
                assert!(result.unwrap_err().contains("input loss"));
                continue;
            }
            let batch = result.unwrap();
            assert!(batch.delivery().is_err());
            if strict {
                assert_eq!(samples(&batch.files), [1.; 24]);
                assert_eq!(batch.files[0].status, TakeStatus::Partial);
            } else {
                let last = batch.files.last().unwrap();
                assert_eq!(last.part.capture_ns, Some(3500000));
                assert_eq!(last.part.offset, if startup { 0 } else { 120 });
                assert_eq!(last.ticks, if startup { 3840 } else { 3845 });
                assert_eq!(samples(std::slice::from_ref(last)), [2.; 12]);
                assert_eq!(batch.files.len(), if startup { 1 } else { 2 });
            }
        }
    }
}

#[test]
fn fractional_range_obeys_both_punch_edges_even_across_callback_boundaries() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    for offset_ms in [-10, 10] {
        let prefs = Preferences {
            punch: Some((480, 2180)),
            extra_passes: 3,
            offset_ms,
            click: crate::capture::metronome::Settings {
                count_bars: 1,
                ..Default::default()
            },
            ..Default::default()
        };
        let plan = Plan::new(&prefs, 44100, 137.5, 9000).unwrap();
        // 20 1/22 frames per tick. Round absolute edges, then subtract.
        assert_eq!(plan.ticks, 480);
        assert_eq!(plan.lengths, [34077, 34077, 34078, 34077]);
        let live = Arc::new(Live::default());
        live.rate.store(44100, Relaxed);
        live.armed.store(true, Relaxed);
        let (disk, queue) = RingBuffer::new(140000);
        let sink = FileSink::open(dir.path(), &plan, queue).unwrap();
        let mut tap = Tap {
            live: live.clone(),
            disk,
            monitor: None,
            first: 0,
            stereo: false,
            count_in: plan.count_in,
            skip: plan.skip,
            remaining: plan.frames,
            previous: None,
        };
        let input: Vec<f32> = (0..215000).map(|i| i as f32).collect();
        assert_no_alloc(|| {
            for (i, block) in input.chunks(371).enumerate() {
                tap.capture(block, 1, i as u64 * 371 * 1_000_000_000 / 44100);
            }
        });
        assert!(live.stop.load(Relaxed));
        let batch = sink.finish(completion_fault(&live, None), Ok(())).unwrap();
        assert_eq!(batch.files.len(), 4);
        let mut next = if offset_ms < 0 { 77416 } else { 76534 };
        for file in &batch.files {
            assert_eq!((file.ticks, file.status), (480, TakeStatus::Saved));
            let mut wav = hound::WavReader::open(&file.path).unwrap();
            for value in wav.samples::<f32>() {
                assert_eq!(value.unwrap(), next as f32);
                next += 1;
            }
        }
        assert_eq!(next, if offset_ms < 0 { 213725 } else { 212843 });
    }
}

#[test]
fn punch_does_not_accept_reversed_or_unbounded_ranges_or_invent_missing_preroll() {
    for punch in [(2, 2), (4, 3), (-1, 20), (0, 491521), (1, i64::MAX)] {
        let prefs = Preferences {
            punch: Some(punch),
            ..Default::default()
        };
        assert!(Plan::new(&prefs, 48000, 120., 0).is_err());
    }
    let prefs = Preferences {
        punch: Some((0, 960)),
        offset_ms: 25,
        ..Default::default()
    };
    assert!(Plan::new(&prefs, 48000, 120., 0).is_err_and(|e| e.contains("count-in")));
}

#[test]
fn fractional_loop_click_repeats_timeline_beats_not_an_invented_downbeat() {
    let map = ConstantTempoMap::new(TempoBpm::new(137.5).unwrap(), 44100).unwrap();
    let mut settings = crate::capture::metronome::Settings {
        through_take: true,
        volume: 100,
        ..Default::default()
    };
    let mut click = Click::new(&settings, map, 0);
    let window = Window {
        start: 480,
        length: 1700,
        passes: 4,
    };
    click.punch(window);
    let mut hits = [0; 8];
    let mut count = 0;
    assert_no_alloc(|| {
        for i in 0..137000 {
            let sample = click.next();
            if sample == 0.15 || sample == 0.25 {
                assert_eq!(sample, 0.15);
                hits[count] = i;
                count += 1;
            }
        }
    });
    assert_eq!(
        hits,
        [9622, 28865, 43699, 62943, 77776, 97020, 111853, 131097]
    );
    settings.count_bars = 1;
    let mut click = Click::new(&settings, map, 0);
    click.punch(window);
    assert_no_alloc(|| {
        click.next();
        click.catch_up(76975 + 77776, 44100);
        assert_eq!(click.next(), 0.15);
    });
}

#[test]
fn count_in_gates_host_and_wav_even_when_stop_races_boundary() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    for cancel in [true, false] {
        let mut recorder = super::super::Recorder::default();
        recorder.prefs.click.count_bars = 2;
        recorder.prefs.offset_ms = -1;
        recorder.prefs.bars = 1;
        let plan = Plan::new(&recorder.prefs, 8000, 120., 0).unwrap();
        assert_eq!(
            (plan.count_in.frames, plan.skip, plan.frames),
            (32000, 8, 16000)
        );
        let live = recorder.live.clone();
        live.rate.store(8000, Relaxed);
        live.armed.store(true, Relaxed);
        let (disk, rx) = RingBuffer::new(16032);
        let sink = FileSink::open(dir.path(), &plan, rx).unwrap();
        let path = sink.path.clone();
        // A worker handle exists until poll; advance the data callbacks by hand.
        recorder.worker = Some(std::thread::spawn(|| Err(String::new())));
        let mut tap = Tap {
            live: live.clone(),
            disk,
            monitor: None,
            first: 0,
            stereo: false,
            count_in: plan.count_in,
            skip: plan.skip,
            remaining: plan.frames,
            previous: None,
        };
        let preroll = vec![0.75f32; 31999];
        let take = vec![0.25f32; 16010];
        assert_no_alloc(|| tap.capture(&preroll, 1, 0));
        assert!(recorder.active() && !recorder.recording());
        assert_eq!(live.beats_left.load(Relaxed), 1);
        assert_eq!(live.frames.load(Relaxed), 0);
        if cancel {
            recorder.stop();
            // Model callback past its initial stop check. CAS still rejects it.
            live.stop.store(false, Relaxed);
        }
        assert_no_alloc(|| tap.capture(&[0.5f32; 9], 1, 3_999_875_000));
        assert_eq!(recorder.recording(), !cancel);
        assert_eq!(live.frames.load(Relaxed), 0);
        if cancel {
            let error = sink
                .finish(completion_fault(&live, None), Ok(()))
                .unwrap_err();
            assert_eq!(error, "Recording cancelled");
            assert!(!path.exists());
        } else {
            assert_no_alloc(|| tap.capture(&take, 1, 4_001_000_000));
            assert!(!recorder.recording());
            assert!(live.stop.load(Relaxed));
            sink.finish(completion_fault(&live, None), Ok(())).unwrap();
            let mut reader = hound::WavReader::open(path).unwrap();
            assert_eq!(reader.duration(), 16000);
            assert!(
                reader
                    .samples::<f32>()
                    .all(|sample| sample.unwrap() == 0.25)
            );
        }
    }
}

#[test]
fn offset_and_punch() {
    let prefs = Preferences {
        offset_ms: -50,
        bars: 2,
        ..Default::default()
    };
    let plan = Plan::new(&prefs, 48000, 120.0, 3840).unwrap();
    assert_eq!((plan.ticks, plan.skip, plan.frames), (3744, 0, 192000));
    let plan = Plan::new(&prefs, 48000, 120.0, 0).unwrap();
    assert_eq!((plan.ticks, plan.skip), (0, 2400));
    assert!(Plan::new(&prefs, 48000, f64::NAN, 0).is_err());
}

#[test]
fn passes_share_one_clock_count_in_and_trim() {
    let prefs = Preferences {
        extra_passes: 2,
        bars: 1,
        stereo: true,
        offset_ms: -10,
        click: super::super::metronome::Settings {
            count_bars: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    let plan = Plan::new(&prefs, 44100, 137.5, 0).unwrap();
    // A bar is 846720/11 input frames. Rounding each pass independently
    // would lose alignment with the through-click by the second boundary.
    assert_eq!(plan.lengths, [76975, 76974, 76975]);
    assert_eq!(
        (plan.count_in.frames, plan.skip, plan.frames, plan.bars),
        (76975, 441, 230924, 3)
    );
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let (disk, rx) = RingBuffer::new(230956);
    let sink = FileSink::open(dir.path(), &plan, rx).unwrap();
    let live = Arc::new(Live::default());
    live.armed.store(true, Relaxed);
    live.rate.store(44100, Relaxed);
    let mut tap = Tap {
        live: live.clone(),
        disk,
        monitor: None,
        first: 0,
        stereo: true,
        count_in: plan.count_in,
        skip: plan.skip,
        remaining: plan.frames,
        previous: None,
    };
    let samples: Vec<_> = (-77416..230940)
        .flat_map(|i| [i as f32, -i as f32])
        .collect();
    assert_no_alloc(|| tap.capture(&samples, 2, 0));
    assert_eq!(live.frames.load(Relaxed), 230924);
    assert!(live.stop.load(Relaxed));
    let batch = sink.finish(completion_fault(&live, None), Ok(())).unwrap();
    assert_eq!(batch.files.len(), 3);
    assert_eq!(batch.delivery().unwrap(), (batch.files[2].path.clone(), 0));
    let mut pos = 0;
    for (index, saved) in batch.files.iter().enumerate() {
        assert_eq!((saved.pass, saved.passes), (index + 1, 3));
        assert_eq!(saved.status, TakeStatus::Saved);
        let mut wav = hound::WavReader::open(&saved.path).unwrap();
        assert_eq!(wav.duration(), plan.lengths[index]);
        assert_eq!(wav.duration(), saved.frames);
        assert_eq!(wav.spec(), saved.spec);
        let mut data = wav.samples::<f32>();
        for _ in 0..saved.frames {
            assert_eq!(data.next().unwrap().unwrap(), pos as f32);
            assert_eq!(data.next().unwrap().unwrap(), -pos as f32);
            pos += 1;
        }
    }
    assert_eq!(pos, 230924);
}

#[test]
fn early_stop_or_fault_keeps_previous_pass_and_any_partial_wav() {
    let prefs = Preferences {
        bars: 1,
        extra_passes: 2,
        ..Default::default()
    };
    let plan = Plan::new(&prefs, 8000, 240., 3840).unwrap();
    for (tail, failed) in [(0, false), (3, false), (0, true), (3, true)] {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let (mut tx, rx) = RingBuffer::new(8000);
        let mut sink = FileSink::open(dir.path(), &plan, rx).unwrap();
        let first = sink.path.clone();
        for i in 0..8000 {
            tx.push(Event::Audio(i, [1.; 2])).unwrap();
        }
        sink.drain().unwrap();
        for i in 0..tail {
            tx.push(Event::Audio(8000 + i, [0.5; 2])).unwrap();
        }
        let live = Live::default();
        live.stop.store(true, Relaxed);
        live.failed.store(failed, Relaxed);
        let batch = sink.finish(completion_fault(&live, None), Ok(())).unwrap();
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            if tail > 0 { 2 } else { 1 }
        );
        assert_eq!(hound::WavReader::open(&first).unwrap().duration(), 8000);
        assert_eq!(batch.files.len(), if tail > 0 { 2 } else { 1 });
        assert_eq!(batch.files[0].path, first);
        assert_eq!(batch.files[0].status, TakeStatus::Saved);
        if failed {
            let error = batch.delivery().unwrap_err();
            assert!(error.starts_with("Input stream interrupted"));
            assert!(error.contains("not imported"));
            assert_eq!(error.contains("Partial WAV"), tail > 0);
            if tail > 0 {
                assert_eq!(batch.files[1].status, TakeStatus::Partial);
                assert_eq!(batch.files[1].frames, 3);
            }
            let mut recorder = crate::capture::Recorder::default();
            recorder.finish(Ok(batch));
            assert_eq!(recorder.take_finished(), Some(Err(error)));
            recorder.poll();
            assert!(recorder.take_finished().is_none());
        } else {
            assert_eq!(batch.delivery().unwrap(), (first, 3840));
            if tail > 0 {
                assert_eq!(batch.files[1].status, TakeStatus::Short);
            }
        }
    }
}

#[test]
fn damaged_tail_never_enters_review_or_hides_previous_pass() {
    let prefs = Preferences {
        bars: 1,
        extra_passes: 1,
        stereo: true,
        ..Default::default()
    };
    let plan = Plan::new(&prefs, 8000, 240., 3840).unwrap();
    for fail_write in [true, false] {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let (mut tx, rx) = RingBuffer::new(8001);
        let mut sink = FileSink::open(dir.path(), &plan, rx).unwrap();
        for i in 0..8001 {
            tx.push(Event::Audio(i, [0.25; 2])).unwrap();
        }
        sink.drain().unwrap();
        let write = if fail_write {
            Err("Write failed".into())
        } else {
            // Incomplete stereo frame: hound rejects finalization.
            sink.writer.as_mut().unwrap().write_sample(0.5_f32).unwrap();
            Ok(())
        };
        let batch = sink
            .finish(Some("Input interrupted".into()), write)
            .unwrap();
        let error = batch.delivery().unwrap_err();
        assert!(!error.contains("Partial WAV"));
        assert_eq!(batch.files.len(), 1);
        assert_eq!(batch.files[0].status, TakeStatus::Saved);
        assert_eq!(batch.files[0].frames, 8000);
    }
}

#[test]
fn truncated_clean_stop_is_not_offered_for_import() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let plan = Plan::new(&Preferences::default(), 48000, 120., 0).unwrap();
    let (mut tx, rx) = RingBuffer::new(2);
    let mut sink = FileSink::open(dir.path(), &plan, rx).unwrap();
    tx.push(Event::Audio(0, [0.5; 2])).unwrap();
    tx.push(Event::Audio(1, [0.25; 2])).unwrap();
    sink.drain().unwrap();
    sink.writer.as_mut().unwrap().flush().unwrap();
    let path = sink.path.clone();
    let len = fs::metadata(&path).unwrap().len();
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(len - 1)
        .unwrap();
    let error = sink.finish(None, Ok(())).unwrap_err();
    assert!(error.contains("Cannot verify WAV"), "{error}");
    assert!(error.contains(&path.display().to_string()));
    assert!(path.exists());
}

#[test]
fn bounded_pass_plans_only() {
    for (bars, extra, valid) in [
        (0, 1, false),
        (16, 7, true),
        (17, 7, false),
        (1, 8, false),
        (u16::MAX, u16::MAX, false),
    ] {
        let prefs = Preferences {
            bars,
            extra_passes: extra,
            ..Default::default()
        };
        assert_eq!(Plan::new(&prefs, 48000, 120., 0).is_ok(), valid);
    }
    let prefs = Preferences {
        bars: 16,
        extra_passes: 7,
        stereo: true,
        ..Default::default()
    };
    let plan = Plan::new(&prefs, 384000, 20., 0).unwrap();
    assert_eq!(plan.frames, 589824000);
    assert_eq!(plan.limit, 536870895);
}

#[test]
fn manual_limit_rotates_and_timestamp_gap_splits_without_splicing() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut plan = Plan::new(&Preferences::default(), 48000, 120., 0).unwrap();
    assert_eq!(plan.limit, 1073741791);
    plan.limit = 3;
    for gap in [false, true] {
        let live = Arc::new(Live::default());
        live.rate.store(48000, Relaxed);
        live.riff_limit.store(3, Relaxed);
        assert_eq!(live.riff_remaining(), Some(1));
        let (disk, rx) = RingBuffer::new(8);
        let sink = FileSink::open(dir.path(), &plan, rx).unwrap();
        let path = sink.path.clone();
        let mut tap = Tap {
            live: live.clone(),
            disk,
            monitor: None,
            first: 0,
            stereo: false,
            count_in: CountIn::default(),
            skip: 0,
            remaining: plan.frames,
            previous: None,
        };
        assert_no_alloc(|| tap.capture(&[1.0f32], 1, 0));
        assert_eq!(live.phase.load(Relaxed), super::super::WAITING);
        live.armed.store(true, Relaxed);
        assert_no_alloc(|| tap.capture(&[0.25f32; 2], 1, 100));
        assert_eq!(live.phase.load(Relaxed), super::super::TAKING);
        assert_no_alloc(|| tap.capture(&[0.5f32; 2], 1, if gap { 200_000_000 } else { 41767 }));
        assert!(!live.stop.load(Relaxed));
        assert_no_alloc(|| drop(tap));
        let batch = sink.finish(completion_fault(&live, None), Ok(())).unwrap();
        assert!(batch.fault.is_none());
        assert_eq!(batch.files.len(), 2);
        assert!(batch.delivery().unwrap_err().contains("segments"));
        assert_eq!(batch.files[1].part.offset, if gap { 9600 } else { 3 });
        assert_eq!(batch.files[1].ticks, if gap { 384 } else { 0 });
        assert_eq!(batch.files[1].part.capture_ns, gap.then_some(200_000_000));
        assert_eq!(samples(&batch.files), [0.25, 0.25, 0.5, 0.5]);
        let reader = hound::WavReader::open(path).unwrap();
        assert_eq!(reader.duration(), if gap { 2 } else { 3 });
    }
}

#[test]
fn stereo_punch_monitor_and_overflow_preserve_prefix() {
    assert!(alloc_guard::is_installed());
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let prefs = Preferences {
        stereo: true,
        ..Default::default()
    };
    let plan = Plan::new(&prefs, 48000, 120.0, 0).unwrap();
    for overflow in [false, true] {
        let live = Arc::new(Live::default());
        live.strict.store(true, Relaxed);
        live.armed.store(true, Relaxed);
        live.rate.store(48000, Relaxed);
        let (disk, rx) = RingBuffer::new(2);
        let (send, queue) = RingBuffer::new(8);
        let mut tap = Tap {
            live: live.clone(),
            disk,
            monitor: Some(send),
            first: 1,
            stereo: true,
            count_in: CountIn::default(),
            skip: 1,
            remaining: if overflow { 8 } else { 2 },
            previous: None,
        };
        let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48000).unwrap();
        let mut settings = prefs.click.clone();
        settings.through_take = true;
        let click = Click::new(&settings, map, 0);
        let (mut monitor, retired) = Monitor::new(Some(queue), Some(click), live.clone(), 1);
        let mut output = [1.0f32; 4];
        let sink = FileSink::open(&dir, &plan, rx).unwrap();
        let path = sink.path.clone();
        assert_no_alloc(|| {
            tap.capture(&[0.0f32, 4.0, -4.0], 3, 100);
            device::render(&mut monitor, &mut output, 2);
            tap.capture(
                &[0.0f32, 0.5, -0.25, 0.0, f32::NAN, 1.25, 0.0, 0.9, 0.8],
                3,
                20933,
            );
            tap.capture(&[0i16; 6], 3, 83433);
        });
        assert_no_alloc(|| {
            if overflow {
                drop(tap);
                drop(monitor);
            } else {
                drop(monitor);
                drop(tap);
            }
        });
        assert_eq!(retired.slots(), 1);
        assert_eq!(live.monitor_underruns.load(Relaxed), 1);
        assert_eq!(live.first_capture_ns.load(Relaxed), 100);
        // First strike adds 0.125 to both sides; the oscillator continues
        // even on input underrun. The raw WAV bytes below must be unaffected.
        assert_eq!(output[..2], [0.25, 0.0]);
        assert_eq!(output[2], output[3]);
        assert!(output[2] > 0.1);
        assert_eq!(live.frames.load(Relaxed), 2);
        assert_eq!(live.overflow.load(Relaxed), overflow);
        assert!(live.stop.load(Relaxed));
        let batch = sink.finish(completion_fault(&live, None), Ok(())).unwrap();
        assert_eq!(batch.delivery().is_err(), overflow);
        assert_eq!(batch.files[0].status == TakeStatus::Partial, overflow);
        let bytes = fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        let expected: Vec<u8> = [0.5f32, -0.25, 0.0, 1.25]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        assert!(bytes.ends_with(&expected));
        let reader = hound::WavReader::open(&path).unwrap();
        assert_eq!(reader.duration(), 2);
        assert_eq!(reader.spec(), plan.spec);
    }
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    fs::remove_dir_all(dir).unwrap();
}
