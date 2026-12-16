use super::*;
use metronome::{Click, CountIn, Settings};
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_engine::alloc_guard::{self, assert_no_alloc};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;

/// cargo test -p rizzdaw --lib wasapi_recorder_cycles -- --ignored --nocapture --test-threads=1
#[cfg(windows)]
#[test]
#[ignore = "records the default WASAPI input into temporary WAVs"]
fn wasapi_recorder_cycles() {
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    fn handles() -> u32 {
        rizz_audio_io::windows_process::handle_count().expect("GetProcessHandleCount")
    }

    // Isolate process-wide counts. A wedged supervisor would also wedge
    // Recorder::drop during unwinding, so the parent owns cleanup and a hard
    // deadline. Only the child command receives the scratch directory.
    let folder = std::env::current_dir().unwrap();
    if !folder.join(".t211-recorder-child").is_file() {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        std::fs::File::create_new(dir.path().join(".t211-recorder-child")).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "capture::tests::wasapi_recorder_cycles",
                "--nocapture",
                "--test-threads=1",
            ])
            .current_dir(dir.path())
            .spawn()
            .unwrap();
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "Recorder cycles failed: {status}");
                assert!(dir.path().join("completed").is_file(), "no cycles ran");
                return;
            }
            if start.elapsed() >= Duration::from_secs(300) {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("Recorder cycles hung during startup or teardown");
            }
            sleep(Duration::from_millis(100));
        }
    }

    // Ignore persisted device, channel, count-in and duration preferences.
    // A manual, mono take on channel zero starts with the first packet.
    let mut recorder = Recorder::default();
    recorder.prefs.clone_from(&Preferences::default());
    // Measure the two lifetimes separately. A first-packet wait masks
    // cancellation races, while immediate stops alone cannot prove input.
    for immediate in [true, false] {
        let mode = if immediate {
            "after play"
        } else {
            "after input"
        };
        let mut after_50 = 0u32;
        let mut cancelled = 0;
        let mut silent = 0;
        for cycle in 1..=150 {
            let take = folder.join(format!("{mode}-{cycle}"));
            std::fs::create_dir(&take).unwrap();
            recorder.start(take.clone(), 120., 0);
            let start = Instant::now();
            while !recorder
                .live
                .play_ack
                .load(std::sync::atomic::Ordering::Acquire)
                || (!immediate && recorder.live.frames.load(Relaxed) == 0)
            {
                recorder.poll();
                assert!(
                    recorder.active(),
                    "cycle {cycle} ({mode}): stopped early: {}",
                    recorder.notice
                );
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "cycle {cycle} ({mode}): timeout: play_ack={}, received={}, frames={}, failed={}",
                    recorder.live.play_ack.load(Relaxed),
                    recorder.live.received.load(Relaxed),
                    recorder.live.frames.load(Relaxed),
                    recorder.live.failed.load(Relaxed)
                );
                sleep(Duration::from_millis(1));
            }
            recorder.stop();
            let stop = Instant::now();
            // poll joins the writer after Playing has joined its supervisor.
            while recorder.active() {
                recorder.poll();
                assert!(
                    stop.elapsed() < Duration::from_secs(10),
                    "cycle {cycle} ({mode}): stop hung"
                );
                sleep(Duration::from_millis(1));
            }
            // Sample after the writer has joined, before inspecting the WAV or
            // asserting delivery, so a failed checkpoint retains its raw count.
            let checkpoint = matches!(cycle, 50 | 150).then(|| {
                sleep(Duration::from_millis(300));
                let count = handles();
                eprintln!("Recorder {mode}, cycle {cycle}: {count} handles");
                count
            });
            let delivery = recorder.take_finished().expect("writer delivered a result");
            let live = &recorder.live;
            let xruns = live.input_xruns.load(Relaxed);
            let loss = live.first_loss.load(Relaxed);
            assert!(
                !live.failed.load(Relaxed),
                "cycle {cycle} ({mode}): input callback failed: {delivery:?}"
            );
            assert!(
                xruns == 0
                    && loss == 0
                    && !live.overflow.load(Relaxed)
                    && !live.discontinuity.load(Relaxed),
                "cycle {cycle} ({mode}): input loss: xruns={xruns}, first_loss={loss}, {delivery:?}"
            );
            let frames = recorder.live.frames.load(Relaxed);
            if immediate && frames == 0 {
                // Only a clean cancellation may finish without a WAV.
                assert_eq!(
                    live.phase.load(Relaxed),
                    CANCELLED,
                    "cycle {cycle}: zero frames without cancellation"
                );
                let error = delivery.unwrap_err();
                assert!(
                    matches!(error.as_str(), "Recording cancelled" | "No frames recorded"),
                    "cycle {cycle}: {error}"
                );
                assert!(
                    std::fs::read_dir(&take).unwrap().next().is_none(),
                    "cycle {cycle}: cancelled take left files"
                );
                cancelled += 1;
            } else {
                let (path, _) =
                    delivery.unwrap_or_else(|error| panic!("cycle {cycle} ({mode}): {error}"));
                assert!(
                    frames > 0 && live.received.load(Relaxed) > 0,
                    "cycle {cycle} ({mode}): no input frames"
                );
                assert_eq!(live.phase.load(Relaxed), TAKING);
                let mut wav = hound::WavReader::open(path).expect("finalized take");
                assert_eq!(wav.spec().channels, 1);
                assert_eq!(u64::from(wav.duration()), frames);
                // Silence is valid hardware delivery. Inspect every finalized
                // sample off the callback; a header alone cannot prove data.
                let mut signal = false;
                let mut read = 0_u64;
                for sample in wav.samples::<f32>() {
                    let sample = sample.expect("read take PCM");
                    assert!(sample.is_finite(), "cycle {cycle} ({mode}): nonfinite PCM");
                    signal |= sample != 0.;
                    read += 1;
                }
                assert_eq!(read, frames);
                if !signal {
                    silent += 1;
                }
            }
            if let Some(count) = checkpoint {
                eprintln!(
                    "Recorder {mode}, cycle {cycle}: {cancelled} cancelled, {silent} silent, {} nonzero",
                    cycle - cancelled - silent
                );
                if cycle == 50 {
                    after_50 = count;
                } else {
                    assert!(
                        after_50.abs_diff(count) <= 2,
                        "handles {after_50} -> {count}"
                    );
                }
            }
        }
    }
    std::fs::File::create_new(folder.join("completed")).unwrap();
}

