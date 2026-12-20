//! Distinguish missing input, a deferred pedal release, and a successfully
//! scheduled voice whose tail was stolen. Retain event indices, not just keys:
//! this performance has one pitch and reuses the same host ID on two channels.
use super::*;
use rizz_dsp::forge::{
    matrix::TrackInput,
    voice::{Gate, VoiceId},
};

const FRAMES: usize = 1024;
type Audio = [[f32; FRAMES]; 2];
const PAIR: &str = r#"{"version":1,"set":{"polyphony":2,"env1.release":0.5}}"#;
const TRIO: &str = r#"{"version":1,"set":{"polyphony":3,"env1.release":0.5}}"#;

fn performance() -> [Event; 11] {
    [
        on(0, 0, 7, 0.9),
        Event::Sustain {
            sample: 103,
            on: true,
        },
        off(199, 0, 7),
        on(251, 0, 7, 0.6),
        Event::Sustain {
            sample: 370,
            on: false,
        },
        on(401, 1, 7, 0.7),
        on(443, 1, 7, 0.4),
        off(590, 0, 7),
        off(601, 1, 7),
        on(623, 0, 8, 1.),
        off(701, 0, 8),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Record {
    frame: usize,
    source: usize,
    gate: Gate,
}

// No string formatting, growth or callback logging. If the trace fills,
// keep the exact first missed edge and continue rendering every gate.
struct Trace<const N: usize> {
    records: [Option<Record>; N],
    count: usize,
    first_missed: Option<Record>,
}

struct Witness<'a, const N: usize> {
    controls: ControlHook<'a>,
    trace: &'a mut Trace<N>,
    source: usize,
    frame: usize,
}

impl<const N: usize> Hooks for Witness<'_, N> {
    fn controls(&mut self, inputs: &mut [TrackInput; 7]) {
        self.controls.controls(inputs);
        // The node dispatches every gate before controls for that sample.
        // A late dispatch must not inherit the input's segment timestamp.
        self.frame += 1;
    }
    fn performance(&mut self) -> [f32; 3] {
        self.controls.performance()
    }
    fn gate(&mut self, gate: Gate) {
        let row = Record {
            frame: self.frame,
            source: self.source,
            gate,
        };
        if let Some(dest) = self.trace.records.get_mut(self.trace.count) {
            *dest = Some(row);
        } else if self.trace.first_missed.is_none() {
            self.trace.first_missed = Some(row);
        }
        self.trace.count = self.trace.count.saturating_add(1);
    }
}

// Distinct input timestamps in this witness. A single input may dispatch
// multiple gates (retrigger) or none (a pedal-owned note-off).
fn traced<const N: usize>(patch: &str) -> (Audio, Trace<N>) {
    let mut synth = StudioInstrument::prepare(patch, 48_000, FRAMES).unwrap();
    let events = performance();
    let mut trace = Trace {
        records: [None; N],
        count: 0,
        first_missed: None,
    };
    let mut pcm = [[f32::NAN; FRAMES]; 2];
    let [l, r] = &mut pcm;
    assert_no_alloc(|| {
        for (source, &event) in events.iter().enumerate() {
            let start = event.sample() as usize;
            let end = events
                .get(source + 1)
                .map_or(FRAMES, |e| e.sample() as usize);
            synth.queue(event);
            let render = &mut *synth.render;
            render.merge_and_convert((end - start) as i32);
            render.adapter_events.clear();
            render.automation.initial[SUSTAIN] = f64::from(render.lanes.sustain);
            let positions = &mut render.positions[..end - start];
            for (i, at) in positions.iter_mut().enumerate() {
                *at = (start + i) as i64;
            }
            let mut hook = Witness {
                controls: ControlHook::new(&render.automation),
                trace: &mut trace,
                source,
                frame: start,
            };
            render.node.as_mut().unwrap().render_live(
                positions,
                &render.live_events,
                &mut l[start..end],
                &mut r[start..end],
                &mut hook,
            );
            render.frame = end as i64;
        }
    });
    assert_eq!(synth.render.dropped_events, 0);
    assert!(synth.render.lanes.lane_key.iter().all(|&k| k == u16::MAX));
    (pcm, trace)
}

#[derive(Clone, Copy)]
enum Change {
    None,
    Omit(usize),
    Soften(usize),
}

