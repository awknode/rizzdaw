//! LX-HOLD-62. Stage in 21e6bbcc's rizz-engine/tests beside breath.patch.json
//! and common/. Sustain and pressure are instance parameters after mapping;
//! channel, pitch and host ID identify keys, not separate pressure streams.
mod common;

use common::{SR, alloc_guard::is_installed, assert_no_alloc};
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::matrix::TrackInput;
use rizz_engine::{
    forge_live::{
        AdapterEvent, ControlHook, Generation, PRESSURE, SUSTAIN, flush_automation_params,
        patch_parameters, push_adapter,
    },
    forge_node::{ForgeNode, Hooks, LiveEvent, LiveGate},
    forge_patch::RecipeBanks,
};
use std::sync::atomic::Ordering::Relaxed;

const PATCH: &str = include_str!("breath.patch.json");
const N: usize = 128;
const HIGH: [f32; N] = [1.; N];
const REFRESH: &[(i32, f64)] = &[(0, 1.)];
type Stereo = [[f32; N]; 2];

fn on(sample: u32, channel: u8) -> AdapterEvent {
    AdapterEvent::NoteOn {
        sample,
        channel,
        pitch: 57,
        note_id: 7,
        velocity: 0.75,
    }
}

fn off(sample: u32, channel: u8, note_id: i32) -> AdapterEvent {
    AdapterEvent::NoteOff {
        sample,
        channel,
        pitch: 57,
        note_id,
    }
}

fn start(sample: u32, lane: u8) -> LiveEvent {
    LiveEvent {
        sample,
        gate: LiveGate::NoteOn {
            lane,
            key: 57,
            velocity: 0.75,
        },
    }
}

fn release(sample: u32, lane: u8) -> LiveEvent {
    LiveEvent {
        sample,
        gate: LiveGate::NoteOff { lane },
    }
}

#[track_caller]
fn block(
    instance: &mut Generation,
    events: &[AdapterEvent],
    pedal: &[(i32, f64)],
    pressure: &[(i32, f64)],
    expected: [f32; N],
    gates: &[LiveEvent],
) -> Stereo {
    let state = &mut instance.render;
    let params = &instance.params.values;
    let mut pcm = [[0.; N]; 2];
    let mut lane = [0.; N];
    let rendered = assert_no_alloc(|| {
        state.automation.reset(params);
        for (index, points) in [(SUSTAIN, pedal), (PRESSURE, pressure)] {
            for &(offset, value) in points {
                state.automation.push(index, offset, value, N as i32);
            }
        }
        flush_automation_params(params, &state.automation, N as i32);
        state.adapter_events.clear();
        for &event in events {
            push_adapter(state, event);
        }
        state.sort_adapter_events();
        state.merge_and_convert(N as i32);
        let [left, right] = &mut pcm;
        let ok = state.render_live_block(state.frame, left, right);
        state.finish_control_levels(N as i32);

        let mut hook = ControlHook::new(&state.automation);
        let mut inputs = [TrackInput {
            sample: 0,
            base_plain: 0.,
            offset: 0.,
        }; 7];
        for value in &mut lane {
            hook.controls(&mut inputs);
            *value = hook.performance()[2];
        }
        ok
    });
    assert!(rendered);
    assert_eq!(state.dropped_events, 0);
    assert_eq!(state.node.as_ref().unwrap().invalid_samples(), 0);
    assert!(pcm.iter().flatten().all(|x| x.is_finite()));
    assert_eq!(state.live_events.as_slice(), gates);
    assert_eq!(lane, expected);
    assert_eq!(
        f64::from_bits(params[PRESSURE].load(Relaxed)),
        f64::from(expected[N - 1])
    );
    pcm
}

fn pedal_held() -> [Box<Generation>; 3] {
    assert!(is_installed());
    let mut banks = RecipeBanks::default();
    std::array::from_fn(|_| {
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, SR).unwrap();
        let node = ForgeNode::prepare(map, banks.bind(PATCH).unwrap(), &[]).unwrap();
        let mut g = Box::new(Generation::prepared(node, N, patch_parameters(PATCH)));
        // Pedal down at key-up: the control must win the same-sample tie.
        block(
            &mut g,
            &[on(0, 0), off(96, 0, 7)],
            &[(96, 1.)],
            REFRESH,
            HIGH,
            &[start(0, 0)],
        );
        let held = block(&mut g, &[], &[], &[], HIGH, &[]);
        assert!(held.iter().flatten().any(|&x| x != 0.));
        assert!(g.render.lanes.sustain && g.render.lanes.sustained[0]);
        g
    })
}