#[test]
fn fractional_beats_land_on_absolute_frames_through_128_bars() {
    let map = ConstantTempoMap::new(TempoBpm::new(137.5).unwrap(), 44100).unwrap();
    let settings = Settings {
        count_bars: 2,
        through_take: true,
        volume: 100,
    };
    let mut click = Click::new(&settings, map, 128);
    // 44,100 * 60 / 137.5 = 211,680 / 11. Even one rounded beat
    // repeated 512 times would finish more than 100 frames late.
    let frame = |beat: u64| (beat * 211680 + 5) / 11;
    let count = CountIn::new(map, 2);
    assert_eq!(count.frames, frame(8));
    for beat in 0..8 {
        assert_eq!(count.beats_left(frame(beat)), 8 - beat as u8);
        assert_eq!(count.beats_left(frame(beat + 1) - 1), 8 - beat as u8);
    }
    assert_eq!(count.beats_left(frame(8)), 0);
    let mut starts = [0; 520];
    let mut hits = 0;
    assert_no_alloc(|| {
        for sample in 0..frame(8) + frame(512) + 1 {
            let amplitude = click.next();
            // Only the first sample reaches its full strike level.
            if amplitude == 0.25 || amplitude == 0.15 {
                starts[hits] = sample;
                assert_eq!(amplitude, if hits.is_multiple_of(4) { 0.25 } else { 0.15 });
                hits += 1;
            }
        }
    });
    assert_eq!(hits, 520);
    for (beat, start) in starts.into_iter().enumerate() {
        let beat = beat as u64;
        assert_eq!(
            start,
            if beat < 8 {
                frame(beat)
            } else {
                frame(8) + frame(beat - 8)
            }
        );
    }
}

