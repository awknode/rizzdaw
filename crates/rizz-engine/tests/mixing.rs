//! R-ENG-03 (track flow, pan, mute/solo), R-DSP-05 (smoothing), R-ENG-05 +
//! R-DSP-04 (latency compensation), R-DSP-06 (meters), scope tap.

mod common;

use std::sync::Arc;

use common::*;
use rizz_core::engine_api::{EngineCommandSink, MeterTarget};
use rizz_core::{BuiltinKind, Db, MasterBus, ParamValues};
use rizz_engine::{
    DspProcessorFactory, MIX_VOLUME_SLOT, NoPlugins, OfflineRenderer, compile, pan_gains, recompile,
};

fn dc_track(p: &mut Proj, v: f32) -> rizz_core::Track {
    let m = p.mono(dc(v, 200_000));
    track(vec![clip(m, 0, 4 * BEAT)])
}

/// R-ENG-03 pan examples: 0 → (0.7071, 0.7071), -1 → (1, 0), +1 → (0, 1).
#[test]
fn pan_law_examples_through_render() {
    for (pan, gl, gr) in [(0.0, CENTRE, CENTRE), (-1.0, 1.0, 0.0), (1.0, 0.0, 1.0)] {
        let mut p = Proj::new();
        let t = dc_track(&mut p, 1.0).with_pan(pan).unwrap();
        p.add_track(t);
        let (l, r) = render(p.compile(512), 512, 1000);
        assert!(
            approx(l[500], gl, 1e-4) && approx(r[500], gr, 1e-4),
            "pan {pan}: {} {}",
            l[500],
            r[500]
        );
    }
    let (l, r) = pan_gains(0.0);
    // SPEC value 0.7071 (written as a computed constant for clippy).
    let spec_centre = 7071.0 / 10_000.0;
    assert!(approx(l, spec_centre, 1e-4) && approx(r, spec_centre, 1e-4));
}

/// Stereo input: pan is a balance control (L·gL, R·gR).
#[test]
fn stereo_pan_is_balance() {
    let mut p = Proj::new();
    let m = p.add_media(vec![dc(0.5, 10_000), dc(0.25, 10_000)]);
    p.add_track(track(vec![clip(m, 0, BEAT / 4)]).with_pan(0.5).unwrap());
    let (l, r) = render(p.compile(512), 512, 1000);
    let (gl, gr) = pan_gains(0.5);
    assert!(approx(l[100], 0.5 * gl, 1e-6) && approx(r[100], 0.25 * gr, 1e-6));
}

#[test]
fn track_and_master_volume() {
    let mut p = Proj::new();
    let t = hard_left(dc_track(&mut p, 0.5))
        .with_volume_db(Db::new(-6.0).unwrap())
        .unwrap();
    p.add_track(t);
    p.doc = p.doc.clone().with_master(Arc::new(
        MasterBus::new()
            .with_volume_db(Db::new(-6.0).unwrap())
            .unwrap(),
    ));
    let (l, _) = render(p.compile(512), 512, 1000);
    let g = 10f32.powf(-6.0 / 20.0);
    assert!(approx(l[100], 0.5 * g * g, 1e-6));
}

/// Mute silences; solo silences non-soloed; mute beats solo.
#[test]
fn mute_and_solo_rules() {
    // A (solo) and B → only A audible.
    let mut p = Proj::new();
    let a = hard_left(dc_track(&mut p, 0.25)).with_solo(true);
    let b = hard_left(dc_track(&mut p, 0.5));
    p.add_track(a);
    p.add_track(b);
    let (l, _) = render(p.compile(512), 512, 1000);
    assert!(approx(l[100], 0.25, 1e-7), "{}", l[100]);

    // A (solo and mute) and B → silence.
    let mut p = Proj::new();
    let a = hard_left(dc_track(&mut p, 0.25))
        .with_solo(true)
        .with_mute(true);
    let b = hard_left(dc_track(&mut p, 0.5));
    p.add_track(a);
    p.add_track(b);
    let (l, r) = render(p.compile(512), 512, 1000);
    assert!(nonzero(&l).is_empty() && nonzero(&r).is_empty());

    // Mute alone.
    let mut p = Proj::new();
    let a = hard_left(dc_track(&mut p, 0.25)).with_mute(true);
    let b = hard_left(dc_track(&mut p, 0.5));
    p.add_track(a);
    p.add_track(b);
    let (l, _) = render(p.compile(512), 512, 1000);
    assert!(approx(l[100], 0.5, 1e-7));
}

