//! Device state machine tests with the fake backend (R-IO-01..03, R-RT-04).

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rizz_audio_io::fake::{FakeBackend, FakeDevice};
use rizz_audio_io::{
    AudioEvent, AudioIo, AudioIoConfig, AudioIoError, AudioRenderer, AudioSettings, CallbackTiming,
    IoState, LostReason, SampleFormatKind, StreamFault, StreamFormat,
};
use rizz_core::engine_api::EngineStatus;

#[derive(Default)]
struct Probe {
    panic_next: std::sync::atomic::AtomicBool,
    frames: AtomicU64,
    rate: AtomicU32,
    prepares: Mutex<Vec<(u32, usize)>>,
}

struct TestRenderer(Arc<Probe>);

impl AudioRenderer for TestRenderer {
    fn prepare(&mut self, sample_rate: u32, max_block: usize) {
        self.0.rate.store(sample_rate, Ordering::Relaxed);
        self.0
            .prepares
            .lock()
            .unwrap()
            .push((sample_rate, max_block));
    }
    fn process(&mut self, out: &mut [&mut [f32]], frames: usize) {
        assert!(
            !self.0.panic_next.swap(false, Ordering::Relaxed),
            "injected renderer fault"
        );
        out[0][..frames].fill(0.25);
        out[1][..frames].fill(-0.25);
        self.0.frames.fetch_add(frames as u64, Ordering::Relaxed);
    }
}

struct Rig {
    fake: FakeBackend,
    io: AudioIo,
    probe: Arc<Probe>,
    status: Arc<EngineStatus>,
}

fn rig_with(auto_reconnect: bool) -> Rig {
    let fake = FakeBackend::new();
    fake.add_device(FakeDevice::new("a", "Speakers A"));
    fake.add_device(FakeDevice::new("b", "Headset B"));
    fake.set_default(Some("a"));
    let probe = Arc::new(Probe::default());
    let status = Arc::new(EngineStatus::new());
    let io = AudioIo::new(
        Box::new(fake.clone()),
        Box::new(TestRenderer(Arc::clone(&probe))),
        Arc::clone(&status),
        AudioIoConfig {
            monitor_interval: Duration::ZERO,
            auto_reconnect,
            ..AudioIoConfig::default()
        },
    );
    Rig {
        fake,
        io,
        probe,
        status,
    }
}

fn rig() -> Rig {
    rig_with(true)
}

#[test]
fn measured_sizes_are_whole_callbacks_not_last_period_or_engine_chunks() {
    let mut r = rig();
    r.io.open(AudioSettings {
        buffer_size: Some(256),
        ..Default::default()
    })
    .unwrap();
    let timing = Arc::new(CallbackTiming::default());
    assert!(r.io.try_measure(timing.clone()));
    for frames in [128, 480, 256] {
        r.fake.render(frames).unwrap();
    }
    r.io.poll();
    assert_eq!(r.io.format().unwrap().buffer_size, 256);
    assert_eq!(timing.last_frames.load(Ordering::Relaxed), 256);
    let report = timing.summary();
    assert_eq!(report.frames, 864);
    assert_eq!(report.bins, [(128, 1), (256, 1), (480, 1)]);
    assert_eq!((report.min, report.max), (128, 480));
    assert_eq!(report.overflow, 0);
    assert_eq!(report.fixed_size(), None);
}

fn measure(io: &AudioIo) -> Arc<CallbackTiming> {
    let probe = Arc::new(CallbackTiming::default());
    let start = std::time::Instant::now();
    while !io.try_measure(probe.clone()) {
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::yield_now();
    }
    probe
}

