use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::{
    lfo::Shape,
    matrix::{Source, TrackInput},
    params::ParamId,
    tables::CYCLE,
    voice::Mode,
};
use rizz_engine::{
    alloc_guard,
    forge_node::{
        Bank, CONTROLS, CompiledNote, Error, ForgeNode, Hooks, Patch, Stereo, VoiceFrame,
    },
};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;

fn map(bpm: f64) -> ConstantTempoMap {
    ConstantTempoMap::new(TempoBpm::new(bpm).unwrap(), 48000).unwrap()
}
fn note(lane: u8, start: i64, off: i64) -> CompiledNote {
    CompiledNote {
        lane,
        start,
        off,
        note_tick: start / 25,
        key: 48 + lane,
        velocity: 96,
    }
}
fn node(bpm: f64) -> ForgeNode {
    ForgeNode::prepare(
        map(bpm),
        Patch::wobble(),
        &[
            note(0, 0, 31000),
            note(1, 512, 23500),
            note(0, 31000, 32000),
        ],
    )
    .unwrap()
}

#[test]
fn reject_bad_score_before_activation() {
    for notes in [
        vec![note(0, 0, 10); 4097],
        vec![note(32, 0, 10)],
        vec![note(0, 0, 10), note(0, 9, 11)],
    ] {
        assert!(ForgeNode::prepare(map(120.), Patch::wobble(), &notes).is_err());
    }
    assert_eq!(ForgeNode::check_prefix(48000, 28_800_000), Ok(()));
    assert_eq!(
        ForgeNode::check_prefix(48000, 28_800_001),
        Err(Error::ChaseWindowExceeded)
    );
}

fn render(n: &mut ForgeNode, start: i64, len: usize, block: usize) -> Vec<[f32; 2]> {
    let positions: Vec<_> = (start..start + len as i64).collect();
    let mut left = vec![0.; len];
    let mut right = left.clone();
    alloc_guard::assert_no_alloc(|| {
        for ((p, l), r) in positions
            .chunks(block)
            .zip(left.chunks_mut(block))
            .zip(right.chunks_mut(block))
        {
            n.render(p, l, r);
        }
    });
    left.into_iter().zip(right).map(|(l, r)| [l, r]).collect()
}

#[test]
fn exact_prefix_and_swap() {
    assert!(alloc_guard::is_installed());
    let full = render(&mut node(120.), 0, 34000, 64);
    assert!(full.iter().any(|[l, r]| (l - r).abs() > 0.001));
    assert!(full[32000..].iter().flatten().any(|v| v.abs() > 0.001));
    for size in [64, 256, 480, 512, 4096] {
        let mut old = node(120.);
        let mut new = node(120.);
        let prefix = render(&mut old, 0, 24000, size);
        assert!(prefix == full[..24000]);
        alloc_guard::assert_no_alloc(|| assert!(new.transfer_from(&mut old)));
        assert!(render(&mut new, 24000, 10000, size) == full[24000..]);
    }
    let live = render(&mut node(120.), 24000, 2048, 512);
    assert!(live != full[24000..26048]);
    assert!(live == render(&mut node(120.), 24000, 2048, 64));
    assert!(live.iter().flatten().any(|v| v.abs() > 0.001));
}

#[test]
fn tempo_changes_filter_and_audio() {
    let mut slow = node(120.);
    let mut fast = node(150.);
    let a = render(&mut slow, 0, 8000, 480);
    let b = render(&mut fast, 0, 8000, 512);
    assert!((slow.cutoff_hz(0) - fast.cutoff_hz(0)).abs() > 50.);
    assert!(a.iter().zip(b).any(|(x, y)| (x[0] - y[0]).abs() > 0.001));
}

#[test]
fn guarded_polyphony_wrap_and_invalid_sample_recovery() {
    struct Bad;
    impl Hooks for Bad {
        fn inserts(&mut self, frame: i64, mix: Stereo) -> Stereo {
            if frame == 3 {
                [f32::INFINITY, f32::NAN]
            } else {
                mix
            }
        }
    }
    let mut p = Patch::wobble();
    for osc in &mut p.oscillators {
        osc.unison = 16;
        osc.detune_cents = 100.;
    }
    let mut score = Vec::new();
    for lane in 0..32 {
        score.extend([note(lane, 0, 8), note(lane, 8, 16), note(lane, 16, 900000)]);
    }
    let mut n = ForgeNode::prepare(map(120.), p, &score).unwrap();
    let positions: Vec<_> = (767960..768000).chain(0..100).collect();
    let mut left = [0.; 140];
    let mut right = left;
    alloc_guard::assert_no_alloc(|| n.render_with(&positions, &mut left, &mut right, &mut Bad));
    assert_eq!(n.invalid_samples(), 2);
    assert!(
        left.iter()
            .chain(&right)
            .all(|v| v.is_finite() && v.abs() < 100.)
    );
    assert!(left[100..].iter().any(|v| v.abs() > 0.001));
}