/// Device chain runs in order and skips disabled devices.
#[test]
fn device_chain_order_and_bypass() {
    let mut p = Proj::new();
    let d1 = builtin(BuiltinKind::GainPan);
    let d2 = builtin(BuiltinKind::GainPan);
    let d3 = builtin(BuiltinKind::GainPan).with_enabled(false);
    let f = TestFactory::default()
        .with(d1.id(), || Box::new(AffineProc { mul: 0.5, add: 0.0 }))
        .with(d2.id(), || Box::new(AffineProc { mul: 1.0, add: 0.1 }))
        .with(d3.id(), || Box::new(AffineProc { mul: 0.0, add: 0.0 }));
    let t = hard_left(dc_track(&mut p, 0.5)).with_devices(vec![
        Arc::new(d1),
        Arc::new(d2),
        Arc::new(d3),
    ]);
    p.add_track(t);
    let (l, _) = render(p.compile_with(&f, 512), 512, 1000);
    // (0.5 × 0.5) + 0.1 = 0.35; (0.5 + 0.1) × 0.5 would be 0.3.
    assert!(approx(l[100], 0.35, 1e-6), "{}", l[100]);
}

/// Master device chain applies after the sum.
#[test]
fn master_devices_after_sum() {
    let mut p = Proj::new();
    let d = builtin(BuiltinKind::GainPan);
    let f = TestFactory::default().with(d.id(), || Box::new(AffineProc { mul: 2.0, add: 0.0 }));
    let a = hard_left(dc_track(&mut p, 0.125));
    let b = hard_left(dc_track(&mut p, 0.25));
    p.add_track(a);
    p.add_track(b);
    p.doc = p
        .doc
        .clone()
        .with_master(Arc::new(MasterBus::new().with_devices(vec![Arc::new(d)])));
    let (l, _) = render(p.compile_with(&f, 512), 512, 1000);
    assert!(approx(l[100], 0.75, 1e-6));
}

/// R-DSP-05: DC 1.0 and a volume step 0 → 1 dB: max per-sample delta ≤
/// (Δlinear / (0.020·sr)) × 1.05, and the ramp completes in 20 ms.
#[test]
fn volume_step_is_smoothed() {
    let mut p = Proj::new();
    let t = hard_left(dc_track(&mut p, 1.0));
    let id = p.add_track(t);
    // Master at -6 dB keeps +1 dB of DC 1.0 below the final hard clip.
    p.doc = p.doc.clone().with_master(Arc::new(
        MasterBus::new()
            .with_volume_db(Db::new(-6.0).unwrap())
            .unwrap(),
    ));
    let mg = 10f32.powf(-6.0 / 20.0);
    let plan = Arc::new(p.compile(256));
    let mix = Arc::clone(plan.track_mix_params(id).unwrap());
    let mut r = OfflineRenderer::new(plan, 256).unwrap();
    let (mut l1, mut r1) = (vec![0.0; 4096], vec![0.0; 4096]);
    assert_no_alloc(|| r.render_into(&mut l1, &mut r1));
    mix.set(MIX_VOLUME_SLOT, 1.0);
    let (mut l2, mut r2) = (vec![0.0; 4096], vec![0.0; 4096]);
    assert_no_alloc(|| r.render_into(&mut l2, &mut r2));
    let all: Vec<f32> = l1.iter().chain(&l2).copied().collect();
    let dlin = 10f32.powf(1.0 / 20.0) - 1.0;
    let bound = mg * dlin / (0.020 * SR as f32) * 1.05;
    let max_delta = all
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    let at = all
        .windows(2)
        .position(|w| (w[1] - w[0]).abs() == max_delta);
    assert!(
        max_delta <= bound,
        "{max_delta} > {bound} at {at:?}: {:?}",
        at.map(|i| &all[i.saturating_sub(2)..i + 3])
    );
    assert!(
        approx(l2[960], mg * 10f32.powf(1.0 / 20.0), 1e-5),
        "{}",
        l2[960]
    );
    assert!(approx(l1[100], mg, 1e-6));
    assert!(l2[100] < l2[960]);
}

/// R-ENG-05: track A has a 0-latency device, track B a test plugin with 64
/// samples of latency; both play an impulse at 0 → both impulses coincide at
/// sample 64 in the master output.
#[test]
fn pdc_aligns_latency_64_plugin() {
    let mut p = Proj::new();
    let m = p.mono(impulse(96_000));
    let a = hard_left(track(vec![clip(m, 0, BEAT)]))
        .with_devices(vec![Arc::new(builtin(BuiltinKind::GainPan))])
        .with_volume_db(Db::new(-12.0).unwrap())
        .unwrap();
    let b = hard_left(track(vec![clip(m, 0, BEAT)]))
        .with_devices(vec![Arc::new(plugin_slot("test.latency64"))])
        .with_volume_db(Db::new(-12.0).unwrap())
        .unwrap();
    let (ia, ib) = (p.add_track(a), p.add_track(b));
    let plan = p.compile(512);
    assert_eq!(plan.track_latency(ib), Some(64));
    assert_eq!(plan.track_compensation(ia), Some(64));
    assert_eq!(plan.track_compensation(ib), Some(0));
    let (l, _) = render(plan, 512, 2000);
    assert_eq!(nonzero(&l), vec![64]);
    let g = 10f32.powf(-12.0 / 20.0);
    assert!(approx(l[64], 2.0 * g, 1e-6));
}

