//! Compare direct and hosted paths, including controls across state transfers.
use super::*;
use rizz_core::TempoBpm;

#[test]
fn driven_stereo_low_matches_generic_across_hosted_cutoff_swap() {
    struct Steps {
        next: i64,
    }
    impl Hooks for Steps {
        fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
            assert_eq!(inputs[0].sample, self.next);
            inputs[0].offset = [0., 0.09, -0.12, 0.04][(self.next / 48) as usize % 4];
            self.next += 1;
        }
    }

    assert!(crate::alloc_guard::is_installed());
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let notes = [(0, 36, 115), (100, 43, 61)].map(|(start, key, velocity)| CompiledNote {
        start,
        off: 900,
        lane: u8::from(start != 0),
        key,
        velocity,
        note_tick: start / 25,
    });
    for via in [None, Some(Source::Velocity)] {
        let node = |cutoff| {
            let mut patch = Patch::wobble();
            patch.filter_enabled = [true, false];
            patch.filters[0].cutoff_hz = cutoff;
            patch.filters[0].drive_db = 12.;
            patch.oscillators[0].unison = 5;
            patch.oscillators[0].spread = 1.;
            patch.routes[0] = Some(Route {
                source: Source::Constant,
                via,
                dest: ParamId(0),
                depth: 0.13,
            });
            ForgeNode::prepare(map, patch, &notes).unwrap()
        };
        let make = |cutoff| {
            let fast = node(cutoff);
            let mut generic = node(cutoff);
            assert_eq!(fast.dependencies.local[0], via.is_some());
            assert!(fast.dependencies.low.is_some());
            assert!(generic.dependencies.low.take().is_some());
            [fast, generic]
        };
        let mut old = make(700.);
        let mut edited = make(2400.);
        let mut hooks = [Steps { next: 0 }, Steps { next: 0 }];
        crate::alloc_guard::assert_no_alloc(|| {
            for block in 0..2 {
                if block == 1 {
                    for (dst, src) in edited.iter_mut().zip(&mut old) {
                        assert!(dst.transfer_from(src));
                    }
                }
                let [fast, generic] = if block == 0 { &mut old } else { &mut edited };
                let at = array::from_fn::<_, 192, _>(|i| block * 192 + i as i64);
                let (mut l, mut r, mut a, mut b) = ([0.; 192], [0.; 192], [0.; 192], [0.; 192]);
                fast.render_with(&at, &mut l, &mut r, &mut hooks[0]);
                generic.render_with(&at, &mut a, &mut b, &mut hooks[1]);
                assert_eq!(l.map(f32::to_bits), a.map(f32::to_bits));
                assert_eq!(r.map(f32::to_bits), b.map(f32::to_bits));
                assert!(l.iter().zip(r).any(|(&x, y)| (x - y).abs() > 0.0001));
                assert!(l.iter().any(|x| x.abs() > 0.0001));
                assert!(r.iter().any(|x| x.abs() > 0.0001));
                assert_eq!((fast.invalid_samples(), generic.invalid_samples()), (0, 0));
                // Even without a local via the second gate snapped to a new
                // target mid-ramp. Shared targets cannot stand in for actual Hz.
                assert_ne!(fast.state.slots[0].values[0], fast.state.slots[1].values[0]);
                for j in 0..2 {
                    assert_eq!(
                        fast.state.slots[j].values[0].to_bits(),
                        generic.state.slots[j].values[0].to_bits()
                    );
                    assert!(!fast.state.slots[j].matrix[0].settled(&fast.targets[0]));
                }
            }
            assert_eq!(hooks.map(|h| h.next), [384; 2]);
        });
    }
}

struct Override;

impl Hooks for Override {
    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        inputs[1].base_plain = 980.;
        inputs[2].offset = -0.3;
        inputs[4].base_plain = 0.25;
        inputs[6].base_plain = 0.012;
    }
}