#[test]
fn pedal_up_releases_the_voice_but_does_not_zero_pressure() {
    let [mut sparse, mut refreshed, mut cleared] = pedal_held();
    let up = [(63, 0.)];
    let gates = [release(63, 0)];
    let a = block(&mut sparse, &[], &up, &[], HIGH, &gates);
    assert_eq!(a, block(&mut refreshed, &[], &up, REFRESH, HIGH, &gates));

    // Anchor the preceding sample so that the reset cannot ramp into the hold.
    let mut step = HIGH;
    step[63..].fill(0.);
    let b = block(&mut cleared, &[], &up, &[(62, 1.), (63, 0.)], step, &gates);
    for (pressed, reset) in a.iter().zip(&b) {
        assert_eq!(pressed[..63], reset[..63]);
    }
    assert_ne!(a, b);
    let tail = block(&mut sparse, &[], &[], &[], HIGH, &[]);
    assert!(tail.iter().flatten().any(|&x| x != 0.));
    assert_eq!(tail, block(&mut refreshed, &[], &[], REFRESH, HIGH, &[]));
    assert_ne!(tail, block(&mut cleared, &[], &[], &[], [0.; N], &[]));
    for g in [&sparse, &refreshed, &cleared] {
        assert!(!g.render.lanes.sustain);
        assert!(g.render.lanes.lane_note_id.iter().all(|&id| id == -1));
        assert!(g.render.node.as_ref().unwrap().has_pending_tail());
    }

    // A released lane is not proof that its DSP voice stopped. Give Breath
    // 1.5 seconds to drain, still holding pressure in the first two banks.
    for _ in 0..72_000_usize.div_ceil(N) {
        let tail = block(&mut sparse, &[], &[], &[], HIGH, &[]);
        assert_eq!(tail, block(&mut refreshed, &[], &[], REFRESH, HIGH, &[]));
        block(&mut cleared, &[], &[], &[], [0.; N], &[]);
    }
    for g in [&sparse, &refreshed, &cleared] {
        assert!(!g.render.node.as_ref().unwrap().has_pending_tail());
    }
}

#[test]
fn reused_id_and_matching_key_on_another_channel_share_pressure_not_releases() {
    let [mut sparse, mut refreshed, mut cleared] = pedal_held();
    // Lane 0 belongs to the pedal. Reuse the exact key/ID, then the same
    // pitch and ID on channel 1. Neither attack may cut off a previous lane.
    let attacks = [on(0, 0), on(31, 1)];
    let up = [(127, 0.)];
    let gates = [start(0, 1), start(31, 2), release(127, 0)];
    let a = block(&mut sparse, &attacks, &up, &[], HIGH, &gates);
    assert_eq!(
        a,
        block(&mut refreshed, &attacks, &up, REFRESH, HIGH, &gates)
    );
    assert_ne!(
        a,
        block(&mut cleared, &attacks, &up, &[(0, 0.)], [0.; N], &gates)
    );

    // Wrong channel and wrong ID are inert. Release the newer channel first
    // to catch routing by ID alone, then release the original channel's key.
    let offs = [off(0, 2, 7), off(7, 0, 8), off(29, 1, 7), off(95, 0, 7)];
    let gates = [release(29, 2), release(95, 1)];
    let b = block(&mut sparse, &offs, &[], &[], HIGH, &gates);
    assert_eq!(b, block(&mut refreshed, &offs, &[], REFRESH, HIGH, &gates));
    assert_ne!(b, block(&mut cleared, &offs, &[], &[], [0.; N], &gates));
    for g in [&sparse, &refreshed, &cleared] {
        assert!(g.render.lanes.sustained.iter().all(|&held| !held));
        assert!(g.render.lanes.lane_note_id.iter().all(|&id| id == -1));
    }
}
