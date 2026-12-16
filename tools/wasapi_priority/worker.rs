//! Compiled only in a disposable export with the two startup call sites wrapped.
#![cfg(windows)]

use cpal::priority_probe::{self, DENIED, FALLBACK, NORMAL};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::thread::sleep;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Observed {
    callbacks: AtomicUsize,
    denied: AtomicUsize,
    unexpected: AtomicUsize,
}

fn cycle(device: &cpal::Device, input: bool, mode: usize) -> (usize, i32) {
    let seen = Arc::new(Observed::default());
    let data = seen.clone();
    let errors = seen.clone();
    let on_error = move |error: cpal::Error| {
        let message = error.message().unwrap_or_default();
        if error.kind() == cpal::ErrorKind::RealtimeDenied
            && message.contains("MMCSS: injected MMCSS denial")
            && message.contains("SetThreadPriority: injected fallback denial")
        {
            errors.denied.fetch_add(1, Relaxed);
        } else {
            errors.unexpected.fetch_add(1, Relaxed);
        }
    };
    let before = priority_probe::attempts();
    let stream = if input {
        let config = device.default_input_config().expect("input format");
        device.build_input_stream_raw(
            config.config(),
            config.sample_format(),
            move |packet, _| {
                if !packet.bytes().is_empty() {
                    data.callbacks.fetch_add(1, Relaxed);
                }
            },
            on_error,
            None,
        )
    } else {
        let config = device.default_output_config().expect("output format");
        let silence = match config.sample_format() {
            cpal::SampleFormat::U8 => 128,
            cpal::SampleFormat::I16
            | cpal::SampleFormat::I24
            | cpal::SampleFormat::I32
            | cpal::SampleFormat::I64
            | cpal::SampleFormat::F32
            | cpal::SampleFormat::F64 => 0,
            other => panic!("unsupported WASAPI output format {other}"),
        };
        device.build_output_stream_raw(
            config.config(),
            config.sample_format(),
            move |packet, _| {
                packet.bytes_mut().fill(silence);
                if !packet.bytes().is_empty() {
                    data.callbacks.fetch_add(1, Relaxed);
                }
            },
            on_error,
            None,
        )
    }
    .expect("open WASAPI stream");
    stream.play().expect("play");
    let start = Instant::now();
    while seen.callbacks.load(Relaxed) < 8 {
        assert_eq!(seen.unexpected.load(Relaxed), 0, "unexpected stream fault");
        assert!(start.elapsed() < Duration::from_secs(5), "delivery timeout");
        sleep(Duration::from_millis(2));
    }
    stream.pause().expect("pause");
    drop(stream);
    assert_eq!(seen.unexpected.load(Relaxed), 0, "unexpected stream fault");
    assert_eq!(seen.denied.load(Relaxed), usize::from(mode == DENIED));
    assert_eq!(
        priority_probe::attempts(),
        (before.0 + 1, before.1 + usize::from(mode != NORMAL))
    );
    let priority = priority_probe::take_priority();
    assert_ne!(
        priority,
        i32::MAX,
        "missing worker priority or query failed"
    );
    if mode == FALLBACK {
        assert_eq!(priority, 15, "THREAD_PRIORITY_TIME_CRITICAL");
    }
    (seen.callbacks.load(Relaxed), priority)
}

#[test]
#[ignore = "requires a safe default WASAPI input and physical output"]
fn priority_worker() {
    let direction = std::env::var("RIZZ_PROBE_DIRECTION").unwrap();
    let host = cpal::host_from_id(cpal::HostId::Wasapi).unwrap();
    let input = match direction.as_str() {
        "input" => true,
        "output" => false,
        _ => panic!("unknown direction"),
    };
    let device = if input {
        host.default_input_device()
    } else {
        host.default_output_device()
    }
    .expect("default WASAPI endpoint unavailable");
    let mode = std::env::var("RIZZ_PROBE_MODE").unwrap();
    let case = match mode.as_str() {
        "normal" => NORMAL,
        "fallback" => FALLBACK,
        "denied" => DENIED,
        _ => panic!("unknown case"),
    };
    priority_probe::select(case);
    for _ in 0..5 {
        cycle(&device, input, case);
    }
    let mut callbacks = 0;
    let mut priorities = std::collections::BTreeMap::new();
    let mut handles = [0u32; 2];
    for n in 1..=150 {
        let (packets, priority) = cycle(&device, input, case);
        callbacks += packets;
        *priorities.entry(priority).or_insert(0) += 1;
        if n == 50 || n == 150 {
            sleep(Duration::from_millis(300));
            let count = rizz_audio_io::windows_process::handle_count().unwrap();
            eprintln!("{direction}/{mode} cycle={n} handles={count} callbacks={callbacks}");
            handles[usize::from(n == 150)] = count;
        }
    }
    assert!(handles[0].abs_diff(handles[1]) <= 2, "slope {handles:?}");
    let (promotions, fallbacks) = priority_probe::attempts();
    eprintln!("worker priorities (150 measured cycles): {priorities:?}");
    eprintln!("verified {direction}/{mode} mmcss_attempts={promotions} fallbacks={fallbacks}");
}
