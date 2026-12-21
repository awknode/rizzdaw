//! Isolate the cost of re-converting untouched control values on every frame.
//! Neither this hook nor its restricted refresh mask is built into a host.

use super::*;
use crate::{alloc_guard, forge_node::CONTROLS};
use rizz_dsp::forge::matrix::TrackInput;
use std::{array, time::Instant};

struct BlockControls<'a> {
    live: ControlHook<'a>,
    plain: [Option<f64>; CONTROLS],
    queued: u32,
    performance: Option<[f32; 3]>,
}

impl<'a> BlockControls<'a> {
    fn new(block: &'a AutomationBlock) -> Self {
        let mut live = ControlHook::new(block);
        let mut queued = 0;
        let plain = array::from_fn(|i| {
            if block.count[i] != 0 {
                queued |= 1 << i;
                None
            } else {
                DESCRIPTORS[i].denormalize(block.initial[i])
            }
        });
        let performance = [WHEEL, BEND, PRESSURE]
            .iter()
            .all(|&i| block.count[i] == 0)
            .then(|| live.performance());
        Self {
            live,
            plain,
            queued,
            performance,
        }
    }
}

impl Hooks for BlockControls<'_> {
    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        let mut moving = self.queued;
        while moving != 0 {
            let i = moving.trailing_zeros() as usize;
            moving &= moving - 1;
            self.plain[i] = DESCRIPTORS[i].denormalize(self.live.value(i, self.live.frame));
        }
        for (input, &plain) in inputs.iter_mut().zip(&self.plain) {
            if let Some(value) = plain {
                input.base_plain = f64::from(value as f32);
                input.offset = 0.;
            }
        }
        self.live.frame += 1;
    }

    fn performance(&mut self) -> [f32; 3] {
        self.performance.unwrap_or_else(|| self.live.performance())
    }
}

const N: usize = 256;
const BEAT: usize = 24_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trial {
    Controls,
    Pitch,
    Carrier,
    StaticCarrier,
    Triplet,
    StaticTriplet,
    Ensemble,
    Expression,
    ExpressiveBand,
    Swell,
    Census,
}

#[derive(Default, Debug)]
struct Work {
    samples: u64,
    destinations: u64,
    filters: u64,
    specialized: u64,
}

// Gather voice-samples separately from service timing. The const branch
// removes all counters in the paired run; reference uses the normal renderer.
struct Swell<'a, const CENSUS: bool> {
    live: ControlHook<'a>,
    work: &'a mut [Work; 2],
}

impl<const CENSUS: bool> Hooks for Swell<'_, CENSUS> {
    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        self.live.controls(inputs);
    }

    fn performance(&mut self) -> [f32; 3] {
        self.live.performance()
    }

    fn specialize_cutoff(&self) -> bool {
        true
    }

    fn voice_work(&mut self, released: bool, work: u32, filters: [bool; 2], fast: bool) {
        if CENSUS {
            let row = &mut self.work[usize::from(released)];
            row.samples += 1;
            row.destinations += u64::from(work.count_ones());
            row.filters += u64::from(filters[0]) + u64::from(filters[1]);
            row.specialized += u64::from(fast);
        }
    }
}

// Overlapping releases and new attacks can have the exact same bent pitch.
// Reuse only the conversion: oscillators, filters, glides and envelopes must
// stay independent. A collision (including gliding notes in one semitone)
// costs a miss, never a quantized frequency. One hook lasts one block.
struct PitchMemo<'a> {
    live: ControlHook<'a>,
    slots: [(u32, u32, f64); 16],
    hits: usize,
    misses: usize,
}

impl Hooks for PitchMemo<'_> {
    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        self.live.controls(inputs);
    }

    fn performance(&mut self) -> [f32; 3] {
        self.live.performance()
    }

    fn pitch_cycles(&mut self, pitch: f32, rate: u32) -> f64 {
        let entry = &mut self.slots[(pitch as i32 as usize) & 15];
        if entry.0 == pitch.to_bits() && entry.1 == rate {
            self.hits += 1;
        } else {
            self.misses += 1;
            *entry = (
                pitch.to_bits(),
                rate,
                crate::forge_node::canonical_cycles(pitch, rate),
            );
        }
        entry.2
    }
}