#[test]
fn busy_callback_during_baseline_is_silent_and_invalidates_fixed_size() {
    let mut r = rig();
    r.io.open(AudioSettings::default()).unwrap();
    let cb = r.fake.callbacks().unwrap();
    r.fake.render(128).unwrap();
    let before = r.probe.frames.load(Ordering::Relaxed);
    let timing = Arc::new(CallbackTiming::default());
    let mut skipped = [1.0_f32; 960];
    let baseline = r.io.try_measure_with_baseline(timing.clone(), || {
        // Force the exact collision, without relying on scheduler timing.
        cb.render(&mut skipped, 2);
        r.probe.frames.load(Ordering::Relaxed)
    });
    assert_eq!(baseline, Some(before));
    assert_eq!(skipped, [0.0; 960]);
    r.fake.render(256).unwrap();
    assert_eq!(r.probe.frames.load(Ordering::Relaxed) - before, 256);
    drop(r.io);
    let s = timing.summary();
    assert_eq!(s.bins, [(256, 1)]);
    assert_eq!(s.skipped, 1);
    assert_eq!(s.fixed_size(), None);
}

#[test]
fn renderer_panic_invalidates_only_the_faulted_generation() {
    let mut r = rig();
    r.io.open(AudioSettings::default()).unwrap();
    let old = measure(&r.io);
    r.fake.render(256).unwrap();
    r.probe.panic_next.store(true, Ordering::Relaxed);
    assert_eq!(r.fake.render(256).unwrap(), [0.0; 512]);
    assert!(r.status.snapshot().fault_reset);
    assert!(old.interrupted());
    let same = measure(&r.io);
    assert!(same.interrupted());
    assert!(r.io.try_reprepare());
    let fresh = measure(&r.io);
    r.fake.render(256).unwrap();
    assert_eq!(r.fake.open_count(), 1);
    assert!(!r.status.snapshot().fault_reset);
    assert!(fresh.summary().generation > old.summary().generation);
    assert_eq!(fresh.summary().fixed_size(), Some(256));
    assert!(same.interrupted());
    assert!(old.interrupted());
    assert_eq!(old.summary().fixed_size(), None);
}

#[test]
fn fatal_report_after_final_poll_survives_teardown() {
    let mut r = rig();
    r.io.open(AudioSettings::default()).unwrap();
    let timing = measure(&r.io);
    r.fake.render(256).unwrap();
    r.io.poll();
    assert!(!timing.interrupted());
    assert!(r.fake.inject_fault(StreamFault::DeviceNotAvailable));
    drop(r.io);
    assert!(timing.summary().interrupted);
    assert_eq!(timing.summary().fixed_size(), None);
}

#[test]
fn retained_callbacks_are_inert_after_failed_attempts_and_controller_drop() {
    use rizz_audio_io::{
        AudioBackend, BackendStream, DeviceInfo, DeviceState, StreamCallbacks, StreamRequest,
    };
    struct Retain(FakeBackend, Arc<Mutex<Vec<StreamCallbacks>>>);
    impl AudioBackend for Retain {
        fn output_devices(&self) -> Result<Vec<DeviceInfo>, AudioIoError> {
            self.0.output_devices()
        }
        fn device_states(&self) -> Result<Vec<DeviceState>, AudioIoError> {
            self.0.device_states()
        }
        fn open_output(
            &self,
            request: &StreamRequest,
            callbacks: StreamCallbacks,
        ) -> Result<Box<dyn BackendStream>, AudioIoError> {
            self.1.lock().unwrap().push(callbacks.clone());
            self.0.open_output(request, callbacks)
        }
    }
    let fake = FakeBackend::new();
    fake.add_device(FakeDevice::new("a", "A"));
    fake.set_default(Some("a"));
    let retained = Arc::new(Mutex::new(Vec::new()));
    let status = Arc::new(EngineStatus::new());
    let mut io = AudioIo::new(
        Box::new(Retain(fake.clone(), retained.clone())),
        Box::new(TestRenderer(Arc::default())),
        status.clone(),
        AudioIoConfig::default(),
    );
    fake.set_fail_open(Some(AudioIoError::Backend("refused".into())));
    assert!(io.open(AudioSettings::default()).is_err());
    fake.set_fail_open(None);
    fake.set_device_rate("a", 1);
    assert!(io.reconnect().is_err());
    fake.set_device_rate("a", 48000);
    fake.set_fail_play(true);
    assert!(io.reconnect().is_err());
    fake.set_fail_play(false);
    io.reconnect().unwrap();
    let timing = measure(&io);
    fake.render(256).unwrap();
    let clones = retained.lock().unwrap();
    assert_eq!(clones.len(), 4);
    let baseline = status.snapshot().xrun_count;
    let replay = |cb: &StreamCallbacks| {
        let mut out = [1.0_f32; 960];
        cb.render(&mut out, 2);
        cb.report(StreamFault::Xrun);
        cb.report(StreamFault::Invalidated);
        assert_eq!(out, [0.0; 960]);
        assert_eq!(status.snapshot().xrun_count, baseline);
        assert!(!timing.interrupted());
        assert_eq!(timing.summary().fixed_size(), Some(256));
    };
    for stale in &clones[..3] {
        replay(stale);
    }
    drop(io);
    replay(&clones[3]);
    assert_eq!(timing.summary().frames, 256);
}

