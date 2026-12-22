//! Test-only: voices with local sources may still agree on the complete
//! cutoff offset, e.g. an envelope cohort or equal-velocity chord.
use super::*;
use std::cell::Cell;

impl ForgeNode {
    pub(crate) fn probe_local_cutoff(&mut self, enabled: bool) -> bool {
        self.dependencies.probe_local_cutoff = enabled;
        self.dependencies.local[0]
    }
}

// One last sum and *unsmoothed* target per cutoff per ControlFrame. Thus
// base and taper are invariant, including across edits to the next sample.
// Cell is local to the serial voice loop; no state follows a gate or swap.
#[derive(Default)]
pub(super) struct Memo(Cell<Option<(u64, f64)>>);

impl Memo {
    #[inline]
    pub(super) fn target(
        &self,
        dest: &Destination,
        input: TrackInput,
        routes: &[Option<Route>; 16],
        mut mask: u16,
        sources: &Sources,
    ) -> Option<(f64, bool)> {
        // Same order, widening, via and finite checks as Matrix::target_value.
        let mut sum = input.offset;
        while mask != 0 {
            let index = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            if let Some(route) = routes[index] {
                let delta = f64::from(sources.read(route.source))
                    * f64::from(route.depth)
                    * f64::from(route.via.map_or(1., |s| sources.read(s)));
                if delta.is_finite() {
                    sum += delta;
                }
            }
        }
        let key = sum.to_bits();
        if let Some((previous, value)) = self.0.get()
            && previous == key
        {
            return Some((value, true));
        }
        let value = Matrix::resolve(dest, input.base_plain, sum)?;
        self.0.set(Some((key, value)));
        Some((value, false))
    }
}

#[test]
fn local_cutoff_common_targets_keep_different_release_and_attack_ramps() {
    let mut patch = Patch::wobble();
    for i in 0..2 {
        patch.routes[i] = Some(Route {
            source: Source::Pressure,
            via: Some(Source::Velocity),
            dest: ParamId(i as u16),
            depth: -0.25,
        });
    }
    let mut node = ForgeNode::prepare(
        ConstantTempoMap::new(rizz_core::TempoBpm::DEFAULT, 48000).unwrap(),
        patch,
        &[],
    )
    .unwrap();
    assert!(node.probe_local_cutoff(true));
    let on = |lane| LiveGate::NoteOn {
        lane,
        key: 48 + lane,
        velocity: 0.75,
    };
    crate::alloc_guard::assert_no_alloc(|| {
        node.live_gate(on(0), 0, &mut ());
        node.sample(0, &mut (), ALL_TARGETS);
        node.live_gate(LiveGate::NoteOff { lane: 0 }, 1, &mut ());
        node.live_gate(on(1), 1, &mut ());
        let mut frame = node.controls(1, &mut ());
        frame.performance[2] = 1.;
        let caches = frame.local_cutoff.as_ref().unwrap();
        let state = &mut *node.state;
        assert!(state.slots[0].released && !state.slots[1].released);
        for slot in &mut state.slots[..2] {
            slot.modulate(
                &node.patch,
                &node.targets,
                &frame,
                &node.dependencies,
                &state.last_targets,
                ALL_TARGETS,
            );
            for (i, cache) in caches.iter().enumerate() {
                let expected = Matrix::target_value(
                    &node.targets[i],
                    frame.inputs[i],
                    &node.patch.routes,
                    |s| slot.sources.read(s),
                )
                .unwrap();
                // A silent fallback to the old evaluation leaves no entry.
                assert_eq!(cache.0.get().unwrap().1.to_bits(), expected.to_bits());
                if slot.released {
                    assert!(slot.values[i] > expected as f32);
                } else {
                    assert_eq!(slot.values[i].to_bits(), (expected as f32).to_bits());
                }
            }
        }
    });
}

#[test]
fn local_cutoff_exact_sum_order_via_and_frame_lifetime() {
    let mut patch = Patch::wobble();
    // (+1 + tiny) - 1 rounds to zero; (+1 - 1) + tiny does not.
    for (i, source, via, depth) in [
        (0, Source::Constant, None, 1.),
        (3, Source::Wheel, Some(Source::Pressure), 1.),
        (9, Source::Constant, None, -1.),
        (15, Source::Bend, None, 1.),
    ] {
        patch.routes[i] = Some(Route {
            source,
            via,
            dest: ParamId(0),
            depth,
        });
    }
    let mut node = ForgeNode::prepare(
        ConstantTempoMap::new(rizz_core::TempoBpm::DEFAULT, 48000).unwrap(),
        patch,
        &[],
    )
    .unwrap();
    assert!(node.probe_local_cutoff(true));
    let dest = &node.targets[0];
    let routes = &node.patch.routes;
    let mask = node.dependencies.routes[0];
    let mut sources = Sources::default();
    crate::alloc_guard::assert_no_alloc(|| {
        for (sample, base) in [(0, 800.), (1, 1234.)] {
            let mut frame = node.controls(sample, &mut ());
            frame.inputs[0].base_plain = base;
            let input = frame.inputs[0];
            let cache = &frame.local_cutoff.as_ref().unwrap()[0];
            for (wheel, pressure, bend, hit) in [
                (0., 0., 0., false),
                (1e-20, 1., 0., true),
                (1., f32::NAN, 0., true),
                (0.5, 0.25, 0., false),
                (0.25, 0.5, 0., true),
                // Distinct f64 sums with identical f32 representations.
                (0.25, 0.5, 1e-10, false),
                (0.25, 0.5, 1e-10, true),
                (0., 0., 0., false),
            ] {
                sources.wheel = wheel;
                sources.pressure = pressure;
                sources.bend = bend;
                let expected = Matrix::target_value(dest, input, routes, |s| sources.read(s));
                let (actual, reused) = cache.target(dest, input, routes, mask, &sources).unwrap();
                assert_eq!(actual.to_bits(), expected.unwrap().to_bits());
                assert_eq!(reused, hit);
            }
        }
    });
}
