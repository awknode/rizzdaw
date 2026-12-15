//! R-P2-02: exercise the standard plan compiler, graph, transport and offline
//! path. All process calls (including plan installation) are allocation guarded.

mod common;

use std::sync::Arc;

use common::*;
use rizz_core::engine_api::{EngineCommandSink, TransportCmd};
use rizz_core::{BuiltinKind, Db, FadeShape, Passthrough, Samples, TempoBpm, Ticks};
use rizz_engine::{CompileIssueKind, Engine};
use serde_json::{Value, json};

const KEY: &str = "org.rizzdaw.pattern";

fn note(start: i64, duration: i64, key: u8, velocity: u8) -> Value {
    json!({"start":start,"duration":duration,"key":key,"velocity":velocity})
}

fn pattern(tone: &str, notes: Vec<Value>) -> Value {
    json!({(KEY): {"version":1,"instrument":"synth","midi":{
        "version":1,"tone":tone,"bars":1,"step":240,"root":0,"scale":"Chromatic","notes":notes
    }}})
}

fn project(data: Value, start: i64) -> Proj {
    let mut p = Proj::new();
    let media = p.mono(dc(0., 96_000));
    let c = clip(media, start, BAR).with_passthrough(Passthrough::from_json(data.to_string()));
    p.add_track(hard_left(track(vec![c])));
    p
}

#[test]
fn midi_fx_keeps_original_pattern_and_matches_baked_audio_freeze_and_seek() {
    use rizz_engine::midi_fx::{Chain, Effect, Resolved};
    let mut p = project(pattern("Silk", vec![note(0, BEAT, 60, 90)]), 0);
    let dry = render(p.compile(512), 512, 30000).0;
    let original = p.doc.tracks()[0].clone();
    let chain = Chain::new(vec![Effect::Ratchet {
        division: "1/16".into(),
        count: 4,
        ramp: 30,
    }])
    .unwrap();
    p.replace_track(chain.apply(&original).unwrap());
    let baked = project(
        pattern(
            "Silk",
            vec![
                note(0, 240, 60, 90),
                note(240, 240, 60, 100),
                note(480, 240, 60, 110),
                note(720, 240, 60, 120),
            ],
        ),
        0,
    );
    let expected = render(baked.compile(512), 512, 30000).0;
    assert_ne!(expected, dry);
    assert_eq!(render(p.compile(71), 71, 30000).0, expected);
    let track = &p.doc.tracks()[0];
    let source = &track.clips()[0];
    assert_eq!(
        source.passthrough().as_json(),
        original.clips()[0].passthrough().as_json()
    );
    let map = rizz_core::ConstantTempoMap::new(p.doc.tempo(), SR).unwrap();
    let fx = Resolved::read(&p.doc, track).unwrap();
    let frozen = rizz_engine::freeze::render_with_fx(source, &map, 96000, &fx).unwrap();
    assert!(expected.iter().zip(&frozen).all(|(&v, f)| f == &[v, v]));
    let stored = rizz_engine::freeze::store(source, source.media()).unwrap();
    let restored = rizz_engine::freeze::thaw_with_fx(&stored, &map, &fx)
        .unwrap()
        .unwrap();
    assert_eq!(
        restored.passthrough().as_json(),
        source.passthrough().as_json()
    );
    let mut parts = Engine::create(cfg(512)).unwrap();
    parts.handle.submit_plan(Arc::new(p.compile(512))).unwrap();
    parts.handle.transport(TransportCmd::Play).unwrap();
    callback(&mut parts.engine, 512);
    parts
        .handle
        .transport(TransportCmd::Seek(Ticks(723)))
        .unwrap();
    assert_eq!(callback(&mut parts.engine, 512), expected[18075..18587]);
    p.replace_track(Chain::default().apply(track).unwrap());
    assert_eq!(render(p.compile(127), 127, 30000).0, dry);
}

#[test]
fn long_patterns_reach_the_last_bar_under_a_front_trim() {
    // The backing is silent. Only a valid live pattern can make sound.
    for bars in [17, 64, 65] {
        let mut p = Proj::new();
        let media = p.mono(dc(0., 96_000));
        let mut data = pattern("Silk", vec![note((bars - 1) * BAR, BEAT, 60, 100)]);
        data[KEY]["midi"]["bars"] = json!(bars);
        let trimmed = clip(media, 0, BAR)
            .with_source_offset(Samples((bars - 1) * 96_000))
            .expect("nonnegative full-bar trim")
            .with_passthrough(Passthrough::from_json(data.to_string()));
        p.add_track(hard_left(track(vec![trimmed])));
        let left = render(p.compile(512), 512, 4096).0;
        assert_eq!(left.iter().any(|x| x.abs() > 0.03), bars <= 64, "{bars}");
        assert_eq!(left, render(p.compile(71), 71, 4096).0);
    }
}

