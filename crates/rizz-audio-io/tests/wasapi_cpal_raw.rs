//! Isolation harness for the handle-growth finding in `wasapi_cycles.rs`:
//! cycles raw vendored-cpal output, input and rejected-configuration streams
//! with no rizz-audio-io controller, null driver or renderer involvement.
//! A leak here is inside vendored cpal (or the OS); a clean result points at
//! the controller layer.
//!
//! ```sh
//! cargo test -p rizz-audio-io --test wasapi_cpal_raw -- --ignored --nocapture --test-threads=1
//! ```

#![cfg(windows)]

use std::thread::sleep;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{InputCallbackInfo, SampleFormat, SizedSample, Stream, StreamConfig};

fn handle_count() -> u32 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetProcessHandleCount(process: isize, count: *mut u32) -> i32;
        fn GetCurrentProcess() -> isize;
    }
    let mut count = 0;
    // SAFETY: the current-process pseudo-handle is valid and count is writable.
    let ok = unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) };
    assert_ne!(
        ok,
        0,
        "GetProcessHandleCount: {}",
        std::io::Error::last_os_error()
    );
    count
}

fn assert_two_phase_slope(label: &str, after_50: u32, after_150: u32) {
    let delta = after_150.abs_diff(after_50);
    eprintln!(
        "{label}: handles after 50 cycles {after_50}, after 150 cycles {after_150} (delta {delta})"
    );
    assert!(
        delta <= 2,
        "{label}: handle count moved {after_50} -> {after_150} between 50 and 150 cycles (allowed ±2)"
    );
}

fn measure_two_phase(label: &str, mut cycle: impl FnMut()) {
    for _ in 0..5 {
        cycle();
    }
    sleep(Duration::from_millis(300));
    let baseline = handle_count();
    let mut after_50 = 0;
    let mut after_150 = 0;
    for i in 0..150 {
        cycle();
        if i == 49 {
            sleep(Duration::from_millis(300));
            after_50 = handle_count();
            eprintln!("cycle 50: handles {after_50} (baseline {baseline})");
        } else if i == 149 {
            sleep(Duration::from_millis(300));
            after_150 = handle_count();
        } else if i % 25 == 24 {
            eprintln!("cycle {}: handles {}", i + 1, handle_count());
        }
    }
    assert_two_phase_slope(label, after_50, after_150);
}

fn one_cycle(host: &cpal::Host) {
    let device = host.default_output_device().expect("default output");
    let supported = device.default_output_config().expect("default config");
    let config = supported.config();
    let stream = device
        .build_output_stream(
            config,
            |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                data.fill(0.0);
            },
            |err| {
                eprintln!("stream error: {err}");
            },
            None,
        )
        .expect("build output stream");
    stream.play().expect("play");
    sleep(Duration::from_millis(20));
    drop(stream);
}

fn default_input(host: &cpal::Host) -> (cpal::Device, cpal::SupportedStreamConfig) {
    let device = host.default_input_device().expect("default input");
    let supported = device.default_input_config().expect("default input config");
    (device, supported)
}

fn build_capture_typed<T: SizedSample>(
    device: &cpal::Device,
    config: StreamConfig,
) -> Result<Stream, cpal::Error> {
    device.build_input_stream::<T, _, _>(
        config,
        |_data: &[T], _info: &InputCallbackInfo| {},
        |err| eprintln!("input stream error: {err}"),
        None,
    )
}

fn build_capture(
    device: &cpal::Device,
    config: StreamConfig,
    format: SampleFormat,
) -> Result<Stream, cpal::Error> {
    match format {
        SampleFormat::F32 => build_capture_typed::<f32>(device, config),
        SampleFormat::F64 => build_capture_typed::<f64>(device, config),
        SampleFormat::I16 => build_capture_typed::<i16>(device, config),
        SampleFormat::I24 => build_capture_typed::<cpal::I24>(device, config),
        SampleFormat::I32 => build_capture_typed::<i32>(device, config),
        other => Err(cpal::Error::with_message(
            cpal::ErrorKind::UnsupportedConfig,
            format!("unsupported capture format {other}"),
        )),
    }
}

fn one_input_cycle(host: &cpal::Host) {
    let (device, supported) = default_input(host);
    let stream = build_capture(&device, supported.config(), supported.sample_format())
        .expect("build input stream");
    stream.play().expect("play input");
    sleep(Duration::from_millis(20));
    drop(stream);
}

/// Mirrors `apps/rizzdaw/src/capture/worker.rs` when a take is stopped
/// immediately after `play`: build the input stream, start it, and drop it
/// without waiting for another caller poll.
fn start_then_immediate_stop_input(host: &cpal::Host) {
    let (device, supported) = default_input(host);
    let stream = build_capture(&device, supported.config(), supported.sample_format())
        .expect("build input stream");
    stream.play().expect("play input");
    drop(stream);
}

/// One host instance reused across cycles (the controller's usage pattern).
#[test]
#[ignore]
fn cpal_raw_cycles_shared_host() {
    let host = cpal::host_from_id(cpal::HostId::Wasapi).expect("wasapi host");
    measure_two_phase("raw output cycles", || one_cycle(&host));
}

/// Input-direction counterpart of `cpal_raw_cycles_shared_host`.
#[test]
#[ignore]
fn cpal_raw_input_cycles_shared_host() {
    let host = cpal::host_from_id(cpal::HostId::Wasapi).expect("wasapi host");
    measure_two_phase("raw input cycles", || one_input_cycle(&host));
}

/// Capture start-then-immediate-stop cycles (input direction).
#[test]
#[ignore]
fn cpal_raw_input_start_immediate_stop_cycles() {
    let host = cpal::host_from_id(cpal::HostId::Wasapi).expect("wasapi host");
    measure_two_phase("capture immediate-stop cycles", || {
        start_then_immediate_stop_input(&host);
    });
}

/// A rejected capture configuration that passes cpal's front-door validation
/// and reaches `IAudioClient::Initialize` inside the WASAPI worker: the
/// shared-mode capture stream refuses the unsupported channel count.
#[test]
#[ignore]
fn cpal_raw_rejected_capture_config_initializes_in_worker() {
    let host = cpal::host_from_id(cpal::HostId::Wasapi).expect("wasapi host");
    let (device, supported) = default_input(&host);
    let unsupported_channels = supported
        .channels()
        .checked_add(1)
        .expect("channel count increment");
    let mut rejected = supported.config();
    rejected.channels = unsupported_channels;
    let format = supported.sample_format();

    let check_initialize_failure = || {
        let error = build_capture(&device, rejected, format)
            .err()
            .expect("unsupported capture channels must fail in worker Initialize");
        assert_eq!(
            error.kind(),
            cpal::ErrorKind::UnsupportedConfig,
            "unexpected error kind: {error}"
        );
        assert!(
            error
                .message()
                .is_some_and(|m| m.contains("Failed to initialize audio client")),
            "expected worker Initialize failure, got {error}"
        );
    };

    measure_two_phase("rejected capture Initialize", || {
        check_initialize_failure();
    });
    // The host must remain usable after the repeated worker failures.
    one_input_cycle(&host);
}
