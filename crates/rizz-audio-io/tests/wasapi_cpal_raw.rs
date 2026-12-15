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

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::thread::sleep;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{InputCallbackInfo, SampleFormat, SizedSample, Stream, StreamConfig};

fn handle_count() -> u32 {
    rizz_audio_io::windows_process::handle_count().expect("GetProcessHandleCount")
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
            eprintln!("{label}: cycle 50 handles {after_50} (baseline {baseline})");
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
    match supported.sample_format() {
        SampleFormat::U8 => output_cycle::<u8>(&device, config),
        SampleFormat::I16 => output_cycle::<i16>(&device, config),
        SampleFormat::I24 => output_cycle::<cpal::I24>(&device, config),
        SampleFormat::I32 => output_cycle::<i32>(&device, config),
        SampleFormat::I64 => output_cycle::<i64>(&device, config),
        SampleFormat::F32 => output_cycle::<f32>(&device, config),
        SampleFormat::F64 => output_cycle::<f64>(&device, config),
        other => panic!("unsupported default WASAPI output format: {other}"),
    }
}

fn output_cycle<T: SizedSample>(device: &cpal::Device, config: StreamConfig) {
    let progress = Arc::new(Progress::default());
    let output = progress.clone();
    let error = progress.clone();
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                data.fill(T::EQUILIBRIUM);
                if !data.is_empty() {
                    output.received.store(true, Relaxed);
                }
            },
            move |_| error.failed.store(true, Relaxed),
            None,
        )
        .expect("build output stream");
    stream.play().expect("play");
    sleep(Duration::from_millis(20));
    progress.wait_for_data("output");
    drop(stream);
    assert!(
        !progress.failed.load(Relaxed),
        "output stream reported an error"
    );
}

fn default_input(host: &cpal::Host) -> (cpal::Device, cpal::SupportedStreamConfig) {
    let device = host.default_input_device().expect("default input");
    let supported = device.default_input_config().expect("default input config");
    (device, supported)
}

#[derive(Default)]
struct Progress {
    received: AtomicBool,
    failed: AtomicBool,
    signal: AtomicBool,
}

impl Progress {
    fn wait_for_data(&self, direction: &str) {
        let start = Instant::now();
        while !self.received.load(Relaxed) {
            assert!(
                !self.failed.load(Relaxed),
                "{direction} stream error before data"
            );
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "timeout: no nonempty {direction} callback"
            );
            sleep(Duration::from_millis(1));
        }
    }
}

fn build_capture_typed<T: SizedSample + PartialEq>(
    device: &cpal::Device,
    config: StreamConfig,
) -> Result<(Stream, Arc<Progress>), cpal::Error> {
    let progress = Arc::new(Progress::default());
    let input = progress.clone();
    let error = progress.clone();
    let stream = device.build_input_stream::<T, _, _>(
        config,
        move |data: &[T], _: &InputCallbackInfo| {
            if !data.is_empty() {
                if !input.signal.load(Relaxed) && data.iter().any(|&x| x != T::EQUILIBRIUM) {
                    input.signal.store(true, Relaxed);
                }
                input.received.store(true, Relaxed);
            }
        },
        move |_| error.failed.store(true, Relaxed),
        None,
    )?;
    Ok((stream, progress))
}

fn build_capture(
    device: &cpal::Device,
    config: StreamConfig,
    format: SampleFormat,
) -> Result<(Stream, Arc<Progress>), cpal::Error> {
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

fn input_cycle(
    device: &cpal::Device,
    supported: &cpal::SupportedStreamConfig,
    settle: bool,
) -> bool {
    let (stream, progress) = build_capture(device, supported.config(), supported.sample_format())
        .expect("build input stream");
    stream.play().expect("play input");
    // play only queues a command. Require data before initiating teardown.
    progress.wait_for_data("input");
    if settle {
        sleep(Duration::from_millis(20));
    }
    drop(stream);
    assert!(
        !progress.failed.load(Relaxed),
        "input stream reported an error"
    );
    progress.signal.load(Relaxed)
}

fn input_cycles(label: &str, settle: bool) {
    let host = cpal::host_from_id(cpal::HostId::Wasapi).expect("wasapi host");
    let mut silent = 0;
    measure_two_phase(label, || {
        let (device, supported) = default_input(&host);
        if !input_cycle(&device, &supported, settle) {
            silent += 1;
        }
    });
    eprintln!("{label}: {silent} silent streams including five warmups; all received data");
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
    input_cycles("raw input cycles", true);
}

/// Capture start-then-immediate-stop cycles (input direction).
#[test]
#[ignore]
fn cpal_raw_input_start_immediate_stop_cycles() {
    input_cycles("capture immediate-stop after first packet", false);
}

/// A rejected capture configuration that passes cpal's front-door validation
/// and reaches `IAudioClient::Initialize` inside the WASAPI worker: the
/// shared-mode capture stream refuses the unsupported channel count.
#[test]
#[ignore]
fn cpal_raw_rejected_capture_config_initializes_in_worker() {
    let host = cpal::host_from_id(cpal::HostId::Wasapi).expect("wasapi host");
    let (device, supported) = default_input(&host);
    let format = supported.sample_format();
    let initialize_failure = |error: &cpal::Error| {
        error.kind() == cpal::ErrorKind::UnsupportedConfig
            && error
                .message()
                .is_some_and(|m| m.contains("Failed to initialize audio client"))
    };
    let rejected = (1..=32)
        .filter(|&channels| channels != supported.channels())
        .find_map(|channels| {
            let mut config = supported.config();
            config.channels = channels;
            match build_capture(&device, config, format) {
                Err(error) if initialize_failure(&error) => Some(config),
                Err(error) => {
                    eprintln!("{channels} channels: not a worker Initialize rejection: {error}");
                    None
                }
                Ok(_) => None,
            }
        })
        .expect("no 1..=32 channel candidate produced UnsupportedConfig in worker Initialize");
    eprintln!("worker Initialize rejects {} channels", rejected.channels);
    measure_two_phase("rejected capture Initialize", || {
        let error = build_capture(&device, rejected, format)
            .err()
            .expect("unsupported capture channels must fail in worker Initialize");
        assert!(
            initialize_failure(&error),
            "expected worker Initialize failure, got {error}"
        );
    });
    // Recover on the same endpoint even if the system default changed.
    let signal = input_cycle(&device, &supported, true);
    eprintln!("post-rejection input recovered: nonzero samples={signal}");
}