struct Carrier<'a, const TRIPLET: bool> {
    live: ControlHook<'a>,
    hits: usize,
    misses: usize,
}

impl<const TRIPLET: bool> Hooks for Carrier<'_, TRIPLET> {
    fn triplet_trial(&self) -> bool {
        TRIPLET
    }

    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        self.live.controls(inputs);
    }

    fn performance(&mut self) -> [f32; 3] {
        self.live.performance()
    }

    fn carrier_trial(&self) -> bool {
        true
    }

    fn carrier_lookup(&mut self, hit: bool) {
        self.hits += usize::from(hit);
        self.misses += usize::from(!hit);
    }
}

struct Part {
    instrument: Option<usize>,
    work: [Work; 2],
    generation: Box<Generation>,
    root: u8,
    left: [f32; N],
    right: [f32; N],
    hits: usize,
    misses: usize,
}

impl Part {
    fn new(control: &mut ControlState, i: usize, trial: Trial, side: usize) -> Self {
        let ensemble = matches!(trial, Trial::Ensemble | Trial::ExpressiveBand);
        let name = if ensemble {
            [
                "Pine Resin",
                "Soft Focus",
                "Ballast",
                "Bowline",
                "Gold Finch",
                "Wobble 1/8T",
                "Bowline",
                "Gold Finch",
            ][i]
        } else if i.is_multiple_of(2) {
            "Pine Resin"
        } else {
            "Soft Focus"
        };
        let mut patch = presets::find(name).unwrap().patch_json();
        let expression =
            matches!(trial, Trial::Expression | Trial::ExpressiveBand) && (!ensemble || i < 2);
        if expression {
            let mut value: serde_json::Value = serde_json::from_str(&patch).unwrap();
            // Stock pads have no expression routes. Include both direct and
            // via expression; every other pad keeps a local velocity via.
            value["route"] = serde_json::json!([
                {"slot":1,"source":"wheel","via":"pressure","dest":"filter1.cutoff","depth":0.27},
                {"slot":2,"source":"bend","dest":"filter1.cutoff","depth":-0.12},
                {"slot":3,"source":"pressure","dest":"osc1.pos","depth":0.19},
                {"slot":4,"source":"wheel","via":if i.is_multiple_of(2) { "bend" } else { "velocity" },"dest":"osc1.level","depth":-0.21}
            ]);
            patch = value.to_string();
        }
        let mut generation = control
            .prepare_generation(&patch, patch_parameters(&patch))
            .unwrap();
        if expression {
            let local = generation
                .render
                .node
                .as_mut()
                .unwrap()
                .probe_expression(side == 1);
            assert_eq!(
                [local[0], local[2], local[4]],
                [side == 0, side == 0, side == 0 || !i.is_multiple_of(2)]
            );
        }
        Self {
            instrument: ensemble.then_some(i),
            work: Default::default(),
            generation,
            root: if ensemble {
                [48, 60, 36, 60, 72, 48, 67, 60][i]
            } else {
                36 + 12 * ((i / 2) % 3) as u8
            },
            left: [0.; N],
            right: [0.; N],
            hits: 0,
            misses: 0,
        }
    }

