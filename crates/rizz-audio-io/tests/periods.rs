//! Independent vectors for the shared-engine period diagnostic.
use rizz_audio_io::periods::SharedPeriods;

#[test]
fn microsoft_44100_example() {
    let p = SharedPeriods::new(448, 4, 48, 448).unwrap();
    for frames in [48, 96, 128, 448] {
        assert!(p.supports(frames));
    }
    for frames in [0, 4, 98, 1000] {
        assert!(!p.supports(frames));
    }
}

#[test]
fn same_default_does_not_imply_same_capabilities() {
    let coarse = SharedPeriods::new(480, 48, 96, 480).unwrap();
    let fine = SharedPeriods::new(480, 16, 64, 480).unwrap();
    for frames in [64, 128, 256] {
        assert!(!coarse.supports(frames));
        assert!(fine.supports(frames));
    }
    assert!(coarse.supports(144));
    assert!(!fine.supports(496));
}

#[test]
fn malformed_responses_cannot_advertise_periods() {
    for (default, step, min, max) in [
        (480, 0, 48, 480),
        (480, 4, 0, 480),
        (480, 4, 480, 48),
        (32, 4, 48, 480),
        (512, 4, 48, 480),
        (65, 16, 65, 79),
        (481, 16, 64, 496),
    ] {
        assert!(SharedPeriods::new(default, step, min, max).is_none());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn virtual_pcm_reports_no_wasapi_periods() {
    use rizz_audio_io::{
        AudioBackend, AudioIoError, CpalBackend, StreamRequest, periods::Unavailable,
    };
    let config = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/alsa-null.conf");
    if std::env::var("ALSA_CONFIG_PATH").as_deref() != Ok(config) {
        // Never replace global ALSA state in the test runner.
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .env("ALSA_CONFIG_PATH", config)
            .args(["--exact", "virtual_pcm_reports_no_wasapi_periods"])
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }
    let backend = CpalBackend::new().unwrap();
    let mut request = StreamRequest {
        device_id: backend
            .output_devices()
            .unwrap()
            .into_iter()
            .find(|d| d.is_default)
            .unwrap()
            .id,
        sample_rate: Some(48_000),
        buffer_size: 256,
    };
    let report = backend.output_periods(&request).unwrap();
    assert_eq!(report.request, request);
    assert_eq!(report.cpal_attempt.sample_rate, 48_000);
    assert_eq!(report.cpal_attempt.buffer_size, 256);
    assert_eq!(report.shared, Err(Unavailable::NotWasapi));
    request.device_id = "unknown-device".into();
    assert!(matches!(
        backend.output_periods(&request),
        Err(AudioIoError::DeviceNotFound(_))
    ));
}

/// Print the preflight separately from a later `--soak` hardware run.
#[cfg(windows)]
#[test]
#[ignore = "requires Windows render endpoint"]
fn wasapi_output_periods() {
    use rizz_audio_io::{AudioBackend, CpalBackend, StreamRequest};

    let backend = CpalBackend::new().unwrap();
    let devices = backend.output_devices().unwrap();
    let wanted = std::env::var("RIZZ_PERIOD_DEVICE_ID").ok();
    for device in &devices {
        println!(
            "{}: {} (default={})",
            device.id, device.name, device.is_default
        );
    }
    let device = devices
        .iter()
        .find(|d| wanted.as_ref().map_or(d.is_default, |id| *id == d.id))
        .expect("requested output endpoint must exist");
    for buffer_size in [256, 128, 64] {
        let report = backend
            .output_periods(&StreamRequest {
                device_id: device.id.clone(),
                sample_rate: Some(48_000),
                buffer_size,
            })
            .unwrap();
        println!("{report:?}");
        let periods = report
            .shared
            .expect("no exact-format capability result; inspect diagnostic");
        assert_eq!(report.cpal_attempt.sample_rate, 48_000, "rate fallback");
        println!(
            "engine permits {buffer_size} frames: {}",
            periods.supports(buffer_size)
        );
    }
}
