//! Diagnostic probe: plays a mono WAV file through a chosen output device
//! (substring of the cpal device id) or the default output. Used with
//! capture_probe for loopback alignment measurements.
//!
//! Run: `cargo run -p rizz-audio-io --example play_probe -- <wav> [device-id-substring]`

#[cfg(not(windows))]
fn main() -> Result<(), &'static str> {
    Err("play_probe requires WASAPI on Windows")
}

#[cfg(windows)]
fn read_wav_f32(path: &str) -> (Vec<f32>, u32) {
    let raw = std::fs::read(path).expect("read wav");
    let mut pos = 12usize;
    let mut rate = 0u32;
    let mut data = &[][..];
    while pos + 8 <= raw.len() {
        let cid = &raw[pos..pos + 4];
        let size = u32::from_le_bytes(raw[pos + 4..pos + 8].try_into().unwrap()) as usize;
        if cid == b"fmt " {
            rate = u32::from_le_bytes(raw[pos + 12..pos + 16].try_into().unwrap());
        }
        if cid == b"data" {
            data = &raw[pos + 8..pos + 8 + size];
            break;
        }
        pos += 8 + size + (size & 1);
    }
    assert!(!data.is_empty(), "no data chunk");
    let n = data.len() / 4;
    let vals: Vec<f32> = (0..n)
        .map(|i| f32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap()))
        .collect();
    (vals, rate)
}

#[cfg(windows)]
fn main() {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

    if std::env::args().nth(1).as_deref() == Some("list") {
        let host = cpal::host_from_id(cpal::HostId::Wasapi).expect("wasapi host");
        for d in host.output_devices().expect("output devices") {
            println!("{}", d.id().map(|i| i.to_string()).unwrap_or_default());
        }
        return;
    }
    let path = std::env::args().nth(1).expect("wav path");
    let filter = std::env::args().nth(2);
    let (samples, rate) = read_wav_f32(&path);
    println!("wav: {} frames at {rate} Hz", samples.len());

    let host = cpal::host_from_id(cpal::HostId::Wasapi).expect("wasapi host");
    let device = match filter {
        Some(f) => host
            .output_devices()
            .expect("output devices")
            .find(|d| d.id().map(|i| i.to_string().contains(&f)).unwrap_or(false))
            .expect("matching output device"),
        None => host.default_output_device().expect("default output"),
    };
    println!(
        "output: {}",
        device.id().map(|i| i.to_string()).unwrap_or_default()
    );
    let config = device.default_output_config().expect("output config");
    let channels = config.channels() as usize;
    println!("config: {:?}", config);

    let xruns = Arc::new(AtomicU64::new(0));
    let done = Arc::new(AtomicBool::new(false));
    let pos = Arc::new(AtomicU64::new(0));
    let (p2, d2, x2) = (pos.clone(), done.clone(), xruns.clone());
    let stream = device
        .build_output_stream(
            config.into(),
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                let start = p2.load(Relaxed) as usize;
                for (i, frame) in out.chunks_mut(channels).enumerate() {
                    let idx = start + i;
                    let v = if idx < samples.len() {
                        samples[idx]
                    } else {
                        0.0
                    };
                    for ch in frame.iter_mut() {
                        *ch = v;
                    }
                }
                let advanced = out.len() / channels;
                let newpos = p2.fetch_add(advanced as u64, Relaxed) as usize + advanced;
                if newpos >= samples.len() {
                    d2.store(true, Relaxed);
                }
            },
            move |err| {
                x2.fetch_add(1, Relaxed);
                eprintln!("stream error: {err}");
            },
            None,
        )
        .expect("build output stream");
    stream.play().expect("play");
    while !done.load(Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    drop(stream);
    println!("played. xruns={}", xruns.load(Relaxed));
}
