//! Offline live-host fixtures. The exported score is the input to the adapter,
//! not the resulting voice gates: another consumer must implement pedal hold.

use rizz_dsp::forge::{matrix::TrackInput, params::V1};
use rizz_engine::{
    forge_live::{
        AdapterEvent, AutomationBlock, BEND, ControlHook, MAX_HOST_EVENTS, MAX_POINTS, RenderState,
        SUSTAIN, push_adapter,
    },
    forge_node::{CONTROLS, ForgeNode, Hooks},
};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
struct Tempo {
    frame: usize,
    ppq: f64,
    bpm: f64,
}

#[derive(Serialize)]
struct Note {
    on: usize,
    off: usize,
    pitch: u8,
    velocity: f32,
    note_id: i32,
}

#[derive(Serialize)]
struct Score<'a> {
    version: u8,
    fixture: &'a str,
    hz: u32,
    frames: usize,
    channel: u8,
    transport: Vec<Tempo>,
    notes: Vec<Note>,
    sustain: Vec<(usize, bool)>,
    linear_normalized: BTreeMap<&'static str, Vec<(usize, f64)>>,
}

fn score(hz: u32, fixture: &str) -> Score<'_> {
    let mut transport = vec![Tempo {
        frame: 0,
        ppq: 0.,
        bpm: 120.,
    }];
    if matches!(fixture, "sync" | "arrangement") {
        // Three bars: two seconds, two and a half seconds, two seconds.
        transport.extend([
            Tempo {
                frame: 2 * hz as usize,
                ppq: 4.,
                bpm: 96.,
            },
            Tempo {
                frame: (4.5 * f64::from(hz)).round() as usize,
                ppq: 8.,
                bpm: 120.,
            },
        ]);
    }
    // Like forge_clock_listen, write in sixteenths. Round the absolute
    // position within a tempo segment, never a repeated step length.
    let frame = |step: u32| {
        let ppq = f64::from(step) / 4.;
        let t = transport.iter().rev().find(|t| t.ppq <= ppq).unwrap();
        t.frame + ((ppq - t.ppq) * 60. * f64::from(hz) / t.bpm).round() as usize
    };
    let mut notes = Vec::new();
    let mut sustain = Vec::new();
    let mut linear_normalized = BTreeMap::new();
    let mut note = |on, off, pitch, velocity| {
        let note_id = notes.len() as i32;
        notes.push(Note {
            on: frame(on),
            off: frame(off),
            pitch,
            velocity,
            note_id,
        });
    };
    let mut pedal = |down, up| sustain.extend([(frame(down), true), (frame(up), false)]);
    let mut curve = |key: &'static str, points: &[(u32, f64)]| {
        linear_normalized.insert(key, points.iter().map(|&(s, v)| (frame(s), v)).collect());
    };
    let end = match fixture {
        "portable" => {
            for (on, off, key, v) in crate::portable::NOTES {
                note(on, off, key, f32::from(v) / 127.);
            }
            crate::portable::END
        }
        "survey" | "survey-tail" => {
            // Same D minor line across the bank. Start exposed; pick up into
            // the fifth, then overlap the final minor chord. One second rest.
            note(0, 6, 38, 0.82);
            note(6, 7, 38, 0.43);
            note(8, 11, 45, 0.89);
            note(10, 16, 50, 0.73);
            note(11, 16, 53, 0.62);
            note(12, 16, 57, 0.67);
            if fixture == "survey-tail" { 96 } else { 24 }
        }
        "hold" => {
            note(0, 16, 69, 0.85);
            32
        }
        "legato" => {
            for (start, key, velocity) in
                [(0, 38, 0.28), (5, 36, 0.95), (10, 38, 0.51), (15, 45, 0.76)]
            {
                note(start, start + 6, key, velocity);
            }
            32
        }
        "arp" => {
            for (i, key) in [50, 53, 57, 60, 62, 60, 57, 53]
                .into_iter()
                .cycle()
                .take(24)
                .enumerate()
            {
                note(
                    i as u32,
                    i as u32 + 1,
                    key,
                    if i % 4 == 0 { 0.92 } else { 0.48 },
                );
            }
            32
        }
        "silence" => 8,
        "pedal" => {
            // Strike D twice under pedal; keep the second D physically held
            // across pedal-up. Each attack has its own host identity.
            pedal(1, 12);
            note(0, 3, 50, 0.74);
            note(3, 6, 57, 0.55);
            note(6, 8, 65, 0.61);
            note(9, 15, 50, 0.68);
            pedal(16, 25);
            note(16, 19, 45, 0.67);
            note(18, 21, 52, 0.52);
            note(20, 22, 60, 0.58);
            32
        }
        "bend" => {
            note(0, 26, 50, 0.78);
            curve(
                "bend",
                &[
                    (0, 0.5),
                    (3, 0.5),
                    (7, 1.),
                    (9, 1.),
                    (12, 0.5),
                    (16, 0.5),
                    (19, 0.),
                    (21, 0.),
                    (24, 0.5),
                ],
            );
            32
        }
        "sync" => {
            // Repeat the clock-listen riff, tying the final pickup across
            // each tempo boundary so running voices also see the new clock.
            for bar in [0, 16, 32] {
                note(bar + 1, bar + 6, 38, 0.82);
                note(bar + 7, bar + 9, 45, 0.66);
                note(bar + 10, bar + 13, 41, 0.75);
                note(bar + 14, bar + 17, 36, 0.61);
            }
            52
        }
        "automation" => {
            note(0, 14, 38, 0.74);
            note(14, 26, 45, 0.69);
            curve(
                "filter1.cutoff",
                &[(0, 0.28), (12, 0.94), (19, 0.42), (25, 0.73)],
            );
            curve("osc1.pos", &[(0, 0.), (6, 1.), (15, 0.25), (24, 0.83)]);
            32
        }
        "arrangement" => {
            // Broken Dm9, a slower Bbmaj7–C, then a bent C resolving to D.
            pedal(1, 13);
            note(0, 7, 38, 0.78);
            note(3, 5, 45, 0.53);
            note(6, 8, 53, 0.61);
            note(8, 10, 60, 0.55);
            note(11, 13, 64, 0.65);
            note(14, 17, 65, 0.71);
            pedal(16, 23);
            note(16, 22, 34, 0.76);
            note(18, 20, 50, 0.54);
            note(20, 22, 57, 0.62);
            note(24, 30, 36, 0.74);
            note(26, 29, 55, 0.56);
            note(30, 35, 60, 0.72);
            note(36, 46, 38, 0.77);
            note(38, 45, 57, 0.48);
            note(40, 46, 65, 0.57);
            note(43, 46, 62, 0.64);
            curve(
                "bend",
                &[
                    (0, 0.5),
                    (14, 0.5),
                    (15, 0.35),
                    (16, 0.5),
                    (31, 0.5),
                    (33, 1.),
                    (35, 1.),
                    (36, 0.5),
                ],
            );
            curve(
                "filter1.cutoff",
                &[
                    (0, 0.37),
                    (12, 0.8),
                    (16, 0.48),
                    (30, 0.72),
                    (36, 0.91),
                    (46, 0.39),
                ],
            );
            curve("osc1.pos", &[(0, 0.08), (16, 0.69), (32, 0.24), (46, 0.56)]);
            52
        }
        "dense" => {
            // 32 distinct keys held together for two seconds, then a tail.
            for i in 0..32u8 {
                let key = 26 + 12 * (i / 7) + [0, 2, 3, 5, 7, 8, 10][usize::from(i % 7)];
                note(0, 16, key, 0.32 - 0.004 * f32::from(i));
            }
            24
        }
        _ => panic!("unknown Forge performance fixture: {fixture}"),
    };
    Score {
        version: 1,
        fixture,
        hz,
        frames: frame(end),
        channel: 0,
        transport,
        notes,
        sustain,
        linear_normalized,
    }
}

