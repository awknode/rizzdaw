use super::*;
use rizz_core::TempoBpm;

struct Step;
impl Hooks for Step {
    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        inputs[4].base_plain = 0.1;
        inputs[0].offset = -0.16;
    }
}

#[test]
fn held_matches_full_refresh_through_host_changes_steal_release_and_wrap() {
    assert!(crate::alloc_guard::is_installed());
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let notes =
        [(0, 2030, 36), (70, 2250, 43), (1760, 2230, 45)].map(|(start, off, key)| CompiledNote {
            start,
            off,
            lane: key - 36,
            key,
            velocity: 80 + key,
            note_tick: start / 25,
        });
    for (lanes, moving) in [(1, true), (7, true), (3, false)] {
        let make = || {
            let mut patch = Patch::wobble();
            patch.voices.polyphony = 2;
            patch.oscillators[0].unison = lanes;
            patch.filter_enabled = [true, false];
            patch.envelopes[0].attack_s = 0.;
            patch.envelopes[0].decay_s = 0.001;
            if !moving {
                patch.routes.fill(None);
            }
            ForgeNode::prepare(map, patch, &notes).unwrap()
        };
        let (mut fast, mut full) = (make(), make());
        crate::alloc_guard::assert_no_alloc(|| {
            for block in 0..24 {
                let at = array::from_fn::<_, 128, _>(|i| (block * 128 + i as i64) % 2381);
                let (mut l, mut r, mut a, mut b) = ([0.; 128], [0.; 128], [0.; 128], [0.; 128]);
                if block == 6 {
                    fast.render_with(&at, &mut l, &mut r, &mut Step);
                    full.render_with(&at, &mut a, &mut b, &mut Step);
                } else {
                    if block == 4 || block == 11 {
                        assert!(fast.held_gains().is_some());
                        assert!(fast.render_held(&at, &mut l, &mut r));
                        assert!(l.iter().any(|x| x.abs() > 0.0001));
                    } else {
                        fast.render(&at, &mut l, &mut r);
                    }
                    full.render_with(&at, &mut a, &mut b, &mut ());
                }
                assert_eq!(l.map(f32::to_bits), a.map(f32::to_bits));
                assert_eq!(r.map(f32::to_bits), b.map(f32::to_bits));
                assert_eq!((fast.invalid_samples(), full.invalid_samples()), (0, 0));
                for (x, y) in fast.state.slots.iter().zip(&full.state.slots) {
                    assert_eq!(x.values.map(f32::to_bits), y.values.map(f32::to_bits));
                    assert_eq!(x.pending, y.pending);
                    assert_eq!(x.id, y.id);
                }
            }
        });
    }
}
