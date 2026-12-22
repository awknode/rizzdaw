//! Opt-in release workload. From the repository root:
//! cargo test --offline --locked --release --manifest-path experimental/rune/Cargo.toml --lib --features manifold-experimental controller::audio::mixed_callback::studio_mixed_callback -- --exact --ignored --nocapture --test-threads=1
//!
//! Stepped wall time includes the allocation counter boundary, device bridge,
//! Studio renderer and stereo conversion. It excludes fixture work, edits,
//! telemetry drains and reporting. Overruns compare this cost to one device
//! period; the stepped driver cannot measure OS scheduling or hardware xruns.
use crate::controller::{
    Controller, MidiNote, forge,
    manifold::{
        self, Source,
        grain_voice::{GrainVoice, print},
        granular::GrainSource,
        score,
    },
    monitor::{self, Input, Voice},
};
use anyhow::{Context, Result, ensure};
use rizz_audio_io::{
    AudioSettings, StreamCallbacks,
    fake::{FakeBackend, FakeDevice},
};
use rizz_core::{BuiltinKind, DeviceId, TrackId, edit::DeviceTarget};
use rizz_engine::{
    alloc_guard,
    automation::{Point, Shape},
};
use std::{collections::BTreeMap, path::Path, sync::Arc, time::Instant};

const RATE: u32 = 48_000;
const WARMUP: usize = 128;
const BLOCKS: usize = 4096;
const POLL_BLOCKS: usize = 8;

struct Mix {
    forge: TrackId,
    filter: DeviceId,
    strings: TrackId,
    grain: TrackId,
}

// Print the actual native part, then use its verified first pluck as the
// physical crop for a separate, seeded cloud. Both WAVs play as resident
// material; only Forge is a scheduled live instrument in the measured graph.
fn fixture(dir: &Path) -> Result<Mix> {
    let path = Controller::create(&dir.join("Blank.rizz"))?;
    let mut ctl = Controller::open(path, true)?;
    ctl.set_tempo(120.)?;
    assert_eq!(ctl.render_rate(), RATE);
    let blank = ctl.project().clone();
    let grain = blank.tracks()[0].id();
    let strings = ctl.add_manifold_track(&blank)?;
    let snapshot = ctl.project().clone();
    let Source::Native(part) = manifold::inspect(&snapshot, strings, true)? else {
        anyhow::bail!("missing native Strings")
    };
    let notes = [60, 64, 67, 62]
        .into_iter()
        .enumerate()
        .map(|(i, key)| score::Note {
            occurrence: i as i32 + 1,
            channel: 0,
            key,
            velocity: 100,
            start: i as i64 * 960,
            duration: 840,
        })
        .collect();
    ctl.replace_manifold_notes(&snapshot, strings, part.instance(), notes)?;
    let prepared = ctl
        .prepare_manifold_print(strings, part.instance(), 4800)?
        .render_native()?;
    ctl.commit_manifold_print(prepared)?;
    let doc = ctl.project();
    let clip = &doc.track(strings).unwrap().clips()[0];
    let source = GrainSource::new(&doc.media()[&clip.media()], 0..12_000)?;
    let pcm = source.read_stereo(doc, ctl.source(), 8 << 20)?;
    let voice = GrainVoice::prepare(pcm, source.rate(), RATE)?;
    let cloud = print::write(
        voice,
        RATE,
        &[print::Note {
            start: 0,
            end: 96_000,
            pitch: 55,
            velocity: 0.5,
        }],
        ctl.source(),
        doc.meta().id,
    )?;
    ctl.import_audio(cloud.import_path()?, grain, 0)?;

    let forge = ctl.add_forge_track("Gold Finch")?;
    let mut notes = Vec::new();
    for beat in 0..4 {
        for key in [60, 64, 67] {
            notes.push(MidiNote {
                start: 960 * beat,
                duration: 900,
                key,
                velocity: 82,
            });
        }
    }
    ctl.record_midi(forge, 0, notes)?;
    let target = DeviceTarget::Track(forge);
    let filter = ctl.insert_builtin(target, 0, BuiltinKind::Filter)?;
    for (tick, value) in [(0, 500.), (1920, 4500.), (3840, 500.)] {
        ctl.edit_automation(
            target,
            filter,
            "freq_hz",
            None,
            Some(Point {
                tick,
                value,
                shape: Shape::Curved,
            }),
        )?;
    }
    ctl.set_master_volume(-12.)?;
    ctl.set_loop(Some((0, 3840)), true)?;
    ctl.save_as(&dir.join("Mixed.rizz"))?;
    Ok(Mix {
        forge,
        filter,
        strings,
        grain,
    })
}