/// Compact JSON, independent of callback size and patch. Times are absolute
/// sample frames; transport PPQ is in quarters. Sustain [frame, down] steps
/// precede coincident notes. Linear [frame, normalized] points hold their last
/// value; bend 0/0.5/1 means -2/0/+2 semitones. Omitted bases stay patch-owned.
pub fn schedule(hz: u32, fixture: &str) -> String {
    if fixture == "portable" {
        return crate::portable::schedule(hz);
    }
    serde_json::to_string(&score(hz, fixture)).expect("finite Forge fixture")
}

pub fn compiled(_: u32, _: &str) -> Result<Vec<rizz_engine::forge_score::CompiledNote>, String> {
    Ok(Vec::new())
}

// The node exposes patch bases through TrackInput, not a public patch getter.
// Advance the canonical hook every frame but only adopt explicitly driven bases.
struct PerformanceHook<'a> {
    controls: ControlHook<'a>,
    driven: [bool; CONTROLS],
}

impl Hooks for PerformanceHook<'_> {
    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        let mut host = *inputs;
        self.controls.controls(&mut host);
        for ((input, value), driven) in inputs.iter_mut().zip(host).zip(self.driven) {
            if driven {
                *input = value;
            }
        }
    }

    fn performance(&mut self) -> [f32; 3] {
        self.controls.performance()
    }
}