#[test]
fn count_only_click_at_output_rate_stays_silent_before_input_and_after_count() {
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48000).unwrap();
    let settings = Settings {
        count_bars: 1,
        ..Default::default()
    };
    let live = Arc::new(Live::default());
    live.rate.store(44100, Relaxed);
    let click = Click::new(&settings, map, 0);
    let (mut speaker, _retired) = input::Monitor::new(None, Some(click), live.clone(), 480);
    let mut audio = vec![1.0f32; 120001];
    assert_no_alloc(|| device::render(&mut speaker, &mut audio[..317], 1));
    assert!(audio[..317].iter().all(|&v| v == 0.));
    live.received.store(128, Relaxed);
    assert_no_alloc(|| {
        for block in audio.chunks_mut(317) {
            device::render(&mut speaker, block, 1);
        }
        drop(speaker);
    });
    assert_eq!(audio[0], 0.125);
    for i in [24000, 48000, 72000] {
        assert_eq!(audio[i - 1], 0.);
        assert_eq!(audio[i], 0.075);
    }
    assert!(audio[96000..].iter().all(|&v| v == 0.));
    assert_eq!(live.monitor_underruns.load(Relaxed), 0);
}

#[test]
fn speaker_xrun_rejoins_count_and_take_but_unrecoverable_clients_stop() {
    use device::Source;
    let live = Arc::new(Live::default());
    live.rate.store(44100, Relaxed);
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48000).unwrap();
    let settings = Settings {
        count_bars: 1,
        through_take: true,
        volume: 100,
    };
    let click = Click::new(&settings, map, 1);
    let (mut monitor, _retired) = input::Monitor::new(None, Some(click), live.clone(), 480);
    let failed = Arc::new(AtomicBool::default());
    let (mut output, mut reports) = device::errors(failed.clone(), monitor.output_xruns());
    let (mut input, mut faults) = device::errors(live.failed.clone(), None);
    let xrun = || cpal::Error::new(cpal::ErrorKind::Xrun);
    live.received.store(128, Relaxed);
    let mut audio = [0f32; 481];
    assert_no_alloc(|| {
        assert_eq!(monitor.next(), [0.25; 2]);
        // Output was starved until 10 ms before beat four.
        live.received.store(65709, Relaxed);
        output(xrun());
        device::render(&mut monitor, &mut audio, 1);
        assert!(audio[..480].iter().all(|&v| v == 0.));
        assert_eq!(audio[480], 0.15);
        // Second gap ends exactly on the first post-count beat.
        live.received.store(88200, Relaxed);
        output(xrun());
        assert_eq!(monitor.next(), [0.25; 2]);
        assert!(!failed.load(Relaxed));
        assert!(live.begin_take());
        live.received.store(132300, Relaxed);
        output(xrun());
        assert_eq!(monitor.next(), [0.15; 2]);
        output(cpal::Error::new(cpal::ErrorKind::DeviceNotAvailable));
        assert!(failed.load(Relaxed));
        assert!(!live.failed.load(Relaxed));
        input(xrun());
    });
    assert!(live.failed.load(Relaxed));
    assert!(faults.pop().unwrap().fatal);
    for _ in 0..3 {
        assert!(!reports.pop().unwrap().fatal);
    }
    assert!(reports.pop().unwrap().fatal);
}

#[test]
fn panel_fits_with_long_names_and_error() {
    let mut recorder = Recorder::default();
    recorder.prefs = Preferences {
        stereo: true,
        device: Some("id".into()),
        ..Default::default()
    };
    recorder.devices = Some(vec![("id".into(), "Input".repeat(60))]);
    recorder.notice = "Capture error".repeat(100);
    let ctx = egui::Context::default();
    rizz_ui::theme::install(&ctx);
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(920., 460.));
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        },
        |ui| {
            recorder.ui(ui, &PathBuf::from("long".repeat(200)), 120., 3840);
            assert!(rect.contains_rect(ui.min_rect()), "{:?}", ui.min_rect());
        },
    );
    output.textures_delta.clear();
}