/// Same with a built-in latency-64 test device; master latency is reported,
/// not compensated.
#[test]
fn pdc_with_builtin_latency_device_and_master_latency() {
    let mut p = Proj::new();
    let m = p.mono(impulse(96_000));
    let a = hard_left(track(vec![clip(m, 0, BEAT)]))
        .with_volume_db(Db::new(-12.0).unwrap())
        .unwrap();
    let b = hard_left(track(vec![clip(m, 0, BEAT)]))
        .with_devices(vec![Arc::new(builtin(BuiltinKind::Compressor))]) // LatencyProc(64)
        .with_volume_db(Db::new(-12.0).unwrap())
        .unwrap();
    p.add_track(a);
    p.add_track(b);
    let md = builtin(BuiltinKind::GainPan);
    let f = TestFactory::default().with(md.id(), || Box::new(LatencyProc::new(10)));
    p.doc = p
        .doc
        .clone()
        .with_master(Arc::new(MasterBus::new().with_devices(vec![Arc::new(md)])));
    let plan = p.compile_with(&f, 512);
    assert_eq!(plan.master_latency(), 10);
    let (l, _) = render(plan, 512, 2000);
    assert_eq!(nonzero(&l), vec![74]);
}

/// R-DSP-04: a bypassed device with latency L still delays by L.
#[test]
fn bypassed_device_keeps_latency() {
    for enabled in [true, false] {
        let mut p = Proj::new();
        let m = p.mono(impulse(96_000));
        let d = builtin(BuiltinKind::GainPan).with_enabled(enabled);
        let f = TestFactory::default().with(d.id(), || Box::new(LatencyProc::new(32)));
        let t = hard_left(track(vec![clip(m, 0, BEAT)])).with_devices(vec![Arc::new(d)]);
        p.add_track(t);
        let (l, _) = render(p.compile_with(&f, 512), 512, 1000);
        assert_eq!(nonzero(&l), vec![32], "enabled={enabled}");
    }
}

/// T-32 RT3: the original processor was constructed with the slot disabled.
/// Re-enabling a carried instance must produce the real Gain/Pan centre gain.
#[test]
fn disabled_at_load_builtin_can_be_enabled_by_recompile() {
    let mut p = Proj::new();
    let t = hard_left(dc_track(&mut p, 1.));
    let d = builtin(BuiltinKind::GainPan);
    let track_with = |enabled| {
        t.clone()
            .with_devices(vec![Arc::new(d.clone().with_enabled(enabled))])
    };
    p.add_track(track_with(false));
    let mut plan =
        Arc::new(compile(&p.doc, &p.media, &DspProcessorFactory, &NoPlugins, cfg(7)).unwrap());
    let mut r = OfflineRenderer::new(plan.clone(), 11).unwrap();
    let mut l = [0.; 11];
    assert_no_alloc(|| r.render_into(&mut l, &mut [0.; 11]));
    assert_eq!(l, [1.; 11]);
    for enabled in [true, false, true] {
        p.replace_track(track_with(enabled));
        plan = Arc::new(
            recompile(
                &p.doc,
                &p.media,
                &DspProcessorFactory,
                &NoPlugins,
                cfg(7),
                &plan,
            )
            .unwrap(),
        );
        r.handle_mut().submit_plan(plan.clone()).unwrap();
        assert_no_alloc(|| r.render_into(&mut l, &mut [0.; 11]));
        let gain = if enabled { CENTRE } else { 1. };
        assert!(l.iter().all(|&x| approx(x, gain, 1e-6)));
        assert!(!r.engine_mut().is_faulted());
    }
}

