use super::*;
use rizz_core::TempoBpm;
use rizz_dsp::forge::lfo::Modulator;

#[test]
fn shared_sine_matches_scalar_bits_at_absolute_grid_edges() {
    let template = Patch::wobble();
    for (rate, bpm) in [(44100, 137.25), (48000, 120.), (96000, 20.), (192000, 999.)] {
        let map = ConstantTempoMap::new(TempoBpm::new(bpm).unwrap(), rate).unwrap();
        for feel in [Feel::Straight, Feel::Dotted, Feel::Triplet] {
            for denominator in [1, 2, 4, 8, 16, 32, 64] {
                let division = Division::new(denominator, feel).unwrap();
                let mut patch = Patch::defaults(template.tables.clone());
                patch.routes = template.routes;
                patch.global[0] = true;
                patch.lfos[0].rate = Rate::Sync(division);
                let node = ForgeNode::prepare(map, patch, &[]).unwrap();
                assert!(node.dependencies.sine_ticks[0] > 0.);
                let edge = division.frames(bpm, rate).unwrap();
                crate::alloc_guard::assert_no_alloc(|| {
                    let check = |at| {
                        let frame = node.controls(at, &mut ());
                        let scalar = Lfo::value(frame.clock, &node.patch.lfos[0]);
                        assert_eq!(frame.shared[0].to_bits(), scalar.to_bits());
                    };
                    for center in [0, edge / 2, edge, 1 << 53, i64::MAX - 1, edge, 0] {
                        for delta in -1..=1 {
                            check(center + delta);
                        }
                    }
                    if rate == 48000 && denominator == 8 && feel == Feel::Triplet {
                        for at in 0..=16000 {
                            check(at);
                        }
                        assert_eq!(
                            node.controls(-1, &mut ()).shared[0].to_bits(),
                            (-0f32).to_bits()
                        );
                        assert_eq!(node.controls(8000, &mut ()).shared[0].to_bits(), 0);
                    }
                });
            }
        }
    }
}

fn patterned(patch: &mut Patch) {
    let pattern = serde_json::json!({"steps":[{"length":"1/4","rate":"1/16"}]});
    patch.patterns[0] = Some(Box::new(
        crate::modulators::rate_pattern(&pattern, "lfo1.pattern").unwrap(),
    ));
}

#[test]
fn nondefault_clocks_stay_scalar() {
    let changes: [fn(&mut Patch); 10] = [
        patterned,
        |p| p.global[0] = false,
        |p| {
            p.global[0] = false;
            p.lfos[0].origin = Origin::Note;
        },
        |p| p.lfos[0].shape = Shape::Triangle,
        |p| p.lfos[0].rate = Rate::FreeHz(6.),
        |p| p.lfos[0].fine = 1f64.next_up(),
        |p| p.lfos[0].phase_deg = 360.,
        |p| p.lfos[0].delay_bars = 0.001,
        |p| p.lfos[0].fade_bars = 0.125,
        |p| p.lfos[0].bipolar = false,
    ];
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    for change in changes {
        let mut patch = Patch::wobble();
        change(&mut patch);
        let node = ForgeNode::prepare(map, patch, &[]).unwrap();
        assert_eq!(node.dependencies.sine_ticks, [0.; 4]);
        for at in [1, 513, 7999, 8000, 101] {
            let frame = node.controls(at, &mut ());
            let expected = if node.patch.global[0] {
                node.patch.lfo(0, frame.clock, frame.grid)
            } else {
                0.
            };
            assert_eq!(frame.shared[0].to_bits(), expected.to_bits());
        }
    }
}

#[test]
fn shared_sine_swaps_follow_new_fine_pattern_and_route() {
    let make = |edit: fn(&mut Patch)| {
        let mut patch = Patch::wobble();
        edit(&mut patch);
        let note = CompiledNote {
            start: 0,
            off: 24000,
            lane: 0,
            key: 36,
            velocity: 100,
            note_tick: 0,
        };
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
        ForgeNode::prepare(map, patch, &[note]).unwrap()
    };
    let mut fast = make(|_| {});
    let mut scalar = make(|_| {});
    scalar.dependencies.sine_ticks.fill(0.);
    let edits: [fn(&mut Patch); 6] = [
        |_| {},
        // Changing the base keeps voice and clock history but retargets
        // the moving filter during the first cycle after the handover.
        |p| p.filters[0].cutoff_hz = 1777.,
        |p| p.lfos[0].fine = 1.25,
        patterned,
        |p| {
            p.routes[0] = Some(Route {
                source: Source::Constant,
                via: Some(Source::Lfo(2)),
                dest: ParamId(0),
                depth: 0.32,
            });
        },
        |_| {},
    ];
    for (index, edit) in edits.into_iter().enumerate() {
        let mut next = make(edit);
        let mut reference = make(edit);
        reference.dependencies.sine_ticks.fill(0.);
        if index == 4 {
            assert_eq!(next.dependencies.sine_ticks, [0., 320., 0., 0.]);
        }
        crate::alloc_guard::assert_no_alloc(|| {
            for at in (0..257).chain(7900..8113).chain(0..257) {
                if at == 8000 {
                    assert_eq!(next.transfer_from(&mut fast), index < 2);
                    assert_eq!(reference.transfer_from(&mut scalar), index < 2);
                    std::mem::swap(&mut fast, &mut next);
                    std::mem::swap(&mut scalar, &mut reference);
                }
                let render = |node: &mut ForgeNode| {
                    let mut l = [0.];
                    let mut r = [0.];
                    node.render(&[at], &mut l, &mut r);
                    [l[0], r[0], node.cutoff_hz(0)].map(f32::to_bits)
                };
                assert_eq!(render(&mut fast), render(&mut scalar));
            }
        });
    }
}