    // Prepare the same four-chord release score and automation density as
    // forge_capacity. The timed region below covers only the live renderer.
    fn prepare(&mut self, base: usize, frames: usize, dense: bool, bend_only: bool) {
        let state = &mut self.generation.render;
        state.adapter_events.clear();
        state.automation.reset(&self.generation.params.values);
        if dense || bend_only {
            for start in (0..frames).step_by(8) {
                let offset = (start + 8).min(frames) - 1;
                let x = (((base + offset) % (2 * BEAT)) as f64 / BEAT as f64 - 1.).abs();
                for (i, value) in [
                    (0, 0.48 + 0.36 * x),
                    (2, 0.9 - 0.8 * x),
                    (4, 0.35 + 0.2 * x),
                    (WHEEL, x),
                    (PRESSURE, 1. - x),
                    (BEND, 0.46 + 0.08 * x),
                ] {
                    let value = if bend_only && i != BEND {
                        state.automation.initial[i]
                    } else {
                        value
                    };
                    state
                        .automation
                        .push(i, offset as i32, value, frames as i32);
                }
            }
        }
        // Two pads, a bass, staggered plucks and single-note melody lines.
        // Shift the attacks and their releases equally, including across
        // callback boundaries, with all offsets still inside one beat.
        let shift = self
            .instrument
            .map_or(0, |i| [0, 0, 0, 3000, 1500, 0, 4500, 3000][i]);
        for edge in [shift, shift + BEAT * 3 / 4] {
            let offset = (edge + BEAT - base % BEAT) % BEAT;
            if offset >= frames {
                continue;
            }
            let chords = [[0, 4, 7, 11], [0, 4, 7, 9], [0, 4, 5, 9], [2, 5, 7, 11]];
            let chord = chords[(base + offset) / BEAT % 4];
            let notes = match self.instrument {
                Some(2) => &chord[..1],
                Some(i) if i >= 3 => std::slice::from_ref(&chord[((base + offset) / BEAT + i) % 4]),
                _ => &chord[..],
            };
            for &interval in notes {
                let pitch = self.root + interval;
                let note_id = i32::from(pitch);
                let sample = offset as u32;
                push_adapter(
                    state,
                    if edge == shift {
                        AdapterEvent::NoteOn {
                            sample,
                            channel: 0,
                            pitch,
                            note_id,
                            velocity: 100. / 127.,
                        }
                    } else {
                        AdapterEvent::NoteOff {
                            sample,
                            channel: 0,
                            pitch,
                            note_id,
                        }
                    },
                );
            }
        }
        state.sort_adapter_events();
        state.merge_and_convert(frames as i32);
    }

    fn render(&mut self, base: usize, frames: usize, trial: Option<Trial>) -> bool {
        let state = &mut self.generation.render;
        let output = (&mut self.left[..frames], &mut self.right[..frames]);
        if trial.is_none() {
            return state.render_live_block(base as i64, output.0, output.1);
        }
        let Some(node) = &mut state.node else {
            return false;
        };
        let positions = &mut state.positions[..frames];
        for (i, at) in positions.iter_mut().enumerate() {
            *at = (base + i) as i64;
        }
        state.frame = (base + frames) as i64;
        if matches!(trial, Some(Trial::Swell | Trial::Census)) {
            let live = ControlHook::new(&state.automation);
            let work = &mut self.work;
            if trial == Some(Trial::Census) {
                node.render_live(
                    positions,
                    &state.live_events,
                    output.0,
                    output.1,
                    &mut Swell::<true> { live, work },
                );
            } else {
                node.render_live(
                    positions,
                    &state.live_events,
                    output.0,
                    output.1,
                    &mut Swell::<false> { live, work },
                );
            }
            return true;
        }
        if matches!(
            trial,
            Some(
                Trial::Carrier
                    | Trial::StaticCarrier
                    | Trial::Triplet
                    | Trial::StaticTriplet
                    | Trial::Ensemble
            )
        ) {
            // Both sides use the same wrapper, lookup counters and event path.
            macro_rules! run {
                ($triplet:literal) => {{
                    let mut hook = Carrier::<$triplet> {
                        live: ControlHook::new(&state.automation),
                        hits: 0,
                        misses: 0,
                    };
                    node.render_live(positions, &state.live_events, output.0, output.1, &mut hook);
                    (hook.hits, hook.misses)
                }};
            }
            let (hits, misses) = if matches!(trial, Some(Trial::Carrier | Trial::StaticCarrier)) {
                run!(false)
            } else {
                run!(true)
            };
            self.hits += hits;
            self.misses += misses;
            return true;
        }
        if trial == Some(Trial::Pitch) {
            let mut hook = PitchMemo {
                live: ControlHook::new(&state.automation),
                slots: [(0, 0, 0.); 16],
                hits: 0,
                misses: 0,
            };
            node.render_live(positions, &state.live_events, output.0, output.1, &mut hook);
            self.hits += hook.hits;
            self.misses += hook.misses;
            return true;
        }
        let mut hook = BlockControls::new(&state.automation);
        let mask = hook.queued;
        node.probe_live_controls(positions, &state.live_events, output, &mut hook, mask);
        true
    }

