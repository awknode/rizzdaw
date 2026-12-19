//! LX-OFFSETS-52 / LX-DROP-53. Stage in 21e6bbcc's rizz-engine/tests
//! alongside breath.patch.json and common/. We supply ordered points after
//! host mapping: one channel-pressure parameter per instance, not per note.
//! This exercises the live engine, not VST3 queue delivery or hardware.
mod common;

use common::{SR, alloc_guard::is_installed, assert_no_alloc};
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::matrix::TrackInput;
use rizz_engine::{
    forge_live::{
        AdapterEvent, ControlHook, Generation, PRESSURE, flush_automation_params, patch_parameters,
        push_adapter,
    },
    forge_node::{ForgeNode, Hooks, LiveGate},
    forge_patch::RecipeBanks,
};
use std::sync::atomic::Ordering::Relaxed;

const PATCH: &str = include_str!("breath.patch.json");
const N: usize = 128;
const ON: AdapterEvent = AdapterEvent::NoteOn {
    sample: 0,
    channel: 0,
    pitch: 57,
    note_id: 7,
    velocity: 0.75,
};
type Lane = [f32; N];
type Stereo = [[f32; N]; 2];

fn instances<const COUNT: usize>() -> [Box<Generation>; COUNT] {
    assert!(is_installed());
    let mut banks = RecipeBanks::default();
    std::array::from_fn(|_| {
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, SR).unwrap();
        let node = ForgeNode::prepare(map, banks.bind(PATCH).unwrap(), &[]).unwrap();
        Box::new(Generation::prepared(node, N, patch_parameters(PATCH)))
    })
}

#[track_caller]
fn block(
    instance: &mut Generation,
    reset_epoch: u64,
    events: &[AdapterEvent],
    points: &[(i32, f64)],
    expected: Lane,
) -> Stereo {
    let state = &mut instance.render;
    let params = &instance.params.values;
    let mut pcm = [[0.; N]; 2];
    let mut lane = [0.; N];
    let rendered = assert_no_alloc(|| {
        state.apply_reset_generation(reset_epoch);
        state.automation.reset(params);
        for &(offset, value) in points {
            state.automation.push(PRESSURE, offset, value, N as i32);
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

        // Probe the same queue with a fresh cursor. The patch smooths DSP
        // targets, so output amplitude is not a sample-offset oracle.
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
    assert_eq!(lane, expected);
    assert_eq!(
        f64::from_bits(params[PRESSURE].load(Relaxed)),
        f64::from(expected[N - 1])
    );
    pcm
}

fn dense(lane: Lane) -> [(i32, f64); N] {
    std::array::from_fn(|i| (i as i32, f64::from(lane[i])))
}

#[test]
fn last_frame_target_ramps_but_next_first_frame_is_immediate() {
    let [mut sparse, mut reference, mut anchored] = instances::<3>();
    // Initial pressure is at virtual frame -1. To step only on the last
    // frame the sender must also anchor the penultimate frame.
    let ramp = std::array::from_fn(|i| (i + 1) as f32 / 128.);
    let mut step = [0.; N];
    step[127] = 1.;
    let a = block(&mut sparse, 0, &[ON], &[(127, 1.)], ramp);
    assert_eq!(a, block(&mut reference, 0, &[ON], &dense(ramp), ramp));
    assert_ne!(
        a,
        block(&mut anchored, 0, &[ON], &[(126, 0.), (127, 1.)], step)
    );

    let low = [0.25; N];
    let b = block(&mut sparse, 0, &[], &[(0, 0.25)], low);
    assert_eq!(b, block(&mut reference, 0, &[], &dense(low), low));
}

#[test]
fn coincident_points_use_first_for_approach_and_last_for_arrival_and_carry() {
    let [mut repeated, mut reference] = instances::<2>();
    let lane = std::array::from_fn(|i| if i < 63 { (i + 1) as f32 / 64. } else { 0.25 });
    let points = [(63, 1.), (63, 0.5), (63, 0.25)];
    assert_eq!(
        block(&mut repeated, 0, &[ON], &points, lane),
        block(&mut reference, 0, &[ON], &dense(lane), lane)
    );
    assert_eq!(
        block(&mut repeated, 0, &[], &[], [0.25; N]),
        block(&mut reference, 0, &[], &[(0, 0.25)], [0.25; N])
    );
    let edges = [(0, 0.), (0, 1.), (127, 1.), (127, 0.)];
    let mut pulse = [1.; N];
    pulse[127] = 0.;
    assert_eq!(
        block(&mut repeated, 0, &[], &edges, pulse),
        block(&mut reference, 0, &[], &dense(pulse), pulse)
    );
    assert_eq!(
        block(&mut repeated, 0, &[], &[], [0.; N]),
        block(&mut reference, 0, &[], &[(0, 0.)], [0.; N])
    );
}

#[test]
fn omitted_pressure_survives_same_id_retrigger_and_another_instances_zero() {
    let [mut missing, mut refreshed, mut cleared] = instances::<3>();
    for g in [&mut missing, &mut refreshed, &mut cleared] {
        block(g, 0, &[ON], &[(0, 1.)], [1.; N]);
        block(g, 0, &[], &[], [1.; N]);
    }
    let zero = block(&mut cleared, 0, &[ON], &[(0, 0.)], [0.; N]);
    let held = block(&mut missing, 0, &[ON], &[], [1.; N]);
    let gates = &missing.render.live_events;
    assert_eq!(gates.len(), 2);
    assert_eq!((gates[0].sample, gates[1].sample), (0, 0));
    assert_eq!(gates[0].gate, LiveGate::NoteOff { lane: 0 });
    assert!(matches!(gates[1].gate, LiveGate::NoteOn { lane: 0, .. }));
    assert_eq!(held, block(&mut refreshed, 0, &[ON], &[(0, 1.)], [1.; N]));
    assert_ne!(held, zero);
    assert_ne!(
        block(&mut cleared, 0, &[], &[], [0.; N]),
        block(&mut missing, 0, &[], &[], [1.; N])
    );
}

#[test]
fn processing_reset_retires_notes_but_resume_keeps_the_parameter_bank() {
    // Model the reset requested by setProcessing(false), applied on the
    // next running block. A transport playing-flag change alone isn't this.
    let [mut missing, mut refreshed, mut cleared] = instances::<3>();
    for g in [&mut missing, &mut refreshed, &mut cleared] {
        let attack = block(g, 0, &[ON], &[(0, 1.)], [1.; N]);
        assert!(attack.iter().flatten().any(|&x| x != 0.));
        let reset = block(g, 1, &[], &[], [1.; N]);
        // Allow the 1 ms transition at 48 kHz, not a continuing voice.
        assert!(reset.iter().all(|ch| ch[48..].iter().all(|&x| x == 0.)));
        assert!(!g.render.node.as_ref().unwrap().has_pending_tail());
        assert!(g.render.lanes.lane_note_id.iter().all(|&id| id == -1));
    }
    let resumed = block(&mut missing, 1, &[ON], &[], [1.; N]);
    assert_eq!(
        resumed,
        block(&mut refreshed, 1, &[ON], &[(0, 1.)], [1.; N])
    );
    assert_ne!(resumed, block(&mut cleared, 1, &[ON], &[(0, 0.)], [0.; N]));
    let held = block(&mut missing, 1, &[], &[], [1.; N]);
    assert!(held.iter().all(|ch| ch[48..].iter().any(|&x| x != 0.)));
}