#[test]
fn invalid_device_and_loss_measure_only_the_null_generation_until_reopen() {
    let mut r = rig_with(false);
    assert!(
        r.io.open(AudioSettings {
            device_id: Some("missing".into()),
            ..Default::default()
        })
        .is_err()
    );
    let null = measure(&r.io);
    let start = std::time::Instant::now();
    while null.frames.load(Ordering::Relaxed) == 0 {
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(2));
    }
    r.io.open(AudioSettings::default()).unwrap();
    assert!(null.interrupted());
    let before = null.summary();
    assert!(before.null);
    assert_eq!(before.frames, 512 * before.callbacks);
    assert!(!r.io.try_measure(null.clone()));
    let first = measure(&r.io);
    r.fake.render(256).unwrap();
    assert_eq!(first.summary().fixed_size(), Some(256));
    r.fake.remove_device("a");
    r.io.poll();
    assert!(first.interrupted());
    assert_eq!(first.summary().fixed_size(), None);
    let fallback = measure(&r.io);
    assert!(fallback.summary().null);
    r.fake.add_device(FakeDevice::new("a", "A"));
    r.fake.set_default(Some("a"));
    r.io.reconnect().unwrap();
    let second = measure(&r.io);
    r.fake.render(480).unwrap();
    assert!(!second.summary().null);
    assert_eq!(second.summary().frames, 480);
    assert_eq!(first.summary().frames, 256);
    assert_eq!(null.summary().frames, before.frames);
    assert!(before.generation < first.summary().generation);
    assert!(first.summary().generation < fallback.summary().generation);
    assert!(fallback.summary().generation < second.summary().generation);
}

#[test]
fn same_rate_restart_and_rate_replacement_each_interrupt_the_probe() {
    let mut r = rig();
    r.io.open(AudioSettings::default()).unwrap();
    let first = measure(&r.io);
    let stale = r.fake.callbacks().unwrap();
    r.fake.render(256).unwrap();
    r.fake.inject_fault(StreamFault::Invalidated);
    r.io.poll();
    assert!(events(&r.io).is_empty());
    assert!(first.interrupted());
    let second = measure(&r.io);
    r.fake.render(128).unwrap();
    r.fake.set_device_rate("a", 44_100);
    r.io.poll();
    let third = measure(&r.io);
    r.fake.render(441).unwrap();
    let mut out = [1.0_f32; 256];
    let xruns = r.status.snapshot().xrun_count;
    stale.render(&mut out, 2);
    stale.report(StreamFault::Xrun);
    assert_eq!(out, [0.0; 256]);
    assert_eq!(r.status.snapshot().xrun_count, xruns);
    assert!(second.interrupted());
    assert_eq!(second.summary().rate, 48_000);
    assert_eq!(third.summary().rate, 44_100);
    assert!(first.summary().generation < second.summary().generation);
    assert!(second.summary().generation < third.summary().generation);
    assert_eq!(first.summary().frames, 256);
    assert_eq!(second.summary().frames, 128);
    assert_eq!(third.summary().frames, 441);
}