#[test]
fn inspire_native_seeks_and_prints_share_the_same_samples() {
    use rizz_engine::inspire::Tone;
    let tone: Tone = serde_json::from_value(
        json!({"preset":"Mosaic","patch":{"noise":31,"drive":72,"unison":5,"chorus":43}}),
    )
    .unwrap();
    assert!(tone.modified());
    let mut data = pattern("Silk", vec![note(0, BEAT, 64, 108)]);
    data[KEY]["midi"]["tone"] = json!(tone);
    let p = project(data, 0);
    let reference = render(p.compile(512), 512, 31000).0;
    assert!(reference.iter().any(|v| v.abs() > 0.03));
    assert_eq!(reference, render(p.compile(71), 71, 31000).0);
    let mut parts = Engine::create(cfg(512)).unwrap();
    parts.handle.submit_plan(Arc::new(p.compile(512))).unwrap();
    parts.handle.transport(TransportCmd::Play).unwrap();
    callback(&mut parts.engine, 512);
    parts
        .handle
        .transport(TransportCmd::Seek(Ticks(575)))
        .unwrap();
    assert_eq!(callback(&mut parts.engine, 512), reference[14375..14887]);
    let map = rizz_core::ConstantTempoMap::new(p.doc.tempo(), 48000).unwrap();
    let frozen =
        rizz_engine::freeze::render_native(&p.doc.tracks()[0].clips()[0], &map, 96000).unwrap();
    assert!(reference.iter().zip(&frozen).all(|(&v, f)| f == &[v, v]));
}

#[test]
fn inspire_factory_scores_are_audibly_distinct_and_bounded() {
    use rizz_engine::inspire::{BANKS, Tone, Voice};
    use std::collections::HashSet;
    let mut names = HashSet::new();
    let mut signals = HashSet::new();
    for tone in Tone::presets() {
        assert!(names.insert(tone.name()));
        assert_eq!(serde_json::from_value::<Tone>(json!(tone)).unwrap(), tone);
        let Some(p) = tone.patch() else { continue };
        assert!(tone.edited(p).is_some());
        let v = Voice::prepare(tone, 60, 110, 48000, 120.).unwrap();
        let mut audio = [0f32; 1024];
        assert_no_alloc(|| {
            for (i, value) in audio.iter_mut().enumerate() {
                *value = v.at(i as u64 * 47, None, 0.);
            }
        });
        assert!(audio.iter().all(|s| s.abs() < 1.), "{tone:?}");
        assert!(audio.iter().any(|s| s.abs() > 0.005), "{tone:?}");
        assert!(
            signals.insert(audio.map(|s| (s * 1000.) as i16)),
            "{tone:?}"
        );
    }
    assert_eq!(signals.len(), 104);
    for bank in &BANKS[1..] {
        assert_eq!(Tone::presets().filter(|p| p.bank() == *bank).count(), 13);
    }
    for patch in [
        json!({"unison":0}),
        json!({"filter":"oops"}),
        json!({"lfo":0}),
        json!({"matrix":[]}),
        json!({"division":0}),
        json!({"unknown":42}),
    ] {
        assert!(serde_json::from_value::<Tone>(json!({"preset":"Nova","patch":patch})).is_err());
    }
}

#[test]
fn studio_partials_attack_and_release_over_silent_backing() {
    for (tone, b, c) in [
        ("Silk", 0.12, 0.04),
        ("Prism", 0.5, 0.24),
        ("Hollow", 0., 0.42),
    ] {
        let p = project(pattern(tone, vec![note(120, BEAT, 69, 96)]), 0);
        let (l, r) = render(p.compile(256), 199, 33_000);
        assert!(r.iter().all(|&s| s == 0.));
        assert!(l[..3001].iter().all(|&s| s == 0.));
        // 440 Hz fundamental, 6 ms attack, 100 ms squared release at 48 kHz.
        for (age, envelope) in [(144, 0.5), (317, 1.), (23_999, 1.), (26_411, 0.24761)] {
            let x = std::f64::consts::TAU * 440. * age as f64 / 48_000.;
            let expected =
                (x.sin() + b * (2. * x).sin() + c * (3. * x).sin()) * 0.16 * 96. / 127. * envelope;
            assert!(approx(l[3000 + age], expected as f32, 1e-6), "{tone} {age}");
        }
        assert!(l[31_799..].iter().all(|&s| s == 0.));
    }
}