    fn finish(&mut self, frames: usize) {
        let state = &mut self.generation.render;
        state.finish_control_levels(frames as i32);
        flush_automation_params(
            &self.generation.params.values,
            &state.automation,
            frames as i32,
        );
        assert_eq!(state.dropped_events, 0);
        assert_eq!(state.node.as_ref().unwrap().invalid_samples(), 0);
    }
}

fn compare(parts: usize, blocks: usize, dense: bool, irregular: bool, trial: Trial) {
    compare_ordered(parts, blocks, dense, irregular, trial, false);
}

fn compare_ordered(
    parts: usize,
    blocks: usize,
    dense: bool,
    irregular: bool,
    trial: Trial,
    reverse: bool,
) {
    let mut control = ControlState::new(Arc::new(ParameterBank::new(array::from_fn(
        default_normalized,
    ))));
    control.sample_rate = 48_000;
    control.maxblock = N;
    let mut pair = array::from_fn::<_, 2, _>(|side| {
        (0..parts)
            .map(|i| Part::new(&mut control, i, trial, side))
            .collect::<Vec<_>>()
    });
    let mut times = [Vec::with_capacity(blocks), Vec::with_capacity(blocks)];
    let mut base = 0;
    let mut sounded = vec![false; parts];
    assert!(alloc_guard::is_installed());
    for block in 0..blocks {
        let frames = if irregular {
            [1, 127, 31, N, 2, 191][block % 6]
        } else {
            N
        };
        let first = (block % 2) ^ usize::from(reverse);
        for side in [first, 1 - first] {
            for (i, part) in pair[side].iter_mut().enumerate() {
                // A host edit without a queue must refresh on the first frame.
                if irregular && block == 7 {
                    part.generation.params.values[2].store(0.125f64.to_bits(), Relaxed);
                }
                let moving = if matches!(trial, Trial::Ensemble | Trial::ExpressiveBand) {
                    i == 4 || i == 1
                } else if irregular {
                    block.is_multiple_of(3)
                } else {
                    dense
                };
                part.prepare(
                    base,
                    frames,
                    moving,
                    !moving
                        && matches!(trial, Trial::Pitch | Trial::Carrier | Trial::Triplet)
                        && (!irregular || block % 3 == 1),
                );
            }
            // Timed comparisons isolate only the new delta. Irregular runs
            // additionally check the combined path against unmodified PCM.
            let mode = if matches!(trial, Trial::Expression | Trial::ExpressiveBand) {
                // Both sides use the very same rendering code, including
                // carrier and triplet. Change only the prepared route mask.
                if irregular && side == 0 {
                    None
                } else {
                    Some(Trial::Triplet)
                }
            } else if side == 1 {
                Some(trial)
            } else if !irregular
                && matches!(
                    trial,
                    Trial::Triplet | Trial::StaticTriplet | Trial::Ensemble
                )
            {
                Some(Trial::Carrier)
            } else {
                None
            };
            let (valid, elapsed) = alloc_guard::assert_no_alloc(|| {
                let start = Instant::now();
                let mut ok = true;
                for part in &mut pair[side] {
                    ok &= part.render(base, frames, mode);
                }
                (ok, start.elapsed().as_nanos())
            });
            assert!(valid);
            if base >= 48_000 {
                times[side].push(elapsed);
            }
            for part in &mut pair[side] {
                part.finish(frames);
            }
        }
        for (i, (a, b)) in pair[0].iter().zip(&pair[1]).enumerate() {
            for (l, r) in [(&a.left, &b.left), (&a.right, &b.right)] {
                for j in 0..frames {
                    assert!(l[j].is_finite());
                    assert_eq!(
                        l[j].to_bits(),
                        r[j].to_bits(),
                        "part={i} frame={}",
                        base + j
                    );
                    sounded[i] |= l[j].abs() > 1e-6;
                }
            }
        }
        base += frames;
    }
    assert!(sounded.into_iter().all(|active| active));
    if trial == Trial::Census {
        for (i, part) in pair[1].iter().enumerate() {
            let [held, releasing] = &part.work;
            // Four notes per 24,000 frames; all four must survive through
            // the 18,000-frame gate. Tail length comes from the actual DSP.
            let expected = 4 * ((base / BEAT) * (BEAT * 3 / 4) + (base % BEAT).min(BEAT * 3 / 4));
            assert_eq!(held.samples, expected as u64);
            assert!(releasing.samples > 0);
            for row in &part.work {
                assert!(row.filters >= row.samples);
                assert!(row.specialized <= row.samples);
                // Continuous multi-destination ramps may correctly keep
                // every sample on the general path. Require a positive
                // witness on the unedited pad score instead.
                if !dense && !irregular {
                    assert!(row.specialized > 0);
                }
            }
            println!(
                "swell part={i} dense={dense} frames={base} held={held:?} releasing={releasing:?}"
            );
        }
        return;
    }
    if matches!(
        trial,
        Trial::Pitch | Trial::Carrier | Trial::Triplet | Trial::Ensemble
    ) {
        let hits = pair[1].iter().map(|p| p.hits).sum::<usize>();
        let misses = pair[1].iter().map(|p| p.misses).sum::<usize>();
        assert!(hits > 0 && misses > 0, "unexercised pitch cache");
        println!("pitch conversions reused={hits} evaluated={misses} parts={parts}");
    }
    if !irregular {
        if matches!(
            trial,
            Trial::Triplet
                | Trial::StaticTriplet
                | Trial::Ensemble
                | Trial::Expression
                | Trial::ExpressiveBand
        ) {
            assert_eq!(times[0].len(), 1125);
            for (a, b) in pair[0].iter().zip(&pair[1]) {
                assert_eq!((a.hits, a.misses), (b.hits, b.misses));
            }
            let mut deltas: Vec<_> = times[0]
                .iter()
                .zip(&times[1])
                .map(|(&a, &b)| a as i128 - b as i128)
                .collect();
            for first in [0, 1] {
                // The first timed block follows ceil(48000/256) warmups.
                let parity = first ^ usize::from(reverse) ^ (48_000usize.div_ceil(N) % 2);
                let mut group: Vec<_> = deltas.iter().skip(parity).step_by(2).copied().collect();
                group.sort_unstable();
                println!(
                    "{trial:?} reverse={reverse} first={first} n={} median_saved_us={:.2} faster={}",
                    group.len(),
                    group[group.len() / 2] as f64 / 1e3,
                    group.iter().filter(|&&d| d > 0).count()
                );
            }
            deltas.sort_unstable();
            println!(
                "{trial:?} dense={dense} reverse={reverse} paired_median_saved_us={:.2} faster={}",
                deltas[deltas.len() / 2] as f64 / 1e3,
                deltas.iter().filter(|&&d| d > 0).count()
            );
        }
        for (side, mut samples) in times.into_iter().enumerate() {
            let mut burst = 0;
            let mut longest = 0;
            for &ns in &samples {
                if ns * 48_000 > N as u128 * 1_000_000_000 {
                    burst += 1;
                    longest = longest.max(burst);
                } else {
                    burst = 0;
                }
            }
            samples.sort_unstable();
            let n = samples.len();
            let us = |p: usize| samples[(n * p).div_ceil(100) - 1] as f64 / 1e3;
            let mean = samples.iter().sum::<u128>() as f64 / n as f64 / 1e3;
            let misses = samples
                .iter()
                .filter(|&&ns| ns * 48_000 > N as u128 * 1_000_000_000)
                .count();
            println!(
                "trial={trial:?} parts={parts} dense={dense} cached={} n={n} mean_us={mean:.2} p50={:.2} p95={:.2} p99={:.2} max={:.2} misses={misses} longest={longest}",
                side == 1,
                us(50),
                us(95),
                us(99),
                us(100)
            );
        }
    }
}

