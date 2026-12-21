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
fn saved_patterns_bind_strictly_and_render_on_the_absolute_grid() {
    use serde_json::json;
    let bank = Patch::wobble().tables[0].clone();
    let bind = |raw: &str| rizz_engine::forge_patch::bind(raw, |_| Some(bank.clone()));
    let steps = ["1/4", "1/8", "1/8T", "1/16"].map(|rate| json!({"length":"1/4","rate":rate}));
    let mut wire = json!({"version":1,"set":{"lfo1.pattern":{"steps":steps,"mode":"continuous"},"lfo1.fine":0.5,"lfo1.phase":0.25,"lfo1.global":true,"lfo1.shape":"sine"},"route":[{"slot":1,"source":"lfo1","dest":"osc1.level","depth":0.4}]});
    let patch = bind(&wire.to_string()).unwrap();
    assert_eq!(patch.lfos[0].fine, 1.);
    assert_eq!(patch.lfos[0].phase_deg, 90.);
    let play = |p, block| {
        render(
            &mut ForgeNode::prepare(map(140.), p, &[note(0, 0, 60000)]).unwrap(),
            0,
            46000,
            block,
        )
    };
    let pcm = play(patch, 64);
    assert_eq!(pcm, play(bind(&wire.to_string()).unwrap(), 4096));
    wire["set"].as_object_mut().unwrap().remove("lfo1.pattern");
    assert_ne!(pcm, play(bind(&wire.to_string()).unwrap(), 480));
    for bad in [
        r#"{"steps":[{"length":"1/4","rate":"hold","r\u0061te":"1/8"}]}"#,
        r#"{"mode":"continuous","mode":"reset","steps":[{"length":"1/4","rate":"hold"}]}"#,
        r#"{"mode":null,"steps":[{"length":"1/4","rate":"hold"}]}"#,
        r#"{"steps":[["1/4","1/8"]]}"#,
        r#"{"steps":[{"length":"1/4","rate":"free"}]}"#,
    ] {
        assert!(
            bind(&format!(
                r#"{{"version":1,"set":{{"lfo1.pattern":{bad}}}}}"#
            ))
            .is_err()
        );
    }
    for key in ["sync", "origin", "phase", "fine"] {
        let set = json!({"lfo4.pattern":{"steps":steps},(format!("lfo4.{key}")):"free"});
        assert!(bind(&json!({"version":1,"set":set}).to_string()).is_err());
    }
}

#[test]
fn saved_controls_bind_without_a_preset_bank() {
    use rizz_dsp::forge::lfo::Rate;
    let bank = Patch::wobble().tables[0].clone();
    let get = |name: &str| (name == "Basic").then(|| bank.clone());
    let raw = r#"{"version":1,"preset":"No longer installed","set":{
        "filter1.cutoff":0.5,"filter2.mode":"low","filter2.cutoff":1,
        "lfo1.sync":"1/8T","lfo1.global":true,"lfo2.rate":1,"lfo2.sync":"free",
        "macro8":0.75,"matrix.16.depth":0.25,"glide.time":0.125,
        "lfo4.step.32.value":0,"lfo4.step.32.glide":1,"lfo4.count":32
    },"route":[{"slot":16,"source":"lfo1","via":"macro8","dest":"filter1.cutoff","depth":1}]}"#;
    let patch = rizz_engine::forge_patch::bind(raw, get).unwrap();
    assert_eq!(patch.levels, [0.5, 0.]);
    assert_eq!(patch.oscillators[0].unison, 1);
    assert_eq!(patch.envelopes[0].decay_s, 0.2);
    assert_eq!(patch.filters[0].cutoff_hz, 632.4555_f32);
    assert_eq!(patch.filters[1].cutoff_hz, 20000.);
    assert_eq!(patch.voices.glide_s, 0.25);
    assert_eq!(patch.lfos[3].steps[31], (-1., 1.));
    assert!(matches!(patch.lfos[0].rate, Rate::Sync(d) if d.ticks() == 320));
    assert!(matches!(patch.lfos[1].rate, Rate::FreeHz(hz) if hz == 40.));
    let route = patch.routes[15].unwrap();
    assert_eq!(route.depth, -0.5);
    assert!(matches!(route.source, Source::Lfo(1)));
    assert!(matches!(route.via, Some(Source::Macro(8))));
    assert_eq!(route.dest, ParamId(0));
    let timeline = [note(0, 0, 16000)];
    let play = |patch, block| {
        let mut voice = ForgeNode::prepare(map(140.), patch, &timeline).unwrap();
        render(&mut voice, 0, 16000, block)
    };
    let a = play(patch, 64);
    let b = play(rizz_engine::forge_patch::bind(raw, get).unwrap(), 4096);
    assert_eq!(a, b);
    assert!(a.iter().flatten().any(|x| x.abs() > 0.01));
    let dry = raw.replace("\"macro8\":0.75", "\"macro8\":0");
    assert_ne!(
        a,
        play(rizz_engine::forge_patch::bind(&dry, get).unwrap(), 64)
    );
}