#[test]
fn polyphony_is_additive_and_independent_of_block_size_and_decode() {
    let first = note(0, BEAT, 66, 112);
    let second = note(120, BEAT, 73, 105);
    let mut p = project(pattern("Prism", vec![second.clone(), first.clone()]), 0);
    let (chord, _) = render(p.compile(512), 512, 32_000);
    p.media.buffers.clear();
    assert_eq!(render(p.compile(71), 113, 32_000).0, chord);
    let solo = |n| {
        render(
            project(pattern("Prism", vec![n]), 0).compile(256),
            256,
            32_000,
        )
        .0
    };
    let a = solo(first);
    let b = solo(second);
    assert!(a[4000].abs() > 0.001 && b[4000].abs() > 0.001);
    for (i, &s) in chord.iter().enumerate() {
        assert_eq!(s, a[i] + b[i]);
    }
}

fn callback(engine: &mut Engine, n: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.; n], vec![0.; n]);
    assert_no_alloc(|| engine.process_block(&mut [&mut l, &mut r], n));
    l
}

#[test]
fn rt_seek_and_mid_release_loop_match_continuous_offline_frames() {
    let p = project(
        pattern(
            "Hollow",
            vec![note(0, BEAT, 69, 127), note(270, BEAT, 71, 83)],
        ),
        0,
    );
    let (reference, _) = render(p.compile(127), 127, 32_000);
    let mut parts = Engine::create(cfg(1024)).unwrap();
    let h = &mut parts.handle;
    h.submit_plan(Arc::new(p.compile(1024))).unwrap();
    h.transport(TransportCmd::Play).unwrap();
    let e = &mut parts.engine;
    let warm = callback(e, 500);
    assert_eq!(warm[240..], reference[240..500]);
    h.transport(TransportCmd::Seek(Ticks(980))).unwrap();
    h.transport(TransportCmd::SetLoop(Some((Ticks(980), Ticks(997))), true))
        .unwrap();
    let looped = callback(e, 960);
    for chunk in looped.chunks(425) {
        assert_eq!(chunk, &reference[24_500..24_500 + chunk.len()]);
    }
    h.transport(TransportCmd::SetLoop(None, false)).unwrap();
    // Last note starts at 270, holds for 960 and releases for 192 ticks.
    h.transport(TransportCmd::Seek(Ticks(1422))).unwrap();
    assert!(callback(e, 500).iter().all(|&s| s == 0.));
}

#[test]
fn tempo_replacement_uses_absolute_endpoints_beyond_proxy_length() {
    let mut p = project(
        pattern(
            "Silk",
            vec![note(1, 120, 69, 127), note(3 * BEAT, 120, 69, 127)],
        ),
        1,
    );
    p.doc = p.doc.with_tempo(TempoBpm::new(128.).unwrap());
    let mut parts = Engine::create(cfg(512)).unwrap();
    parts.handle.submit_plan(Arc::new(p.compile(512))).unwrap();
    parts.engine.start_without_fade();
    // 23.4375 frames/tick: round(2 ticks) = 47, not 23 + 23. Phase 0 is silent.
    assert_eq!(nonzero(&callback(&mut parts.engine, 512))[0], 48);
    p.doc = p.doc.with_tempo(TempoBpm::new(60.).unwrap());
    parts.handle.submit_plan(Arc::new(p.compile(512))).unwrap();
    parts
        .handle
        .transport(TransportCmd::Seek(Ticks(3 * BEAT)))
        .unwrap();
    let slow = callback(&mut parts.engine, 512);
    assert_eq!(nonzero(&slow)[0], 51);
    assert_eq!(parts.engine.position_samples(), 144_512);
}

#[test]
fn tempo_swap_keeps_sub_tick_loop_phase_and_stop_target() {
    let mut p = project(pattern("Silk", vec![note(0, BAR, 69, 96)]), 0);
    p.set_loop(0, BAR);
    let mut parts = Engine::create(cfg(512)).unwrap();
    let h = &mut parts.handle;
    let e = &mut parts.engine;
    h.submit_plan(Arc::new(p.compile(512))).unwrap();
    h.transport(TransportCmd::Seek(Ticks(2880))).unwrap();
    h.transport(TransportCmd::Play).unwrap();
    callback(e, 512);
    assert_eq!(e.position_samples(), 72_512);

    p.doc = p.doc.with_tempo(TempoBpm::new(240.).unwrap());
    h.submit_plan(Arc::new(p.compile(512))).unwrap();
    let heard = callback(e, 512);
    assert_eq!(e.position_samples(), 36_768);
    assert!(heard.iter().any(|s| s.abs() > 0.05));
    let pass = callback(e, 48_000);
    assert_eq!(e.position_samples(), 36_768);
    assert_eq!(callback(e, 48_000), pass);
    h.transport(TransportCmd::Stop).unwrap();
    callback(e, 512);
    assert_eq!(e.position_samples(), 36_000);
}

