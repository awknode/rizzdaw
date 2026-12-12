//! Linux cpal integration. Use a private, silent ALSA PCM (not NullDriver).
#![cfg(target_os = "linux")]

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use rizz_audio_io::{
    AudioBackend, AudioIo, AudioIoConfig, AudioRenderer, AudioSettings, CpalBackend, IoState,
};
use rizz_core::engine_api::EngineStatus;

struct Probe(Arc<AtomicU32>);

impl AudioRenderer for Probe {
    fn prepare(&mut self, _: u32, _: usize) {}
    fn process(&mut self, out: &mut [&mut [f32]], frames: usize) {
        for channel in out {
            channel.fill(0.0);
        }
        self.0.store(frames as u32, Ordering::Relaxed);
    }
}

#[test]
fn unlisted_alsa_default_negotiates_and_reopens() {
    let config = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/alsa-null.conf");
    if std::env::var("ALSA_CONFIG_PATH").as_deref() != Ok(config) {
        // ALSA reads process-wide configuration at initialization.
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("ALSA_CONFIG_PATH", config)
            .args([
                "--exact",
                "unlisted_alsa_default_negotiates_and_reopens",
                "--nocapture",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let backend = CpalBackend::new().unwrap();
    assert!(backend.host_name().eq_ignore_ascii_case("ALSA"));
    let devices = backend.output_devices().unwrap();
    let mut defaults = devices.iter().filter(|d| d.is_default);
    let default = defaults
        .next()
        .expect("default PCM despite missing ALSA hint");
    assert!(defaults.next().is_none());
    assert!(default.sample_rates.contains(&44_100) && default.sample_rates.contains(&48_000));
    let measured = Arc::new(AtomicU32::new(0));
    let status = Arc::new(EngineStatus::new());
    let mut io = AudioIo::new(
        Box::new(backend),
        Box::new(Probe(measured.clone())),
        status.clone(),
        AudioIoConfig {
            monitor_interval: Duration::ZERO,
            ..Default::default()
        },
    );
    for (rate, period) in [(44_100, 128), (48_000, 256)] {
        let settings = AudioSettings {
            sample_rate: Some(rate),
            buffer_size: Some(period),
            ..Default::default()
        };
        let fmt = io.open(settings.clone()).unwrap();
        assert_eq!(io.settings(), &settings);
        assert_eq!((fmt.sample_rate, fmt.buffer_size), (rate, period));
        // A callback *after* open proves this is not a stale NullDriver block.
        measured.store(0, Ordering::Relaxed);
        let start = Instant::now();
        while measured.load(Ordering::Relaxed) == 0 && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(1));
        }
        io.poll();
        assert_eq!(measured.load(Ordering::Relaxed), period);
        assert_eq!(io.format(), Some(fmt));
        let snapshot = status.snapshot();
        assert_eq!((snapshot.sample_rate, snapshot.block_size), (rate, period));
    }
    io.close();
    assert!(matches!(io.state(), IoState::Null));
    assert_eq!(io.reconnect().unwrap().sample_rate, 48_000);
}
