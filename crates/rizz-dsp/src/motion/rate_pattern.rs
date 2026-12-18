//! M7: compiled LFO rate patterns.
use super::division::Division;
use super::lfo::{Clock, GridAnchor, LfoParams, Origin, PatternPhase, Shape, reached_frame};

pub const MAX_STEPS: usize = 32;
// LCM of the straight, dotted and triplet whole notes (3840, 5760,
// 2560 ticks). Every supported division therefore advances an integer
// number of these phase units per tick.
const UNITS: i64 = 23_040;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PatternMode {
    #[default]
    Reset,
    Continuous,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepRate {
    Sync(Division),
    Hold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatternStep {
    pub length: Division,
    pub rate: StepRate,
}

impl PatternStep {
    pub const fn new(length: Division, rate: StepRate) -> Self {
        Self { length, rate }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatternError {
    Empty,
    TooManySteps,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RatePattern {
    mode: PatternMode,
    steps: [PatternStep; MAX_STEPS],
    count: u8,
    prefix_ticks: [i64; MAX_STEPS + 1],
    prefix_units: [i64; MAX_STEPS + 1],
    hold_units: [i64; MAX_STEPS],
    total_ticks: i64,
    total_units: i64,
}

impl RatePattern {
    pub fn compile(mode: PatternMode, steps: &[PatternStep]) -> Result<Self, PatternError> {
        if steps.is_empty() {
            return Err(PatternError::Empty);
        }
        if steps.len() > MAX_STEPS {
            return Err(PatternError::TooManySteps);
        }
        let count = steps.len();
        let mut copy = [steps[0]; MAX_STEPS];
        copy[..count].copy_from_slice(steps);
        let mut prefix_ticks = [0i64; MAX_STEPS + 1];
        let mut prefix_units = [0; MAX_STEPS + 1];
        let mut hold_units = [0; MAX_STEPS];
        let mut last_run = 0;
        for i in 0..count {
            let ticks = copy[i].length.ticks();
            prefix_ticks[i + 1] = prefix_ticks[i] + ticks;
            let advance = match copy[i].rate {
                StepRate::Sync(rate) => {
                    last_run = ticks * (UNITS / rate.ticks());
                    last_run
                }
                StepRate::Hold => {
                    hold_units[i] = last_run;
                    0
                }
            };
            prefix_units[i + 1] = prefix_units[i] + advance;
        }
        let total_ticks = prefix_ticks[count];
        let total_units = prefix_units[count];
        Ok(Self {
            mode,
            steps: copy,
            count: count as u8,
            prefix_ticks,
            prefix_units,
            hold_units,
            total_ticks,
            total_units,
        })
    }

    pub fn new(steps: &[PatternStep]) -> Result<Self, PatternError> {
        Self::compile(PatternMode::Reset, steps)
    }

    pub const fn mode(&self) -> PatternMode {
        self.mode
    }

    pub const fn len(&self) -> usize {
        self.count as usize
    }

    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn step(&self, index: usize) -> Option<PatternStep> {
        (index < self.len()).then(|| self.steps[index])
    }

    pub const fn total_ticks(&self) -> i64 {
        self.total_ticks
    }

    pub const fn total_cycles(&self) -> f64 {
        self.total_units as f64 / UNITS as f64
    }

    pub fn phase(&self, clock: Clock, params: &LfoParams) -> PatternPhase {
        self.phase_on_grid(clock, params, GridAnchor::default())
    }

    pub fn phase_on_grid(
        &self,
        clock: Clock,
        params: &LfoParams,
        grid: GridAnchor,
    ) -> PatternPhase {
        let offset = clamp_finite(params.phase_deg, 0.0, 0.0, 360.0) / 360.0;
        let fine = clamp_finite(params.fine, 1.0, 0.5, 2.0);
        if !clock.tick.is_finite() {
            return split_phase(offset);
        }
        let anchor = match params.origin {
            Origin::Transport => 0.0,
            Origin::Note => clock.seed.note_tick as f64,
            Origin::Free => clock.voice_start as f64,
        };
        let position = clock.tick - anchor;
        if !position.is_finite() {
            return split_phase(offset);
        }
        let count = self.len();
        let loop_ticks = self.total_ticks as f64;
        let (mut loops, rel) = split_loop(position, loop_ticks);
        let mut index = 0usize;
        for (i, &prefix) in self.prefix_ticks.iter().enumerate().take(count).skip(1) {
            if rel >= prefix as f64 {
                index = i;
            } else {
                break;
            }
        }
        let mut local = rel - self.prefix_ticks[index] as f64;
        let frame = clock.frame.filter(|frame| {
            frame.sample_rate > 0 && clock.bpm.is_finite() && (20.0..=999.0).contains(&clock.bpm)
        });
        if let Some(frame) = frame {
            let next = if index + 1 < count { index + 1 } else { 0 };
            let wrap = i64::from(next == 0);
            let boundary =
                anchor + (loops as f64 + wrap as f64) * loop_ticks + self.prefix_ticks[next] as f64;
            if reached_frame(frame, clock.bpm, boundary, 1.0, grid) {
                index = next;
                loops = loops.saturating_add(wrap);
                local = 0.0;
            }
        }
        let step = self.steps[index];
        // Even i64::MAX repetitions of 32 maximum advances fit in i128.
        let start_units = match self.mode {
            PatternMode::Reset => i128::from(self.hold_units[index]),
            PatternMode::Continuous => {
                i128::from(loops) * i128::from(self.total_units)
                    + i128::from(self.prefix_units[index])
            }
        };
        // At unity fine keep whole repetitions out of the fractional math,
        // even on long timelines and before the first pattern origin.
        let (whole, start) = if fine == 1.0 {
            let scale = i128::from(UNITS);
            (
                start_units.div_euclid(scale),
                start_units.rem_euclid(scale) as f64,
            )
        } else {
            (0, start_units as f64 * fine)
        };
        let start = start + offset * UNITS as f64;
        let finish = |mut phase: PatternPhase| {
            phase.cycle = (whole + i128::from(phase.cycle))
                .clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
            phase
        };
        let StepRate::Sync(rate) = step.rate else {
            return finish(split_units(start));
        };
        let speed = (UNITS / rate.ticks()) as f64 * fine;
        let units = start + local * speed;
        let mut raw = units / UNITS as f64;
        if !raw.is_finite() {
            return split_phase(offset);
        }
        let step_len = step.length.ticks() as f64;
        let start_tick = anchor + loops as f64 * loop_ticks + self.prefix_ticks[index] as f64;
        if matches!(params.shape, Shape::Steps) {
            // Compare absolute entry starts as ratios, including fractional
            // ticks. Do not recombine the selected fraction with its cycle:
            // subtracting a nonzero cycle could put V4 in the previous entry.
            let count = i64::from(params.count.clamp(2, 32));
            let denominator = speed * count as f64;
            let mut phase = split_units(units);
            let mut entry = sat_i64((units * count as f64 / UNITS as f64).floor());
            // As in V4, allow multiple entries to round to one frame.
            for _ in 0..4 {
                let next = entry.saturating_add(1);
                let delta = next as f64 * UNITS as f64 - start * count as f64;
                if !(0.0..step_len * denominator).contains(&delta) {
                    break;
                }
                let numerator = start_tick * denominator + delta;
                let reached = match frame {
                    Some(f) => reached_frame(f, clock.bpm, numerator, denominator, grid),
                    None => clock.tick >= numerator / denominator,
                };
                if !reached {
                    break;
                }
                entry = next;
            }
            let cycle = entry.div_euclid(count);
            let fraction = entry.rem_euclid(count) as f64 / count as f64;
            if cycle > phase.cycle || (cycle == phase.cycle && fraction > phase.fraction) {
                phase = PatternPhase { cycle, fraction };
            }
            return finish(phase);
        }
        if let Some(frame) = frame {
            let width = clamp_finite(f64::from(params.width), 0.5, 0.01, 0.99);
            let (boundaries, count) = match params.shape {
                Shape::Square => ([0.0, 0.5], 2),
                Shape::Pulse => ([0.0, width], 2),
                Shape::Hold => ([0.0, 0.0], 1),
                _ => return finish(split_units(units)),
            };
            let mut effective = raw;
            for &boundary in &boundaries[..count] {
                let mut k = (raw - boundary).floor();
                let mut candidate = k + boundary;
                if candidate < raw {
                    k += 1.0;
                    candidate = k + boundary;
                }
                if candidate > raw && candidate.is_finite() {
                    let local_tick = (candidate * UNITS as f64 - start) / speed;
                    if (0.0..step_len).contains(&local_tick) {
                        let tick = start_tick + local_tick;
                        if reached_frame(frame, clock.bpm, tick, 1.0, grid) && candidate > effective
                        {
                            effective = candidate;
                        }
                    }
                }
            }
            raw = effective;
        }
        finish(split_phase(raw))
    }
}

pub fn resolve(pattern: &RatePattern, clock: Clock, params: &LfoParams) -> PatternPhase {
    pattern.phase(clock, params)
}

fn clamp_finite(value: f64, fallback: f64, min: f64, max: f64) -> f64 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

fn sat_i64(value: f64) -> i64 {
    if !value.is_finite() {
        return 0;
    }
    value.clamp(i64::MIN as f64, i64::MAX as f64) as i64
}

// Split before dividing so e.g. cycle 1 plus one third still returns
// exactly the same fraction as cycle 0 plus one third.
fn split_units(units: f64) -> PatternPhase {
    let cycle = (units / UNITS as f64).floor();
    let fraction = (units - cycle * UNITS as f64) / UNITS as f64;
    PatternPhase {
        cycle: sat_i64(cycle),
        fraction: fraction.clamp(0.0, 1.0f64.next_down()),
    }
}

fn split_phase(phase: f64) -> PatternPhase {
    if !phase.is_finite() {
        return PatternPhase {
            cycle: 0,
            fraction: 0.0,
        };
    }
    let floor = phase.floor();
    let mut fraction = phase - floor;
    let mut cycle = sat_i64(floor);
    if !fraction.is_finite() || fraction <= 0.0 {
        fraction = 0.0;
    } else if fraction >= 1.0 {
        cycle = cycle.wrapping_add(1);
        fraction = 0.0;
    }
    PatternPhase { cycle, fraction }
}

fn split_loop(position: f64, loop_ticks: f64) -> (i64, f64) {
    let quotient = (position / loop_ticks).floor();
    let loops = sat_i64(quotient);
    let mut rel = position - quotient * loop_ticks;
    if !rel.is_finite() || rel < 0.0 {
        rel = 0.0;
    }
    if rel >= loop_ticks {
        rel = loop_ticks.next_down().max(0.0);
    }
    (loops, rel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forge::Seed;
    use crate::motion::division::Feel;
    use crate::motion::lfo::{Frame, Lfo, Modulator, Origin, Rate, Shape};

    fn div(n: u8, feel: Feel) -> Division {
        Division::new(n, feel).unwrap()
    }

    fn straight(n: u8) -> Division {
        div(n, Feel::Straight)
    }

    fn triplet(n: u8) -> Division {
        div(n, Feel::Triplet)
    }

    fn sync(division: Division) -> StepRate {
        StepRate::Sync(division)
    }

    fn step(length: Division, rate: StepRate) -> PatternStep {
        PatternStep::new(length, rate)
    }

    fn params() -> LfoParams {
        LfoParams {
            shape: Shape::Sine,
            rate: Rate::Sync(straight(4)),
            fine: 1.0,
            phase_deg: 0.0,
            origin: Origin::Transport,
            delay_bars: 0.0,
            fade_bars: 0.0,
            bipolar: true,
            width: 0.5,
            steps: [(0.0, 0.0); 32],
            count: 2,
        }
    }

    fn clock(tick: f64) -> Clock {
        Clock {
            tick,
            frame: None,
            pattern: None,
            bpm: 140.0,
            voice_start: 0,
            seed: Seed {
                note_tick: 0,
                key: 60,
            },
        }
    }

    fn gate_steps() -> [PatternStep; 4] {
        [
            step(straight(4), sync(straight(4))),
            step(straight(4), sync(straight(8))),
            step(straight(4), sync(triplet(8))),
            step(straight(4), sync(straight(16))),
        ]
    }

    fn same_phase(a: PatternPhase, b: PatternPhase) -> bool {
        a.cycle == b.cycle && a.fraction == b.fraction
    }

    fn assert_phase(got: PatternPhase, cycle: i64, fraction: f64, label: &str) {
        assert_eq!(got.cycle, cycle, "{label}: got cycle {}", got.cycle);
        assert!(
            (got.fraction - fraction).abs() < 1e-9,
            "{label}: got ({}, {}), want fraction {fraction}",
            got.cycle,
            got.fraction
        );
    }

    fn sample(pattern: &RatePattern, mut c: Clock, p: &LfoParams) -> (PatternPhase, f32) {
        let phase = pattern.phase(c, p);
        c.pattern = Some(phase);
        (phase, Lfo::value(c, p))
    }

    fn framed(absolute: i64, sample_rate: u32, bpm: f64) -> Clock {
        Clock {
            frame: Some(Frame {
                absolute,
                sample_rate,
            }),
            bpm,
            ..clock(absolute as f64 * bpm * 16.0 / f64::from(sample_rate))
        }
    }

    #[test]
    fn live_pattern_edges_follow_the_segment_after_a_tempo_jump() {
        let pattern = RatePattern::compile(PatternMode::Continuous, &gate_steps()).unwrap();
        let mut p = params();
        p.shape = Shape::Steps;
        p.count = 4;
        // At sample 24000 the host starts beat 1 at 60 BPM, then delivers
        // a new anchor halfway through the next tick (25 frames later).
        let grid = GridAnchor {
            sample: 24025,
            tick: 960.5,
        };
        for offset in [0, 1, 5999, 6000, 6001, 47999, 48000] {
            let reference = framed(48000 + offset, 48000, 60.);
            let mut shifted = reference;
            shifted.frame.as_mut().unwrap().absolute -= 24000;
            assert!(same_phase(
                pattern.phase(reference, &p),
                pattern.phase_on_grid(shifted, &p, grid)
            ));
        }
    }

    #[test]
    fn m7_exact_held_endpoints_across_signed_loops() {
        let hold = step(straight(4), StepRate::Hold);
        let reset = RatePattern::new(&[
            step(straight(4), sync(div(4, Feel::Dotted))),
            step(straight(4), sync(straight(4))),
            hold,
            hold,
        ])
        .unwrap();
        let mut six = [step(triplet(16), sync(straight(4))); 8];
        six[6..].fill(hold);
        let cont = RatePattern::compile(PatternMode::Continuous, &six).unwrap();
        let mut p = params();
        p.shape = Shape::Square;
        p.origin = Origin::Free;
        for lap in [-5, -2, -1, 0, 1, 17] {
            for (pattern, tick, cycle) in [
                (&reset, lap * 3840 + 1920, 1),
                (&cont, lap * 2880 + 960, lap + 1),
            ] {
                for delta in [0, 959, 960, 1919] {
                    let mut c = clock((tick + delta) as f64);
                    let phase = pattern.phase(c, &p);
                    assert_eq!((phase.cycle, phase.fraction), (cycle, 0.0));
                    // Shift preroll past V4's depth gate without changing phase modulo one.
                    c.voice_start = -8 * pattern.total_ticks();
                    assert_eq!(sample(pattern, c, &p).1, 1.0);
                }
            }
        }
    }

    #[test]
    fn m7_waveform_steps_follow_absolute_grid() {
        let mut p = params();
        p.shape = Shape::Steps;
        p.origin = Origin::Note;
        for (i, entry) in p.steps.iter_mut().enumerate() {
            entry.0 = i as f32 / 32.0;
        }
        for mode in [PatternMode::Reset, PatternMode::Continuous] {
            let pattern = RatePattern::compile(mode, &gate_steps()[..1]).unwrap();
            // First third at frame 6857; include a nonzero cycle, fractional
            // ticks and signed half-frame ties (±20 ticks at 44.1 kHz/125 BPM).
            for (count, anchor, lap, rate, bpm) in [
                (3, 0, 0, 48000, 140),
                (3, -960, 1, 48000, 140),
                (7, -4000, 2, 44100, 143),
                (32, 37, 3, 96000, 999),
                (3, -300, 0, 44100, 125),
                (3, -340, 0, 44100, 125),
            ] {
                p.count = count;
                for i in 1..count {
                    let tick =
                        (anchor + lap * 960) as f64 + 960.0 * f64::from(i) / f64::from(count);
                    let edge = (tick * f64::from(rate) / (16.0 * f64::from(bpm))).round() as i64;
                    for (frame, index) in [(edge - 1, i - 1), (edge, i)] {
                        let mut c = framed(frame, rate, f64::from(bpm));
                        c.seed.note_tick = anchor;
                        let expected = f32::from(index) / 32.0;
                        assert_eq!(Lfo::value(c, &p), expected);
                        assert_eq!(sample(&pattern, c, &p).1, expected, "frame {frame}");
                    }
                }
            }
        }
    }

    #[test]
    fn m7_sequential_render_and_absolute_seek_across_loop() {
        for mode in [PatternMode::Reset, PatternMode::Continuous] {
            let pattern = RatePattern::compile(mode, &gate_steps()).unwrap();
            let p = params();
            // 44.8 kHz gives exactly 20 frames per tick at 140 BPM.
            let render = |i| sample(&pattern, framed(i, 44800, 140.0), &p);
            let sequential: Vec<_> = (0..78000).map(render).collect();
            let (phase, value) = sequential[40000];
            assert_eq!(value, 1.0);
            assert_phase(
                phase,
                if mode == PatternMode::Reset { 0 } else { 3 },
                0.25,
                "step 3",
            );
            let seek = sample(&pattern, clock(2000.0), &p);
            assert!(same_phase(phase, seek.0));
            assert_eq!(value, seek.1);
            crate::alloc_guard::assert_no_alloc(|| {
                for block in [64, 256, 480, 512, 4096] {
                    for (n, chunk) in sequential.chunks(block).enumerate().rev() {
                        for (i, &(phase, value)) in chunk.iter().enumerate() {
                            let got = render((n * block + i) as i64);
                            assert!(same_phase(phase, got.0));
                            assert_eq!(value.to_bits(), got.1.to_bits());
                        }
                    }
                }
            });
        }
    }

    #[test]
    fn m7_gate_cycles_seek_and_detected_rates() {
        let p = params();
        let reset = RatePattern::compile(PatternMode::Reset, &gate_steps()).unwrap();
        let cont = RatePattern::compile(PatternMode::Continuous, &gate_steps()).unwrap();
        assert_eq!(PatternMode::default(), PatternMode::Reset);
        assert_eq!(reset.len(), 4);
        assert!(!reset.is_empty());
        assert_eq!(reset.total_ticks(), 3840);
        assert_eq!(reset.total_cycles(), 10.0);

        // Exact cycle starts over four beats: 1, 2, 3 and 4 cycles per beat.
        for (tick, reset_cycle, cont_cycle) in [
            (0, 0, 0),
            (960, 0, 1),
            (1440, 1, 2),
            (1920, 0, 3),
            (2240, 1, 4),
            (2560, 2, 5),
            (2880, 0, 6),
            (3120, 1, 7),
            (3360, 2, 8),
            (3600, 3, 9),
            (3840, 0, 10),
        ] {
            assert_phase(
                reset.phase(clock(tick as f64), &p),
                reset_cycle,
                0.0,
                &format!("reset tick {tick}"),
            );
            assert_phase(
                cont.phase(clock(tick as f64), &p),
                cont_cycle,
                0.0,
                &format!("continuous tick {tick}"),
            );
        }

        // Beat 3 is step 3 (1/8T), 80 ticks in: 0.25 cycles, reset 0 / continuous 3.
        let seek = reset.phase(clock(2000.0), &p);
        assert_phase(seek, 0, 0.25, "reset seek tick 2000");
        assert_phase(
            cont.phase(clock(2000.0), &p),
            3,
            0.25,
            "cont seek tick 2000",
        );
        let _ = reset.phase(clock(-12345.5), &p);
        assert!(same_phase(seek, reset.phase(clock(2000.0), &p)));
        assert!(same_phase(seek, resolve(&reset, clock(2000.0), &p)));

        // Resolver deltas only; the A3 detector is an integration gate.
        let expected_per_beat = [1.0, 2.0, 3.0, 4.0];
        let beat_hz = 140.0 / 60.0;
        for (beat, want_cycles) in expected_per_beat.into_iter().enumerate() {
            let a = cont.phase(clock(beat as f64 * 960.0), &p);
            let b = cont.phase(clock((beat + 1) as f64 * 960.0), &p);
            let delta = (b.cycle - a.cycle) as f64 + (b.fraction - a.fraction);
            let measured_hz = delta * beat_hz;
            let expected_hz = want_cycles * beat_hz;
            assert!(
                (measured_hz / expected_hz - 1.0).abs() <= 0.03,
                "beat {beat}: {measured_hz} vs {expected_hz}"
            );
        }
    }

    #[test]
    fn m7_fractional_cycles_holds_modes_origin_fine_and_offset() {
        let steps = [
            step(straight(8), sync(triplet(8))),
            step(straight(8), StepRate::Hold),
            step(straight(4), sync(straight(16))),
            step(straight(16), sync(triplet(8))),
        ];
        let reset = RatePattern::compile(PatternMode::Reset, &steps).unwrap();
        let cont = RatePattern::compile(PatternMode::Continuous, &steps).unwrap();
        assert_eq!(reset.total_ticks(), 2160);
        assert_eq!(reset.total_cycles(), 6.25);
        let p = params();

        for (tick, rc, rf, cc, cf) in [
            (0.0, 0, 0.0, 0, 0.0),
            (160.0, 0, 0.5, 0, 0.5),
            (480.0, 1, 0.5, 1, 0.5),
            (800.0, 1, 0.5, 1, 0.5),
            (960.0, 0, 0.0, 1, 0.5),
            (1200.0, 1, 0.0, 2, 0.5),
            (1920.0, 0, 0.0, 5, 0.5),
            (2000.0, 0, 0.25, 5, 0.75),
            (2160.0, 0, 0.0, 6, 0.25),
            (2400.0, 0, 0.75, 7, 0.0),
        ] {
            let label = format!("tick {tick}");
            assert_phase(reset.phase(clock(tick), &p), rc, rf, &label);
            assert_phase(cont.phase(clock(tick), &p), cc, cf, &label);
        }

        // Fractional fine applies exactly once to accumulated and frozen phases.
        let mut fine = params();
        fine.fine = 1.5;
        assert_phase(reset.phase(clock(160.0), &fine), 0, 0.75, "fine reset");
        assert_phase(reset.phase(clock(800.0), &fine), 2, 0.25, "fine hold");
        assert_phase(cont.phase(clock(2160.0), &fine), 9, 0.375, "fine loop");

        // Origin anchors the pattern; negative signed positions wrap continuously.
        let mut note = params();
        note.origin = Origin::Note;
        let mut c = clock(2100.0);
        c.seed.note_tick = 100;
        assert!(same_phase(
            reset.phase(c, &note),
            reset.phase(clock(2000.0), &p)
        ));
        let mut free = params();
        free.origin = Origin::Free;
        let mut f = clock(-500.0 + 2000.0);
        f.voice_start = -500;
        assert!(same_phase(
            cont.phase(f, &free),
            cont.phase(clock(2000.0), &p)
        ));

        // First-step hold freezes the offset initial phase; continuous adds loops.
        let hold_first = [
            step(straight(8), StepRate::Hold),
            step(straight(8), sync(straight(8))),
        ];
        let hr = RatePattern::compile(PatternMode::Reset, &hold_first).unwrap();
        let hc = RatePattern::compile(PatternMode::Continuous, &hold_first).unwrap();
        let mut off = params();
        off.phase_deg = 90.0;
        off.fine = 1.5;
        assert_phase(hr.phase(clock(400.0), &off), 0, 0.25, "first hold reset");
        assert_phase(hr.phase(clock(960.0), &off), 0, 0.25, "first hold loop");
        assert_phase(hc.phase(clock(400.0), &off), 0, 0.25, "first hold cont");
        assert_phase(hc.phase(clock(720.0), &off), 1, 0.0, "run after hold");
        assert_phase(hc.phase(clock(960.0), &off), 1, 0.75, "cont loop");
    }

    #[test]
    fn m7_signed_fractional_clocks_and_grid_rounding() {
        let single = [step(straight(4), sync(triplet(8)))];
        let reset = RatePattern::compile(PatternMode::Reset, &single).unwrap();
        let cont = RatePattern::compile(PatternMode::Continuous, &single).unwrap();
        let p = params();
        assert_phase(reset.phase(clock(-0.25), &p), 2, 0.999_218_75, "neg reset");
        assert_phase(cont.phase(clock(-0.25), &p), -1, 0.999_218_75, "neg cont");
        assert_phase(reset.phase(clock(-960.0), &p), 0, 0.0, "boundary reset");
        assert_phase(cont.phase(clock(-960.0), &p), -3, 0.0, "boundary cont");
        assert_phase(
            reset.phase(clock(-960.5), &p),
            2,
            0.998_437_5,
            "neg half reset",
        );
        assert_phase(
            cont.phase(clock(-960.5), &p),
            -4,
            0.998_437_5,
            "neg half cont",
        );

        let two = [
            step(triplet(8), sync(triplet(8))),
            step(triplet(8), sync(triplet(8))),
        ];
        let reset = RatePattern::compile(PatternMode::Reset, &two).unwrap();
        let cont = RatePattern::compile(PatternMode::Continuous, &two).unwrap();
        let mut square = params();
        square.shape = Shape::Square;
        let tick_at = |frame: i64| frame as f64 * 140.0 / 3000.0;
        // Boundary tick 320 at 140 BPM/48 kHz rounds to absolute frame 6857.
        let mut before = clock(tick_at(6856));
        before.frame = Some(Frame {
            absolute: 6856,
            sample_rate: 48000,
        });
        let mut at = clock(tick_at(6857));
        at.frame = Some(Frame {
            absolute: 6857,
            sample_rate: 48000,
        });
        assert_eq!(
            Lfo::value(
                Clock {
                    pattern: Some(reset.phase(before, &square)),
                    ..before
                },
                &square
            ),
            -1.0
        );
        assert_eq!(
            Lfo::value(
                Clock {
                    pattern: Some(reset.phase(at, &square)),
                    ..at
                },
                &square
            ),
            1.0
        );
        assert_phase(reset.phase(at, &square), 0, 0.0, "reset step edge");
        assert_phase(cont.phase(at, &square), 1, 0.0, "cont step edge");

        // Internal 1/8T square cycle edge also advances at frame 6857.
        let one = [step(straight(4), sync(triplet(8)))];
        let pat = RatePattern::compile(PatternMode::Reset, &one).unwrap();
        let mut sq = params();
        sq.shape = Shape::Square;
        let ph = pat.phase(at, &sq);
        assert_phase(ph, 1, 0.0, "internal grid edge");
        assert_eq!(
            Lfo::value(
                Clock {
                    pattern: Some(ph),
                    ..at
                },
                &sq
            ),
            1.0
        );
        let ph_before = pat.phase(before, &sq);
        assert_eq!(
            Lfo::value(
                Clock {
                    pattern: Some(ph_before),
                    ..before
                },
                &sq
            ),
            -1.0
        );
    }

    #[test]
    fn m7_random_cycles_and_populated_partition_parity() {
        let steps = [
            step(straight(8), sync(triplet(8))),
            step(straight(8), StepRate::Hold),
            step(straight(4), sync(straight(16))),
            step(straight(16), sync(triplet(8))),
        ];
        let cont = RatePattern::compile(PatternMode::Continuous, &steps).unwrap();
        let mut hold = params();
        hold.shape = Shape::Hold;
        let mut at = clock(0.0);
        at.seed = Seed {
            note_tick: 17,
            key: 64,
        };
        let value = |tick: f64| {
            let mut c = clock(tick);
            c.seed = at.seed;
            let ph = cont.phase(c, &hold);
            Lfo::value(
                Clock {
                    pattern: Some(ph),
                    ..c
                },
                &hold,
            )
        };
        let frozen = value(600.0);
        for tick in [480.0, 600.0, 800.0, 960.0] {
            assert_eq!(value(tick), frozen, "hold freeze at {tick}");
        }
        assert_eq!(value(479.999), frozen, "continuous cycle continuity");
        assert_eq!(value(2159.999), value(2160.0), "loop wrap cycle continuity");
        assert_ne!(value(2000.0), frozen, "running step changes cycle");

        // All 32 slots populated, nonzero, and varied.
        let mut populated = [PatternStep::new(straight(4), StepRate::Hold); 32];
        for (i, slot) in populated.iter_mut().enumerate() {
            let length = if i % 3 == 0 {
                triplet(32)
            } else {
                straight(16)
            };
            let rate = match i % 4 {
                0 => sync(triplet(64)),
                1 => sync(straight(32)),
                2 => sync(triplet(16)),
                _ => StepRate::Hold,
            };
            *slot = step(length, rate);
        }
        let full = RatePattern::compile(PatternMode::Continuous, &populated).unwrap();
        assert_eq!(full.len(), 32);
        assert_eq!(full.step(31), Some(populated[31]));
        assert!(full.step(32).is_none());
        let short = RatePattern::compile(PatternMode::Continuous, &populated[..4]).unwrap();
        let clean = RatePattern::compile(PatternMode::Continuous, &populated[..4]).unwrap();
        assert_eq!(short.len(), 4);
        assert!(short.step(4).is_none());
        let p = params();
        for tick in [-100.0, 0.0, 80.0, 160.0, 239.5, 300.0, 1919.25] {
            assert!(same_phase(
                short.phase(clock(tick), &p),
                clean.phase(clock(tick), &p)
            ));
        }
        assert!(!same_phase(
            full.phase(clock(130.0), &p),
            full.phase(clock(0.0), &p)
        ));

        let mut reference = [0f32; 4096];
        for (frame, slot) in reference.iter_mut().enumerate() {
            let mut c = clock(frame as f64 * 140.0 * 16.0 / 48000.0);
            c.frame = Some(Frame {
                absolute: frame as i64,
                sample_rate: 48000,
            });
            let ph = full.phase(c, &hold);
            *slot = Lfo::value(
                Clock {
                    pattern: Some(ph),
                    ..c
                },
                &hold,
            );
        }
        assert!(reference.iter().any(|&v| v != reference[0]));
        for block in [64usize, 256, 480, 512, 4096] {
            let mut rendered = [0f32; 4096];
            let mut start = 0;
            while start < 4096 {
                let end = (start + block).min(4096);
                for (frame, slot) in rendered.iter_mut().enumerate().take(end).skip(start) {
                    let mut c = clock(frame as f64 * 140.0 * 16.0 / 48000.0);
                    c.frame = Some(Frame {
                        absolute: frame as i64,
                        sample_rate: 48000,
                    });
                    let ph = full.phase(c, &hold);
                    *slot = Lfo::value(
                        Clock {
                            pattern: Some(ph),
                            ..c
                        },
                        &hold,
                    );
                }
                start = end;
            }
            assert_eq!(rendered, reference, "block {block}");
        }
    }

    #[test]
    fn m7_guards_and_allocation_free_resolution() {
        let steps = [
            step(triplet(8), sync(triplet(8))),
            step(triplet(8), StepRate::Hold),
            step(straight(4), sync(straight(16))),
        ];
        assert_eq!(
            RatePattern::compile(PatternMode::Reset, &[]).unwrap_err(),
            PatternError::Empty
        );
        let too_many = [PatternStep::new(straight(4), StepRate::Hold); 33];
        assert_eq!(
            RatePattern::compile(PatternMode::Reset, &too_many).unwrap_err(),
            PatternError::TooManySteps
        );
        let pattern = RatePattern::compile(PatternMode::Continuous, &steps).unwrap();
        let mut p = params();
        p.fine = f64::NAN;
        p.phase_deg = f64::INFINITY;
        p.width = f32::NAN;
        let mut c = clock(0.0);
        c.frame = Some(Frame {
            absolute: i64::MAX,
            sample_rate: 0,
        });
        c.bpm = f64::NAN;
        c.voice_start = i64::MIN;
        c.seed.note_tick = i64::MAX;
        crate::alloc_guard::assert_no_alloc(|| {
            for shape in [Shape::Steps, Shape::Square, Shape::Pulse, Shape::Hold] {
                let mut discrete = params();
                discrete.shape = shape;
                discrete.count = 3;
                for frame in [-6857, 0, 2286, 6857, 7000, i64::MAX] {
                    let (phase, value) = sample(&pattern, framed(frame, 48000, 140.0), &discrete);
                    assert!((0.0..1.0).contains(&phase.fraction) && value.is_finite());
                }
            }
            for i in 0..4096 {
                let mut q = clock(f64::from(i) * 0.3125 - 640.0);
                q.frame = Some(Frame {
                    absolute: i as i64 - 640,
                    sample_rate: 48000,
                });
                let ph = pattern.phase(q, &p);
                assert!(ph.fraction.is_finite() && (0.0..1.0).contains(&ph.fraction));
            }
            for tick in [
                f64::NAN,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::MAX,
                -1e30,
                -0.0,
            ] {
                let mut q = c;
                q.tick = tick;
                let ph = pattern.phase(q, &p);
                assert!(ph.fraction.is_finite() && (0.0..1.0).contains(&ph.fraction));
                assert!(
                    Lfo::value(
                        Clock {
                            pattern: Some(ph),
                            ..q
                        },
                        &p
                    )
                    .is_finite()
                );
            }
        });
    }
}