#[test]
fn swell_release_census_and_fast_path_match_irregular_edits() {
    compare(2, 125, false, false, Trial::Census);
    compare(2, 256, false, false, Trial::Swell);
    compare(2, 560, false, true, Trial::Census);
    compare(2, 560, false, true, Trial::Swell);
}

#[test]
#[ignore = "serialized release: separate counters and timed pairs"]
fn swell_release_service_time() {
    for dense in [false, true] {
        let blocks = 48_000usize.div_ceil(N) + 1125;
        compare(2, blocks, dense, false, Trial::Census);
        compare(8, blocks, dense, false, Trial::Swell);
    }
}

#[test]
fn block_controls_match_across_edits_releases_and_irregular_callbacks() {
    compare(2, 255, false, true, Trial::Controls);
}

#[test]
#[ignore = "serialized release measurement only"]
fn paired_control_service_time() {
    for dense in [false, true] {
        compare(
            8,
            48_000usize.div_ceil(N) + 1125,
            dense,
            false,
            Trial::Controls,
        );
    }
}

#[test]
fn expression_pair_irregular_stereo_and_local_via() {
    compare(2, 560, true, true, Trial::Expression);
    compare(8, 560, true, true, Trial::ExpressiveBand);
}

#[test]
#[ignore = "serialized paired expression and reversed-order triplet comparison"]
fn expression_pair_service() {
    let blocks = 48_000usize.div_ceil(N) + 1125;
    // Same unmodified bend score as 8d148995, opposite first arm. Do not
    // subtract timings from independent runs to infer code savings.
    compare_ordered(8, blocks, false, false, Trial::Triplet, true);
    for reverse in [false, true] {
        for trial in [Trial::Expression, Trial::ExpressiveBand] {
            compare_ordered(8, blocks, true, false, trial, reverse);
        }
    }
}

