//! Diagnostic only: wall time for the same callback path, excluding setup.
use rizz_audio_io::fake::{FakeBackend, FakeDevice};
use rizz_audio_io::{AudioIo, AudioIoConfig, AudioRenderer, AudioSettings, CallbackTiming};
use rizz_core::engine_api::EngineStatus;
use std::{hint::black_box, sync::Arc, time::Instant};

struct ToneFree;
impl AudioRenderer for ToneFree {
    fn prepare(&mut self, _: u32, _: usize) {}
    fn process(&mut self, out: &mut [&mut [f32]], _: usize) {
        out[0].fill(0.25);
        out[1].fill(-0.25);
    }
}

#[test]
#[ignore = "release measurement, no timing assertion"]
fn probe_overhead() {
    const N: usize = 100_000;
    let sample = |enabled| {
        let fake = FakeBackend::new();
        fake.add_device(FakeDevice::new("a", "A"));
        fake.set_default(Some("a"));
        let mut io = AudioIo::new(
            Box::new(fake.clone()),
            Box::new(ToneFree),
            Arc::new(EngineStatus::new()),
            AudioIoConfig::default(),
        );
        io.open(AudioSettings {
            buffer_size: Some(256),
            ..Default::default()
        })
        .unwrap();
        let cb = fake.callbacks().unwrap();
        let mut buf = [0.0_f32; 512];
        let timing = Arc::new(CallbackTiming::default());
        if enabled {
            assert!(io.try_measure(timing.clone()));
        }
        let mut run = |count| {
            for _ in 0..count {
                cb.render(black_box(&mut buf), 2);
                black_box(&buf);
            }
        };
        run(10_000);
        let start = Instant::now();
        run(N);
        let ns = start.elapsed().as_nanos() as f64 / N as f64;
        assert_eq!(
            timing.frames.load(std::sync::atomic::Ordering::Relaxed),
            if enabled { 28_160_000 } else { 0 }
        );
        ns
    };
    for i in 0..7 {
        let (off, on) = if i % 2 == 0 {
            (sample(false), sample(true))
        } else {
            let on = sample(true);
            (sample(false), on)
        };
        println!("ns/callback off={off:.2} on={on:.2} delta={:.2}", on - off);
    }
}
