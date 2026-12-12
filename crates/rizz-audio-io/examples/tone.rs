//! Manual demonstration (T-14): plays a 1 kHz sine at -12 dBFS through the
//! default output device for 3 seconds and prints what happened.
//!
//! Run: `cargo run -p rizz-audio-io --example tone`

use std::f64::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rizz_audio_io::{AudioIo, AudioIoConfig, AudioRenderer, AudioSettings, CpalBackend, IoState};
use rizz_core::engine_api::EngineStatus;

const FREQ_HZ: f64 = 1_000.0;
const LEVEL_DBFS: f64 = -12.0;

struct Tone {
    phase: f64,
    step: f64,
    amp: f32,
    frames: Arc<AtomicU64>,
}

impl AudioRenderer for Tone {
    fn prepare(&mut self, sample_rate: u32, _max_block: usize) {
        self.step = TAU * FREQ_HZ / f64::from(sample_rate);
    }

    fn process(&mut self, out: &mut [&mut [f32]], frames: usize) {
        for i in 0..frames {
            #[allow(clippy::cast_possible_truncation)]
            let s = self.amp * self.phase.sin() as f32;
            out[0][i] = s;
            out[1][i] = s;
            self.phase = (self.phase + self.step) % TAU;
        }
        self.frames.fetch_add(frames as u64, Ordering::Relaxed);
    }
}

fn main() {
    let backend = match CpalBackend::new() {
        Ok(b) => b,
        Err(e) => {
            eprintln!("host unavailable: {e}");
            std::process::exit(1);
        }
    };
    println!("host: {}", backend.host_name());
    match rizz_audio_io::AudioBackend::output_devices(&backend) {
        Ok(devs) => {
            for d in devs {
                println!(
                    "device{}: {:?} id={} rates={:?} default_rate={} buffer_range={:?} channels={}",
                    if d.is_default { " (default)" } else { "" },
                    d.name,
                    d.id,
                    d.sample_rates,
                    d.default_rate,
                    d.buffer_range,
                    d.channels
                );
            }
        }
        Err(e) => println!("device enumeration failed: {e}"),
    }

    #[allow(clippy::cast_possible_truncation)]
    let amp = 10f64.powf(LEVEL_DBFS / 20.0) as f32;
    let frames = Arc::new(AtomicU64::new(0));
    let status = Arc::new(EngineStatus::new());
    let mut io = AudioIo::new(
        Box::new(backend),
        Box::new(Tone {
            phase: 0.0,
            step: 0.0,
            amp,
            frames: Arc::clone(&frames),
        }),
        Arc::clone(&status),
        AudioIoConfig::default(),
    );

    let settings = AudioSettings {
        buffer_size: Some(256),
        ..AudioSettings::default()
    };
    match io.open(settings) {
        Ok(fmt) => println!(
            "opened: rate={} Hz buffer={} frames channels={} format={:?} (requested buffer 256)",
            fmt.sample_rate, fmt.buffer_size, fmt.channels, fmt.sample_format
        ),
        Err(e) => println!("open failed: {e} (state: {:?})", io.state()),
    }
    if let IoState::Running { device_name, .. } = io.state() {
        println!(
            "playing 1 kHz at {LEVEL_DBFS} dBFS (amplitude {amp:.4}) on {device_name:?} for 3 s"
        );
    }

    let start_frames = frames.load(Ordering::Relaxed);
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(3) {
        io.poll();
        while let Some(ev) = io.try_event() {
            println!("event: {ev:?}");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let elapsed = t0.elapsed().as_secs_f64();
    let rendered = frames.load(Ordering::Relaxed) - start_frames;
    let snap = status.snapshot();
    println!(
        "rendered {rendered} frames in {elapsed:.3} s ({:.0} frames/s); status rate={} block={} xruns={} fault_reset={}",
        rendered as f64 / elapsed,
        snap.sample_rate,
        snap.block_size,
        snap.xrun_count,
        snap.fault_reset
    );
    println!("final state: {:?}", io.state());
    io.close();
}