#[test]
fn compact_record_keeps_review_actions_and_live_stop_in_view() {
    use egui_kittest::{Harness, kittest::Queryable};
    let mut recorder = Recorder::default();
    recorder.simulate_passes(std::path::Path::new("Take.wav"));
    recorder.take_finished().unwrap().unwrap();
    let mut h = Harness::builder()
        .with_context_setup(rizz_ui::theme::install)
        .with_size(egui::vec2(960., 210.))
        .build_ui_state(
            |ui, r: &mut Recorder| r.ui(ui, std::path::Path::new("."), 120., 0),
            recorder,
        );
    h.run_steps(3);
    let footer = h.get_by_label("Takes folder").rect();
    assert!(footer.bottom() <= 210.);
    assert!(h.get_by_label("Add as new track").rect().bottom() < footer.top());
    let stop = h.get_by_label("Stop").rect();
    h.state_mut().worker = Some(std::thread::spawn(|| Err(String::new())));
    h.state().live.phase.store(TAKING, Relaxed);
    h.state().live.monitor_muted.store(true, Relaxed);
    h.run_steps(3);
    h.get_by_label("Monitor / click output interrupted");
    assert_eq!(stop, h.get_by_label("Stop").rect());
    h.get_by_label("Stop").click();
    h.run_steps(3);
    assert!(h.state().live.stop.load(Relaxed));
}

#[test]
fn errors_retire_off_rt_and_stop_capture() {
    assert!(alloc_guard::is_installed());
    let live = Live::default();
    let (mut report, mut retired) = device::errors(live.failed.clone(), None);
    let error =
        cpal::Error::with_message(cpal::ErrorKind::DeviceNotAvailable, "unplugged".to_string());
    assert_no_alloc(|| report(cpal::Error::new(cpal::ErrorKind::RealtimeDenied)));
    assert!(!live.failed.load(Relaxed));
    assert_no_alloc(|| report(error));
    assert!(live.failed.load(Relaxed));
    retired.pop().unwrap();
    assert_eq!(retired.pop().unwrap().error.message(), Some("unplugged"));
}

#[test]
fn stalled_error_consumer_bounds_memory_and_forces_shutdown() {
    let live = Live::default();
    let (mut report, retired) = device::errors(live.failed.clone(), None);
    // Allocation guards also count deallocations. Every owned diagnostic
    // must be reclaimed, including overflow in the CPAL error-only path.
    let messages: Vec<_> = (0..4096)
        .map(|_| {
            cpal::Error::with_message(
                cpal::ErrorKind::RealtimeDenied,
                String::from("owned warning"),
            )
        })
        .collect();
    let (_, released) = alloc_guard::count_allocations(|| {
        for error in messages {
            report(error);
        }
    });
    assert!(live.failed.load(Relaxed));
    assert_eq!(retired.slots(), 1024);
    // 3072 overflow messages and the vector backing storage.
    assert_eq!(released, 3073);
    assert_no_alloc(|| drop(report));
    drop(retired);
}

#[test]
fn monitoring_is_never_rearmed_by_preferences() {
    let prefs = Preferences {
        monitor: true,
        strict: true,
        extra_passes: 4,
        offset_ms: -9,
        ..Default::default()
    };
    let restored: Preferences =
        serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    assert!(!restored.monitor);
    assert!(restored.strict);
    assert!(!serde_json::from_str::<Preferences>("{}").unwrap().strict);
    assert_eq!(restored.extra_passes, 0);
    assert_eq!(restored.offset_ms, -9);
}

