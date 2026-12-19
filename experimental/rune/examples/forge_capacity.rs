//! Serial, unpaced Forge live block probe. See docs/evidence/forge-live-capacity.md.
use anyhow::{Context, Result, ensure};
use rizz_dsp::forge::presets;
use rizz_engine::forge_live::{
    AdapterEvent, ControlState, Generation, ParameterBank, SUSTAIN, default_normalized,
    flush_automation_params, patch_parameters, push_adapter,
};
use std::{sync::Arc, time::Instant};

const RATE: usize = 48_000;
const PERIOD: usize = RATE / 4;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Case {
    Idle,
    Active,
    Sustained,
}

struct Track {
    generation: Box<Generation>,
    root: u8,
    left: Vec<f32>,
    right: Vec<f32>,
    signal: bool,
}

impl Track {
    fn block(&mut self, case: Case, base: usize, lift: bool) -> bool {
        let frames = self.left.len();
        let params = &self.generation.params.values;
        let state = &mut self.generation.render;
        state.adapter_events.clear();
        state.automation.reset(params);
        if case == Case::Sustained && (base == 0 || lift) {
            state
                .automation
                .push(SUSTAIN, 0, if lift { 0. } else { 1. }, frames as i32);
        }
        // Identical absolute event times even for non-divisor block sizes.
        if case == Case::Active || (case == Case::Sustained && base < PERIOD) {
            for edge in [0, 9_000] {
                let offset = (PERIOD + edge - base % PERIOD) % PERIOD;
                if offset >= frames || (case == Case::Sustained && base + offset >= PERIOD) {
                    continue;
                }
                for interval in [0, 4, 7, 11] {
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

fn run(count: usize, case: Case, frames: usize) -> Result<()> {
    let mut control = ControlState::new(Arc::new(ParameterBank::new(std::array::from_fn(
        default_normalized,
    ))));
    control.sample_rate = RATE as u32;
    control.maxblock = frames;
    let mut tracks = Vec::with_capacity(count);
    for i in 0..count {
        let (name, root) = if i % 2 == 0 {
            ("Wobble 1/8T", 31)
        } else {
            ("Parade Float", 48)
        };
        let patch = presets::find(name)
            .context("missing factory preset")?
            .patch_json();
        tracks.push(Track {
            generation: control.prepare_generation(&patch, patch_parameters(&patch))?,
            root: root + (i / 2) as u8,
            left: vec![0.; frames],
            right: vec![0.; frames],
            signal: false,
        });
    }

    let warmup = RATE.div_ceil(frames);
    let blocks = (6 * RATE).div_ceil(frames);
    let total = warmup + blocks;
    let mut times = Vec::with_capacity(blocks);
    for block in 0..total {
        let start = Instant::now();
        let mut ok = true;
        for track in &mut tracks {
            ok &= track.block(case, block * frames, false);
        }
        let ns = start.elapsed().as_nanos();
        ensure!(ok, "live block rejected");
        if block >= warmup {
            times.push(ns);
        }
        for track in &mut tracks {
            let mut signal = false;
            for &sample in track.left.iter().chain(&track.right) {
                ensure!(sample.is_finite(), "nonfinite output");
                signal |= sample != 0.;
            }
            ensure!(case != Case::Idle || !signal, "idle signal");
            if (total - block) * frames <= PERIOD {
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
                track.block(case, total * frames, true),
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
    if case == Case::Active {
        let mut stats = [(0usize, 0usize, 0u128); 3];
        for (i, &ns) in times.iter().enumerate() {
            let phase = (i + warmup) * frames % PERIOD;
            let class = if (PERIOD - phase) % PERIOD < frames {
                0
            } else if (PERIOD + 9000 - phase) % PERIOD < frames {
                1
            } else {
                2
            };
            let (total, misses, worst) = &mut stats[class];
            *total += 1;
            *misses += usize::from(ns * RATE as u128 > frames as u128 * 1_000_000_000);
            *worst = (*worst).max(ns);
        }
        for (kind, (total, misses, worst)) in
            ["attack", "release", "between"].into_iter().zip(stats)
        {
            eprintln!(
                "frames={frames} tracks={count} {kind} misses={misses}/{total} worst_us={:.3}",
                worst as f64 / 1000.
            );
        }
    }
    times.sort_unstable();
    let us = |p: usize| times[(blocks * p).div_ceil(100) - 1] as f64 / 1000.;
    let mean = times.iter().sum::<u128>() as f64 / blocks as f64 / 1000.;
    let load = 100. * mean * RATE as f64 / (frames as f64 * 1e6);
    let misses = times
        .iter()
        .filter(|&&ns| ns * RATE as u128 > frames as u128 * 1_000_000_000)
        .count();
    println!(
        "{RATE},{frames},{count},{case:?},{blocks},{mean:.3},{:.3},{:.3},{:.3},{:.3},{load:.3},{misses}",
        us(50),
        us(95),
        us(99),
        us(100)
    );
    Ok(())
}

fn main() -> Result<()> {
    let frames = std::env::args()
        .nth(1)
        .map_or(Ok(256), |s| s.parse::<usize>())?;
    ensure!((64..=512).contains(&frames), "expected 64..512 frames");
    println!(
        "hz,frames,tracks,case,blocks,mean_us,p50_us,p95_us,p99_us,max_us,mean_pct,over_deadline"
    );
    for count in [4, 8, 16] {
        for case in [Case::Idle, Case::Active, Case::Sustained] {
            run(count, case, frames)?;
        }
    }
    Ok(())
}
