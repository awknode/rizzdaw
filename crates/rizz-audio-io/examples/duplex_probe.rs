//! Diagnostic probe: full-duplex loopback measurement in one process.
//! Plays a click train through a chosen output while capturing from a chosen
//! input, sharing frame counters so the round-trip latency is exact.
//! Validates fixed-delay versus clock skew: inter-click intervals in the
//! capture reveal drift; absolute positions reveal round-trip latency.
//!
//! Run: `cargo run -p rizz-audio-io --example duplex_probe -- <output-id-sub> <input-id-sub>`

#[cfg(not(windows))]
fn main() -> Result<(), &'static str> {
    Err("duplex_probe requires WASAPI on Windows")
}

#[cfg(windows)]
fn main() {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::Duration;

    let out_filter = std::env::args().nth(1).expect("output id substring");
    let in_filter = std::env::args().nth(2).expect("input id substring");
    let host = cpal::host_from_id(cpal::HostId::Wasapi).expect("wasapi host");
    let out_dev = host
        .output_devices()
        .expect("outputs")
        .find(|d| {
            d.id()
                .map(|i| i.to_string().contains(&out_filter))
                .unwrap_or(false)
        })
        .expect("output device");
    let in_dev = host
        .input_devices()
        .expect("inputs")
        .find(|d| {
            d.id()
                .map(|i| i.to_string().contains(&in_filter))
                .unwrap_or(false)
        })
        .expect("input device");
    let out_cfg = out_dev.default_output_config().expect("out cfg");
    let in_cfg = in_dev.default_input_config().expect("in cfg");
    println!("out: {:?}", out_cfg);
    println!("in:  {:?}", in_cfg);
    assert_eq!(out_cfg.sample_rate(), in_cfg.sample_rate(), "rate mismatch");
    let rate: u32 = out_cfg.sample_rate();
    let out_ch = out_cfg.channels() as usize;
    let in_ch = in_cfg.channels() as usize;

    // Click train: clicks at integer seconds 1..=6 in the output timeline.
    let played = Arc::new(AtomicU64::new(0)); // output frames written
    let captured = Arc::new(Mutex::new(Vec::<f32>::new()));
    let in_xruns = Arc::new(AtomicU64::new(0));
    let out_xruns = Arc::new(AtomicU64::new(0));

    // (first frame index of packet, capture instant in microseconds)
    let in_times = Arc::new(Mutex::new(Vec::<(u64, i64)>::new()));
    let it2 = in_times.clone();
    // output playback instant (micros) of output frame 48000 (click 1 start)
    let out_click_instant = Arc::new(AtomicU64::new(0));
    let oc2 = out_click_instant.clone();

    // Input stream first so no early output is missed.
    let (c2, ix2) = (captured.clone(), in_xruns.clone());
    let input = in_dev
        .build_input_stream(
            in_cfg.into(),
            move |data: &[f32], info: &cpal::InputCallbackInfo| {
                if let Ok(mut v) = c2.lock() {
                    let first = v.len() as u64;
                    for frame in data.chunks(in_ch) {
                        v.push(frame[0]);
                    }
                    let instant = info.timestamp().capture;
                    if let Ok(mut t) = it2.lock() {
                        t.push((first, (instant.as_nanos() / 1000) as i64));
                    }
                }
            },
            move |err| {
                ix2.fetch_add(1, Relaxed);
                eprintln!("input error: {err}");
            },
            None,
        )
        .expect("input stream");
    input.play().expect("input play");
    std::thread::sleep(Duration::from_millis(300));

    let (p2, ox2) = (played.clone(), out_xruns.clone());
    let output = out_dev
        .build_output_stream(
            out_cfg.into(),
            move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let start = p2.load(Relaxed);
                let frames_here = (out.len() / out_ch) as u64;
                if start <= 48000 && 48000 < start + frames_here {
                    // playback instant of the first frame of this callback,
                    // offset by frames within the callback to reach click 1
                    let base = (info.timestamp().playback.as_nanos() / 1000) as i64;
                    let delta_frames = 48000 - start;
                    let micros_per_frame = 1_000_000f64 / f64::from(rate);
                    oc2.store(
                        (base as f64 + delta_frames as f64 * micros_per_frame) as u64,
                        Relaxed,
                    );
                }
                for (i, frame) in out.chunks_mut(out_ch).enumerate() {
                    let pos = start + i as u64;
                    let t = pos as f64 / rate as f64;
                    let mut v = 0.0f32;
                    for click in 1..=6u32 {
                        let dt = t - f64::from(click);
                        if (0.0..0.002).contains(&dt) {
                            v = 0.9
                                * (2.0 * std::f64::consts::PI * 3000.0 * dt).sin() as f32
                                * (1.0 - dt / 0.002) as f32;
                        }
                    }
                    for ch in frame.iter_mut() {
                        *ch = v;
                    }
                }
                p2.fetch_add((out.len() / out_ch) as u64, Relaxed);
            },
            move |err| {
                ox2.fetch_add(1, Relaxed);
                eprintln!("output error: {err}");
            },
            None,
        )
        .expect("output stream");
    output.play().expect("output play");

    std::thread::sleep(Duration::from_secs(8));
    drop(output);
    drop(input);
    let cap = captured.lock().expect("cap").clone();
    println!(
        "captured {} frames ({:.2}s), in_xruns={} out_xruns={}",
        cap.len(),
        cap.len() as f64 / rate as f64 / in_ch as f64,
        in_xruns.load(Relaxed),
        out_xruns.load(Relaxed),
    );
    println!(
        "click1 output playback instant: {} us",
        out_click_instant.load(Relaxed)
    );
    if let Ok(times) = in_times.lock() {
        if let Some(first) = times.first() {
            println!(
                "first input packet at frame {} instant {} us ({} packets)",
                first.0,
                first.1,
                times.len()
            );
        }
        // write timing csv for analysis
        let csv: String = times
            .iter()
            .map(|(f, t)| {
                format!(
                    "{f},{t}
"
                )
            })
            .collect();
        std::fs::write(
            std::env::var("TIMES_OUT").unwrap_or_else(|_| "times.csv".into()),
            csv,
        )
        .ok();
    }
    // NOTE: captured vec is mono-collapsed already (first channel per frame).
    // Write capture for external analysis.
    if let Ok(path) = std::env::var("CAPTURE_OUT") {
        let mut buf = Vec::with_capacity(cap.len() * 4 + 128);
        let data_len = (cap.len() * 4) as u32;
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_len).to_le_bytes());
        buf.extend_from_slice(b"WAVEfmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&3u16.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&rate.to_le_bytes());
        buf.extend_from_slice(&(rate * 4).to_le_bytes());
        buf.extend_from_slice(&4u16.to_le_bytes());
        buf.extend_from_slice(&32u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_len.to_le_bytes());
        for v in &cap {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(&path, buf).expect("write wav");
        println!("capture written to {path}");
    }
}