#[test]
#[cfg(target_os = "linux")]
fn count_and_punch_finish_even_without_a_playback_device() {
    let config = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/alsa-input-only.conf");
    if std::env::var("ALSA_CONFIG_PATH").as_deref() != Ok(config) {
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .env("ALSA_CONFIG_PATH", config)
                .args([
                    "--exact",
                    "capture::tests::count_and_punch_finish_even_without_a_playback_device"
                ])
                .status()
                .unwrap()
                .success()
        );
        return;
    }
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let live = Arc::new(Live::default());
    let prefs = Preferences {
        bars: 1,
        monitor: true,
        click: Settings {
            count_bars: 1,
            through_take: true,
            volume: 50,
        },
        ..Default::default()
    };
    let batch = worker::record(dir.path().to_owned(), prefs, live.clone(), 240., 3840).unwrap();
    assert!(live.monitor_muted.load(Relaxed));
    assert!(live.output_error.get().is_some());
    assert!(batch.fault.is_none());
    check_virtual_punch(batch.delivery(), &live, dir.path(), 1);
}

// The unpaced ALSA null device may report host scheduling gaps. In that
// case require timestamped segments, never a silently shortened WAV.
#[cfg(target_os = "linux")]
fn check_virtual_punch(result: Take, live: &Live, dir: &std::path::Path, channels: u16) {
    let rate = live.rate.load(Relaxed);
    assert_eq!(live.frames.load(Relaxed), u64::from(rate));
    assert!(live.received.load(Relaxed) >= 2 * u64::from(rate));
    if let Ok((wav, ticks)) = result {
        assert_eq!(ticks, 3840);
        let reader = hound::WavReader::open(wav).unwrap();
        assert_eq!(reader.spec().channels, channels);
        assert_eq!(reader.duration(), reader.spec().sample_rate);
        return;
    }
    assert!(result.unwrap_err().contains("segments saved"));
    assert!(live.split.load(Relaxed));
    let manifest = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|ext| ext == "json"))
        .unwrap();
    let entries: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(manifest).unwrap()).unwrap();
    let mut end = 0;
    let mut anchored = false;
    for entry in entries {
        let offset = entry["part"]["offset"].as_u64().unwrap();
        assert!(offset >= end);
        let anchor = entry["part"]["capture_ns"].is_u64();
        assert!(anchor || (offset == 0 && end == 0));
        anchored |= anchor;
        let reader = hound::WavReader::open(dir.join(entry["wav"].as_str().unwrap())).unwrap();
        assert_eq!(reader.spec().channels, channels);
        assert_eq!(reader.spec().sample_rate, rate);
        assert_eq!(entry["frames"], reader.duration());
        end = offset + u64::from(reader.duration());
    }
    assert!(anchored);
    assert_eq!(end, u64::from(rate));
}

#[test]
#[cfg(target_os = "linux")]
fn alsa_null_capture_and_preview() {
    let config = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/rizz-audio-io/tests/alsa-null.conf"
    );
    if std::env::var("ALSA_CONFIG_PATH").as_deref() != Ok(config) {
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .env("ALSA_CONFIG_PATH", config)
                .args(["--exact", "capture::tests::alsa_null_capture_and_preview"])
                .status()
                .unwrap()
                .success()
        );
        return;
    }
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let mut recorder = Recorder::default();
    recorder.prefs.device = Some("missing-device".into());
    recorder.start(dir.clone(), 240.0, 0);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while recorder.active() {
        assert!(std::time::Instant::now() < deadline);
        recorder.poll();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(recorder.take_finished().unwrap().is_err());
    assert!(!dir.exists());
    recorder.prefs = Preferences {
        bars: 1,
        click: metronome::Settings {
            count_bars: 1,
            through_take: true,
            ..Default::default()
        },
        stereo: true,
        monitor: true,
        ..Preferences::default()
    };
    recorder.start(dir.clone(), 240.0, 3840);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while recorder.active() {
        assert!(std::time::Instant::now() < deadline);
        recorder.poll();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    check_virtual_punch(recorder.take_finished().unwrap(), &recorder.live, &dir, 2);
    assert!(recorder.take_finished().is_none());
    std::fs::remove_dir_all(dir).unwrap();
    let mut preview = Audition::default();
    preview.play(vec![[0.25, 0.5]; 4410], 44100, true).unwrap();
    preview.poll();
    assert!(preview.position().unwrap() < 4410);
    preview.stop();
    assert_eq!(preview.position(), None);
}
