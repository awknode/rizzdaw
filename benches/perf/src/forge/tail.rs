//! Callback durations only. Sort the existing buffer after timing and validation.
//! `worst_pass` is one-based; block is zero-based after warmup and start frame
//! is zero-based from transport start in that pass (including warmup).
//!
//! PowerShell from the repository root, one command at a time:
//! ```text
//! cargo test --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf nearest_rank -- --test-threads=1
//! cargo run --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf -- forge
//! cargo test --release --locked --manifest-path benches/perf/Cargo.toml --bin rizz-perf forge_callback_tail -- --ignored --nocapture --test-threads=1
//! ```
use super::{BLOCK, Duration};
use std::fmt;

pub(super) struct Tail {
    percentiles: [Duration; 3],
    samples: usize,
    at_or_over: usize,
    worst_pass: usize,
    worst_block: usize,
    worst_frame: usize,
}

// Equal-sized windows in pass order. Pick the first maximum before sorting.
pub(super) fn summarize(
    times: &mut [Duration],
    warm: usize,
    calls: usize,
    first_pass: usize,
) -> Tail {
    assert!(!times.is_empty() && calls > 0 && times.len().is_multiple_of(calls));
    let mut worst = 0;
    let mut at_or_over = 0;
    for (i, &time) in times.iter().enumerate() {
        if time > times[worst] {
            worst = i;
        }
        if time >= Duration::from_millis(10) {
            at_or_over += 1;
        }
    }
    times.sort_unstable();
    let samples = times.len();
    // Nearest rank, one-based ceil(N * p); no interpolation or float rounding.
    let percentiles = [950_usize, 990, 999].map(|p| times[(samples * p).div_ceil(1000) - 1]);
    Tail {
        percentiles,
        samples,
        at_or_over,
        worst_pass: first_pass + worst / calls,
        worst_block: worst % calls,
        worst_frame: (warm + worst % calls) * BLOCK,
    }
}

impl fmt::Display for Tail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [p95, p99, p999] = self.percentiles.map(|d| d.as_secs_f64() * 1000.);
        write!(
            f,
            "p95={p95:.6}ms p99={p99:.6}ms p99.9={p999:.6}ms ge10ms={} samples={} worst_pass={} worst_block0={} worst_start_frame0={}",
            self.at_or_over, self.samples, self.worst_pass, self.worst_block, self.worst_frame
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forge::{CASES, RATE, RELEASE_WINDOW, window};
    use anyhow::{Result, ensure};

    #[test]
    fn nearest_rank_includes_the_deadline_and_keeps_first_tie() {
        assert_eq!(BLOCK * 100, RATE as usize);
        let mut times = [10_000_001, 9_999_999, 10_000_002, 10_000_000, 10_000_002, 0]
            .map(Duration::from_nanos);
        let t = summarize(&mut times, 32, 3, 1);
        assert_eq!((t.at_or_over, t.samples), (4, 6));
        assert_eq!(t.percentiles, [Duration::from_nanos(10_000_002); 3]);
        assert_eq!((t.worst_pass, t.worst_block, t.worst_frame), (1, 2, 16320));
    }

    #[test]
    fn nearest_rank_single_and_pooled_windows() {
        let mut times: Vec<_> = (1..=600).rev().map(Duration::from_micros).collect();
        let t = summarize(&mut times, 32, 600, 3);
        assert_eq!(t.percentiles, [570, 594, 600].map(Duration::from_micros));
        assert_eq!((t.worst_pass, t.worst_block, t.worst_frame), (3, 0, 15360));
        // Ranks 1710, 1782 and ceil(1798.2) = 1799; max in the last window.
        times.extend((601..=1800).map(Duration::from_micros));
        let t = summarize(&mut times, 32, 600, 1);
        assert_eq!(t.percentiles, [1710, 1782, 1799].map(Duration::from_micros));
        assert_eq!(
            (t.worst_pass, t.worst_block, t.worst_frame),
            (3, 599, 302880)
        );
    }

    #[test]
    #[ignore = "manual release-only callback tail diagnostic; not a gate"]
    fn forge_callback_tail() -> Result<()> {
        ensure!(!cfg!(debug_assertions), "run with --release");
        const PASSES: usize = 20;
        let (warm, calls) = RELEASE_WINDOW;
        let cases = [CASES[0], CASES[1], CASES[2]];
        let mut pools = cases.map(|_| Vec::with_capacity(PASSES * calls));
        println!(
            "\nforge-tail rate={RATE} block={BLOCK} warm={warm} calls={calls} passes={PASSES} rank=nearest"
        );
        for _ in 0..PASSES {
            for (case, pool) in cases.iter().zip(&mut pools) {
                let (_, times) = window(*case, warm, calls)?;
                pool.extend(times);
            }
        }
        for (case, mut times) in cases.iter().zip(pools) {
            ensure!(times.len() == PASSES * calls, "incomplete callback pool");
            let tail = summarize(&mut times, warm, calls, 1);
            let max = times.last().unwrap().as_secs_f64() * 1000.;
            println!("forge-tail case={} max={max:.6}ms {tail}", case.name);
        }
        Ok(())
    }
}
