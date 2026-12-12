//! Diagnostic probe: captures from the default input device for N seconds
//! using vendored cpal directly and reports xrun (discontinuity) counts,
//! packet sizes, and peak level. Isolates raw cpal/WASAPI capture behavior
//! from the application recording pipeline.
//!
//! Run: `cargo run -p rizz-audio-io --example capture_probe -- [seconds]`

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

fn main() {
    let seconds: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let host = cpal::host_from_id(cpal::HostId::Wasapi).expect("wasapi host");
    let device = host.default_input_device().expect("default input device");
    let name = device.id().map(|id| id.to_string()).unwrap_or_else(|_| "?".into());
    let config = device.default_input_config().expect("input config");
    println!("device: {name} | config: {:?}", config);

    let packets = Arc::new(AtomicU64::new(0));
    let frames = Arc::new(AtomicU64::new(0));
    let xruns = Arc::new(AtomicU64::new(0));
    let errors = Arc::new(AtomicU64::new(0));
    let peak_bits = Arc::new(AtomicU64::new(0));

    let (p2, f2, x2, e2, pk2) = (
        packets.clone(),
        frames.clone(),
        xruns.clone(),
        errors.clone(),
        peak_bits.clone(),
    );
    let started = Instant::now();
    let err_log = move |err: cpal::Error| {
        e2.fetch_add(1, Relaxed);
        if matches!(err.kind(), cpal::ErrorKind::Xrun) {
            x2.fetch_add(1, Relaxed);
        }
        eprintln!("stream error at +{:?}: {err}", started.elapsed());
    };
    let stream_config: cpal::StreamConfig = config.clone().into();
    let stream = device
        .build_input_stream(
            stream_config,
            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                p2.fetch_add(1, Relaxed);
                f2.fetch_add(data.len() as u64, Relaxed);
                for &s in data {
                    let bits = s.abs().to_bits();
                    let cur = pk2.load(Relaxed);
                    if u64::from(bits) > cur {
                        pk2.store(u64::from(bits), Relaxed);
                    }
                }
            },
            err_log,
            None,
        )
        .expect("build input stream");
    stream.play().expect("play");
    println!("capturing {seconds}s ...");
    std::thread::sleep(Duration::from_secs(seconds));
    drop(stream);
    let peak = f32::from_bits(peak_bits.load(Relaxed) as u32);
    println!(
        "packets={} frames={} xruns={} errors={} peak={peak:.3}",
        packets.load(Relaxed),
        frames.load(Relaxed),
        xruns.load(Relaxed),
        errors.load(Relaxed),
    );
}
