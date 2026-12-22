//! Offline only. One chronological, contiguous capture per invocation.
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub struct Block<'a> {
    pub frame: u64,
    pub frames: u32,
    pub service_ns: u64,
    pub heap: Option<(u64, u64)>, // measured allocations, deallocations
    pub schedule: Option<(u64, u64)>, // scheduled release, actual entry (ns)
    pub segment: &'a str,
}

/// `benches/perf/src/forge.rs::window` before tail::summarize sorts it.
/// These are process_block durations, with neither start times nor heap counters.
pub fn forge_window(
    warm: usize,
    block: usize,
    times: &[Duration],
) -> Result<Vec<Block<'static>>, String> {
    let offset = warm.checked_mul(block).ok_or("warmup overflow")?;
    let mut samples = Vec::with_capacity(times.len());
    for time in times {
        samples.push((
            block,
            u64::try_from(time.as_nanos()).map_err(|_| "duration overflow")?,
        ));
    }
    forge_lab(offset as u64, &samples)
}

/// Historical Forge Lab Trace.0: actual frame counts may vary even in one run.
/// Only attach heap data separately if the corresponding guard is evidenced.
pub fn forge_lab(mut frame: u64, samples: &[(usize, u64)]) -> Result<Vec<Block<'static>>, String> {
    let mut blocks = Vec::with_capacity(samples.len());
    for &(frames, service_ns) in samples {
        let frames = u32::try_from(frames).map_err(|_| "frame count overflow")?;
        blocks.push(Block {
            frame,
            frames,
            service_ns,
            heap: None,
            schedule: None,
            segment: "measured",
        });
        frame = frame
            .checked_add(u64::from(frames))
            .ok_or("frame overflow")?;
    }
    Ok(blocks)
}

#[derive(Default, Debug)]
pub struct Misses {
    pub count: usize,
    pub longest: usize,
    pub start_frame: Option<u64>,
    last: Option<usize>,
    run: usize,
    start: u64,
}

impl Misses {
    fn record(&mut self, index: usize, frame: u64) {
        // Original ordinal, not rank in a filtered cohort. Never splice
        // nonadjacent misses or bridge a missing schedule observation.
        if self.last.is_none_or(|i| i + 1 != index) {
            self.run = 0;
            self.start = frame;
        }
        self.last = Some(index);
        self.run += 1;
        self.count += 1;
        if self.run > self.longest {
            self.longest = self.run;
            self.start_frame = Some(self.start);
        }
    }
}

#[derive(Debug, Default)]
pub struct Report {
    pub calls: usize,
    pub service_misses: Misses,
    pub heap_calls: usize,
    pub allocations: u128,
    pub deallocations: u128,
    pub scheduled: usize,
    pub late_entries: usize,
    pub max_late_ns: u64,
    pub completion_misses: Misses,
    pub late_only: usize,
    times: Vec<u64>,
}

impl Report {
    /// Nearest rank (one-based ceil), p50/p95/p99/max in ns.
    pub fn ranks(&self) -> [u64; 4] {
        [50, 95, 99, 100].map(|p| self.times[(self.calls as u128 * p).div_ceil(100) as usize - 1])
    }

    fn add(&mut self, i: usize, b: Block<'_>, rate: u32) {
        self.calls += 1;
        self.times.push(b.service_ns);
        let misses = |ns: u128| ns * u128::from(rate) >= u128::from(b.frames) * 1_000_000_000;
        let slow = misses(u128::from(b.service_ns));
        if slow {
            self.service_misses.record(i, b.frame);
        }
        if let Some((a, d)) = b.heap {
            self.heap_calls += 1;
            self.allocations += u128::from(a);
            self.deallocations += u128::from(d);
        }
        if let Some((due, entry)) = b.schedule {
            self.scheduled += 1;
            self.late_entries += usize::from(entry > due);
            self.max_late_ns = self.max_late_ns.max(entry.saturating_sub(due));
            // An early entry buys real slack. Widen before adding service.
            let finish = u128::from(entry) + u128::from(b.service_ns);
            if misses(finish.saturating_sub(u128::from(due))) {
                self.completion_misses.record(i, b.frame);
                self.late_only += usize::from(!slow);
            }
        }
    }
}

pub fn analyze(rate: u32, blocks: &[Block<'_>]) -> Result<BTreeMap<String, Report>, String> {
    if rate == 0 || blocks.is_empty() {
        return Err("need a positive rate and at least one call".into());
    }
    let mut reports = BTreeMap::<String, Report>::new();
    let mut next = blocks[0].frame;
    let mut previous = None;
    for (i, &b) in blocks.iter().enumerate() {
        if b.frame != next || b.frames == 0 || b.service_ns == 0 {
            return Err(format!(
                "block {i}: expected frame {next}, positive frames and duration"
            ));
        }
        next = next
            .checked_add(u64::from(b.frames))
            .ok_or_else(|| format!("block {i}: frame overflow"))?;
        if let Some((due, entry)) = b.schedule {
            if previous.is_some_and(|(d, e)| due <= d || entry < e) {
                return Err(format!("block {i}: nonmonotone schedule or entry"));
            }
            previous = b.schedule;
        }
        if b.segment.is_empty()
            || !b
                .segment
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        {
            return Err(format!("block {i}: invalid segment"));
        }
        for key in [
            "all".to_owned(),
            format!("frames:{}", b.frames),
            format!("segment:{}", b.segment),
        ] {
            reports.entry(key).or_default().add(i, b, rate);
        }
    }
    for report in reports.values_mut() {
        report.times.sort_unstable();
    }
    Ok(reports)
}
