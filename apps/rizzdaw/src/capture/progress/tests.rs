use super::*;

#[test]
fn delayed_poll_rotates_to_correct_range_pass_and_does_not_shift_offset_twice() {
    let prefs = Preferences {
        punch: Some((480, 2180)),
        extra_passes: 3,
        offset_ms: -50,
        ..Default::default()
    };
    let mut trace = Trace::new(&prefs, 137.5, 480);
    let live = Live::default();
    live.rate.store(44100, Relaxed);
    live.frames.store(102232, Relaxed);
    trace.sample(&live);
    assert_eq!(trace.pass, 2);
    assert_eq!(trace.timing(44100, 137.5), (0, 1700));
    live.frames.store(102233, Relaxed);
    trace.sample(&live);
    assert_eq!(trace.pass, 3);
    assert_eq!(trace.timing(44100, 137.5), (0, 0));
}

#[test]
fn poll_follows_captured_frames_through_count_in_stop_and_finish() {
    let mut recorder = Recorder::default();
    recorder.trace.stereo = true;
    assert!(recorder.progress(120.).is_none());
    let live = recorder.live.clone();
    let worker_live = live.clone();
    recorder.worker = Some(std::thread::spawn(move || {
        while !worker_live.stop.load(Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Err("interrupted".into())
    }));
    assert_eq!(recorder.progress(120.).unwrap().2, "Opening");
    live.rate.store(48000, Relaxed);
    live.beats_left.store(3, Relaxed);
    live.received.store(24000, Relaxed);
    live.peaks[0].store(0.9f32.to_bits(), Relaxed);
    recorder.poll();
    let (_, ticks, phase, peaks) = recorder.progress(120.).unwrap();
    assert_eq!((ticks, phase, peaks.len()), (0, "Count-in", 0));

    assert!(live.begin_take());
    live.peaks[0].store(0.1f32.to_bits(), Relaxed);
    live.peaks[1].store(0.75f32.to_bits(), Relaxed);
    live.frames.store(480, Relaxed);
    recorder.poll();
    let (_, ticks, phase, peaks) = recorder.progress(120.).unwrap();
    assert_eq!((ticks, phase), (19, "Recording"));
    assert_eq!(&*peaks, &[0.75]);
    // The panel can still consume both channel peaks.
    assert_eq!(live.peaks[0].swap(0, Relaxed), 0.1f32.to_bits());
    assert_eq!(live.peaks[1].swap(0, Relaxed), 0.75f32.to_bits());
    recorder.poll();
    assert!(Arc::ptr_eq(&peaks, &recorder.progress(120.).unwrap().3));
    live.frames.store(24000, Relaxed);
    recorder.poll();
    let (_, ticks, _, tail) = recorder.progress(120.).unwrap();
    assert_eq!(ticks, 960);
    assert_eq!(tail.len(), 50);
    assert!(tail[1..].iter().all(|&v| v == 0.0));
    recorder.stop();
    assert_eq!(recorder.progress(120.).unwrap().2, "Finalizing");
    let result = recorder.worker.take().unwrap().join().unwrap();
    recorder.finish(result);
    assert!(recorder.progress(120.).is_none());
    assert!(recorder.trace.snapshot.is_empty());
}

#[test]
fn offset_is_rounded_in_samples_and_trim_is_not_subtracted_twice() {
    for (at, offset_ms, delta) in [(3840, -50, -96), (0, 50, 96), (40, -50, -40)] {
        let prefs = Preferences {
            offset_ms,
            ..Default::default()
        };
        let mut trace = Trace::new(&prefs, 120., at);
        let live = Live::default();
        live.rate.store(48000, Relaxed);
        live.frames.store(48000, Relaxed);
        trace.sample(&live);
        assert_eq!(trace.timing(48000, 120.), (delta, 1920));
    }
}

#[test]
fn fractional_pass_ends_belong_to_the_previous_file() {
    let prefs = Preferences {
        bars: 1,
        extra_passes: 2,
        ..Default::default()
    };
    let mut trace = Trace::new(&prefs, 137.5, 0);
    let live = Live::default();
    live.rate.store(44100, Relaxed);
    for end in [76975, 153949, 230924] {
        live.frames.store(end, Relaxed);
        live.peaks[0].store(0.8f32.to_bits(), Relaxed);
        trace.sample(&live);
        assert_eq!(trace.timing(44100, 137.5), (0, 3840));
        if end != 230924 {
            live.frames.store(end + 1, Relaxed);
            live.peaks[0].store(0, Relaxed);
            trace.sample(&live);
            assert_eq!(trace.timing(44100, 137.5), (0, 0));
            assert_eq!(&*trace.snapshot, &[0.0]);
        }
    }
}

#[test]
fn long_take_preserves_transients_and_silence_across_compaction() {
    let mut trace = Trace::default();
    let live = Live::default();
    live.rate.store(48000, Relaxed);
    live.frames.store(480, Relaxed);
    live.peaks[0].store(2f32.to_bits(), Relaxed);
    live.peaks[1].store(2f32.to_bits(), Relaxed); // Mono panel only resets L.
    trace.sample(&live);
    live.frames.store(48000 * 3600, Relaxed);
    live.peaks[0].store(0, Relaxed);
    trace.sample(&live);
    assert_eq!(trace.timing(48000, 120.), (0, 6912000));
    assert!(trace.snapshot.len() <= 512);
    assert_eq!(trace.snapshot[0], 1.0);
    assert!(trace.snapshot[1..].iter().all(|&v| v == 0.0));
}
