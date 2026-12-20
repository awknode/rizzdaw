//! Unpaced, serialized service-time trial. Use the Studio document path and
//! canonical engine, including nested groups, a wet parallel return, a duck
//! key, automated cutoff, track inserts and the master lookahead. Setup and
//! output fingerprinting are deliberately outside the timed callback.

use super::*;
use crate::{controller::MidiNote, mixer::ReturnKind};
use rizz_core::{BuiltinKind, edit::DeviceTarget};
use rizz_engine::automation::{Point, Shape};
use std::time::Instant;

const N: usize = 256;
const RATE: usize = 48_000;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn session(dir: &Path, width: usize) -> Result<(Snapshot, Vec<TrackId>)> {
    let path = DocumentController::create(&dir.join("Session.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    ensure!(ctl.render_rate() as usize == RATE, "expected 48 kHz");
    let outer = ctl.add_return(ReturnKind::Group)?;
    let inner = ctl.add_return(ReturnKind::Group)?;
    let wet = ctl.add_return(ReturnKind::Delay)?;
    ctl.set_mix_output(inner, Some(outer))?;
    ctl.insert_builtin(DeviceTarget::Track(inner), 0, BuiltinKind::Shaper)?;
    ctl.insert_builtin(DeviceTarget::Master, 0, BuiltinKind::Limiter)?;
    let mut tracks = Vec::with_capacity(width);
    for i in 0..width {
        let patches = ["Pine Resin", "Soft Focus", "Gold Finch", "Floor Pillow"];
        let id = ctl.add_forge_track(patches[i % patches.len()])?;
        let mut notes = Vec::new();
        for beat in 0..16 {
            // Two pad voices, a staggered upper riff and a moving bass. The
            // pads repeat common tones across attacks while old tails decay.
            let root = [48, 45, 41, 43][beat / 4] + (i / 4 % 2) as u8 * 12;
            let intervals: &[u8] = match i % 4 {
                0 => &[0, 3, 7, 10],
                1 => &[0, 5, 7],
                2 => &[12 + [0, 7, 10, 3][beat % 4]],
                _ => &[0],
            };
            for &interval in intervals {
                notes.push(MidiNote {
                    start: beat as i64 * 960 + (i as i64 % 4) * 30,
                    duration: [720, 800, 210, 420][i % 4],
                    key: root + interval,
                    velocity: 76 + (beat % 4) as u8 * 8,
                });
            }
        }
        ctl.record_midi(id, 0, notes)?;
        ctl.set_volume(id, -24.)?;
        ctl.set_mix_output(id, Some(if i.is_multiple_of(2) { inner } else { outer }))?;
        if i.is_multiple_of(4) {
            ctl.set_mix_send(id, Some(wet), -15.)?;
            let points = (0..32)
                .map(|step| Point {
                    tick: step * 480,
                    value: [0.38, 0.59, 0.8, 0.66][step as usize % 4],
                    shape: Shape::Linear,
                })
                .collect();
            ctl.replace_macro_points(&ctl.project().clone(), id, 1, points)?;
        } else if i % 4 == 2 {
            ctl.insert_builtin(DeviceTarget::Track(id), 0, BuiltinKind::Filter)?;
            ctl.set_mix_duck(id, Some(tracks[i - 2]), 8.)?;
        }
        tracks.push(id);
    }
    // Drop the controller and its live backend before any timed work.
    Ok((ctl.wav_snapshot(), tracks))
}

fn trial(snapshot: &Snapshot, tracks: &[TrackId], blocks: usize) -> Result<()> {
    let plan = snapshot.plan(None)?;
    let delay = plan.post_fader_delay(tracks[0]).context("missing tap")?;
    ensure!(delay > 0, "expected compensated source");
    let mut renderer = OfflineRenderer::new(plan, N)?;
    let mut times = Vec::with_capacity(blocks);
    let mut hash = blake3::Hasher::new();
    let (mut left, mut right) = ([0.; N], [0.; N]);
    let mut energy = [0_f64; 2];
    let warm = RATE.div_ceil(N);
    let mut burst = 0;
    let mut worst = 0;
    let late = |ns: u128| ns * RATE as u128 > N as u128 * 1_000_000_000;
    for index in 0..warm + blocks {
        let start = Instant::now();
        renderer.render_into(&mut left, &mut right);
        let ns = start.elapsed().as_nanos();
        if index >= warm {
            times.push(ns);
            burst = if late(ns) { burst + 1 } else { 0 };
            worst = worst.max(burst);
        }
        for (sum, channel) in energy.iter_mut().zip([&left, &right]) {
            for &sample in channel {
                *sum += f64::from(sample).powi(2);
                hash.update(&sample.to_le_bytes());
            }
        }
    }
    let engine = renderer.engine_mut();
    ensure!(
        !engine.is_faulted() && engine.position_samples() == ((blocks + warm) * N) as i64,
        "short render"
    );
    ensure!(
        energy.into_iter().all(|x| x.is_finite() && x > 0.0001),
        "silent channel"
    );
    let clips = engine.status().snapshot().master_clip_count;
    times.sort_unstable();
    let mean = times.iter().sum::<u128>() as f64 / blocks as f64 / 1000.;
    let quantile = |pct: usize| times[(blocks * pct).div_ceil(100) - 1] as f64 / 1000.;
    let misses = times.iter().filter(|&&ns| late(ns)).count();
    println!(
        "graph tracks={} delay={delay} blocks={blocks} mean_us={mean:.2} load_pct={:.2} p50={:.2} p95={:.2} p99={:.2} max={:.2} misses={misses} consecutive={worst} clips={clips} hash={}",
        tracks.len(),
        mean * RATE as f64 / (N * 10_000) as f64,
        quantile(50),
        quantile(95),
        quantile(99),
        quantile(100),
        hash.finalize()
    );
    ensure!(clips == 0, "master clipped");
    Ok(())
}

#[test]
#[ignore = "serialized release only, compare sustained throughput and deadline bursts"]
fn studio_graph_scale() -> Result<()> {
    for width in [8, 16, 32] {
        let path = std::env::temp_dir().join(format!("rune-graph-{}", ProjectId::new()));
        fs::create_dir(&path)?;
        let scratch = Scratch(path);
        let (snapshot, tracks) = session(&scratch.0, width)?;
        trial(&snapshot, &tracks, 1125)?;
    }
    Ok(())
}
