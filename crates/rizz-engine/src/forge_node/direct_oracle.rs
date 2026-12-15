//! Direct rendering must match a host which supplies no external motion.
use super::*;
use rizz_core::TempoBpm;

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