#[test]
fn reprepare_after_fault_keeps_stream_and_observes_the_next_fault() {
    let mut r = rig();
    let fmt = r.io.open(AudioSettings::default()).unwrap();
    let prepares = r.probe.prepares.lock().unwrap().len();
    for _ in 0..2 {
        r.status.set_fault_reset(true);
        assert!(r.io.try_reprepare());
        assert!(!r.status.snapshot().fault_reset);
        assert_eq!(r.fake.render(1).unwrap(), [0.25, -0.25]);
    }
    assert_eq!(r.probe.prepares.lock().unwrap().len(), prepares + 2);
    assert_eq!(r.io.format(), Some(fmt));
    assert_eq!(r.fake.open_count(), 1);
}

#[test]
fn unsupported_negotiated_rates_do_not_retime_the_null_fallback() {
    for rate in [0, 1, 2, 768_001, u32::MAX] {
        let mut r = rig();
        r.fake.set_device_rate("a", rate);
        assert!(matches!(
            r.io.open(AudioSettings::default()),
            Err(AudioIoError::UnsupportedFormat(_))
        ));
        assert!(matches!(
            r.io.reconnect(),
            Err(AudioIoError::UnsupportedFormat(_))
        ));
        assert_eq!(r.probe.rate.load(Ordering::Relaxed), 48_000);
        assert!(matches!(r.io.state(), IoState::Lost { .. }));
        assert!(r.fake.active_stream().is_none());
        assert!(events(&r.io).is_empty());
        r.fake.set_device_rate("a", 44_100);
        assert_eq!(r.io.reconnect().unwrap().sample_rate, 44_100);
    }
}

fn events(io: &AudioIo) -> Vec<AudioEvent> {
    std::iter::from_fn(|| io.try_event()).collect()
}

fn running_on(io: &AudioIo) -> Option<String> {
    match io.state() {
        IoState::Running { device_id, .. } => Some(device_id.clone()),
        _ => None,
    }
}

fn lost_reason(io: &AudioIo) -> Option<LostReason> {
    match io.state() {
        IoState::Lost { reason, .. } => Some(reason.clone()),
        _ => None,
    }
}

const FMT_48K_512: StreamFormat = StreamFormat {
    sample_rate: 48_000,
    buffer_size: 512,
    channels: 2,
    sample_format: SampleFormatKind::F32,
};

#[test]
fn starts_null_and_null_driver_renders() {
    let r = rig();
    assert_eq!(r.io.state(), &IoState::Null);
    std::thread::sleep(Duration::from_millis(100));
    assert!(r.probe.frames.load(Ordering::Relaxed) > 0);
    let snap = r.status.snapshot();
    assert_eq!((snap.sample_rate, snap.block_size), (48_000, 512));
}

#[test]
fn null_to_running_on_default_device() {
    let mut r = rig();
    let fmt = r.io.open(AudioSettings::default()).unwrap();
    assert_eq!(fmt, FMT_48K_512);
    assert_eq!(running_on(&r.io).as_deref(), Some("a"));
    let (dev, _, playing) = r.fake.active_stream().unwrap();
    assert_eq!(dev, "a");
    assert!(playing);
    // The device callback drives the renderer and converts planar → interleaved.
    let out = r.fake.render(4).unwrap();
    assert_eq!(out, [0.25, -0.25, 0.25, -0.25, 0.25, -0.25, 0.25, -0.25]);
    assert_eq!(r.io.format(), Some(FMT_48K_512));
    assert!(events(&r.io).is_empty());
}

