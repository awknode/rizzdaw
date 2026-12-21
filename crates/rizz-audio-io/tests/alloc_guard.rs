//! Proves the device callback path is allocation-free (R-RT-01).

mod common;

use std::sync::Arc;

use common::alloc_guard::{GuardAlloc, assert_no_alloc};
use rizz_audio_io::convert::{deinterleave, interleave_stereo};
use rizz_audio_io::{AudioRenderer, Bridge, RenderSlot};

#[global_allocator]
static ALLOC: GuardAlloc = GuardAlloc;

struct Sine {
    phase: f32,
}

impl AudioRenderer for Sine {
    fn prepare(&mut self, _: u32, _: usize) {}
    fn process(&mut self, out: &mut [&mut [f32]], frames: usize) {
        for i in 0..frames {
            let s = self.phase.sin() * 0.25;
            out[0][i] = s;
            out[1][i] = s;
            self.phase += 0.1;
        }
    }
}

#[test]
fn guard_detects_allocation() {
    // Observing only len() lets release builds remove the whole allocation.
    let r = std::panic::catch_unwind(|| {
        assert_no_alloc(|| std::hint::black_box(Vec::<u8>::with_capacity(16)).len())
    });
    assert!(r.is_err());
}

#[test]
fn conversion_functions_do_not_allocate() {
    let l = vec![0.5f32; 256];
    let r = vec![-0.5f32; 256];
    let mut f = vec![0.0f32; 512];
    let mut s = vec![0i16; 512];
    let mut w = vec![0i32; 256]; // mono
    let mut pl = vec![0.0f32; 256];
    let mut pr = vec![0.0f32; 256];
    assert_no_alloc(|| {
        interleave_stereo(&l, &r, &mut f, 2);
        interleave_stereo(&l, &r, &mut s, 2);
        interleave_stereo(&l, &r, &mut w, 1);
        deinterleave(&f, 2, &mut [&mut pl, &mut pr]);
        deinterleave(&s, 2, &mut [&mut pl, &mut pr]);
        deinterleave(&w, 1, &mut [&mut pl, &mut pr]);
    });
    assert_eq!(pl[0], 0.0);
    assert_eq!(s[0], 16_384);
}

#[test]
fn bridge_render_does_not_allocate() {
    let mut b = Bridge::new(Box::new(Sine { phase: 0.0 }));
    b.prepare(48_000, 256);
    let mut f = vec![0.0f32; 1024 * 2]; // larger than max_block: chunked
    let mut s = vec![0i16; 64 * 2];
    let mut w = vec![0i32; 512];
    let mut u = vec![0u16; 300];
    assert_no_alloc(|| {
        b.render_interleaved(&mut f, 2);
        b.render_interleaved(&mut s, 2);
        b.render_interleaved(&mut w, 1);
        b.render_interleaved(&mut u, 6);
        b.render_discard(1000);
    });
    assert!(f.iter().any(|&x| x != 0.0));
}

#[test]
fn slot_callback_path_does_not_allocate() {
    let slot = Arc::new(RenderSlot::new(Box::new(Sine { phase: 0.0 })));
    slot.with_exclusive(|b| b.prepare(44_100, 512));
    let mut out = vec![0.0f32; 512 * 2];
    assert_no_alloc(|| {
        for _ in 0..10 {
            slot.try_with(|b| b.render_interleaved(&mut out, 2));
        }
        // Busy slot path (silence) also allocation-free.
        slot.try_with(|_| slot.try_with(|b| b.render_interleaved(&mut out, 2)));
    });
}

#[test]
fn device_callbacks_do_not_allocate() {
    use rizz_audio_io::fake::{FakeBackend, FakeDevice};
    use rizz_audio_io::{AudioIo, AudioIoConfig, AudioSettings, StreamFault};
    use rizz_core::engine_api::EngineStatus;

    let fake = FakeBackend::new();
    fake.add_device(FakeDevice::new("a", "A"));
    fake.set_default(Some("a"));
    let status = Arc::new(EngineStatus::new());
    let mut io = AudioIo::new(
        Box::new(fake.clone()),
        Box::new(Sine { phase: 0.0 }),
        Arc::clone(&status),
        AudioIoConfig::default(),
    );
    io.open(AudioSettings::default()).unwrap();
    let cb = fake.callbacks().unwrap();
    let mut f = vec![0.0f32; 512 * 2];
    let mut s = vec![0i16; 512 * 2];
    let mut w = vec![0i32; 512 * 2];
    assert_no_alloc(|| {
        cb.render(&mut f, 2);
        cb.render(&mut s, 2);
        cb.render(&mut w, 2);
        cb.report(StreamFault::Xrun);
        cb.report(StreamFault::Invalidated);
    });
    assert_eq!(status.snapshot().xrun_count, 1);
    assert!(s.iter().any(|&x| x != 0));

    let timing = Arc::new(rizz_audio_io::CallbackTiming::default());
    assert!(io.try_measure(timing.clone()));
    let mut overflow = vec![0.0f32; 8193 * 2];
    assert_no_alloc(|| {
        cb.render(&mut f[..256], 2);
        cb.render(&mut s[..960], 2);
        cb.render(&mut overflow, 2);
        cb.report(StreamFault::Xrun);
    });
    assert_eq!(timing.summary().overflow, 1);
    assert_eq!(timing.summary().frames, 8801);
    assert_eq!(status.snapshot().xrun_count, 2);
}
