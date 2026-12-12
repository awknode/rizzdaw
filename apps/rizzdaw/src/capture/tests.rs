use super::*;
use metronome::{Click, CountIn, Settings};
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_engine::alloc_guard::{self, assert_no_alloc};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;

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
    let (mut report, mut retired) = device::errors(live.failed.clone());
    let error =
        cpal::Error::with_message(cpal::ErrorKind::DeviceNotAvailable, "unplugged".to_string());
    assert_no_alloc(|| report(cpal::Error::new(cpal::ErrorKind::RealtimeDenied)));
    assert!(!live.failed.load(Relaxed));
    assert_no_alloc(|| report(error));
    assert!(live.failed.load(Relaxed));
    retired.pop().unwrap();
    assert_eq!(retired.pop().unwrap().message(), Some("unplugged"));
}

#[test]
fn stalled_error_consumer_bounds_memory_and_forces_shutdown() {
    let live = Live::default();
    let (mut report, retired) = device::errors(live.failed.clone());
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
        extra_passes: 4,
        offset_ms: -9,
        ..Default::default()
    };
    let restored: Preferences =
        serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    assert!(!restored.monitor);
    assert_eq!(restored.extra_passes, 0);
    assert_eq!(restored.offset_ms, -9);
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
    let (wav, ticks) = recorder.take_finished().unwrap().unwrap();
    assert_eq!(ticks, 3840);
    let reader = hound::WavReader::open(wav).unwrap();
    assert_eq!(reader.spec().channels, 2);
    assert_eq!(reader.duration(), reader.spec().sample_rate);
    assert!(recorder.take_finished().is_none());
    drop(reader);
    std::fs::remove_dir_all(dir).unwrap();
    let mut preview = Audition::default();
    preview.play(vec![[0.25, 0.5]; 4410], 44100, true).unwrap();
    preview.poll();
    assert!(preview.position().unwrap() < 4410);
    preview.stop();
    assert_eq!(preview.position(), None);
}