/// Number each input frame so a cold dry delay or replay of wet history
/// cannot pass. Toggle during warmup and recompile while it is in progress.
#[test]
fn live_bypass_keeps_every_frame_across_short_and_long_toggles() {
    for d in [
        builtin(BuiltinKind::Compressor),
        plugin_slot("test.latency64"),
    ] {
        let mut p = Proj::new();
        let numbered: Vec<_> = (1..=512).map(|n| n as f32 / 512.).collect();
        let m = p.mono(numbered.clone());
        let t = hard_left(track(vec![clip(m, 0, BEAT)]));
        let track_with = |enabled| {
            t.clone()
                .with_devices(vec![Arc::new(d.clone().with_enabled(enabled))])
        };
        p.add_track(track_with(true));
        let f = TestFactory::default();
        let plugins = TestPlugins::default();
        let mut plan = Arc::new(compile(&p.doc, &p.media, &f, &plugins, cfg(17)).unwrap());
        let mut r = OfflineRenderer::new(plan.clone(), 29).unwrap();
        let mut out = [0.; 512];
        let mut pos = 0;
        for (end, enabled) in [
            (107, true),
            (108, false),
            (138, true),
            (153, false),
            (170, true),
            (270, true),
            (360, false),
            (512, true),
        ] {
            if pos > 0 {
                p.replace_track(track_with(enabled));
                plan = Arc::new(recompile(&p.doc, &p.media, &f, &plugins, cfg(17), &plan).unwrap());
                r.handle_mut().submit_plan(plan.clone()).unwrap();
            }
            assert_eq!(plan.device_latency(d.id()), Some(64));
            assert_no_alloc(|| r.render_into(&mut out[pos..end], &mut [0.; 512]));
            assert!(!r.engine_mut().is_faulted());
            pos = end;
        }
        assert_eq!(f.created.get() + plugins.created.get(), 1);
        assert_eq!(&out[..64], &[0.; 64]);
        assert_eq!(&out[64..], &numbered[..448]);
    }
}

/// R-DSP-06: meter frames reach the MeterQueue ≥ 30 per second for each
/// target; RMS of DC 0.5 is 0.5.
#[test]
fn meters_and_scope() {
    let mut p = Proj::new();
    let t = hard_left(dc_track(&mut p, 0.5));
    let id = p.add_track(t);
    let mut r = OfflineRenderer::new(Arc::new(p.compile(512)), 512).unwrap();
    let (mut l, mut rr) = (vec![0.0; SR as usize], vec![0.0; SR as usize]);
    // Scope queue is 65,536 samples; drain the first 4,000 after a short render.
    assert_no_alloc(|| r.render_into(&mut l[..4000], &mut rr[..4000]));
    let mut scope = vec![0.0; 4000];
    assert_eq!(r.handle_mut().read_scope(&mut scope), 4000);
    assert!(approx(scope[100], 0.25, 1e-7), "mono sum (l+r)/2");
    assert_no_alloc(|| r.render_into(&mut l[4000..], &mut rr[4000..]));
    let (mut track_frames, mut master_frames, mut last) = (0, 0, None);
    while let Some(f) = r.handle_mut().pop_meter() {
        match f.target {
            MeterTarget::Track(t) => {
                assert_eq!(t, id);
                track_frames += 1;
                last = Some(f);
            }
            MeterTarget::Master => master_frames += 1,
        }
    }
    assert!(
        track_frames >= 30 && master_frames >= 30,
        "{track_frames} {master_frames}"
    );
    let f = last.unwrap();
    assert!(approx(f.peak_l, 0.5, 1e-6) && approx(f.rms_l, 0.5, 1e-4) && f.peak_r == 0.0);
}

/// R-RT-03: output is hard-clipped at the final write only, and counted.
#[test]
fn final_hard_clip_and_counter() {
    let mut p = Proj::new();
    let m = p.mono(dc(1.0, 10_000));
    // +12 dB clip gain → 3.98 pre-clip; a master device halves it to 1.99.
    let c = clip(m, 0, BEAT / 4)
        .with_gain_db(Db::new(12.0).unwrap())
        .unwrap();
    let d = builtin(BuiltinKind::GainPan);
    let f = TestFactory::default().with(d.id(), || Box::new(AffineProc { mul: 0.5, add: 0.0 }));
    p.add_track(hard_left(track(vec![c])));
    p.doc = p
        .doc
        .clone()
        .with_master(Arc::new(MasterBus::new().with_devices(vec![Arc::new(d)])));
    let plan = Arc::new(p.compile_with(&f, 512));
    let mut r = OfflineRenderer::new(plan, 512).unwrap();
    let (mut l, mut rr) = (vec![0.0; 1000], vec![0.0; 1000]);
    assert_no_alloc(|| r.render_into(&mut l, &mut rr));
    assert_eq!(l[10], 1.0, "not clipped inside the mix (would be 0.5)");
    let snap = r.handle_mut().status().snapshot();
    assert_eq!(snap.master_clip_count, 1000);
}

/// Device params are written from the document into the ParamBlock.
#[test]
fn device_params_from_document() {
    let mut p = Proj::new();
    let d = builtin(BuiltinKind::GainPan).with_params(ParamValues::new().with("gain_db", -20.0));
    let did = d.id();
    let t = hard_left(dc_track(&mut p, 1.0)).with_devices(vec![Arc::new(d)]);
    p.add_track(t);
    let plan = p.compile(512);
    assert_eq!(plan.device_params(did).unwrap().get(0), -20.0);
    let (l, _) = render(plan, 512, 4000);
    // GainProc ramps from unity over 20 ms to 0.1.
    assert!(approx(l[3000], 0.1, 1e-5), "{}", l[3000]);
}
