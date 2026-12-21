//! Studio MIDI events vs the host-neutral side of the VST3 processor at
//! 6fabb945. No COM, plugin loading, editor echoes or generation changes.
use super::*;
use crate::forge_live::{ControlState, Generation, ParameterBank, flush_automation_params};
use std::sync::Arc;

const RATE: u32 = 48_000;
const STEP: usize = 6_000; // sixteenth at 120 BPM
const END: usize = 32 * STEP;
const MAX_BLOCK: usize = 511;
const SOUND: &str = r#"{
    "version":1,
    "set":{"osc1.unison":3,"osc1.detune":0.12,"osc1.spread":0.88,"osc1.random":0.42},
    "route":[{"slot":1,"source":"pressure","dest":"osc1.level","depth":-0.35}]
}"#;

// 50250b8e examples/lab/performance.rs, "pedal": the second D stays
// physically held over the first pedal lift. Distinct IDs for both strikes.
fn phrase(base: usize, frames: usize, events: &mut Vec<Event>) {
    let block = base..base + frames;
    events.clear();
    for (step, on) in [(1, true), (12, false), (16, true), (25, false)] {
        let at = step * STEP;
        if block.contains(&at) {
            events.push(Event::Sustain {
                sample: (at - base) as u32,
                on,
            });
        }
    }
    // Overlay the anchored last-frame step and first-frame return from
    // lab/pressure_carry.rs, then change pressure inside held chords.
    for (at, value) in [(127, 1.), (128, 0.25), (40_097, 0.75), (109_013, 0.)] {
        if block.contains(&at) {
            events.push(Event::Pressure {
                sample: (at - base) as u32,
                value,
            });
        }
    }
    for (id, (on, off, pitch, velocity)) in [
        (0, 3, 50, 0.74),
        (3, 6, 57, 0.55),
        (6, 8, 65, 0.61),
        (9, 15, 50, 0.68),
        (16, 19, 45, 0.67),
        (18, 21, 52, 0.52),
        (20, 22, 60, 0.58),
    ]
    .into_iter()
    .enumerate()
    {
        let note_id = id as i32;
        if block.contains(&(on * STEP)) {
            events.push(Event::NoteOn {
                sample: (on * STEP - base) as u32,
                channel: 0,
                pitch,
                note_id,
                velocity,
            });
        }
        if block.contains(&(off * STEP)) {
            events.push(Event::NoteOff {
                sample: (off * STEP - base) as u32,
                channel: 0,
                pitch,
                note_id,
            });
        }
    }
    // Stable: pedal before coincident gates, previous off before next on.
    events.sort_by_key(|e| e.sample());
}

fn host_block(
    host: &mut Generation,
    base: usize,
    events: &[Event],
    left: &mut [f32],
    right: &mut [f32],
) -> bool {
    let frames = left.len() as i32;
    let state = &mut host.render;
    let params = &host.params.values;
    state.automation.reset(params);
    state.adapter_events.clear();
    for &event in events {
        match event {
            Event::NoteOn {
                sample,
                channel,
                pitch,
                note_id,
                velocity,
            } => {
                push_adapter(
                    state,
                    AdapterEvent::NoteOn {
                        sample,
                        channel,
                        pitch,
                        note_id,
                        velocity,
                    },
                );
            }
            Event::NoteOff {
                sample,
                channel,
                pitch,
                note_id,
            } => {
                push_adapter(
                    state,
                    AdapterEvent::NoteOff {
                        sample,
                        channel,
                        pitch,
                        note_id,
                    },
                );
            }
            Event::Sustain { sample, on } => {
                state
                    .automation
                    .push(SUSTAIN, sample as i32, f64::from(on), frames);
            }
            Event::Pressure { sample, value } => {
                // A lone endpoint ramps from virtual frame -1. Anchor the
                // previous sample to reproduce a MIDI step without lookahead.
                let at = sample as i32;
                if at > 0 {
                    let held = state.automation.value_at(PRESSURE, at - 1);
                    state.automation.push(PRESSURE, at - 1, held, frames);
                }
                state
                    .automation
                    .push(PRESSURE, at, f64::from(value), frames);
            }
            _ => return false,
        }
    }
    flush_automation_params(params, &state.automation, frames);
    state.sort_adapter_events();
    state.merge_and_convert(frames);
    let Some(node) = &mut state.node else {
        return false;
    };
    node.set_live_transport(120., base as i64, base as f64 / 24_000.);
    let ok = state.render_live_block(base as i64, left, right);
    state.finish_control_levels(frames);
    ok
}

#[test]
fn lab_pedal_and_stepped_pressure_match_vst3_host_neutral_stereo_bits() {
    assert!(is_installed());
    let mut studio = StudioInstrument::prepare(SOUND, RATE, MAX_BLOCK).unwrap();
    let values = patch_parameters(SOUND);
    let mut control = ControlState::new(Arc::new(ParameterBank::new(values)));
    control.sample_rate = RATE;
    control.maxblock = MAX_BLOCK;
    let mut host = control.prepare_generation(SOUND, values).unwrap();
    let mut events = Vec::with_capacity(4);
    let mut base = 0;
    let mut pedal_signal = false;
    let mut stereo = false;
    for size in [128, 127, MAX_BLOCK, 64].into_iter().cycle() {
        let frames = size.min(END - base);
        phrase(base, frames, &mut events);
        let [mut sl, mut sr, mut hl, mut hr] = [[f32::NAN; MAX_BLOCK]; 4];
        assert_no_alloc(|| {
            studio.set_transport(120., base as i64, base as f64 / 24_000.);
            studio.process(&events, &mut sl[..frames], &mut sr[..frames])
        })
        .unwrap();
        assert!(assert_no_alloc(|| host_block(
            &mut host,
            base,
            &events,
            &mut hl[..frames],
            &mut hr[..frames]
        )));
        for offset in 0..frames {
            let frame = base + offset;
            for (channel, actual, expected) in
                [("L", sl[offset], hl[offset]), ("R", sr[offset], hr[offset])]
            {
                assert!(
                    actual.is_finite()
                        && expected.is_finite()
                        && actual.to_bits() == expected.to_bits(),
                    "frame {frame} {channel} (block {base}+{offset}/{frames}): Studio {actual:?} {:#010x}, host {expected:?} {:#010x}; events {events:?}",
                    actual.to_bits(),
                    expected.to_bits()
                );
            }
            stereo |= sl[offset] != sr[offset];
            if (24 * STEP..25 * STEP).contains(&frame) {
                pedal_signal |= sl[offset].abs() > 0.0001;
            }
        }
        base += frames;
        if base == END {
            break;
        }
    }
    assert!(
        stereo && pedal_signal,
        "expected stereo and pedal-only signal"
    );
    for state in [&*studio.render, &host.render] {
        assert_eq!(state.dropped_events, 0);
        let node = state.node.as_ref().unwrap();
        assert_eq!(node.invalid_samples(), 0);
        assert!(!node.has_pending_tail());
    }
}