#[test]
fn boundary_glide_from_last_held_pitch() {
    struct Pitch(f64);
    impl Hooks for Pitch {
        fn oscillators(&mut self, frame: VoiceFrame<'_>) -> Stereo {
            self.0 = 69. + 12. * (frame.cycles * 48000. / 440.).log2();
            [0.; 2]
        }
    }
    for mode in [Mode::Mono, Mode::Legato] {
        for multiple in [false, true] {
            let mut p = Patch::wobble();
            p.voices.mode = mode;
            p.voices.polyphony = 1;
            p.voices.glide_s = 1.;
            let score = [
                note(0, 0, 110000),
                CompiledNote {
                    key: 60,
                    ..note(1, 20, 110000)
                },
                CompiledNote {
                    key: 72,
                    ..note(2, 100, 48100)
                },
            ];
            let mut n = ForgeNode::prepare(map(120.), p, &score[usize::from(!multiple)..]).unwrap();
            let mut pitch = Pitch(0.);
            let mut block = |start, len, expected: f64| {
                let positions: Vec<_> = (start..start + len).collect();
                let mut l = vec![0.; positions.len()];
                let mut r = l.clone();
                alloc_guard::assert_no_alloc(|| {
                    n.render_with(&positions, &mut l, &mut r, &mut pitch)
                });
                assert!(
                    (pitch.0 - expected).abs() < 0.00001,
                    "{} vs {expected}",
                    pitch.0
                );
            };
            // Direct jump, then wrap from the end of the return glide.
            for _ in 0..2 {
                block(100, 1, 60.00025);
                block(101, 23999, 66.);
                block(24100, 24000, 72.);
                block(48100, 1, 71.99975);
                block(48101, 47999, 60.);
            }
        }
    }
}

#[test]
fn synthetic_steal_does_not_square_the_seek_fade() {
    let chase = |score: &[CompiledNote]| {
        let mut p = Patch::wobble();
        p.voices.polyphony = 1;
        let mut n = ForgeNode::prepare(map(120.), p, score).unwrap();
        render(&mut n, 100, 48, 48)
    };
    let held = [note(0, 0, 500), note(1, 10, 500)];
    let single = chase(&held[1..]);
    assert!(single[23][0].abs() > 1e-6);
    assert!(single == chase(&held));
}

#[test]
fn bank_transfer_is_by_content_and_incompatible_audio_crossfades() {
    let make = |sign: f32| {
        let mut p = Patch::wobble();
        let cycle = std::array::from_fn::<_, CYCLE, _>(|i| sign * (i as f32 / 1024. - 1.));
        p.tables[0] = Bank::build(&[cycle]).unwrap();
        ForgeNode::prepare(map(120.), p, &[note(0, 0, 5000)]).unwrap()
    };
    let mut old = make(1.);
    let mut same = make(1.);
    let mut changed = make(-1.);
    render(&mut old, 0, 1024, 64);
    alloc_guard::assert_no_alloc(|| assert!(same.transfer_from(&mut old)));
    let last = render(&mut same, 1024, 64, 64)[63];
    alloc_guard::assert_no_alloc(|| assert!(!changed.transfer_from(&mut same)));
    let jumped = render(&mut changed, 1088, 48, 48);
    let fresh = render(&mut make(-1.), 1088, 48, 48);
    for i in 0..48 {
        let expected = fresh[i][0] + last[0] * (47 - i) as f32 / 48.;
        assert!((jumped[i][0] - expected).abs() < 1e-6);
    }
}

#[test]
fn untracked_constants_and_shape_changes_require_chase() {
    let make = |p| ForgeNode::prepare(map(120.), p, &[note(0, 0, 5000)]).unwrap();
    let mut old = make(Patch::wobble());
    render(&mut old, 0, 512, 64);
    for edit in [
        |p: &mut Patch| p.filters[0].drive_db = 3.,
        |p: &mut Patch| p.lfos[0].shape = Shape::Triangle,
        |p: &mut Patch| p.routes[0].as_mut().unwrap().source = Source::Constant,
        |p: &mut Patch| p.macros[3] = 0.5,
        |p: &mut Patch| p.envelopes[2].curves[1] = 30.,
    ] {
        let mut p = Patch::wobble();
        edit(&mut p);
        let mut new = make(p);
        alloc_guard::assert_no_alloc(|| assert!(!new.transfer_from(&mut old)));
    }
}