#[test]
fn catalog_binding_shares_tables_and_reproduces_saved_timbre() {
    use rizz_engine::forge_patch::RecipeBanks;
    let mut cache = RecipeBanks::default();
    let saved = r#"{"version":1,"set":{"osc1.table":"Coil Jaw","osc2.table":"Coil Jaw","osc1.pos":0.5,"filter1.mode":"off"}}"#;
    let patch = cache.bind(saved).unwrap();
    assert!(std::ptr::eq(&*patch.tables[0], &*patch.tables[1]));
    let next = cache.bind(saved).unwrap();
    assert!(std::ptr::eq(&*patch.tables[0], &*next.tables[0]));
    let missing = cache.bind(&saved.replace("Coil Jaw", "coil jaw"));
    assert_eq!(
        missing.err().as_deref(),
        Some("set.osc1.table: unknown table")
    );
    let mut fresh = RecipeBanks::default();
    let rebuilt = fresh.bind(saved).unwrap();
    let basic = fresh.bind(&saved.replace("Coil Jaw", "Basic")).unwrap();
    assert_eq!(
        patch.tables[0].fingerprint(),
        rebuilt.tables[0].fingerprint()
    );
    assert_ne!(patch.tables[0].fingerprint(), basic.tables[0].fingerprint());
    drop(cache);
    drop(fresh);
    let play = |patch, block| {
        let mut node = ForgeNode::prepare(map(120.), patch, &[note(0, 0, 10000)]).unwrap();
        render(&mut node, 0, 4096, block)
    };
    let reference = play(patch, 64);
    assert_eq!(reference, play(rebuilt, 512));
    assert_ne!(reference, play(basic, 512));
}

#[test]
fn bypassed_filters_do_not_color_audio_or_inherit_incompatible_state() {
    use serde_json::json;
    let bank = Patch::wobble().tables[0].clone();
    let make = |fields| {
        let raw = json!({"version":1,"set":fields}).to_string();
        let patch = rizz_engine::forge_patch::bind(&raw, |_| Some(bank.clone())).unwrap();
        ForgeNode::prepare(map(120.), patch, &[note(0, 0, 10000)]).unwrap()
    };
    let mut direct = make(json!({"filter1.mode":"off","filter1.cutoff":0}));
    let mut both_off = make(json!({"filter1.mode":"off","routing":"parallel","filter2.cutoff":0}));
    let a = render(&mut direct, 0, 512, 64);
    assert_eq!(a, render(&mut both_off, 0, 512, 512));
    let mut low = make(json!({"filter1.mode":"low","filter1.cutoff":0}));
    assert!(!low.transfer_from(&mut direct));
    assert_ne!(a, render(&mut low, 0, 512, 64));
    let mut second = make(
        json!({"filter1.mode":"off","filter2.mode":"low","filter2.cutoff":0,"routing":"parallel"}),
    );
    let mut first = make(json!({"filter1.cutoff":0}));
    assert_eq!(
        render(&mut first, 0, 512, 64),
        render(&mut second, 0, 512, 64)
    );
}