#[test]
fn requested_rate_and_buffer_are_honoured_and_clamped() {
    let mut r = rig();
    let s = |rate, buf| AudioSettings {
        device_id: Some("b".into()),
        sample_rate: Some(rate),
        buffer_size: Some(buf),
        ..AudioSettings::default()
    };
    let fmt = r.io.open(s(44_100, 128)).unwrap();
    assert_eq!((fmt.sample_rate, fmt.buffer_size), (44_100, 128));
    assert_eq!(
        *r.probe.prepares.lock().unwrap().last().unwrap(),
        (44_100, 128)
    );
    assert_eq!(r.status.snapshot().sample_rate, 44_100);
    // Going 48k → 44.1k re-prepared the renderer and announced the change.
    assert_eq!(
        events(&r.io),
        [AudioEvent::RateChanged {
            old: 48_000,
            new: 44_100
        }]
    );
    assert_eq!(r.io.open(s(48_000, 16)).unwrap().buffer_size, 64);
    assert_eq!(r.io.open(s(48_000, 4096)).unwrap().buffer_size, 2048);
    // Unsupported rate falls back to the device rate; the actual rate is reported.
    assert_eq!(r.io.open(s(96_000, 256)).unwrap().sample_rate, 48_000);
}

#[test]
fn actual_period_follows_device_callbacks_without_rewriting_settings() {
    let mut r = rig();
    let mut usb = FakeDevice::new("usb", "USB");
    usb.buffer_range = (256, 1024);
    r.fake.add_device(usb);
    let settings = AudioSettings {
        device_id: Some("usb".into()),
        sample_rate: Some(96_000),
        buffer_size: Some(64),
        ..Default::default()
    };
    let fmt = r.io.open(settings.clone()).unwrap();
    assert_eq!((fmt.sample_rate, fmt.buffer_size), (48_000, 256));
    // Larger than the prepared bridge: report one device callback, not the
    // final sub-block or the requested size.
    r.fake.render(640).unwrap();
    r.io.poll();
    assert_eq!(r.io.format().unwrap().buffer_size, 640);
    assert_eq!(r.status.snapshot().block_size, 640);
    assert_eq!(r.io.settings(), &settings);
    assert!(events(&r.io).is_empty());
    assert_eq!(r.fake.open_count(), 1);
}

#[test]
fn failed_start_rolls_back_the_null_clock_and_reconnect_applies_request() {
    let mut r = rig_with(false);
    r.io.open(AudioSettings::default()).unwrap();
    let settings = AudioSettings {
        sample_rate: Some(44_100),
        buffer_size: Some(128),
        ..Default::default()
    };
    r.fake.set_fail_play(true);
    assert!(r.io.open(settings.clone()).is_err());
    assert!(matches!(
        lost_reason(&r.io),
        Some(LostReason::OpenFailed(_))
    ));
    assert!(r.fake.active_stream().is_none());
    assert_eq!(r.io.settings(), &settings);
    assert_eq!(r.probe.rate.load(Ordering::Relaxed), 48_000);
    let s = r.status.snapshot();
    assert_eq!((s.sample_rate, s.block_size), (48_000, 512));
    assert!(events(&r.io).is_empty());
    assert!(r.io.reconnect().is_err());
    assert!(events(&r.io).is_empty());
    r.fake.set_fail_play(false);
    let fmt = r.io.reconnect().unwrap();
    assert_eq!((fmt.sample_rate, fmt.buffer_size), (44_100, 128));
    assert!(
        matches!(events(&r.io).as_slice(), [AudioEvent::RateChanged { old: 48_000, new: 44_100 }, AudioEvent::Restored {format, ..}] if *format == fmt)
    );
}

