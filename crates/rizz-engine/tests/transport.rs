//! R-ENG-04 (transport), R-ENG-06 (block-size independence, determinism),
//! NullAudioIo and the command sink.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rizz_core::engine_api::{EngineCommandSink, SinkError, TransportCmd};
use rizz_core::{BuiltinKind, Db, FadeShape, ParamValues, Ticks};
use rizz_engine::{
    Engine, EngineConfig, MIX_PAN_SLOT, MIX_VOLUME_SLOT, NullAudioIo, OfflineRenderer,
};

/// A ramp whose value identifies the media frame: `k / 2^17` (exact).
fn ramp(len: usize) -> Vec<f32> {
    (0..len).map(|k| k as f32 / 131_072.0).collect()
}

/// R-ENG-04 example: loop [bar 1, bar 2) = samples [0, 96,000); with block
/// size 1000 the block starting at 95,500 renders 500 frames from 95,500 and
/// 500 frames from 0.
#[test]
fn loop_splits_block_sample_accurately() {
    let mut p = Proj::new();
    let m = p.mono(ramp(200_000));
    p.add_track(hard_left(track(vec![clip(m, 0, 2 * BAR)])));
    p.set_loop(0, BAR);
    let plan = p.compile(1000);
    assert_eq!(plan.loop_samples(), (Some((0, 96_000)), true));
    let mut r = OfflineRenderer::new(Arc::new(plan), 1000).unwrap();
    let (mut l, mut rr) = (vec![0.0; 96_000], vec![0.0; 96_000]);
    assert_no_alloc(|| r.render_into(&mut l[..95_500], &mut rr[..95_500]));
    assert_eq!(r.handle_mut().status().snapshot().position_samples, 95_500);
    let (mut bl, mut br) = (vec![0.0; 1000], vec![0.0; 1000]);
    assert_no_alloc(|| r.render_into(&mut bl, &mut br));
    for i in 0..500 {
        assert_eq!(bl[i], (95_500 + i) as f32 / 131_072.0, "frame {i}");
        assert_eq!(bl[500 + i], i as f32 / 131_072.0, "frame {}", 500 + i);
    }
    assert_eq!(r.handle_mut().status().snapshot().position_samples, 500);
}

/// R-ENG-04 example: a looping impulse at sample 0 over 3 loops → impulses at
/// 0, 96,000 and 192,000.
#[test]
fn looping_impulse_three_times() {
    for block in [512, 1000, 4096] {
        let mut p = Proj::new();
        let m = p.mono(impulse(200_000));
        p.add_track(hard_left(track(vec![clip(m, 0, 2 * BAR)])));
        p.set_loop(0, BAR);
        let (l, _) = render(p.compile(1024), block, 3 * 96_000);
        assert_eq!(nonzero(&l), vec![0, 96_000, 192_000], "block {block}");
    }
}

fn dc_engine(max_block: usize) -> (Engine, rizz_engine::EngineHandle, rizz_core::TrackId) {
    let mut p = Proj::new();
    let m = p.mono(dc(0.5, 500_000));
    let id = p.add_track(hard_left(track(vec![clip(m, 0, 4 * BAR)])));
    let parts = Engine::create(cfg(max_block)).unwrap();
    let mut h = parts.handle;
    h.submit_plan(Arc::new(p.compile(max_block))).unwrap();
    (parts.engine, h, id)
}

fn block(e: &mut Engine, n: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    {
        let mut out: [&mut [f32]; 2] = [&mut l, &mut r];
        assert_no_alloc(|| e.process_block(&mut out, n));
    }
    (l, r)
}

/// Play fades in over 5 ms (240 samples at 48 kHz); Stop fades out over
/// 5 ms, then halts and returns to where playback started.
#[test]
fn play_stop_fades_and_return_position() {
    let (mut e, mut h, _) = dc_engine(512);
    let (l, _) = block(&mut e, 512);
    assert!(nonzero(&l).is_empty(), "stopped: silent");
    h.transport(TransportCmd::Seek(Ticks(BEAT))).unwrap();
    block(&mut e, 512);
    assert_eq!(e.position_samples(), 24_000, "seek while stopped");
    h.transport(TransportCmd::Play).unwrap();
    let (l, _) = block(&mut e, 512);
    for (i, v) in l.iter().enumerate().take(240) {
        assert!(
            approx(*v, 0.5 * (i + 1) as f32 / 240.0, 1e-6),
            "fade-in {i}: {v}"
        );
    }
    assert_eq!(l[240], 0.5);
    assert_eq!(h.status().snapshot().position_samples, 24_512);
    assert!(h.status().snapshot().playing);
    block(&mut e, 512);
    h.transport(TransportCmd::Stop).unwrap();
    let (l, _) = block(&mut e, 512);
    for (i, v) in l.iter().enumerate().take(240) {
        assert!(
            approx(*v, 0.5 * (239 - i) as f32 / 240.0, 1e-6),
            "fade-out {i}: {v}"
        );
    }
    assert!(l[239..].iter().all(|v| *v == 0.0));
    assert!(!e.is_playing());
    assert_eq!(
        e.position_samples(),
        24_000,
        "Stop returns to the play start"
    );
    let snap = h.status().snapshot();
    assert!(!snap.playing);
    assert_eq!(snap.position_samples, 24_000);
}

/// Seek while playing jumps at the next block boundary.
#[test]
fn seek_while_playing_jumps_at_block_boundary() {
    let (mut e, mut h, _) = dc_engine(512);
    e.start_without_fade();
    block(&mut e, 512);
    assert_eq!(e.position_samples(), 512);
    h.transport(TransportCmd::Seek(Ticks(2 * BEAT))).unwrap();
    assert_eq!(e.position_samples(), 512, "not before the next block");
    block(&mut e, 100);
    assert_eq!(e.position_samples(), 48_100);
}

