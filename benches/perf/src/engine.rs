//! R-PERF-04: timed engine callbacks under the real paced null driver.

use std::cell::Cell;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use rizz_core::engine_api::{EngineCommandSink, EngineStatusSnapshot, TransportCmd};
use rizz_engine::{Clock, Engine, MonotonicClock, NullAudioIo};

use crate::fixture::{self, BLOCK, CONFIG, FRAMES, RATE};

#[derive(Default)]
struct Totals {
    calls: AtomicU64,
    ns: AtomicU64,
    over: AtomicU64,
}

// T-13 reads the injected clock at entry and exit of each nonempty block.
// Retain the same readings for a whole-run mean (the status field is an EMA).
// One writer; inspect only after joining it. Check pair count vs driver count.
#[derive(Default)]
struct MeterClock {
    clock: MonotonicClock,
    entry: Cell<Option<Duration>>,
    totals: Arc<Totals>,
}

impl Clock for MeterClock {
    fn now(&self) -> Duration {
        let time = self.clock.now();
        if let Some(start) = self.entry.take() {
            let elapsed = time.saturating_sub(start);
            self.totals.ns.fetch_add(elapsed.as_nanos() as u64, Relaxed);
            self.totals.calls.fetch_add(1, Relaxed);
            if elapsed.as_secs_f64() > BLOCK as f64 / f64::from(RATE) {
                self.totals.over.fetch_add(1, Relaxed);
            }
        } else {
            self.entry.set(Some(time));
        }
        time
    }
}

pub fn run(dir: &Path, seconds: u32) -> Result<()> {
    ensure!(seconds > 0, "expected a positive number of seconds");
    let doc = fixture::load(dir)?;
    let plan = fixture::plan(&doc, fixture::import(&doc)?)?;
    let clock = MeterClock::default();
    let totals = clock.totals.clone();
    let mut parts = Engine::with_clock(CONFIG, Box::new(clock))?;
    parts.handle.submit_plan(plan)?;
    parts.handle.transport(TransportCmd::Play)?;
    let target = (u64::from(seconds) * u64::from(RATE)).div_ceil(BLOCK as u64);
    let start = Instant::now();
    let driver = NullAudioIo::start(parts.engine, BLOCK)?;
    let mut signal = false;
    while driver.blocks_processed() < target {
        std::thread::sleep(Duration::from_millis(16));
        while let Some(m) = parts.handle.pop_meter() {
            signal |= m.peak_l > 0.0 && m.peak_r > 0.0;
        }
        while parts.handle.pop_scope().is_some() {}
        ensure!(
            !parts.handle.status().snapshot().fault_reset,
            "engine fault"
        );
        ensure!(
            start.elapsed().as_secs() < 2 * u64::from(seconds) + 10,
            "driver stalled"
        );
    }
    let driver_blocks = driver.blocks_processed();
    let engine = driver.stop().context("null driver failed")?;
    let wall = start.elapsed().as_secs_f64();
    let status = engine.status().snapshot();
    let blocks = totals.calls.load(Relaxed);
    let frames = blocks * BLOCK as u64;
    ensure!(
        blocks >= driver_blocks && blocks <= driver_blocks + 1,
        "unexpected engine clock read count"
    );
    ensure!(
        signal
            && status.playing
            && !status.fault_reset
            && status.position_samples == (frames % FRAMES as u64) as i64,
        "playback failed: {status:?}"
    );
    report(&totals, status, wall);
    Ok(())
}

fn report(totals: &Totals, status: EngineStatusSnapshot, wall: f64) {
    let calls = totals.calls.load(Relaxed);
    let audio = (calls * BLOCK as u64) as f64 / f64::from(RATE);
    let mean = Duration::from_nanos(totals.ns.load(Relaxed)).as_secs_f64() / audio * 100.0;
    println!(
        "R-PERF-04 null calls={calls} wall_s={wall:.3} audio_s={audio:.3} xruns={} over_budget={} mean_load_pct={mean:.3} final_ema_pct={:.3}",
        status.xrun_count,
        totals.over.load(Relaxed),
        status.callback_load_pct_avg
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_engine::alloc_guard::{CountingAllocator, assert_no_alloc, is_installed};

    #[global_allocator]
    static ALLOC: CountingAllocator = CountingAllocator;

    #[test]
    fn guard_timed_render_and_loop() -> Result<()> {
        assert!(is_installed());
        let dir = std::env::current_dir()?.join("target");
        std::fs::create_dir_all(&dir)?;
        let dir = dir.join(format!("timing-{}", rizz_core::ProjectId::new()));
        fixture::generate(&dir)?;
        let doc = fixture::load(&dir)?;
        let plan = fixture::plan(&doc, fixture::import(&doc)?)?;
        std::fs::remove_dir_all(dir)?;
        let clock = MeterClock::default();
        let totals = clock.totals.clone();
        let mut parts = Engine::with_clock(CONFIG, Box::new(clock))?;
        parts.handle.submit_plan(plan)?;
        parts.handle.transport(TransportCmd::Play)?;
        parts.engine.set_position_samples(768_000 - 128);
        let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
        for _ in 0..4 {
            assert_no_alloc(|| parts.engine.process_block(&mut [&mut l, &mut r], 256));
        }
        let s = parts.handle.status().snapshot();
        assert_eq!((s.sample_rate, s.block_size), (48_000, 256));
        assert!(s.playing && !s.fault_reset);
        assert_eq!(s.position_samples, 896);
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
        assert!(l.iter().zip(r).any(|(a, b)| *a != b));
        assert_eq!(totals.calls.load(Relaxed), 4);
        assert_eq!(totals.over.load(Relaxed), s.xrun_count);
        Ok(())
    }
}