fn device(ctl: &mut Controller, frames: usize) -> Result<(FakeBackend, StreamCallbacks)> {
    let backend = FakeBackend::new();
    backend.add_device(FakeDevice::new("mixed", "Studio mixed callback"));
    backend.set_default(Some("mixed"));
    ctl.replace_output(
        Some(AudioSettings {
            sample_rate: Some(RATE),
            buffer_size: Some(frames as u32),
            ..Default::default()
        }),
        Box::new(backend.clone()),
    )?;
    let (_, format, playing) = backend.active_stream().context("missing stream")?;
    assert!(playing);
    assert_eq!(
        (format.sample_rate, format.channels, format.buffer_size),
        (RATE, 2, frames as u32)
    );
    let cb = backend.callbacks().context("missing stepped callback")?;
    Ok((backend, cb))
}

// Eight control edges per 256 blocks. Installation replaces the previous
// voice on later passes. Mute/unmute submit replacement plans. Each change
// is prepared outside the timer; its consumption is part of the callback.
fn transition(ctl: &mut Controller, mix: &Mix, step: usize) -> Result<Option<&'static str>> {
    let label = match step {
        0 => {
            ctl.seek(960)?;
            "seek"
        }
        32 => {
            let track = ctl.project().track(mix.forge).unwrap().clone();
            let voice = Voice::prepare_following(&track, RATE, monitor::BLOCK, 120.)?;
            ctl.install_track_monitor(voice, RATE, &track)?;
            ctl.monitor_input(Input::NoteOn {
                sample: 0,
                channel: 0,
                pitch: 76,
                note_id: 77,
                velocity: 0.6,
            })?;
            "monitor_attack"
        }
        64 => {
            ctl.panic_monitor();
            "monitor_panic"
        }
        96 | 112 => {
            ctl.set_mute(mix.grain, step == 96)?;
            if step == 96 { "mute" } else { "unmute" }
        }
        144 => {
            ctl.seek(3839)?; // wrap 25 frames into this callback
            "seek_wrap"
        }
        192 => {
            ctl.stop()?;
            "stop"
        }
        196 => {
            assert!(!ctl.audio.handle.status().snapshot().playing);
            ctl.seek(0)?;
            ctl.play()?;
            "restart"
        }
        _ => return Ok(None),
    };
    Ok(Some(label))
}

#[derive(Clone, Copy)]
struct Sample {
    block: usize,
    ns: u128,
    heap_calls: u64,
}

fn report(label: &str, frames: usize, samples: &mut [Sample]) -> u64 {
    samples.sort_unstable_by_key(|s| (s.ns, s.block));
    let n = samples.len();
    let percentile = |p: usize| samples[(p * n).div_ceil(100) - 1].ns;
    let period = frames as u128 * 1_000_000_000;
    let deadline = period as f64 / f64::from(RATE);
    let mean = samples.iter().map(|s| s.ns).sum::<u128>() as f64 / n as f64;
    let max = samples[n - 1];
    let overruns = samples
        .iter()
        .filter(|s| s.ns * u128::from(RATE) > period)
        .count();
    // The existing thread-local allocator counts alloc, alloc_zeroed,
    // realloc and dealloc together. Zero rules out every kind of call.
    let calls: u64 = samples.iter().map(|s| s.heap_calls).sum();
    eprintln!(
        "studio_mixed phase={label} rate={RATE} frames={frames} n={n} p50_ns={} p95_ns={} p99_ns={} max_ns={} deadline_ns={deadline:.2} overruns={overruns} alloc_realloc_dealloc_calls={calls} mean_load_pct={:.3} p99_load_pct={:.3} max_block={}",
        percentile(50),
        percentile(95),
        percentile(99),
        max.ns,
        mean * 100. / deadline,
        percentile(99) as f64 * 100. / deadline,
        max.block
    );
    calls
}

