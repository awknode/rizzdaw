use rizz_dsp::forge::recipes;
use rizz_forge_visual_model::{InvalidatingGeometryCache, f32_input_bits, reduce_extrema_pairs};
use rizz_vm::forge::analysis::Frames;
use serde_json::{Value, json};
use std::hint::black_box;
use std::time::Instant;

const REQUESTS: usize = 2048;

type ReductionKey = (&'static str, u32, usize, &'static str);

fn recipe(name: &str) -> &'static recipes::Recipe {
    recipes::find(name).expect("recipe")
}

fn percentile(sorted: &[u128], p: f64) -> u128 {
    let index = ((sorted.len() as f64 * p).ceil() as usize).saturating_sub(1);
    sorted[index.min(sorted.len() - 1)]
}

fn stats(mut samples: Vec<u128>) -> Value {
    samples.sort_unstable();
    let sum: u128 = samples.iter().sum();
    json!({
        "count":samples.len(),
        "medianNs":percentile(&samples,0.50),
        "p95Ns":percentile(&samples,0.95),
        "p99Ns":percentile(&samples,0.99),
        "maxNs":*samples.last().unwrap(),
        "minNs":samples[0],
        "meanNs":sum as f64/samples.len() as f64,
    })
}

fn build_reduction(frames: &Frames, position: f32, columns: usize) -> Vec<(f32, f32)> {
    let samples = frames.samples(position);
    reduce_extrema_pairs(&samples, columns).expect("extrema reduction")
}

fn measure_reduction_workload(
    keys: &[ReductionKey],
    positions: &[f32],
    frames: &Frames,
) -> (Value, Value) {
    assert_eq!(keys.len(), positions.len());
    let mut cache = InvalidatingGeometryCache::<ReductionKey, Vec<(f32, f32)>>::default();
    for index in 0..32.min(keys.len()) {
        black_box(cache.get_or_build(keys[index], || {
            build_reduction(frames, positions[index], keys[index].2)
        }));
    }
    let mut cache = InvalidatingGeometryCache::<ReductionKey, Vec<(f32, f32)>>::default();
    let mut samples = Vec::with_capacity(keys.len());
    for (key, position) in keys.iter().zip(positions) {
        let columns = key.2;
        let start = Instant::now();
        black_box(cache.get_or_build(*key, || build_reduction(frames, *position, columns)));
        samples.push(start.elapsed().as_nanos());
    }
    (
        stats(samples),
        json!({"hits":cache.counters().hits,"builds":cache.counters().builds}),
    )
}

