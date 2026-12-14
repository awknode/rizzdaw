//! One isolated serial/resident run; matrix.py owns pairing and analysis.
mod fixture;

use std::io::{IsTerminal, Write};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

use anyhow::{Result, ensure};
use rizz_core::engine_api::EngineCommandSink;
use rizz_engine::{DspProcessorFactory, Engine, NoPlugins, compile};
use serde_json::{Value, json};

use crate::fixture::{BLOCK, CONFIG, RATE};
use fixture::SEED;

const WARMUP: usize = 32;
const CALLS: usize = 1024;

fn rss_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|s| s.starts_with("VmRSS:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

fn callback(engine: &mut Engine, l: &mut [f32], r: &mut [f32]) {
    #[cfg(test)]
    rizz_engine::alloc_guard::assert_no_alloc(|| engine.process_block(&mut [l, r], BLOCK));
    #[cfg(not(test))]
    engine.process_block(&mut [l, r], BLOCK);
}

fn measure(case: &str, mode: &str) -> Result<(Value, Vec<u8>)> {
    ensure!(matches!(mode, "scan" | "index"), "unknown path");
    let session = fixture::build(case)?;
    let fixture = blake3::hash(&serde_json::to_vec(&session.doc)?).to_string();
    let mut config = CONFIG;
    if case == "retire-full" {
        config.retire_queue_capacity = 2;
    }
    let plan = |doc: &rizz_core::Document| -> Result<_> {
        let p = compile(
            doc,
            &session,
            &DspProcessorFactory::new(),
            &NoPlugins,
            config,
        )?;
        ensure!(p.report().is_clean(), "{:?}", p.report());
        Ok(Arc::new(if mode == "index" {
            p.with_clip_index()
        } else {
            p
        }))
    };
    let mut parts = Engine::create(config)?;
    let initial = plan(&session.doc)?;
    let lookup = initial.clip_lookup(session.doc.tracks()[0].id()).unwrap();
    let mut expected = initial.generation();
    parts.handle.submit_plan(initial)?;
    parts.engine.start_without_fade();
    let (mut l, mut r) = ([0.; BLOCK], [0.; BLOCK]);
    for _ in 0..WARMUP {
        callback(&mut parts.engine, &mut l, &mut r);
    }
    let mut pcm = Vec::with_capacity(CALLS * BLOCK * 8);
    let mut ns = Vec::with_capacity(CALLS);
    let mut retire_peak = 0;
    let mut installs = 0;
    let before = parts.handle.status().snapshot();
    session.source.reads.store(0, Relaxed);
    let start = Instant::now();
    for i in 0..CALLS {
        if (case == "edits" && i % 8 == 0) || (case == "retire-full" && i == 1) {
            // Intermediate documents are audibly wrong if installed. Restore
            // the original without resetting the unchanged filter/compressor.
            let t = &session.doc.tracks()[0];
            let muted = session
                .doc
                .clone()
                .with_tracks(vec![Arc::new((**t).clone().with_mute(true))]);
            let empty = session
                .doc
                .clone()
                .with_tracks(vec![Arc::new((**t).clone().with_clips(vec![]))]);
            for doc in [&muted, &empty, &session.doc] {
                let replacement = plan(doc)?;
                expected = replacement.generation();
                parts.handle.submit_plan(replacement)?;
            }
            installs += 1;
        }
        let t = Instant::now();
        callback(&mut parts.engine, &mut l, &mut r);
        ns.push(t.elapsed().as_nanos() as u64);
        ensure!(
            parts
                .engine
                .active_plan()
                .is_some_and(|p| p.generation() == expected),
            "stale plan"
        );
        ensure!(
            parts.engine.has_held_plan() == (case == "retire-full" && i == 1),
            "retirement recovery"
        );
        retire_peak = retire_peak.max(parts.retired.len());
        parts.retired.drain();
        for (a, b) in l.iter().zip(&r) {
            pcm.extend_from_slice(&a.to_le_bytes());
            pcm.extend_from_slice(&b.to_le_bytes());
        }
    }
    let elapsed_ns = start.elapsed().as_nanos() as u64;
    let s = parts.handle.status().snapshot();
    ensure!(
        s.playing && !s.fault_reset && s.sample_rate == RATE && s.block_size == BLOCK as u32,
        "{s:?}"
    );
    ensure!(
        s.missed_plan_count == u64::from(case == "retire-full"),
        "unexpected plan pressure"
    );
    let row = json!({"case":case,"mode":mode,"seed":SEED,"rate":s.sample_rate,"block":s.block_size,
        "channels":2,"warmup":WARMUP,"workers":0,"starvation":null,"worker_misses":null,
        "lookup":format!("{lookup:?}"),"fixture":fixture,"hits":session.source.reads.load(Relaxed),
        "xruns":s.xrun_count-before.xrun_count,"plan_misses":s.missed_plan_count,
        "retire_peak":retire_peak,"installs":installs,"elapsed_ns":elapsed_ns,"rss_kib":rss_kib(),"ns":ns});
    Ok((row, pcm))
}

pub fn run(case: &str, mode: &str) -> Result<()> {
    ensure!(!cfg!(debug_assertions), "build with --release");
    ensure!(
        !std::io::stdout().is_terminal(),
        "binary output; use matrix.py"
    );
    let (header, pcm) = measure(case, mode)?;
    let mut stream = std::io::stdout().lock();
    writeln!(stream, "{header}")?;
    stream.write_all(&pcm)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_engine::alloc_guard;

    #[test]
    fn same_audio_through_edit_bursts_and_retire_backpressure() -> Result<()> {
        assert!(alloc_guard::is_installed());
        let (_, reference) = measure("wide1", "scan")?;
        for case in ["edits", "retire-full"] {
            let (row, actual) = measure(case, "index")?;
            assert_eq!(row["plan_misses"], u64::from(case == "retire-full"));
            assert!(actual == reference, "{case}: state discontinuity");
        }
        Ok(())
    }

    #[test]
    fn reset_clears_audio_and_reinstall_restarts_at_zero() -> Result<()> {
        assert!(alloc_guard::is_installed());
        let session = fixture::build("sparse")?;
        let mut l = [f32::NAN; BLOCK];
        let mut r = l;
        for index in [false, true, false] {
            let mut parts = Engine::create(CONFIG)?;
            callback(&mut parts.engine, &mut l, &mut r);
            assert_eq!(parts.engine.position_samples(), 0);
            assert!(l.iter().chain(&r).all(|x| *x == 0.));
            let p = compile(
                &session.doc,
                &session,
                &DspProcessorFactory::new(),
                &NoPlugins,
                CONFIG,
            )?;
            parts
                .handle
                .submit_plan(Arc::new(if index { p.with_clip_index() } else { p }))?;
            parts.engine.start_without_fade();
            callback(&mut parts.engine, &mut l, &mut r);
            assert_eq!(l[0], -316. / 1024.);
            assert_eq!(parts.engine.position_samples(), 256);
        }
        Ok(())
    }

    #[test]
    fn outlier_forces_tree_with_full_overlap_and_identical_hits() -> Result<()> {
        assert!(alloc_guard::is_installed());
        let (dense, reference) = measure("dense", "index")?;
        assert_eq!(dense["lookup"], "Dense");
        let (near, actual) = measure("near-dense", "index")?;
        assert_eq!(near["lookup"], "Indexed");
        assert_eq!(near["hits"], 262144);
        assert!(actual == reference);
        Ok(())
    }
}
