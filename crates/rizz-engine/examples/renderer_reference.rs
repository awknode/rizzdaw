//! Single-case lab process. Run through tools/renderer_lab/live.py only.
use serde_json::{Value, json};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    collections::BTreeMap,
    io::{self, Write},
    time::Instant,
};

#[path = "renderer_reference/forge.rs"]
mod forge;
#[path = "renderer_reference/routing.rs"]
mod routing;
// Compile the same private primitives, without exposing them in the library.
#[allow(dead_code)]
#[path = "../src/rt.rs"]
mod rt;

thread_local! {
    static TRAFFIC: Cell<Option<(u64,u64)>> = const { Cell::new(None) };
}

fn count(alloc: u64, free: u64) {
    let _ = TRAFFIC.try_with(|t| {
        if let Some((a, f)) = t.get() {
            t.set(Some((a + alloc, f + free)));
        }
    });
}

struct Audit;
#[global_allocator]
static AUDIT: Audit = Audit;

// SAFETY: all requests and results pass through System unchanged. Only the
// current thread's const-initialized counters are touched; no nested allocation.
unsafe impl GlobalAlloc for Audit {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(1, 0);
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(1, 0);
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count(0, 1);
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count(1, 1);
        unsafe { System.realloc(ptr, layout, size) }
    }
}

struct Capture {
    audio: BTreeMap<String, [Vec<f32>; 2]>,
    spans: Vec<(usize, usize)>,
    state: Vec<Value>,
    gaps: Vec<String>,
    latency: usize,
    calls: Vec<(u64, u64, u64)>,
}

impl Capture {
    fn new(case: &Value) -> Self {
        let frames = case["frames"].as_u64().unwrap() as usize;
        let mut spans = Vec::new();
        let mut at = 0;
        for block in case["blocks"].as_array().unwrap().iter().cycle() {
            let n = (block.as_u64().unwrap() as usize).min(frames - at);
            spans.push((at, n));
            at += n;
            if at == frames {
                break;
            }
        }
        let audio = case["outputs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| {
                (
                    id.as_str().unwrap().to_owned(),
                    std::array::from_fn(|_| vec![0.; frames]),
                )
            })
            .collect();
        Self {
            audio,
            calls: Vec::with_capacity(spans.len()),
            spans,
            state: vec![],
            gaps: vec![],
            latency: 0,
        }
    }

    fn measure<R>(&mut self, f: impl FnOnce() -> R) -> R {
        TRAFFIC.set(Some((0, 0)));
        let start = Instant::now();
        let value = f();
        let elapsed = start.elapsed().as_nanos() as u64;
        let (alloc, free) = TRAFFIC.replace(None).unwrap();
        self.calls.push((elapsed, alloc, free));
        value
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let case: Value = serde_json::from_str(&std::env::args().nth(1).ok_or("missing lab case")?)?;
    let blocks = case["blocks"].as_array().ok_or("blocks")?;
    if blocks.is_empty()
        || blocks.iter().any(|b| !matches!(b.as_u64(), Some(1..=512)))
        || !matches!(case["frames"].as_u64(), Some(1..=48000))
        || case["rate"] != 48000
        || !matches!(case["outputs"].as_array().map(Vec::len), Some(1..=4))
    {
        return Err("outside live v1 bounds".into());
    }
    // Force an observable allocation AND destruction before accepting a run.
    TRAFFIC.set(Some((0, 0)));
    drop(std::hint::black_box(Box::new(73_u64)));
    if !matches!(TRAFFIC.replace(None), Some((1.., 1..))) {
        return Err("guard inactive".into());
    }
    let cap = match case["id"].as_str() {
        Some(id) if id.starts_with("music-graph-") => routing::run(&case)?,
        Some(id) if id.starts_with("music-") => forge::run(&case)?,
        Some("forge-expression" | "swap-active" | "tempo-history") => forge::run(&case)?,
        Some("pdc-continuity" | "nested-key" | "monitor-exclusion") => routing::run(&case)?,
        _ => return Err("unknown live fixture".into()),
    };
    if cap.calls.len() != cap.spans.len() {
        return Err("callback count mismatch".into());
    }
    let mut stream = io::BufWriter::new(io::stdout().lock());
    for output in case["outputs"].as_array().unwrap() {
        let [l, r] = &cap.audio[output.as_str().unwrap()];
        for (left, right) in l.iter().zip(r) {
            stream.write_all(&left.to_le_bytes())?;
            stream.write_all(&right.to_le_bytes())?;
        }
    }
    serde_json::to_writer(
        &mut stream,
        &json!({"case":case,"state":cap.state,"gaps":cap.gaps,
        "latency":cap.latency,"spans":cap.spans,"calls":cap.calls}),
    )?;
    stream.flush()?;
    Ok(())
}