fn run(path: &Path, mix: &Mix, frames: usize) -> Result<u64> {
    let mut ctl = Controller::open(path, true)?;
    let track = ctl.project().track(mix.forge).unwrap();
    assert!(forge::live_midi(track));
    assert_eq!(Controller::midi_grid(&track.clips()[0])?.notes.len(), 12);
    let lane = ctl.automation_lane(DeviceTarget::Track(mix.forge), mix.filter, "freq_hz")?;
    assert_eq!(lane.at(0), Some(500.));
    assert_eq!(lane.at(1920), Some(4500.));
    let Source::Native(part) = manifold::inspect(ctl.project(), mix.strings, true)? else {
        anyhow::bail!("lost native Strings on reopen")
    };
    assert!(part.backing_current(ctl.project(), RATE));
    let (backend, cb) = device(&mut ctl, frames)?;
    let mut out = vec![0f32; 2 * frames];
    ctl.seek(0)?;
    ctl.play()?;
    for _ in 0..WARMUP {
        alloc_guard::assert_no_alloc(|| cb.render(&mut out, 2));
    }
    let initial = ctl.telemetry();
    assert_eq!(initial.status.position_samples, (WARMUP * frames) as i64);
    let mut serial = initial.meter_serial;
    let mut status = initial.status;
    let mut replaced = Vec::new();
    let mut calls = 0;
    for scripted in [false, true] {
        let phase = if scripted { "scripted" } else { "loop" };
        let baseline = status;
        let collected = ctl.audio._collector.collected();
        let mut samples = Vec::with_capacity(BLOCKS);
        let mut edges = Vec::with_capacity(BLOCKS / 32);
        let mut by_edge = BTreeMap::<_, Vec<Sample>>::new();
        let mut fresh_windows = 0;
        let mut mixed = Vec::with_capacity(BLOCKS);
        let mut peak = 0f32;
        for i in 0..BLOCKS {
            let step = i % 256;
            let swap = scripted && matches!(step, 96 | 112);
            if swap {
                let plan = &ctl.audio.plan;
                assert_eq!(
                    ctl.audio.handle.installed_generation(),
                    Some(plan.generation())
                );
                replaced.push(Arc::downgrade(plan));
            }
            let edge = if scripted {
                transition(&mut ctl, mix, step)?
            } else {
                None
            };
            if swap {
                assert_ne!(
                    ctl.audio.handle.installed_generation(),
                    Some(ctl.audio.plan.generation())
                );
            }
            out.fill(f32::NAN);
            let start = Instant::now();
            let ((), heap_calls) = alloc_guard::count_allocations(|| cb.render(&mut out, 2));
            let ns = start.elapsed().as_nanos();
            let sample = Sample {
                block: i,
                ns,
                heap_calls,
            };
            samples.push(sample);
            if swap {
                assert_eq!(
                    ctl.audio.handle.installed_generation(),
                    Some(ctl.audio.plan.generation())
                );
                assert_eq!(ctl.track_gate_open(mix.grain), Some(step == 112));
            }
            if let Some(label) = edge {
                edges.push(sample);
                by_edge.entry(label).or_default().push(sample);
            }
            for &x in &out {
                assert!(x.is_finite());
                peak = peak.max(x.abs());
            }
            if !scripted || edge.is_some() {
                let status = ctl.audio.handle.status().snapshot();
                if !scripted {
                    assert!(status.playing);
                    assert_eq!(
                        status.position_samples,
                        (((WARMUP + i + 1) * frames) % 96_000) as i64
                    );
                } else if step == 144 {
                    assert_eq!(status.position_samples, frames as i64 - 25);
                } else if step == 196 {
                    assert_eq!(status.position_samples, frames as i64);
                }
            }
            if (i + 1).is_multiple_of(POLL_BLOCKS) {
                let t = ctl.telemetry();
                assert!(!t.null_audio && !t.device_lost && !t.status.fault_reset);
                assert_eq!(t.status.missed_plan_count, 0);
                status = t.status;
                if t.meter_serial != serial {
                    fresh_windows += 1;
                    if [mix.forge, mix.strings, mix.grain].iter().all(|id| {
                        t.tracks
                            .get(id)
                            .is_some_and(|m| m.peak_l.max(m.peak_r) > 1e-6)
                    }) {
                        // A meter drain describes a window, not individual callbacks.
                        mixed.extend_from_slice(&samples[i + 1 - POLL_BLOCKS..]);
                    }
                }
                serial = t.meter_serial;
            }
        }
        ensure!(!mixed.is_empty() && peak > 1e-5, "missing mixed signal");
        eprintln!(
            "studio_mixed phase={phase} frames={frames} mixed_meter_windows={} device_peak={peak} fresh_windows={fresh_windows} polls={} status_xruns={} master_clips={} swaps={} collector_drops={}",
            mixed.len() / POLL_BLOCKS,
            BLOCKS / POLL_BLOCKS,
            status.xrun_count - baseline.xrun_count,
            status.master_clip_count - baseline.master_clip_count,
            replaced.len(),
            ctl.audio._collector.collected() - collected,
        );
        calls += report(phase, frames, &mut samples);
        // These overlapping subsets must not contribute to the heap-call total.
        report(&format!("{phase}_mixed_windows"), frames, &mut mixed);
        if scripted {
            assert_eq!(edges.len(), 128);
            assert_eq!(by_edge.len(), 8);
            assert_eq!(replaced.len(), 32);
            report("scripted_edges", frames, &mut edges);
            for (label, mut group) in by_edge {
                assert_eq!(group.len(), 16);
                report(&format!("edge_{label}"), frames, &mut group);
            }
        }
    }
    // Collector polling races the stepped driver. Check final ownership only
    // after its shutdown drain, without sleeping or pinning a retired plan.
    drop((cb, backend, ctl));
    let retained = replaced.iter().filter(|p| p.strong_count() != 0).count();
    eprintln!("studio_mixed frames={frames} retained_after_shutdown={retained}");
    assert_eq!(retained, 0);
    Ok(calls)
}

#[test]
#[ignore = "opt-in serialized release measurement of Studio device callbacks"]
fn studio_mixed_callback() -> Result<()> {
    assert!(alloc_guard::is_installed());
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mix = fixture(dir.path())?;
    let mut calls = 0;
    for frames in [128, 256, 512] {
        calls += run(&dir.path().join("Mixed.rizz"), &mix, frames)?;
    }
    assert_eq!(calls, 0, "allocator activity in guarded device callbacks");
    Ok(())
}
