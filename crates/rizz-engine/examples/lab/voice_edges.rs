//! LX-NOTE-06 / LX-MOD-07: host callbacks through Forge's live voice path.
mod common;

use common::{SR, alloc_guard::is_installed, assert_no_alloc};
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::{
    matrix::TrackInput,
    params::DESCRIPTORS,
    voice::{Gate, VoiceId},
};
use rizz_engine::{
    forge_live::{
        AdapterEvent, ControlHook, PANIC, ParameterBank, RenderState, SUSTAIN, default_normalized,
        flush_automation_params, push_adapter,
    },
    forge_node::{CONTROLS, ForgeNode, Hooks, LiveGate, Patch},
};

// Observe the DSP generations, not just the adapter's lane bookkeeping. Keep
// the real control interpolation, oscillators, filters and envelopes running.
struct Trace<'a> {
    control: ControlHook<'a>,
    gates: &'a mut Vec<Gate>,
}

impl Hooks for Trace<'_> {
    fn gate(&mut self, event: Gate) {
        self.gates.push(event);
    }

    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        self.control.controls(inputs);
    }

    fn performance(&mut self) -> [f32; 3] {
        self.control.performance()
    }
}

struct Fixture {
    host: RenderState,
    bank: ParameterBank,
    node: ForgeNode,
    gates: Vec<Gate>,
}

impl Fixture {
    fn new(polyphony: u8) -> Self {
        assert!(is_installed());
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, SR).unwrap();
        let mut patch = Patch::wobble();
        patch.voices.polyphony = polyphony;
        patch.envelopes[0].release_s = 0.001;
        patch.routes.fill(None); // Isolate the host cutoff from the preset LFO.
        Self {
            host: RenderState::new(),
            bank: ParameterBank::new(std::array::from_fn(default_normalized)),
            node: ForgeNode::prepare(map, patch, &[]).unwrap(),
            gates: Vec::with_capacity(34),
        }
    }

    fn block<const N: usize>(
        &mut self,
        notes: &[AdapterEvent],
        points: &[(usize, i32, f64)],
    ) -> [[f32; N]; 2] {
        let r = &mut self.host;
        let frames = N as i32;
        let mut pcm = [[f32::NAN; N]; 2];
        assert_no_alloc(|| {
            self.gates.clear();
            r.adapter_events.clear();
            r.automation.reset(&self.bank.values);
            for &(index, offset, value) in points {
                r.automation.push(index, offset, value, frames);
            }
            for &event in notes {
                push_adapter(r, event);
            }
            r.sort_adapter_events();
            r.merge_and_convert(frames);
            let positions: [i64; N] = std::array::from_fn(|i| r.frame + i as i64);
            let [left, right] = &mut pcm;
            self.node.render_live(
                &positions,
                &r.live_events,
                left,
                right,
                &mut Trace {
                    control: ControlHook::new(&r.automation),
                    gates: &mut self.gates,
                },
            );
            r.frame += N as i64;
            r.finish_control_levels(frames);
            flush_automation_params(&self.bank.values, &r.automation, frames);
        });
        assert_eq!(r.dropped_events, 0);
        assert_eq!(self.node.invalid_samples(), 0);
        assert!(pcm.iter().flatten().all(|x| x.is_finite()));
        pcm
    }
}

fn on(sample: u32, channel: u8, note_id: i32) -> AdapterEvent {
    AdapterEvent::NoteOn {
        sample,
        channel,
        pitch: 60,
        note_id,
        velocity: 0.75,
    }
}

fn off(sample: u32, channel: u8, note_id: i32) -> AdapterEvent {
    AdapterEvent::NoteOff {
        sample,
        channel,
        pitch: 60,
        note_id,
    }
}

fn start(gate: Gate, lane: u8, victim: Option<VoiceId>) -> VoiceId {
    let Gate::Start { id, note, stolen } = gate else {
        panic!("expected attack, got {gate:?}")
    };
    assert_eq!((note.lane, stolen), (lane, victim));
    id
}

#[test]
fn lx_note_06_same_id_is_pedal_owned_on_one_channel_and_held_on_another() {
    let mut f = Fixture::new(8);
    // Pedal-down and key-up coincide on the very last frame.
    f.block::<64>(
        &[on(0, 0, 7), on(1, 15, 7), off(63, 0, 7)],
        &[(SUSTAIN, 63, 1.)],
    );
    assert_eq!(f.gates.len(), 2);
    let pedal = start(f.gates[0], 0, None);
    let held = start(f.gates[1], 1, None);

    // Same ID on both channels: one new lane, one in-place lane retrigger.
    f.block::<17>(&[on(0, 0, 7), on(16, 15, 7)], &[]);
    assert_eq!(f.gates.len(), 3);
    let new_key = start(f.gates[0], 2, None);
    assert_eq!(f.gates[1], Gate::Release(held));
    let other = start(f.gates[2], 1, None);

    f.block::<64>(&[off(0, 0, 7), off(1, 0, 7)], &[(SUSTAIN, 0, 0.)]);
    assert_eq!(f.gates, [Gate::Release(pedal), Gate::Release(new_key)]);
    assert!(f.node.has_pending_tail()); // Only channel 15 survives the 1 ms releases.
    f.block::<64>(&[off(0, 15, 7)], &[]);
    assert_eq!(f.gates, [Gate::Release(other)]);
    assert!(!f.node.has_pending_tail());
}