#[test]
fn malformed_or_unavailable_patches_cannot_replace_backing_audio() {
    let bank = Patch::wobble().tables[0].clone();
    let bind =
        |raw: &str| rizz_engine::forge_patch::bind(raw, |id| (id == "Basic").then(|| bank.clone()));
    for fields in [
        r#""osc1.pos":1,"osc\u0031.pos":0"#,
        r#""osc01.pos":0"#,
        r#""osc1.pos":1.00000001"#,
        r#""osc2.table":"basic""#,
        r#""filter1.mode":"LOW""#,
        r#""osc1.unison":17"#,
        r#""env4.attack":0"#,
        r#""lfo1.pattern":{}"#,
        r#""lfo2.sync":"1/08T""#,
        r#""lfo2.origin":"free""#,
        r#""lfo3.origin":"note","lfo3.global":true"#,
        r#""lfo4.step.33.value":0"#,
        r#""matrix.1.depth":0"#,
        r#""fm.index":0.1"#,
        r#""polyphony":0"#,
    ] {
        let raw = format!(r#"{{"version":1,"set":{{{fields}}}}}"#);
        assert!(bind(&raw).is_err(), "{fields}");
    }
    let route = r#"{"slot":1,"source":"env1","dest":"osc1.level","depth":-1}"#;
    for entry in [
        format!("{route},{route}"),
        route.replace("env1", "env0"),
        route.replace("osc1.level", "env1.release"),
        route.replace("-1", "-1.00000001"),
        route.replace("\"slot\"", r#""slot":2,"\u0073lot""#),
    ] {
        let raw = format!(r#"{{"version":1,"set":{{}},"route":[{entry}]}}"#);
        assert!(bind(&raw).is_err(), "{entry}");
    }
    let mut raw = r#"{"version":1,"set":{}}"#.to_owned();
    raw.push_str(&" ".repeat(131072 - raw.len()));
    assert!(bind(&raw).is_ok());
    raw.push(' ');
    assert!(bind(&raw).is_err());
}

#[test]
fn forge_plain_lane_precedes_modulation_and_matches_manual_bases_across_wrap() {
    use rizz_engine::{
        automation::{Point, Shape as Segment},
        forge_node::lanes::Lane,
    };
    struct CheckBase(bool);
    impl Hooks for CheckBase {
        fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
            let input = &mut inputs[0];
            // 48 kHz, 120 BPM: 25 samples/tick. Linear rise then a held step.
            let base = match input.sample {
                0..=1000 => 200.,
                1001..=2000 => 200. + (input.sample - 1000) as f64,
                2001..=2999 => 1200.,
                _ => 400.,
            };
            if self.0 {
                assert!((input.base_plain - base).abs() < 1e-9);
            } else {
                input.base_plain = base;
            }
            input.offset = -0.05;
        }
    }
    let mut patch = Patch::wobble();
    patch.automation.lanes.push(Lane {
        target: "forge.filter1.cutoff".into(),
        points: vec![
            Point {
                tick: 40,
                value: 200.,
                shape: Segment::Linear,
            },
            Point {
                tick: 80,
                value: 1200.,
                shape: Segment::Step,
            },
            Point {
                tick: 120,
                value: 400.,
                shape: Segment::Step,
            },
        ],
    });
    let positions: Vec<i64> = (0..4100).chain(0..3350).collect();
    let perform = |patch, check, size| {
        let mut node = ForgeNode::prepare(map(120.), patch, &[note(0, 0, 6000)]).unwrap();
        let mut left = vec![0.; positions.len()];
        let mut right = left.clone();
        alloc_guard::assert_no_alloc(|| {
            for ((p, l), r) in positions
                .chunks(size)
                .zip(left.chunks_mut(size))
                .zip(right.chunks_mut(size))
            {
                node.render_with(p, l, r, &mut CheckBase(check));
            }
        });
        (left, right)
    };
    let manual = perform(Patch::wobble(), false, 64);
    assert!(manual.0.iter().any(|x| x.abs() > 0.001));
    let automated = perform(patch, true, 480);
    // Fractional interpolation is in f64, before the common f32 destination.
    assert!(manual == automated);
}

#[test]
fn automated_cutoff_keeps_the_last_ramp_sample_and_retargets_on_swap() {
    use rizz_engine::{
        automation::{Point, Shape as Segment},
        forge_node::lanes::Lane,
    };
    struct Cancel;
    impl Hooks for Cancel {
        fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
            inputs[0].offset = 0.25;
        }
    }
    let make = |return_step: bool| {
        let mut p = Patch::wobble();
        let route = p.routes[0].as_mut().unwrap();
        route.source = Source::Constant;
        route.depth = -0.25;
        let step = |tick, value| Point {
            tick,
            value,
            shape: Segment::Step,
        };
        let mut points = vec![step(0, 600.), step(20, 900.)];
        if return_step {
            points.push(step(40, 600.));
        }
        p.automation.lanes.push(Lane {
            target: "forge.filter1.cutoff".into(),
            points,
        });
        ForgeNode::prepare(map(120.), p, &[note(0, 0, 5000)]).unwrap()
    };
    // 25 frames/tick. The two offsets cancel exactly, so each 300 Hz
    // step takes 240 samples of 1.25 Hz. The second wrap starts on the
    // preceding target, even though the new voice must initialize afresh.
    let times: Vec<i64> = (0..1500).chain(0..1250).collect();
    let mut uninterrupted = make(true);
    let mut first = make(false);
    let mut second = make(false);
    let mut edited = make(true);
    let mut left = vec![0.; times.len()];
    let mut right = left.clone();
    alloc_guard::assert_no_alloc(|| {
        uninterrupted.render_with(&times, &mut left, &mut right, &mut Cancel);
        for (i, &at) in times.iter().enumerate() {
            if i == 739 {
                assert!(second.transfer_from(&mut first));
            } else if i == 1000 {
                assert!(edited.transfer_from(&mut second));
            }
            let node = match i {
                0..739 => &mut first,
                739..1000 => &mut second,
                _ => &mut edited,
            };
            let (mut l, mut r) = ([0.], [0.]);
            node.render_with(&[at], &mut l, &mut r, &mut Cancel);
            let expected = match at {
                500..=739 => 600. + (at - 499) as f32 * 1.25,
                740..=999 => 900.,
                1000..=1239 => 900. - (at - 999) as f32 * 1.25,
                _ => 600.,
            };
            assert!((node.cutoff_hz(0) - expected).abs() < 0.0001);
            assert_eq!(l[0].to_bits(), left[i].to_bits());
            assert_eq!(r[0].to_bits(), right[i].to_bits());
        }
    });
    assert!(left.iter().zip(right).any(|(l, r)| (l - r).abs() > 0.001));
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
