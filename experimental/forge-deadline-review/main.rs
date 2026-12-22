//! `rustc --edition 2024 main.rs` — see README.md for trace provenance.
pub mod review;
use review::{Block, Report, analyze};
use std::io::{self, Read};
use std::process::ExitCode;

fn pair(a: &str, b: &str) -> Option<Option<(u64, u64)>> {
    if (a, b) == ("-", "-") {
        Some(None)
    } else {
        Some(Some((a.parse().ok()?, b.parse().ok()?)))
    }
}

fn block(line: &str) -> Option<Block<'_>> {
    let fields: Vec<_> = line.split_ascii_whitespace().collect();
    let &[frame, frames, ns, a, d, due, entry, segment] = fields.as_slice() else {
        return None;
    };
    Some(Block {
        frame: frame.parse().ok()?,
        frames: frames.parse().ok()?,
        service_ns: ns.parse().ok()?,
        heap: pair(a, d)?,
        schedule: pair(due, entry)?,
        segment,
    })
}

fn parse(input: &str) -> Result<(u32, Vec<Block<'_>>), String> {
    let mut lines = input.lines();
    let header: Vec<_> = lines
        .next()
        .unwrap_or_default()
        .split_ascii_whitespace()
        .collect();
    let &["forge-deadline-v1", rate, count] = header.as_slice() else {
        return Err("expected: forge-deadline-v1 RATE_HZ CALLS".into());
    };
    let rate = rate.parse().map_err(|_| "invalid rate")?;
    let count: usize = count.parse().map_err(|_| "invalid block count")?;
    let mut blocks = Vec::new();
    for (i, line) in lines.enumerate() {
        blocks.push(
            block(line)
                .ok_or_else(|| format!("line {}: invalid block or incomplete pair", i + 2))?,
        );
    }
    if blocks.len() != count {
        return Err(format!("expected {count} calls, got {}", blocks.len()));
    }
    Ok((rate, blocks))
}

fn line(name: &str, r: &Report) -> String {
    let [p50, p95, p99, max] = r.ranks();
    let m = &r.service_misses;
    let start = |frame: Option<u64>| frame.map_or_else(|| "-".into(), |n| n.to_string());
    let mut row = format!(
        "{name} calls={} p50_ns={p50} p95_ns={p95} p99_ns={p99} max_ns={max} overruns={} longest={} burst_frame={} heap_calls={}",
        r.calls,
        m.count,
        m.longest,
        start(m.start_frame),
        r.heap_calls
    );
    if r.heap_calls == 0 {
        row.push_str(" alloc=NA free=NA");
    } else {
        row.push_str(&format!(
            " alloc={} free={}",
            r.allocations, r.deallocations
        ));
    }
    row.push_str(&format!(" scheduled_calls={}", r.scheduled));
    if r.scheduled == 0 {
        row.push_str(" scheduling=NA");
    } else {
        let c = &r.completion_misses;
        row.push_str(&format!(" late_entries={} max_late_ns={} completion_misses={} completion_longest={} completion_burst_frame={} late_only={}", r.late_entries, r.max_late_ns, c.count, c.longest, start(c.start_frame), r.late_only));
    }
    row
}

fn run() -> Result<(), String> {
    if std::env::args_os().len() != 1 {
        return Err("usage: deadline-review < capture.trace".into());
    }
    let mut text = String::new();
    io::stdin()
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    let (rate, blocks) = parse(&text)?;
    let reports = analyze(rate, &blocks)?;
    println!("rate_hz={rate} rank=nearest miss=at-or-over optional_counts=observed-only");
    for (name, report) in reports {
        println!("{}", line(&name, &report));
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("deadline-review: {e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests;