#[test]
fn direct_targets_follow_host_handover_and_live_base_edits() {
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let make = |level, local| {
        let mut patch = Patch::wobble();
        patch.levels[0] = level;
        patch.oscillators[0].pos = 0.5; // Override moves to 0.2 instead of clamping at zero.
        if local {
            patch.routes[1] = Some(Route {
                source: Source::Env(1),
                via: Some(Source::Lfo(1)),
                dest: ParamId(3),
                depth: -0.18,
            });
        } else {
            patch.routes.fill(None);
        }
        let notes = [0, 93, 331].map(|start| CompiledNote {
            start,
            off: start + 500,
            lane: (start % 5) as u8,
            key: 36 + (start % 7) as u8,
            velocity: 110,
            note_tick: start / 25,
        });
        ForgeNode::prepare(map, patch, &notes).unwrap()
    };
    for local in [false, true] {
        let mut direct = make(0.75, local);
        let mut host = make(0.75, local);
        let mut edited = make(0.37, local);
        let mut reference = make(0.37, local);
        crate::alloc_guard::assert_no_alloc(|| {
            let mut left = [0.; 480];
            let mut right = [0.; 480];
            let mut expected_l = left;
            let mut expected_r = right;
            for block in 0..5 {
                if block == 2 {
                    assert!(edited.transfer_from(&mut direct));
                    assert!(reference.transfer_from(&mut host));
                    std::mem::swap(&mut direct, &mut edited);
                    std::mem::swap(&mut host, &mut reference);
                }
                let positions = std::array::from_fn::<_, 480, _>(|i| {
                    let at = i as i64;
                    match block {
                        0 => at,
                        1 => at + 480,
                        2 => (at + 960) % 1193,
                        3 => at + 247,
                        _ => at - 17,
                    }
                });
                if block == 0 || block == 3 {
                    direct.render_with(&positions, &mut left, &mut right, &mut Override);
                    host.render_with(&positions, &mut expected_l, &mut expected_r, &mut Override);
                    assert_eq!(direct.state.slots[0].values[2], 0.2);
                } else {
                    direct.render(&positions, &mut left, &mut right);
                    host.render_with(&positions, &mut expected_l, &mut expected_r, &mut ());
                }
                assert_eq!(left.map(f32::to_bits), expected_l.map(f32::to_bits));
                assert_eq!(right.map(f32::to_bits), expected_r.map(f32::to_bits));
                for (a, b) in direct.state.slots.iter().zip(host.state.slots.iter()) {
                    assert_eq!(a.values.map(f32::to_bits), b.values.map(f32::to_bits));
                    assert_eq!(a.pending, b.pending);
                }
            }
        });
    }
}

fn held(level: f32, routed: bool) -> ForgeNode {
    let mut patch = Patch::wobble();
    patch.levels[0] = level;
    patch.routes[0] = routed.then_some(Route {
        source: Source::Lfo(1),
        via: None,
        dest: ParamId(4),
        depth: 0.25,
    });
    let note = CompiledNote {
        start: 0,
        off: 8000,
        lane: 0,
        key: 48,
        velocity: 110,
        note_tick: 0,
    };
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    ForgeNode::prepare(map, patch, &[note]).unwrap()
}

#[test]
fn host_refreshes_unrouted_level_inside_block() {
    struct Step;
    impl Hooks for Step {
        fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
            if inputs[4].sample >= 1 {
                inputs[4].base_plain = 0.25;
            }
        }
    }
    let mut block = held(0.75, false);
    let mut scalar = held(0.75, false);
    let positions = array::from_fn::<_, 121, _>(|i| i as i64);
    crate::alloc_guard::assert_no_alloc(|| {
        let (mut l, mut r) = ([0.; 121], [0.; 121]);
        block.render_with(&positions, &mut l, &mut r, &mut Step);
        for (i, at) in positions.into_iter().enumerate() {
            let (mut a, mut b) = ([0.], [0.]);
            scalar.render_with(&[at], &mut a, &mut b, &mut Step);
            assert_eq!(
                [l[i], r[i]].map(f32::to_bits),
                [a[0], b[0]].map(f32::to_bits)
            );
        }
        // Frame zero snaps to 0.75; frames 1..=120 cover half of 5 ms.
        assert_eq!(block.state.slots[0].values[4], 0.5);
        assert!(l.iter().any(|x| x.abs() > 0.0001));
        assert_eq!((block.invalid_samples(), scalar.invalid_samples()), (0, 0));
    });
}