#[test]
fn triplet_pair_irregular_matches_original() {
    compare(2, 560, false, true, Trial::Triplet);
    compare(8, 560, false, true, Trial::Ensemble);
}

#[test]
#[ignore = "alternating carrier vs carrier+triplet service"]
fn triplet_pair_service() {
    for (trial, dense) in [
        (Trial::StaticTriplet, false),
        (Trial::Triplet, false),
        (Trial::Triplet, true),
        (Trial::Ensemble, false),
    ] {
        compare(8, 48_000usize.div_ceil(N) + 1125, dense, false, trial);
    }
}

#[test]
fn carrier_reuse_matches_irregular_bend_and_release_overlap() {
    compare(2, 560, false, true, Trial::Carrier);
}

#[test]
#[ignore = "serialized paired 48 kHz / 256 service and sample comparison"]
fn carrier_reuse_paired_service() {
    for (trial, dense) in [
        (Trial::StaticCarrier, false),
        (Trial::Carrier, false),
        (Trial::Carrier, true),
    ] {
        compare(8, 48_000usize.div_ceil(N) + 1125, dense, false, trial);
    }
}

#[test]
fn pitch_memo_matches_irregular_bend_and_release_overlap() {
    compare(2, 560, false, true, Trial::Pitch);
}

#[test]
#[ignore = "serialized paired release measurement; dense=false is bend only"]
fn pitch_memo_service_time() {
    for dense in [false, true] {
        compare(
            8,
            48_000usize.div_ceil(N) + 1125,
            dense,
            false,
            Trial::Pitch,
        );
    }
}