/// Supply a fresh, empty-score live node prepared at `hz`. Dense requires
/// polyphonic mode with 32 voices to realize all of the scheduled attacks.
pub fn performance(
    node: &mut ForgeNode,
    hz: u32,
    block: usize,
    fixture: &str,
    trace: &mut crate::Trace,
) -> (Vec<f32>, Vec<f32>) {
    assert!(block > 0);
    let score = score(hz, fixture);
    let mut left = vec![0.; score.frames];
    let mut right = vec![0.; score.frames];
    let mut state = RenderState::new();
    state.positions.resize(block.min(score.frames), 0);
    let mut edges = Vec::with_capacity(2 * score.notes.len());
    for note in &score.notes {
        edges.extend([(note.on, note, true), (note.off, note, false)]);
    }
    edges.sort_by_key(|&(at, _, on)| (at, on)); // off before on; preserve chord order
    assert!(edges.len() <= MAX_HOST_EVENTS && score.sustain.len() <= MAX_POINTS);
    let mut edges = edges.iter().peekable();
    let mut pedal = score.sustain.iter().peekable();

    // One continuous cursor over the entire performance avoids re-quantizing
    // ramps at callback boundaries. Only stepped pedal edges are block-local.
    let mut curves = AutomationBlock::new();
    curves.initial[BEND] = 0.5;
    for (&key, points) in &score.linear_normalized {
        let index = if key == "bend" {
            BEND
        } else {
            usize::from(V1::destination(key).expect("Forge destination").0)
        };
        for &(at, value) in points {
            curves.push(index, at as i32, value, score.frames as i32);
        }
        assert_eq!(curves.count[index], points.len());
    }
    let mut hook = PerformanceHook {
        controls: ControlHook::new(&curves),
        driven: std::array::from_fn(|i| curves.count[i] != 0),
    };

    for (i, tempo) in score.transport.iter().enumerate() {
        let stop = score.transport.get(i + 1).map_or(score.frames, |t| t.frame);
        for start in (tempo.frame..stop).step_by(block) {
            let n = block.min(stop - start);
            let end = start + n;
            let ppq = tempo.ppq + (start - tempo.frame) as f64 * tempo.bpm / (60. * f64::from(hz));
            trace.measure(n, || {
                node.set_live_transport(tempo.bpm, start as i64, ppq);
                state.adapter_events.clear();
                while let Some(&(at, note, on)) = edges.next_if(|e| e.0 < end) {
                    let sample = (at - start) as u32;
                    let channel = score.channel;
                    let Note { pitch, note_id, .. } = *note;
                    let event = if on {
                        AdapterEvent::NoteOn {
                            sample,
                            channel,
                            pitch,
                            note_id,
                            velocity: note.velocity,
                        }
                    } else {
                        AdapterEvent::NoteOff {
                            sample,
                            channel,
                            pitch,
                            note_id,
                        }
                    };
                    push_adapter(&mut state, event);
                }
                state.automation.count[SUSTAIN] = 0;
                state.automation.initial[SUSTAIN] = if state.lanes.sustain { 1. } else { 0. };
                while let Some(&(at, down)) = pedal.next_if(|p| p.0 < end) {
                    state.automation.push(
                        SUSTAIN,
                        (at - start) as i32,
                        if down { 1. } else { 0. },
                        n as i32,
                    );
                }
                state.merge_and_convert(n as i32);
                for (j, pos) in state.positions[..n].iter_mut().enumerate() {
                    *pos = (start + j) as i64;
                }
                node.render_live(
                    &state.positions[..n],
                    &state.live_events,
                    &mut left[start..end],
                    &mut right[start..end],
                    &mut hook,
                );
            });
        }
    }
    assert_eq!(state.dropped_events, 0);
    (left, right)
}
