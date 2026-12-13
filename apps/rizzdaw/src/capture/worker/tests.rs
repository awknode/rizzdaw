use super::*;
use rizz_engine::alloc_guard::{self, assert_no_alloc};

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
        let (disk, rx) = RingBuffer::new(16000);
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
    let (disk, rx) = RingBuffer::new(230924);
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
        for _ in 0..8000 {
            tx.push([1.; 2]).unwrap();
        }
        sink.drain().unwrap();
        for _ in 0..tail {
            tx.push([0.5; 2]).unwrap();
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
        for _ in 0..8001 {
            tx.push([0.25; 2]).unwrap();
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
    tx.push([0.5; 2]).unwrap();
    tx.push([0.25; 2]).unwrap();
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
    assert!(Plan::new(&prefs, 384000, 20., 0).is_err_and(|e| e.contains("WAV")));
}

#[test]
fn manual_limit_and_time_gap_report_recoverable_files() {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let plan = Plan::new(&Preferences::default(), 48000, 120., 0).unwrap();
    for gap in [false, true] {
        let live = Arc::new(Live::default());
        live.rate.store(48000, Relaxed);
        live.riff_limit.store(plan.frames, Relaxed);
        assert_eq!(live.riff_warning(), None);
        live.riff_limit.store(3, Relaxed);
        assert_eq!(live.riff_warning(), Some(1));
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
            remaining: 3,
            previous: None,
        };
        assert_no_alloc(|| tap.capture(&[1.0f32], 1, 0));
        assert_eq!(live.phase.load(Relaxed), super::super::WAITING);
        live.armed.store(true, Relaxed);
        assert_no_alloc(|| tap.capture(&[0.25f32; 2], 1, 100));
        assert_eq!(live.phase.load(Relaxed), super::super::TAKING);
        assert_no_alloc(|| tap.capture(&[0.5f32; 2], 1, if gap { 200_000_000 } else { 41767 }));
        assert!(live.stop.load(Relaxed));
        assert_no_alloc(|| drop(tap));
        let batch = sink.finish(completion_fault(&live, None), Ok(())).unwrap();
        assert_eq!(batch.files[0].status, TakeStatus::Partial);
        let error = batch.delivery().unwrap_err();
        assert!(error.contains(if gap {
            "timestamp gap"
        } else {
            "RIFF size limit"
        }));
        assert!(error.contains(&path.display().to_string()));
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