fn measure_frame_table_workload(tables: &[&'static str]) -> (Value, Value) {
    let mut warm = InvalidatingGeometryCache::<&'static str, Frames>::default();
    for table in tables.iter().take(32) {
        black_box(warm.get_or_build(table, || Frames::build(recipe(table))));
    }
    let mut cache = InvalidatingGeometryCache::<&'static str, Frames>::default();
    let mut samples = Vec::with_capacity(tables.len());
    for table in tables {
        let start = Instant::now();
        black_box(cache.get_or_build(table, || Frames::build(recipe(table))));
        samples.push(start.elapsed().as_nanos());
    }
    (
        stats(samples),
        json!({"hits":cache.counters().hits,"builds":cache.counters().builds}),
    )
}

fn reduction_sequence(kind: &str) -> (Vec<ReductionKey>, Vec<f32>, &'static str) {
    match kind {
        "continuous-morph" => {
            let positions: Vec<f32> = (0..REQUESTS)
                .map(|index| 0.5 + index as f32 * 0.0001)
                .collect();
            let keys = positions
                .iter()
                .map(|position| ("Basic", f32_input_bits(*position), 64, "extrema"))
                .collect();
            (
                keys,
                positions,
                "every morph step has a distinct f32 bit key, so every request rebuilds",
            )
        }
        "static-morph" => {
            let positions = vec![0.5f32; REQUESTS];
            let keys = positions
                .iter()
                .map(|position| ("Basic", f32_input_bits(*position), 64, "extrema"))
                .collect();
            (
                keys,
                positions,
                "identical position bits and geometry key hit after the first build",
            )
        }
        "alternating-width-tabs" => {
            let positions = vec![0.5f32; REQUESTS];
            let keys = (0..REQUESTS)
                .map(|index| {
                    let columns = if index % 2 == 0 { 16 } else { 32 };
                    ("Basic", f32_input_bits(0.5), columns, "extrema")
                })
                .collect();
            (
                keys,
                positions,
                "alternating narrow-tab widths evict the single current cache entry, so every switch rebuilds",
            )
        }
        "static-width-tab" => {
            let positions = vec![0.5f32; REQUESTS];
            let keys = positions
                .iter()
                .map(|position| ("Basic", f32_input_bits(*position), 16, "extrema"))
                .collect();
            (
                keys,
                positions,
                "same narrow width and exact input key hit after the first build",
            )
        }
        _ => unreachable!(),
    }
}

fn main() {
    let frames = Frames::build(recipe("Basic"));
    let mut workloads = Vec::new();
    for kind in [
        "continuous-morph",
        "static-morph",
        "alternating-width-tabs",
        "static-width-tab",
    ] {
        let (keys, positions, truth) = reduction_sequence(kind);
        let distinct_bits = positions
            .iter()
            .map(|position| f32_input_bits(*position))
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let (timing, counters) = measure_reduction_workload(&keys, &positions, &frames);
        workloads.push(json!({
            "name":kind,
            "requests":keys.len(),
            "distinctPositionBitCount":distinct_bits,
            "truth":truth,
            "counters":counters,
            "timing":timing,
        }));
    }

    let alternating_tables = (0..REQUESTS)
        .map(|index| {
            if index % 2 == 0 {
                "Basic"
            } else {
                "Quiet Nave"
            }
        })
        .collect::<Vec<_>>();
    let (alternating_table_timing, alternating_table_counters) =
        measure_frame_table_workload(&alternating_tables);
    let static_tables = vec!["Basic"; REQUESTS];
    let (static_table_timing, static_table_counters) = measure_frame_table_workload(&static_tables);

    let output = json!({
        "fixture":"fw21-dynamic-cache-invalidation",
        "schema":1,
        "source":"dev-only single-current-entry visual geometry cache harness using canonical Frames/extrema reduction; measurements are wall-clock observations on this session VM, not product performance guarantees",
        "measurementMethod":{
            "requestsPerWorkload":REQUESTS,
            "warmupRequests":32,
            "clock":"std::time::Instant per individual get_or_build request",
            "percentileRule":"nearest-rank ceil(n*p) after sorting",
            "reductionWorkload":"Basic canonical frame, 2048 source samples, extrema reduction",
            "volatility":"timing numbers are host/session-load dependent and intentionally not bit-reproducible; exact cache hit/build counters and invalidation truths are the stable oracle",
        },
        "cacheLaw":"single-current-entry exact-key presentation cache; equal key hit, any different key or explicit invalidation rebuilds once; float keys use input bits",
        "reductionWorkloads":workloads,
        "tableFrameWorkloads":[
            {
                "name":"alternating-table-tabs",
                "requests":REQUESTS,
                "truth":"alternating Basic/Quiet Nave table identity evicts the single current Frames entry, so every switch rebuilds",
                "counters":alternating_table_counters,
                "timing":alternating_table_timing,
            },
            {
                "name":"static-table-tab",
                "requests":REQUESTS,
                "truth":"same table identity hits after first build",
                "counters":static_table_counters,
                "timing":static_table_timing,
            }
        ],
        "boundaries":[
            "this is control/UI-thread presentation geometry only; no GPU timing, audio-thread use or DSP truth is claimed",
            "continuous morphing is cache-hostile when every position bit changes: exact-key correctness intentionally rebuilds rather than reusing stale geometry",
            "single-current retention means alternating widths or tables cannot hit even when both entries were recently built",
            "wall-clock medians/percentiles include builder work and cache bookkeeping together because that is the host-visible request path",
            "timings are observational evidence for this VM/session only and must be re-measured on target hardware before product performance claims"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).expect("serialize")
    );
}