#[test]
fn first_direct_frame_replaces_negative_zero_target() {
    struct NegativeZero;
    impl Hooks for NegativeZero {
        fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
            inputs[2].base_plain = -0.;
        }
    }
    let mut node = held(0.75, false);
    crate::alloc_guard::assert_no_alloc(|| {
        node.render_with(&[0], &mut [0.], &mut [0.], &mut NegativeZero);
        assert_eq!(node.state.slots[0].values[2].to_bits(), (-0f32).to_bits());
        node.render(&[1], &mut [0.], &mut [0.]);
        assert_eq!(node.state.last_targets[2].map(f64::to_bits), Some(0));
        assert_ne!(node.state.slots[0].pending & (1 << 2), 0);
        let rest = array::from_fn::<_, 239, _>(|i| 2 + i as i64);
        node.render(&rest, &mut [0.; 239], &mut [0.; 239]);
        assert_eq!(node.state.slots[0].values[2].to_bits(), 0);
        assert_eq!(node.state.slots[0].pending & (1 << 2), 0);
    });
}

fn compare<const N: usize>(direct: &mut ForgeNode, host: &mut ForgeNode, start: i64) {
    let at = array::from_fn::<_, N, _>(|i| start + i as i64);
    let (mut l, mut r, mut a, mut b) = ([0.; N], [0.; N], [0.; N], [0.; N]);
    direct.render(&at, &mut l, &mut r);
    host.render_with(&at, &mut a, &mut b, &mut ());
    assert_eq!(l.map(f32::to_bits), a.map(f32::to_bits));
    assert_eq!(r.map(f32::to_bits), b.map(f32::to_bits));
    assert_eq!((direct.invalid_samples(), host.invalid_samples()), (0, 0));
    if N > 1 {
        assert!(l.iter().any(|x| x.abs() > 0.0001));
    }
}

#[test]
fn held_level_finishes_on_step_240_then_new_route_chases() {
    let mut original = held(0.75, false);
    let mut baseline = held(0.75, false);
    let mut direct = held(0.25, false);
    let mut host = held(0.25, false);
    let mut routed = held(0.25, true);
    let mut reference = held(0.25, true);
    crate::alloc_guard::assert_no_alloc(|| {
        compare::<256>(&mut original, &mut baseline, 1504);
        assert!(direct.transfer_from(&mut original));
        assert!(host.transfer_from(&mut baseline));
        compare::<239>(&mut direct, &mut host, 1760);
        let slot = &direct.state.slots[0];
        assert_ne!(slot.pending & (1 << 4), 0);
        assert_eq!(slot.values[4], 121. / 480.);
        compare::<1>(&mut direct, &mut host, 1999);
        assert_eq!(direct.state.slots[0].pending & (1 << 4), 0);
        assert_eq!(direct.state.slots[0].values[4], 0.25);
        assert!(!routed.transfer_from(&mut direct));
        assert!(!reference.transfer_from(&mut host));
        // 1/8T at 120 BPM spans 8000 frames. Chase snaps at the sine peak.
        compare::<1>(&mut routed, &mut reference, 2000);
        assert_eq!(routed.state.slots[0].values[4], 0.5);
        compare::<256>(&mut routed, &mut reference, 2001);
        assert!(routed.state.slots[0].values[4] < 0.5);
    });
}
