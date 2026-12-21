//! Serial, unpaced Forge live block probe. See docs/evidence/forge-live-capacity.md.
//!
//! `forge_capacity [frames]` retains the 48 kHz baseline (default 256).
//! `forge_capacity --matrix [hz [frames [tracks]]]` adds 32 tracks and two
//! matched pad workloads. Omit trailing arguments to sweep those dimensions;
//! e.g. `--matrix 48000 256` runs all four tiers at one device setting.
//! `--attribute` pairs the same 48 kHz / 256 / eight-track release score
//! with static, timbre-only, expression-only and combined automation.
//! `--bend` separates moving pitch from fixed detuning and wheel/pressure
//! with the same six parameter queues. Both probes reverse order on pass two.
//! CSV on stdout; burst diagnostics on stderr. Misses are elapsed times over
//! the block budget, not device xruns. No mixer, inserts, GUI or host I/O.
use anyhow::{Context, Result, ensure};
use rizz_dsp::forge::presets;
use rizz_engine::forge_live::{
    AdapterEvent, AutomationBlock, BEND, ControlState, Generation, PRESSURE, ParameterBank,
    SUSTAIN, WHEEL, default_normalized, flush_automation_params, patch_parameters, push_adapter,
};
use std::{sync::Arc, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Case {
    Idle,
    Active,
    Sustained,
    Tails,
    Flat,
    Timbre,
    Detuned,
    BendOnly,
    WheelPressure,
    Expression,
    DenseAutomation,
}

impl Case {
    fn pads(self) -> bool {
        !matches!(self, Self::Idle | Self::Active | Self::Sustained)
    }

    fn automated(self) -> bool {
        self.pads() && self != Self::Tails
    }
}

// First filter cutoff, oscillator-one position and level, then performance.
const CONTROLS: [usize; 6] = [0, 2, 4, WHEEL, PRESSURE, BEND];
const POINT_FRAMES: usize = 8;

fn automate(automation: &mut AutomationBlock, base: usize, frames: usize, beat: usize, case: Case) {
    // One point per eight frames including the final sample (at most 128
    // points/queue). Carry the previous endpoint via the real parameter bank.
    for start in (0..frames).step_by(POINT_FRAMES) {
        let offset = (start + POINT_FRAMES).min(frames) - 1;
        let phase = ((base + offset) % (2 * beat)) as f64 / beat as f64;
        let x = (phase - 1.).abs();
        let values = [
            0.48 + 0.36 * x,
            0.9 - 0.8 * x,
            0.35 + 0.2 * x,
            x,
            1. - x,
            0.46 + 0.08 * x,
        ];
        for (index, value) in CONTROLS.into_iter().zip(values) {
            // Keep the exact six queues and offsets in every automated run.
            // Freeze the other axis at its original normalized patch value.
            let moving = match case {
                Case::BendOnly => index == BEND,
                Case::WheelPressure => matches!(index, WHEEL | PRESSURE),
                Case::Expression => index >= WHEEL,
                Case::Timbre => index < WHEEL,
                Case::DenseAutomation => true,
                _ => false,
            };
            let value = if moving {
                value
            } else {
                automation.initial[index]
            };
            automation.push(index, offset as i32, value, frames as i32);
        }
    }
}

// Offsets to the next attack and key-up. Every supported block is shorter
// than either part of the cycle, so at most one edge falls inside it.
fn edges(base: usize, period: usize) -> [usize; 2] {
    let phase = base % period;
    [0, 3 * period / 4].map(|edge| (period + edge - phase) % period)
}

struct Track {
    generation: Box<Generation>,
    root: u8,
    left: Vec<f32>,
    right: Vec<f32>,
    signal: bool,
}

impl Track {
    fn block(&mut self, case: Case, period: usize, base: usize, lift: bool) -> bool {
        let frames = self.left.len();
        let params = &self.generation.params.values;
        let state = &mut self.generation.render;
        state.adapter_events.clear();
        state.automation.reset(params);
        if case.automated() {
            automate(&mut state.automation, base, frames, period, case);
        } else if case == Case::Sustained && (base == 0 || lift) {
            state
                .automation
                .push(SUSTAIN, 0, if lift { 0. } else { 1. }, frames as i32);
        }
        // Identical absolute event times even for non-divisor block sizes.
        if case != Case::Idle && (case != Case::Sustained || base < period) {
            for (edge, offset) in edges(base, period).into_iter().enumerate() {
                if offset >= frames || (case == Case::Sustained && base + offset >= period) {
                    continue;
                }
                // Cmaj7, Am7/C, Fmaj7/C, G7/D. Derive both edges from the
                // event's beat, even if the attack is mid-block.
                let chord = if case.pads() {
                    match (base + offset) / period % 4 {
                        1 => [0, 4, 7, 9],
                        2 => [0, 4, 5, 9],
                        3 => [2, 5, 7, 11],
                        _ => [0, 4, 7, 11],
                    }
                } else {
                    [0, 4, 7, 11]
                };
                for interval in chord {
                    let pitch = self.root + interval;
                    let note_id = i32::from(pitch);
                    let sample = offset as u32;
                    push_adapter(
                        state,
                        if edge == 0 {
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
        }
        state.sort_adapter_events();
        state.merge_and_convert(frames as i32);
        let ok = state.render_live_block(base as i64, &mut self.left, &mut self.right);
        state.finish_control_levels(frames as i32);
        flush_automation_params(params, &state.automation, frames as i32);
        ok
    }
}

fn run(
    rate: usize,
    frames: usize,
    count: usize,
    case: Case,
    fingerprint: bool,
) -> Result<blake3::Hash> {
    let mut pcm = blake3::Hasher::new();
    let mut control = ControlState::new(Arc::new(ParameterBank::new(std::array::from_fn(
        default_normalized,
    ))));
    control.sample_rate = rate as u32;
    control.maxblock = frames;
    // Pads change on quarter notes at 120 BPM, otherwise eighth notes.
    let period = if case.pads() { rate / 2 } else { rate / 4 };
    let mut tracks = Vec::with_capacity(count);
    for i in 0..count {
        let (name, root) = if case.pads() {
            // Both presets release for longer than the 125 ms key-up gap.
            let name = if i.is_multiple_of(2) {
                "Pine Resin"
            } else {
                "Soft Focus"
            };
            (name, 36 + 12 * ((i / 2) % 3) as u8)
        } else if i.is_multiple_of(2) {
            ("Wobble 1/8T", 31 + (i / 2) as u8)
        } else {
            ("Parade Float", 48 + (i / 2) as u8)
        };
        let patch = presets::find(name)
            .context("missing factory preset")?
            .patch_json();
        let mut values = patch_parameters(&patch);
        // One static +16 cent offset from the first sample. Starting the bank
        // at the endpoint avoids accidentally timing a ramp on the first chord.
        if case == Case::Detuned {
            values[BEND] = 0.54;
        }
        tracks.push(Track {
            generation: control.prepare_generation(&patch, values)?,
            root,
            left: vec![0.; frames],
            right: vec![0.; frames],
            signal: false,
        });
    }

    let warmup = rate.div_ceil(frames);
    let blocks = (6 * rate).div_ceil(frames);
    let total = warmup + blocks;
    let mut times = Vec::with_capacity(blocks);
    for block in 0..total {
        let start = Instant::now();
        let mut ok = true;
        for track in &mut tracks {
            ok &= track.block(case, period, block * frames, false);
        }
        let ns = start.elapsed().as_nanos();
        ensure!(ok, "live block rejected");
        if block >= warmup {
            times.push(ns);
        }
        // Last full block before each pad attack: no keys down, yet the
        // release must still be sounding. Check outside the timed section.
        let before_attack = edges((block + 1) * frames, period)[0] < frames;
        for (i, track) in tracks.iter_mut().enumerate() {
            if fingerprint {
                for channel in [&track.left, &track.right] {
                    for sample in channel {
                        pcm.update(&sample.to_le_bytes());
                    }
                }
            }
            let mut peak = 0_f32;
            for &sample in track.left.iter().chain(&track.right) {
                ensure!(sample.is_finite(), "nonfinite output");
                peak = peak.max(sample.abs());
            }
            ensure!(case != Case::Idle || peak == 0., "idle signal");
            let signal = peak > 1e-6; // Don't accept numerical residue as a sounding track.
            let state = &track.generation.render;
            if case.pads() && before_attack {
                ensure!(
                    state.lanes.lane_key.iter().all(|&key| key == u16::MAX),
                    "held key in tail gap: track {i}, block {block}"
                );
                ensure!(
                    signal && state.node.as_ref().context("no node")?.has_pending_tail(),
                    "missing tail: track {i}, block {block}"
                );
            }
            if case.automated() {
                ensure!(
                    CONTROLS.iter().all(
                        |&index| state.automation.count[index] == frames.div_ceil(POINT_FRAMES)
                    ),
                    "automation truncated: track {i}, block {block}"
                );
            }
            if (total - block) * frames <= rate / 4 {
                track.signal |= signal;
            }
        }
    }
    for track in &mut tracks {
        ensure!(case == Case::Idle || track.signal, "silent final window");
        if case == Case::Sustained {
            let deferred = &track.generation.render.lanes.sustained;
            ensure!(deferred.iter().filter(|&&s| s).count() == 4, "lost sustain");
            ensure!(
                track.block(case, period, total * frames, true),
                "pedal lift rejected"
            );
            ensure!(
                !track.generation.render.lanes.sustained.contains(&true),
                "stuck pedal"
            );
        }
        let state = &track.generation.render;
        ensure!(state.dropped_events == 0, "dropped event");
        ensure!(
            state.node.as_ref().context("no node")?.invalid_samples() == 0,
            "invalid DSP sample"
        );
    }
    // Diagnose bursts without adding branch instrumentation to a timed block.
    // Classify by actual attack offsets, not by approximate callback number.
    let missed = |ns: u128| ns * rate as u128 > frames as u128 * 1_000_000_000;
    if case == Case::Active || case.pads() {
        let mut stats = [(0usize, 0usize, 0u128); 3];
        for (i, &ns) in times.iter().enumerate() {
            let [attack, release] = edges((i + warmup) * frames, period);
            let class = if attack < frames {
                0
            } else if release < frames {
                1
            } else {
                2
            };
            let (total, misses, worst) = &mut stats[class];
            *total += 1;
            *misses += usize::from(missed(ns));
            *worst = (*worst).max(ns);
        }
        for (kind, (total, misses, worst)) in
            ["attack", "release", "between"].into_iter().zip(stats)
        {
            eprintln!(
                "hz={rate} frames={frames} tracks={count} case={case:?} {kind} misses={misses}/{total} worst_us={:.3}",
                worst as f64 / 1000.
            );
        }
    }
    times.sort_unstable();
    let us = |p: usize| times[(blocks * p).div_ceil(100) - 1] as f64 / 1000.;
    let mean = times.iter().sum::<u128>() as f64 / blocks as f64 / 1000.;
    let load = 100. * mean * rate as f64 / (frames as f64 * 1e6);
    let misses = times.iter().filter(|&&ns| missed(ns)).count();
    println!(
        "{rate},{frames},{count},{case:?},{blocks},{mean:.3},{:.3},{:.3},{:.3},{:.3},{load:.3},{misses}",
        us(50),
        us(95),
        us(99),
        us(100)
    );
    Ok(pcm.finalize())
}

fn main() -> Result<()> {
    const USAGE: &str = "forge_capacity [frames] | forge_capacity --matrix [hz [frames [tracks]]] | forge_capacity --attribute | forge_capacity --bend";
    const RATES: [usize; 4] = [44_100, 48_000, 88_200, 96_000];
    const SIZES: [usize; 6] = [64, 128, 256, 480, 512, 1024];
    const TRACKS: [usize; 4] = [4, 8, 16, 32];
    let mut args = std::env::args().skip(1);
    let first = args.next();
    if matches!(first.as_deref(), Some("--help" | "-h")) {
        println!(
            "{USAGE}\nBaseline: 48000 Hz, 64..512 frames (default 256), 4/8/16 tracks.\nMatrix defaults: Hz {RATES:?}, frames {SIZES:?} (accepts 32..1024), tracks {TRACKS:?}."
        );
        return Ok(());
    }
    if matches!(first.as_deref(), Some("--attribute" | "--bend")) {
        ensure!(args.next().is_none(), USAGE);
        println!(
            "hz,frames,tracks,case,blocks,mean_us,p50_us,p95_us,p99_us,max_us,mean_pct,over_deadline"
        );
        let bend = first.as_deref() == Some("--bend");
        let mut order = if bend {
            [
                Case::Flat,
                Case::Detuned,
                Case::BendOnly,
                Case::WheelPressure,
                Case::Expression,
            ]
        } else {
            [
                Case::Tails,
                Case::Flat,
                Case::Timbre,
                Case::Expression,
                Case::DenseAutomation,
            ]
        };
        let mut reference = std::collections::BTreeMap::new();
        for pass in 0..2 {
            for case in order {
                let hash = run(48_000, 256, 8, case, true)?;
                eprintln!("pass={pass} case={case:?} all_channels={hash}");
                if let Some(expected) = reference.insert(case as u8, hash) {
                    ensure!(expected == hash, "PCM mismatch at {case:?}, pass {pass}");
                }
            }
            let pcm = |case: Case| reference[&(case as u8)];
            if bend {
                ensure!(
                    pcm(Case::Flat) != pcm(Case::Detuned),
                    "fixed detuning had no effect"
                );
                ensure!(
                    pcm(Case::BendOnly) != pcm(Case::Flat)
                        && pcm(Case::BendOnly) != pcm(Case::Detuned),
                    "moving bend had no distinct output"
                );
                ensure!(
                    pcm(Case::Expression) != pcm(Case::WheelPressure),
                    "bend lost with expression"
                );
                eprintln!(
                    "pass={pass} wheel_pressure_changes_pcm={} with_bend={}",
                    pcm(Case::Flat) != pcm(Case::WheelPressure),
                    pcm(Case::BendOnly) != pcm(Case::Expression)
                );
            } else {
                ensure!(
                    pcm(Case::Flat) == pcm(Case::Tails),
                    "static queues changed release PCM"
                );
            }
            order.reverse();
        }
        return Ok(());
    }
    let matrix = first.as_deref() == Some("--matrix");
    let mut cases = vec![Case::Idle, Case::Active, Case::Sustained];
    let (rates, sizes, counts) = if matrix {
        let mut axis = |defaults: &[usize]| -> Result<Vec<usize>> {
            match args.next() {
                Some(s) => Ok(vec![s.parse().context(USAGE)?]),
                None => Ok(defaults.to_vec()),
            }
        };
        let rates = axis(&RATES)?;
        let sizes = axis(&SIZES)?;
        let counts = axis(&TRACKS)?;
        ensure!(RATES.contains(&rates[0]), "expected Hz in {RATES:?}");
        ensure!((32..=1024).contains(&sizes[0]), "expected 32..1024 frames");
        ensure!(TRACKS.contains(&counts[0]), "expected tracks in {TRACKS:?}");
        cases.extend([Case::Tails, Case::DenseAutomation]);
        (rates, sizes, counts)
    } else {
        let frames = first
            .map_or(Ok(256), |s| s.parse::<usize>())
            .context(USAGE)?;
        ensure!((64..=512).contains(&frames), "expected 64..512 frames");
        (vec![48_000], vec![frames], vec![4, 8, 16])
    };
    ensure!(args.next().is_none(), USAGE);
    println!(
        "hz,frames,tracks,case,blocks,mean_us,p50_us,p95_us,p99_us,max_us,mean_pct,over_deadline"
    );
    for rate in rates {
        for &frames in &sizes {
            for &count in &counts {
                for &case in &cases {
                    run(rate, frames, count, case, false).with_context(|| {
                        format!("hz={rate} frames={frames} tracks={count} case={case:?}")
                    })?;
                }
            }
        }
    }
    Ok(())
}
