use super::*;
use rizz_engine::alloc_guard::{self, assert_no_alloc};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;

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
        offset_ms: -9,
        ..Default::default()
    };
    let restored: Preferences =
        serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    assert!(!restored.monitor);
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
