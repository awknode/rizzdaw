//! Diagnostic probe: captures from the default input device for N seconds
//! using vendored cpal directly and reports xrun (discontinuity) counts,
//! packet sizes, and peak level. Isolates raw cpal/WASAPI capture behavior
//! from the application recording pipeline.
//!
//! Run: `cargo run -p rizz-audio-io --example capture_probe -- [seconds]`

#[cfg(not(windows))]
fn main() -> Result<(), &'static str> {
    Err("capture_probe requires WASAPI on Windows")
}

#[cfg(windows)]
fn main() {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::{Duration, Instant};

    if std::env::args().nth(1).as_deref() == Some("list") {
        let host = cpal::host_from_id(cpal::HostId::Wasapi).expect("wasapi host");
        for d in host.input_devices().expect("input devices") {
            let id = d.id().map(|i| i.to_string()).unwrap_or_else(|_| "?".into());
            let cfg = d
                .default_input_config()
                .map(|c| format!("{:?}", c))
                .unwrap_or_else(|_| "no config".into());
            println!(
                "{id}
  {cfg}"
            );
        }
        return;
    }
    let seconds: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let host = cpal::host_from_id(cpal::HostId::Wasapi).expect("wasapi host");
    let filter = std::env::args().nth(2);
    let device = match filter {
        Some(f) => host
            .input_devices()
            .expect("input devices")
            .find(|d| d.id().map(|i| i.to_string().contains(&f)).unwrap_or(false))
            .expect("matching input device"),
        None => host.default_input_device().expect("default input device"),
    };
    let name = device
        .id()
        .map(|id| id.to_string())
        .unwrap_or_else(|_| "?".into());
    let config = device.default_input_config().expect("input config");
    println!("device: {name} | config: {:?}", config);

    let packets = Arc::new(AtomicU64::new(0));
    let frames = Arc::new(AtomicU64::new(0));
    let xruns = Arc::new(AtomicU64::new(0));
    let errors = Arc::new(AtomicU64::new(0));
    let peak_bits = Arc::new(AtomicU64::new(0));

    let collected = std::sync::Arc::new(std::sync::Mutex::new(Vec::<f32>::new()));
    let c2 = collected.clone();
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
    let stream_config: cpal::StreamConfig = config.into();
    let stream = device
        .build_input_stream(
            stream_config,
            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                p2.fetch_add(1, Relaxed);
                f2.fetch_add(data.len() as u64, Relaxed);
                if let Ok(mut v) = c2.lock() {
                    // first channel only, plenty for alignment measurement
                    let ch = 2usize;
                    for frame in data.chunks(ch) {
                        v.push(frame[0]);
                    }
                }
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
    if let Ok(path) = std::env::var("CAPTURE_OUT") {
        let vals = collected.lock().expect("collect").clone();
        let mut out = Vec::with_capacity(vals.len() * 4 + 128);
        let data_len = (vals.len() * 4) as u32;
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&48000u32.to_le_bytes());
        out.extend_from_slice(&(48000u32 * 4).to_le_bytes());
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for v in vals {
            out.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(&path, out).expect("write capture wav");
        println!("capture written to {path}");
    }
}