#[test]
fn unplug_dominates_fault_bursts_and_retired_stream_cannot_poison_reconnect() {
    let mut r = rig_with(false);
    r.io.open(AudioSettings::default()).unwrap();
    let old = r.fake.callbacks().unwrap();
    for _ in 0..128 {
        old.report(StreamFault::Invalidated);
    }
    old.report(StreamFault::DeviceNotAvailable);
    old.report(StreamFault::Other);
    r.io.poll();
    assert_eq!(lost_reason(&r.io), Some(LostReason::Disappeared));
    r.io.reconnect().unwrap();
    old.report(StreamFault::DeviceNotAvailable);
    r.io.poll();
    assert_eq!(running_on(&r.io).as_deref(), Some("a"));
    assert!(matches!(
        events(&r.io).as_slice(),
        [AudioEvent::DeviceLost { .. }, AudioEvent::Restored { .. }]
    ));
}

#[test]
fn device_found_by_name_when_id_changed() {
    let mut r = rig();
    let settings = AudioSettings {
        device_id: Some("old-id".into()),
        device_name: Some("Headset B".into()),
        ..AudioSettings::default()
    };
    r.io.open(settings).unwrap();
    assert_eq!(running_on(&r.io).as_deref(), Some("b"));
}

#[test]
fn open_missing_device_goes_lost_then_restores_when_plugged() {
    let mut r = rig();
    let settings = AudioSettings {
        device_id: Some("usb".into()),
        ..AudioSettings::default()
    };
    let err = r.io.open(settings).unwrap_err();
    assert_eq!(err, AudioIoError::DeviceNotFound("usb".into()));
    assert!(matches!(
        lost_reason(&r.io),
        Some(LostReason::OpenFailed(_))
    ));
    r.io.poll();
    assert!(lost_reason(&r.io).is_some());
    r.fake.add_device(FakeDevice::new("usb", "USB Headset"));
    r.io.poll();
    assert_eq!(running_on(&r.io).as_deref(), Some("usb"));
    assert_eq!(
        events(&r.io),
        [AudioEvent::Restored {
            device_id: "usb".into(),
            device_name: "USB Headset".into(),
            format: FMT_48K_512,
        }]
    );
}

#[test]
fn open_failure_goes_lost() {
    let mut r = rig();
    r.fake
        .set_fail_open(Some(AudioIoError::DeviceBusy("exclusive".into())));
    let err = r.io.open(AudioSettings::default()).unwrap_err();
    assert_eq!(err, AudioIoError::DeviceBusy("exclusive".into()));
    assert!(matches!(
        lost_reason(&r.io),
        Some(LostReason::OpenFailed(_))
    ));
    r.fake.set_fail_open(None);
    r.io.poll();
    assert_eq!(running_on(&r.io).as_deref(), Some("a"));
}

#[test]
fn unplug_with_error_goes_lost_runs_null_and_replug_restores() {
    let mut r = rig();
    r.io.open(AudioSettings {
        device_id: Some("b".into()),
        ..AudioSettings::default()
    })
    .unwrap();
    r.fake.remove_device("b");
    r.io.poll();
    assert_eq!(lost_reason(&r.io), Some(LostReason::Disappeared));
    assert!(
        r.fake.active_stream().is_none(),
        "stream closed by the controller"
    );
    assert_eq!(
        events(&r.io),
        [AudioEvent::DeviceLost {
            device_id: "b".into(),
            device_name: "Headset B".into(),
            reason: LostReason::Disappeared,
        }]
    );
    // The Null driver keeps the renderer running at device cadence.
    let before = r.probe.frames.load(Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(150));
    let rendered = r.probe.frames.load(Ordering::Relaxed) - before;
    assert!(
        rendered >= 2 * 512,
        "null driver rendered {rendered} frames"
    );
    // Explicit device: the default device "a" is not used as a substitute.
    r.io.poll();
    assert!(lost_reason(&r.io).is_some());
    r.fake.add_device(FakeDevice::new("b", "Headset B"));
    r.io.poll();
    assert_eq!(running_on(&r.io).as_deref(), Some("b"));
    assert!(matches!(
        events(&r.io).as_slice(),
        [AudioEvent::Restored { device_id, .. }] if device_id == "b"
    ));
}