#[test]
fn lx_sustain_29_two_pedal_generations_end_after_their_own_release() {
    for overlap in [false, true] {
        let mut f = Fixture::new(32);
        let events = |attack: bool| {
            (0..16)
                .map(|i| {
                    let make = if attack { on } else { off };
                    make(i as u32, i % 4, i32::from(i))
                })
                .collect::<Vec<_>>()
        };
        for generation in 1..=2 {
            f.block::<127>(&events(true), &[(SUSTAIN, 0, 1.)]);
            assert_eq!(f.gates.len(), 16);
            f.block::<127>(&events(false), &[]);
            assert!(f.gates.is_empty());
            assert!(f.node.has_pending_tail());
            if generation == 2 || !overlap {
                f.block::<64>(&[], &[(SUSTAIN, 63, 0.)]);
                assert_eq!(f.gates.len(), if overlap { 32 } else { 16 });
                assert!(
                    f.gates
                        .iter()
                        .all(|event| matches!(event, Gate::Release(_)))
                );
                assert!(f.node.has_pending_tail());
                f.block::<64>(&[], &[]);
                assert!(!f.node.has_pending_tail());
                let silence = f.block::<64>(&[], &[]);
                assert_eq!(silence, [[0.; 64]; 2]);
            }
        }
    }
}

#[test]
fn lx_note_06_boundary_steal_stale_off_and_panic_during_the_crossfade() {
    for limit in [1, 8, 32] {
        let mut f = Fixture::new(limit);
        let chord: Vec<_> = (0..limit).map(|id| on(0, 0, i32::from(id))).collect();
        f.block::<128>(&chord, &[]);
        assert_eq!(f.gates.len(), chord.len());
        let oldest = start(f.gates[0], 0, None);

        // Equal ENV1 levels tie at slot zero. At 32 the adapter must also
        // evict its oldest lane before the DSP reclaims the released slot.
        let before = f.block::<13>(&[on(0, 0, 99), off(12, 0, 0)], &[]);
        let replacement = if limit == 32 {
            assert_eq!(f.gates.len(), 2);
            assert_eq!(f.gates[0], Gate::Release(oldest));
            start(f.gates[1], 0, Some(oldest))
        } else {
            assert_eq!(f.gates.len(), 1);
            start(f.gates[0], limit, Some(oldest))
        };
        assert_eq!(replacement.slot, oldest.slot);
        assert_ne!(replacement.generation, oldest.generation);

        // Panic owns one 1 ms transition from the *mixed* preceding sample,
        // including the still-running steal. Split it across callbacks.
        let first = f.block::<1>(&[], &[(PANIC, 0, 1.)]);
        assert_eq!(f.host.live_events.len(), 1);
        assert_eq!(f.host.live_events[0].gate, LiveGate::Panic);
        assert!(!f.node.has_pending_tail());
        let rest = f.block::<63>(&[], &[]);
        assert!(f.host.live_events.is_empty());
        assert!(before.iter().any(|ch| ch[12].abs() > 1e-6));
        for ch in 0..2 {
            for (i, &actual) in first[ch].iter().chain(&rest[ch]).enumerate() {
                let weight = (1. - (i + 1) as f64 / 48.).max(0.);
                assert_eq!(actual, (f64::from(before[ch][12]) * weight) as f32);
            }
        }
        let restarted = f.block::<64>(&[off(0, 0, 99), on(1, 0, 99)], &[]);
        assert_eq!(f.gates.len(), 1);
        start(f.gates[0], 0, None);
        assert!(restarted.iter().flatten().any(|x| x.abs() > 1e-6));
    }
}

#[test]
fn lx_mod_07_interrupted_cutoff_keeps_private_history_for_a_late_voice() {
    let cutoff = |at, hz| (0, at, DESCRIPTORS[0].normalize(hz).unwrap());
    let mut f = Fixture::new(8);
    let intro = f.block::<32>(&[on(0, 0, 1)], &[cutoff(0, 600.)]);
    let rise = f.block::<95>(&[], &[cutoff(0, 1800.)]);
    let late = f.block::<1>(&[on(0, 0, 2)], &[]);
    // 5 ms = 240 frames. After 96 steps of +5 Hz, voice 0 is at 1080
    // while the new voice initializes directly at the current target.
    let hz = |f: &Fixture| [f.node.cutoff_hz(0), f.node.cutoff_hz(1)];
    assert_eq!(hz(&f), [1080., 1800.]);
    let turn = f.block::<1>(&[], &[cutoff(0, 360.)]);
    assert_eq!(hz(&f), [1077., 1794.]);
    let fall = f.block::<238>(&[], &[]);
    assert_eq!(hz(&f), [363., 366.]);
    let end = f.block::<1>(&[], &[]);
    assert_eq!(hz(&f), [360., 360.]);

    // The unsplit host needs adjacent points to encode the same steps rather
    // than interpolating between them. Compare both channels at every sample.
    let reference = Fixture::new(8).block::<368>(
        &[on(0, 0, 1), on(127, 0, 2)],
        &[
            cutoff(0, 600.),
            cutoff(31, 600.),
            cutoff(32, 1800.),
            cutoff(127, 1800.),
            cutoff(128, 360.),
        ],
    );
    assert!(reference.iter().flatten().any(|x| x.abs() > 1e-6));
    for ch in 0..2 {
        let split = [
            &intro[ch][..],
            &rise[ch],
            &late[ch],
            &turn[ch],
            &fall[ch],
            &end[ch],
        ]
        .concat();
        assert_eq!(split, reference[ch]);
    }
}
