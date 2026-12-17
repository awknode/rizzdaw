use super::*;
use rizz_core::TempoBpm;

struct Step;
impl Hooks for Step {
    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        inputs[4].base_plain = 0.1;
        inputs[0].offset = -0.16;
    }
}

fn compare_block(pair: &mut [ForgeNode; 2], start: i64, frames: usize, held: usize) {
    let [fast, full] = pair;
    let before = fast.state.sustained_frames;
    let at = array::from_fn::<_, 512, _>(|i| start + i as i64);
    let (mut l, mut r, mut a, mut b) = ([0.; 512], [0.; 512], [0.; 512], [0.; 512]);
    crate::alloc_guard::assert_no_alloc(|| {
        fast.render(&at[..frames], &mut l[..frames], &mut r[..frames]);
        full.render_with(&at[..frames], &mut a[..frames], &mut b[..frames], &mut ());
    });
    assert_eq!(fast.state.sustained_frames - before, held, "frame {start}");
    assert_eq!(full.state.sustained_frames, 0);
    assert_eq!(l.map(f32::to_bits), a.map(f32::to_bits));
    assert_eq!(r.map(f32::to_bits), b.map(f32::to_bits));
    assert_eq!((fast.invalid_samples(), full.invalid_samples()), (0, 0));
    let (x, y) = (&fast.state.slots[0], &full.state.slots[0]);
    assert_eq!(x.id, y.id);
    assert_eq!(x.pending, y.pending);
    assert_eq!(x.pitch.to_bits(), y.pitch.to_bits());
    assert_eq!(x.values.map(f32::to_bits), y.values.map(f32::to_bits));
}

#[test]
fn four_phase_tails_and_short_scalar_blocks_preserve_stereo_on_reentry() {
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let notes = [36, 43].map(|key| CompiledNote {
        start: 0,
        off: 1536,
        lane: key - 36,
        key,
        velocity: 100,
        note_tick: 0,
    });
    let mut pair = array::from_fn(|_| {
        let mut patch = Patch::wobble();
        patch.voices.polyphony = 2;
        patch.oscillators[0].unison = 7;
        patch.oscillators[0].pos = 0.;
        patch.filter_enabled = [true, false];
        patch.envelopes[0].attack_s = 0.;
        patch.envelopes[0].decay_s = 0.001;
        ForgeNode::prepare(map, patch, &notes).unwrap()
    });
    compare_block(&mut pair, 0, 512, 0);
    let mut at = 512;
    for frames in [129, 1, 130, 2, 131, 3, 132, 7, 489] {
        compare_block(
            &mut pair,
            at,
            frames,
            if frames < 16 { 0 } else { frames - 1 },
        );
        at += frames as i64;
    }
    assert_eq!(at, 1536);
    compare_block(&mut pair, at, 128, 0);
}

#[test]
fn retarget_glide_boundary_then_unmute_across_a_compatible_swap() {
    // Both the rate and glide are powers of two. Glide reaches its exact
    // endpoint on the 256th sample, without accumulating rounding error.
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 65536).unwrap();
    let notes =
        [(0, 2048, 36, 70), (512, 1535, 48, 117)].map(|(start, off, key, velocity)| CompiledNote {
            start,
            off,
            lane: u8::from(start != 0),
            key,
            velocity,
            note_tick: start / 32,
        });
    let make = |second| {
        array::from_fn(|_| {
            let mut patch = Patch::wobble();
            patch.voices.mode = voice::Mode::Legato;
            patch.voices.glide_s = 1. / 256.;
            patch.voices.constant_rate = false;
            patch.filter_enabled = [true, false];
            patch.envelopes[0].attack_s = 0.;
            patch.envelopes[0].decay_s = 0.001;
            patch.levels[1] = second;
            ForgeNode::prepare(map, patch, &notes).unwrap()
        })
    };
    for prefix in [254, 255] {
        let mut pair = make(0.);
        compare_block(&mut pair, 0, 512, 0);
        let id = pair[0].state.slots[0].id.unwrap();
        compare_block(&mut pair, 512, prefix, 0);
        assert_eq!(pair[0].state.slots[0].id, Some(id));
        assert_eq!(pair[0].state.voices.settled_velocity(id), None);
        compare_block(
            &mut pair,
            512 + prefix as i64,
            32,
            if prefix == 255 { 31 } else { 0 },
        );
        assert_eq!(pair[0].state.voices.settled_velocity(id), Some(117. / 127.));
        compare_block(&mut pair, 544 + prefix as i64, 480 - prefix, 479 - prefix);

        let mut edited = make(0.4);
        for (new, old) in edited.iter_mut().zip(&mut pair) {
            assert!(new.transfer_from(old));
        }
        // The 328-step level ramp needs every sample including its last.
        compare_block(&mut edited, 1024, 327, 0);
        assert_ne!(edited[0].state.slots[0].pending & (1 << 5), 0);
        compare_block(&mut edited, 1351, 32, 31);
        assert_eq!(edited[0].state.slots[0].values[5], 0.4);
        compare_block(&mut edited, 1383, 153, 0); // Retarget at final frame.
        compare_block(&mut edited, 1536, 256, 0);
        assert_eq!(
            edited[0].state.voices.settled_velocity(id),
            Some(70. / 127.)
        );
        compare_block(&mut edited, 1792, 256, 255);
        compare_block(&mut edited, 2048, 32, 0);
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
                        let before = fast.state.sustained_frames;
                        fast.render(&at, &mut l, &mut r);
                        assert_eq!(fast.state.sustained_frames - before, 127);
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