#[test]
fn tempo_swap_last_frame_stays_inside_offset_loop() {
    let mut p = project(pattern("Silk", vec![note(0, BAR, 69, 96)]), 0);
    p.set_loop(BEAT, 2 * BEAT);
    let mut parts = Engine::create(cfg(512)).unwrap();
    let h = &mut parts.handle;
    let e = &mut parts.engine;
    h.submit_plan(Arc::new(p.compile(512))).unwrap();
    h.transport(TransportCmd::Seek(Ticks(1919))).unwrap();
    h.transport(TransportCmd::Play).unwrap();
    callback(e, 24);
    assert_eq!(e.position_samples(), 47_999);
    p.doc = p.doc.with_tempo(TempoBpm::new(240.).unwrap());
    h.submit_plan(Arc::new(p.compile(512))).unwrap();
    callback(e, 2);
    assert_eq!(e.position_samples(), 12_001);
    // A seek outside the loop is intentional. Its rounded tick anchor must
    // survive slowing down (240 BPM gives 12.5 samples per tick).
    h.transport(TransportCmd::Seek(Ticks(1921))).unwrap();
    callback(e, 0);
    p.doc = p.doc.with_tempo(TempoBpm::new(120.).unwrap());
    h.submit_plan(Arc::new(p.compile(512))).unwrap();
    callback(e, 1);
    assert_eq!(e.position_samples(), 48_026);
    h.transport(TransportCmd::Stop).unwrap();
    callback(e, 512);
    assert_eq!(e.position_samples(), 48_025);
}

#[test]
fn growing_releases_do_not_replace_live_notes_with_proxy_on_tempo_swap() {
    let notes = (48..65)
        .map(|k| note(0, 120, k, 50))
        .chain((48..64).map(|k| note(240, 120, k, 50)))
        .collect();
    let mut p = project(pattern("Silk", notes), 0);
    p.doc = p.doc.with_tempo(TempoBpm::new(60.).unwrap());
    let mut parts = Engine::create(cfg(512)).unwrap();
    let h = &mut parts.handle;
    let e = &mut parts.engine;
    h.submit_plan(Arc::new(p.compile(512))).unwrap();
    h.transport(TransportCmd::Play).unwrap();
    let slow = callback(e, 12_000);
    assert!(slow[..6000].iter().any(|s| s.abs() > 0.05));
    assert!(slow[10_800..].iter().all(|&s| s == 0.));

    // 100 ms now spans 192 ticks instead of 96. The two chords overlap
    // only in release. The first chord is fully over by frame 7800.
    p.doc = p.doc.with_tempo(TempoBpm::new(120.).unwrap());
    h.submit_plan(Arc::new(p.compile(512))).unwrap();
    let fast = callback(e, 3000);
    assert!(fast[1800..].iter().any(|s| s.abs() > 0.05));
    let offline = render(p.compile(127), 127, 9000).0;
    assert_eq!(fast, offline[6000..]);
    let second = (48..64).map(|k| note(240, 120, k, 50)).collect();
    let reference = render(project(pattern("Silk", second), 0).compile(256), 256, 9000).0;
    for (&actual, &expected) in fast[1800..].iter().zip(&reference[7800..]) {
        assert!(approx(actual, expected, 1e-6));
    }
}