#[test]
fn silent_disappearance_detected_by_polling() {
    let mut r = rig();
    r.io.open(AudioSettings::default()).unwrap();
    r.fake.remove_device_silently("a");
    r.io.poll();
    assert_eq!(lost_reason(&r.io), Some(LostReason::Disappeared));
    assert!(matches!(
        events(&r.io).as_slice(),
        [AudioEvent::DeviceLost {
            reason: LostReason::Disappeared,
            ..
        }]
    ));
}

#[test]
fn invalidated_stream_is_rebuilt_in_place() {
    let mut r = rig();
    r.io.open(AudioSettings::default()).unwrap();
    assert_eq!(r.fake.open_count(), 1);
    assert!(r.fake.inject_fault(StreamFault::Invalidated));
    r.io.poll();
    assert_eq!(running_on(&r.io).as_deref(), Some("a"));
    assert_eq!(r.fake.open_count(), 2);
    assert!(events(&r.io).is_empty());
}

#[test]
fn invalidated_stream_that_cannot_reopen_goes_lost() {
    let mut r = rig();
    r.io.open(AudioSettings::default()).unwrap();
    r.fake
        .set_fail_open(Some(AudioIoError::Backend("gone".into())));
    r.fake.inject_fault(StreamFault::Other);
    r.io.poll();
    assert!(matches!(lost_reason(&r.io), Some(LostReason::Failed(_))));
    assert!(matches!(
        events(&r.io).as_slice(),
        [AudioEvent::DeviceLost {
            reason: LostReason::Failed(_),
            ..
        }]
    ));
}

#[test]
fn fault_with_enumeration_failure_goes_lost() {
    let mut r = rig();
    r.io.open(AudioSettings::default()).unwrap();
    r.fake.set_fail_enumeration(true);
    r.io.poll();
    assert!(
        running_on(&r.io).is_some(),
        "enumeration failure alone is ignored"
    );
    r.fake.inject_fault(StreamFault::Other);
    r.io.poll();
    assert!(matches!(lost_reason(&r.io), Some(LostReason::Failed(_))));
}

#[test]
fn default_device_change_while_following_default() {
    let mut r = rig();
    r.io.open(AudioSettings::default()).unwrap();
    r.fake.set_default(Some("b"));
    r.io.poll();
    assert_eq!(lost_reason(&r.io), Some(LostReason::DefaultChanged));
    assert!(r.fake.active_stream().is_none());
    assert_eq!(
        events(&r.io),
        [AudioEvent::DeviceChanged {
            from: Some("a".into()),
            to: Some("b".into())
        }]
    );
    r.io.poll();
    assert_eq!(running_on(&r.io).as_deref(), Some("b"));
    assert!(matches!(
        events(&r.io).as_slice(),
        [AudioEvent::Restored { device_id, .. }] if device_id == "b"
    ));
}

#[test]
fn default_device_change_ignored_for_explicit_device() {
    let mut r = rig();
    r.io.open(AudioSettings {
        device_id: Some("a".into()),
        ..AudioSettings::default()
    })
    .unwrap();
    r.fake.set_default(Some("b"));
    r.io.poll();
    assert_eq!(running_on(&r.io).as_deref(), Some("a"));
    assert_eq!(r.fake.open_count(), 1);
    assert!(events(&r.io).is_empty());
}