#[test]
fn combined_offset_and_compatible_swap_ramp_once() {
    struct Offset;
    impl Hooks for Offset {
        fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
            inputs[0].offset = 1.;
        }
    }
    let make = |hz| {
        let mut p = Patch::wobble();
        p.filters[0].cutoff_hz = hz;
        let route = p.routes[0].as_mut().unwrap();
        route.source = Source::Constant;
        route.depth = -0.75;
        ForgeNode::prepare(map(120.), p, &[note(0, 0, 5000)]).unwrap()
    };
    let mut old = make(200.);
    let mut new = make(400.);
    let start = 1124.6826503806983;
    alloc_guard::assert_no_alloc(|| {
        old.render_with(&[0], &mut [0.], &mut [0.], &mut Offset);
        assert!((f64::from(old.cutoff_hz(0)) - start).abs() < 0.0001);
        assert!(new.transfer_from(&mut old));
        for t in 1..=240 {
            new.render_with(&[t], &mut [0.], &mut [0.], &mut Offset);
            assert!((f64::from(new.cutoff_hz(0)) - start * (1. + t as f64 / 240.)).abs() < 0.0002);
        }
    });
}

#[test]
fn invalid_or_unavailable_controls_are_rejected() {
    use rizz_engine::forge_node::control_id;
    assert_eq!(control_id("filter1.cutoff"), Some(ParamId(0)));
    assert_eq!(control_id("glide.time"), Some(ParamId(6)));
    for name in [
        "lfo1.rate",
        "macro1",
        "matrix.1.depth",
        "filter2.drive",
        "env1.release",
        "unknown",
    ] {
        assert_eq!(control_id(name), None);
    }
    for edit in [
        |p: &mut Patch| p.routes[0].as_mut().unwrap().dest = ParamId(7),
        |p: &mut Patch| p.routes[0].as_mut().unwrap().via = Some(Source::Env(4)),
        |p: &mut Patch| p.macros[7] = f32::NAN,
        |p: &mut Patch| p.filters[1].drive_db = 36.01,
        |p: &mut Patch| p.lfos[0].width = 0.,
        |p: &mut Patch| p.oscillators[0].curve = 4.1,
        |p: &mut Patch| p.envelopes[0].release_s = 0.,
    ] {
        let mut p = Patch::wobble();
        edit(&mut p);
        assert!(matches!(
            ForgeNode::prepare(map(120.), p, &[]),
            Err(Error::InvalidPatch)
        ));
    }
}

#[test]
fn guarded_extreme_controls_comb_resets_and_recovery() {
    struct Fault;
    impl Hooks for Fault {
        fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
            inputs[0].base_plain = -1.;
            inputs[1].offset = f64::INFINITY;
            inputs[2].base_plain = f64::NAN;
        }
        fn oscillators(&mut self, frame: VoiceFrame<'_>) -> Stereo {
            assert!((20.0..=20000.).contains(&frame.values[0]));
            if frame.id.generation == 1 {
                [f32::NAN, f32::INFINITY]
            } else {
                [1.; 2]
            }
        }
    }
    let score: Vec<_> = (0..32)
        .map(|i| CompiledNote {
            key: 60,
            velocity: 127,
            ..note(i, 0, 6000)
        })
        .collect();
    for rate in [44100, 192000] {
        let mut p = Patch::wobble();
        p.filters[0].mode = rizz_dsp::forge::filter::Mode::Comb;
        for f in &mut p.filters {
            f.drive_db = 36.;
            f.resonance = 1.;
            f.cutoff_hz = 5000.;
        }
        p.routes = [None; 16];
        let mut n = ForgeNode::prepare(
            ConstantTempoMap::new(TempoBpm::DEFAULT, rate).unwrap(),
            p,
            &score,
        )
        .unwrap();
        let positions: Vec<_> = (1..513).chain(1..513).collect();
        let mut l = [0.; 1024];
        let mut r = l;
        alloc_guard::assert_no_alloc(|| n.render_with(&positions, &mut l, &mut r, &mut Fault));
        assert_eq!(n.invalid_samples(), 2048);
        assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() < 82.));
        assert!(l[800..].iter().any(|x| x.abs() > 0.001));
        assert!(l[256..512] == l[768..]);
    }
}