#[test]
fn native_trim_clip_gain_fades_device_and_pan_apply_to_synth() {
    let pattern = pattern("Prism", vec![note(0, BAR, 57, 127)]);
    let (original, _) = render(project(pattern.clone(), 0).compile(64), 64, 19_200);
    let mut p = Proj::new();
    let media = p.add_media_native(vec![dc(0., 96_000)], 44_100, 88_200);
    let trimmed = clip(media, 120, 480)
        .with_passthrough(Passthrough::from_json(pattern.to_string()))
        .with_source_offset(Samples(4410))
        .unwrap()
        .with_gain_db(Db::new(-6.0206).unwrap())
        .unwrap()
        .with_fades(Ticks(120), Ticks(120), FadeShape::Linear)
        .unwrap();
    let fx = builtin(BuiltinKind::GainPan);
    let factory =
        TestFactory::default().with(fx.id(), || Box::new(AffineProc { mul: -1., add: 0. }));
    p.add_track(
        track(vec![trimmed])
            .with_devices(vec![Arc::new(fx)])
            .with_pan(1.)
            .unwrap(),
    );
    let (l, r) = render(p.compile_with(&factory, 512), 512, 16_000);
    assert!(l.iter().all(|s| s.abs() < 1e-6));
    assert!(r[..3000].iter().chain(&r[15_000..]).all(|&s| s == 0.));
    for (age, fade) in [(1500, 0.5), (6102, 1.), (10_500, 0.5)] {
        let expected = -0.5 * fade * original[4800 + age];
        assert!(expected.abs() > 0.001);
        assert!(approx(r[3000 + age], expected, 1e-6));
    }
}

#[test]
fn overlap_replaces_media_even_during_rests_and_releases_lanes_at_end() {
    let mut p = Proj::new();
    let media = p.mono(dc(0.25, 96_000));
    let data = pattern("Silk", vec![note(16, BEAT, 69, 1); 32]);
    let synth =
        |start| clip(media, start, BEAT).with_passthrough(Passthrough::from_json(data.to_string()));
    // Eight concurrent 32-voice reservations fit exactly. The ninth is
    // rejected, but an adjacent one is free to reuse the original lanes.
    for _ in 0..8 {
        p.add_track(hard_left(track(vec![synth(0)])).with_mute(true));
    }
    let rejected = synth(1);
    let id = rejected.id();
    p.add_track(hard_left(track(vec![
        clip(media, 0, BAR),
        rejected,
        synth(BEAT),
    ])));
    let plan = p.compile(512);
    assert!(plan.report().warnings.iter().any(|w| {
        w.kind == CompileIssueKind::SynthBudgetExceeded
            && w.message.contains(&id.to_string())
            && w.message.contains("256 concurrent")
    }));
    let (l, _) = render(plan, 512, 48_001);
    assert_eq!(l[25], 0.25);
    assert!(l[24_000..24_401].iter().all(|&s| s == 0.));
    assert!(l[24_401..48_000].iter().any(|s| s.abs() > 0.01));
    assert_eq!(l[48_000], 0.25);
}

#[test]
fn held_chord_overflow_reports_clip_and_fixed_audio_fallback() {
    let mut p = Proj::new();
    let media = p.mono(dc(0.25, 96_000));
    let data = pattern("Silk", (48..81).map(|k| note(0, BEAT, k, 50)).collect());
    let c = clip(media, 0, BAR).with_passthrough(Passthrough::from_json(data.to_string()));
    let id = c.id();
    p.add_track(hard_left(track(vec![c])));
    let plan = p.compile(64);
    assert!(plan.report().warnings.iter().any(|w| {
        w.kind == CompileIssueKind::SynthBudgetExceeded
            && w.message.contains(&id.to_string())
            && w.message.contains("32 simultaneous")
            && w.message.contains("fixed audio")
    }));
    assert_eq!(render(plan, 64, 128).0, vec![0.25; 128]);
}

#[test]
fn invalid_unknown_and_oversized_patterns_fall_back_atomically() {
    let n = note(0, BEAT, 69, 127);
    let valid = pattern("Silk", vec![n.clone()]);
    let mut future = valid.clone();
    future[KEY]["version"] = json!(2);
    let mut unknown = valid.clone();
    unknown[KEY]["instrument"] = json!("other");
    let mut large = valid;
    large["unrelated"] = json!("x".repeat(1024 * 1024));
    for data in [
        "{".to_string(),
        future.to_string(),
        unknown.to_string(),
        large.to_string(),
        pattern("Silk", vec![n.clone(), note(1, i64::MAX, 0, 127)]).to_string(),
        pattern("Silk", vec![note(0, 1, 60, 0)]).to_string(),
        pattern("Silk", vec![n; 4097]).to_string(),
    ] {
        let mut p = Proj::new();
        let media = p.mono(dc(0.25, 96_000));
        let c = clip(media, 0, BAR).with_passthrough(Passthrough::from_json(data));
        p.add_track(hard_left(track(vec![c])));
        let plan = p.compile(64);
        assert!(
            !plan
                .report()
                .warnings
                .iter()
                .any(|w| w.kind == CompileIssueKind::SynthBudgetExceeded)
        );
        assert_eq!(render(plan, 64, 128).0, vec![0.25; 128]);
    }
}