#[test]
fn device_rate_change_reopens_and_reports_rate_changed() {
    let mut r = rig();
    r.io.open(AudioSettings::default()).unwrap();
    r.fake.set_device_rate("a", 44_100);
    r.io.poll();
    assert_eq!(running_on(&r.io).as_deref(), Some("a"));
    assert_eq!(r.io.format().unwrap().sample_rate, 44_100);
    assert_eq!(r.probe.rate.load(Ordering::Relaxed), 44_100);
    assert_eq!(r.status.snapshot().sample_rate, 44_100);
    assert_eq!(
        events(&r.io),
        [AudioEvent::RateChanged {
            old: 48_000,
            new: 44_100
        }]
    );
    // Stable afterwards: no further reopen.
    r.io.poll();
    assert_eq!(r.fake.open_count(), 2);
}

#[test]
fn device_rate_change_keeps_requested_rate_when_still_supported() {
    let mut r = rig();
    r.io.open(AudioSettings {
        sample_rate: Some(48_000),
        ..AudioSettings::default()
    })
    .unwrap();
    r.fake.set_device_rate("a", 44_100);
    r.io.poll();
    assert_eq!(r.fake.open_count(), 2, "stream rebuilt");
    assert_eq!(r.io.format().unwrap().sample_rate, 48_000);
    assert!(events(&r.io).is_empty());
}

#[test]
fn xruns_are_counted_without_state_change() {
    let mut r = rig();
    r.io.open(AudioSettings::default()).unwrap();
    r.fake.inject_fault(StreamFault::Xrun);
    r.fake.inject_fault(StreamFault::Xrun);
    r.io.poll();
    assert_eq!(r.status.snapshot().xrun_count, 2);
    assert_eq!(running_on(&r.io).as_deref(), Some("a"));
    assert_eq!(r.fake.open_count(), 1);
}

#[test]
fn stale_faults_from_a_closed_stream_are_ignored() {
    let mut r = rig();
    r.io.open(AudioSettings::default()).unwrap();
    r.fake.inject_fault(StreamFault::DeviceNotAvailable);
    // Reopen before the fault is processed: the fault belongs to the old stream.
    r.io.open(AudioSettings::default()).unwrap();
    r.io.poll();
    assert_eq!(running_on(&r.io).as_deref(), Some("a"));
    assert!(events(&r.io).is_empty());
}

#[test]
fn close_goes_null_and_null_never_auto_opens() {
    let mut r = rig();
    r.io.open(AudioSettings::default()).unwrap();
    r.io.close();
    assert_eq!(r.io.state(), &IoState::Null);
    assert!(r.fake.active_stream().is_none());
    r.io.poll();
    assert_eq!(r.io.state(), &IoState::Null);
    let before = r.probe.frames.load(Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(100));
    assert!(r.probe.frames.load(Ordering::Relaxed) > before);
    // Explicit reconnect from Null works without a Restored event.
    r.io.reconnect().unwrap();
    assert_eq!(running_on(&r.io).as_deref(), Some("a"));
    assert!(events(&r.io).is_empty());
}

#[test]
fn without_auto_reconnect_lost_waits_for_explicit_reconnect() {
    let mut r = rig_with(false);
    r.io.open(AudioSettings::default()).unwrap();
    r.fake.remove_device("a");
    r.io.poll();
    assert_eq!(lost_reason(&r.io), Some(LostReason::Disappeared));
    r.fake.add_device(FakeDevice::new("a", "Speakers A"));
    r.fake.set_default(Some("a"));
    r.io.poll();
    assert!(lost_reason(&r.io).is_some());
    let fmt = r.io.reconnect().unwrap();
    assert_eq!(fmt, FMT_48K_512);
    let ev = events(&r.io);
    assert!(matches!(ev.last(), Some(AudioEvent::Restored { .. })));
}

#[test]
fn device_list_reports_rates_and_buffer_ranges() {
    let r = rig();
    let devs = r.io.output_devices().unwrap();
    assert_eq!(devs.len(), 2);
    assert!(devs[0].is_default);
    assert_eq!(devs[0].sample_rates, [44_100, 48_000]);
    assert_eq!(devs[0].buffer_range, Some((32, 4096)));
}