/// SetLoop via the transport command overrides the plan's loop.
#[test]
fn set_loop_command() {
    let mut p = Proj::new();
    let m = p.mono(impulse(200_000));
    p.add_track(hard_left(track(vec![clip(m, 0, 2 * BAR)])));
    let mut r = OfflineRenderer::new(Arc::new(p.compile(512)), 512).unwrap();
    r.handle_mut()
        .transport(TransportCmd::SetLoop(Some((Ticks(0), Ticks(BEAT))), true))
        .unwrap();
    let (l, _) = r.render(72_000);
    assert_eq!(nonzero(&l), vec![0, 24_000, 48_000]);
}

/// Fixture with fades, clip gain, gain smoothing (device and track volume),
/// a stateful device, a latency device (PDC), a plugin, and a loop whose end
/// is not a multiple of any block size.
fn fixture() -> (Proj, rizz_core::TrackId) {
    let mut p = Proj::new();
    let noise: Vec<f32> = (0..400_000u32)
        .map(|i| {
            let x = i.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            ((x >> 9) as f32 / (1u32 << 23) as f32) * 0.5 - 0.25
        })
        .collect();
    let sine: Vec<f32> = (0..400_000)
        .map(|i| (i as f32 * 0.031).sin() * 0.3)
        .collect();
    let mn = p.mono(noise);
    let ms = p.add_media(vec![sine.clone(), sine.iter().map(|v| -v).collect()]);
    let a = track(vec![
        clip(mn, 0, BAR)
            .with_fades(Ticks(BEAT), Ticks(BEAT / 3), FadeShape::EqualPower)
            .unwrap()
            .with_gain_db(Db::new(-3.0).unwrap())
            .unwrap(),
        clip(mn, BAR / 2 + 7, BAR)
            .with_fades(Ticks(101), Ticks(BEAT), FadeShape::Linear)
            .unwrap(),
    ])
    .with_devices(vec![
        Arc::new(
            builtin(BuiltinKind::GainPan).with_params(ParamValues::new().with("gain_db", -9.0)),
        ),
        Arc::new(builtin(BuiltinKind::Filter)),
    ])
    .with_pan(-0.3)
    .unwrap();
    let b = track(vec![
        clip(ms, 13, 2 * BAR)
            .with_fades(Ticks(77), Ticks(BEAT), FadeShape::Linear)
            .unwrap(),
    ])
    .with_devices(vec![
        Arc::new(builtin(BuiltinKind::Compressor)), // latency 64
        Arc::new(plugin_slot("test.latency7")),
    ]);
    let ta = p.add_track(a);
    p.add_track(b);
    p.set_loop(BEAT / 2, BAR + 7);
    (p, ta)
}

fn render_fixture(block: usize, max_block: usize) -> (Vec<f32>, Vec<f32>) {
    let (p, ta) = fixture();
    let plan = p.compile(max_block);
    // Track-volume and pan steps before the first block: ramps start at
    // sample 0 for any block size.
    plan.track_mix_params(ta)
        .unwrap()
        .set(MIX_VOLUME_SLOT, -4.0);
    plan.track_mix_params(ta).unwrap().set(MIX_PAN_SLOT, 0.4);
    render(plan, block, 250_000)
}

/// R-ENG-06: block sizes 64, 512, 4096 (and an odd size with internal
/// chunking) match within 1e-6.
#[test]
fn block_size_independence() {
    let (rl, rr) = render_fixture(64, 4096);
    assert!(rl.iter().any(|v| v.abs() > 0.01));
    for (block, max) in [(512, 4096), (4096, 4096), (1000, 256)] {
        let (l, r) = render_fixture(block, max);
        let d = rl
            .iter()
            .zip(&l)
            .chain(rr.iter().zip(&r))
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(d <= 1e-6, "block {block}/{max}: max diff {d}");
    }
}

/// R-ENG-06: two renders with the same settings are bit-identical.
#[test]
fn determinism() {
    let (a, b) = (render_fixture(512, 512), render_fixture(512, 512));
    assert!(
        a.0.iter()
            .zip(&b.0)
            .all(|(x, y)| x.to_bits() == y.to_bits())
    );
    assert!(
        a.1.iter()
            .zip(&b.1)
            .all(|(x, y)| x.to_bits() == y.to_bits())
    );
}

/// `NullAudioIo` drives the same `process_block` from a timer thread.
#[test]
fn null_audio_io_runs_engine() {
    let (engine, mut h, _) = dc_engine(256);
    h.transport(TransportCmd::Play).unwrap();
    let io = NullAudioIo::start(engine, 256).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    assert!(io.blocks_processed() > 3);
    let snap = h.status().snapshot();
    assert!(snap.playing && snap.position_samples > 0);
    let engine = io.stop().unwrap();
    assert!(engine.position_samples() > 0);
    assert!(h.pop_meter().is_some());
}

#[test]
fn command_sink_errors() {
    let mut c = EngineConfig::new(SR, 64);
    c.plan_queue_capacity = 1;
    let parts = Engine::create(c).unwrap();
    let mut h = parts.handle;
    let p = Proj::new();
    h.submit_plan(Arc::new(p.compile(64))).unwrap();
    assert_eq!(
        h.submit_plan(Arc::new(p.compile(64))),
        Err(SinkError::QueueFull)
    );
    drop(parts.engine);
    assert_eq!(
        h.transport(TransportCmd::Play),
        Err(SinkError::Disconnected)
    );
}

#[test]
fn engine_is_send() {
    fn is_send<T: Send>() {}
    fn is_send_sync<T: Send + Sync>() {}
    is_send::<Engine>();
    is_send_sync::<rizz_engine::RenderPlan>();
}