// Independent public Studio entry, with the same edges rebased onto blocks
// which alternately land on or straddle the key and sustain transitions.
fn ordinary(patch: &str, shapes: &[usize], change: Change) -> Audio {
    let mut synth = StudioInstrument::prepare(patch, 48_000, FRAMES).unwrap();
    let events = performance();
    let mut pcm = [[f32::NAN; FRAMES]; 2];
    let [l, r] = &mut pcm;
    let mut start = 0;
    for &size in shapes.iter().cycle() {
        let end = (start + size).min(FRAMES);
        let mut batch = events;
        let mut used = 0;
        for (index, &event) in events.iter().enumerate() {
            let at = event.sample() as usize;
            if matches!(change, Change::Omit(i) if i == index) || !(start..end).contains(&at) {
                continue;
            }
            let local = (at - start) as u32;
            batch[used] = match event {
                Event::NoteOn {
                    channel,
                    note_id,
                    velocity,
                    ..
                } => {
                    let gain = if matches!(change, Change::Soften(i) if i == index) {
                        0.5
                    } else {
                        1.
                    };
                    on(local, channel, note_id, velocity * gain)
                }
                Event::NoteOff {
                    channel, note_id, ..
                } => off(local, channel, note_id),
                Event::Sustain { on, .. } => Event::Sustain { sample: local, on },
                _ => unreachable!(),
            };
            used += 1;
        }
        assert_no_alloc(|| synth.process(&batch[..used], &mut l[start..end], &mut r[start..end]))
            .unwrap();
        start = end;
        if start == FRAMES {
            break;
        }
    }
    assert!(pcm.iter().flatten().all(|x| x.is_finite()));
    pcm
}

fn first_difference(a: &Audio, b: &Audio) -> Option<usize> {
    (0..FRAMES).find(|&i| (0..2).any(|ch| a[ch][i].to_bits() != b[ch][i].to_bits()))
}

#[test]
fn voicebound_retrigger_pedal_and_release_first_steals() {
    assert!(is_installed());
    let (pcm, trace) = traced::<10>(PAIR);
    assert_eq!(trace.count, 10);
    assert_eq!(trace.first_missed, None);
    let rows = trace.records.map(Option::unwrap);
    let id = |slot, generation| VoiceId { slot, generation };
    // The first 7 remains under the pedal. Its replacement on channel zero
    // gets a fresh lane. Channel one's retrigger releases before restarting.
    assert_eq!(
        rows.map(|r| (r.source, r.frame)),
        [
            (0, 0),
            (3, 251),
            (4, 370),
            (5, 401),
            (6, 443),
            (6, 443),
            (7, 590),
            (8, 601),
            (9, 623),
            (10, 701)
        ]
    );
    for (i, voice, lane, victim) in [
        (0, id(0, 1), 0, None),
        (1, id(1, 2), 1, None),
        (3, id(0, 4), 0, Some(id(0, 1))),
        (5, id(0, 6), 0, Some(id(0, 4))),
        // Both slots have released. The older tail in slot one must go
        // first even though slot zero has the lower index.
        (8, id(1, 9), 0, Some(id(1, 2))),
    ] {
        let Gate::Start { id, note, stolen } = rows[i].gate else {
            panic!("missing start {i}")
        };
        assert_eq!((id, note.lane, stolen), (voice, lane, victim));
        let Event::NoteOn {
            pitch, velocity, ..
        } = performance()[rows[i].source]
        else {
            panic!()
        };
        assert_eq!((note.seed.key, note.velocity), (pitch, velocity));
    }
    for (i, voice) in [
        (2, id(0, 1)),
        (4, id(0, 4)),
        (6, id(1, 2)),
        (7, id(0, 6)),
        (9, id(1, 9)),
    ] {
        assert_eq!(rows[i].gate, Gate::Release(voice));
    }
    let (limited, short) = traced::<4>(PAIR);
    assert_eq!(short.count, 10);
    assert_eq!(short.first_missed, Some(rows[4]));
    assert_eq!(first_difference(&pcm, &limited), None);
    assert_eq!(
        first_difference(&pcm, &ordinary(PAIR, &[FRAMES], Change::None)),
        None
    );
    let shapes = [103, 96, 1, 51, 119, 31, 43, 193, 17];
    assert_eq!(
        first_difference(&pcm, &ordinary(PAIR, &shapes, Change::None)),
        None
    );
    let wide = ordinary(TRIO, &shapes, Change::None);
    let changed = first_difference(&pcm, &wide).unwrap();
    assert!((401..443).contains(&changed));
    let mut deltas = [[0; 2]; 5];
    for (dest, i) in deltas.iter_mut().zip([0, 1, 3, 5, 8]) {
        let event = rows[i];
        // Omitting an attack can change the victim's tail even if the new
        // voice is silent. Halving velocity keeps both the steal and fade.
        *dest = [Change::Omit(event.source), Change::Soften(event.source)].map(|change| {
            let control = ordinary(PAIR, &shapes, change);
            let first = first_difference(&pcm, &control).unwrap();
            assert!(
                (event.frame..event.frame + 42).contains(&first),
                "{event:?}: {first}"
            );
            first
        });
    }
    eprintln!(
        "voicebound starts=5 releases=5 stolen=3 first_polyphony_delta={changed} omit_and_soften_deltas={deltas:?}"
    );
}
