use rizz_dsp::forge::recipes;
use rizz_forge_visual_model::{
    InvalidatingGeometryCache, f32_input_bits, finite_min_max, reduce_extrema_pairs,
    reduce_uniform_samples, uniform_sample_indexes,
};
use rizz_vm::forge::analysis::Frames;
use serde_json::{Value, json};
use std::hint::black_box;
use std::time::Instant;

const WIDTHS: [usize; 4] = [16, 32, 64, 128];

fn recipe(name: &str) -> &'static recipes::Recipe {
    recipes::find(name).expect("recipe")
}

fn median_time_ns(mut iterations: usize, mut f: impl FnMut()) -> u128 {
    for _ in 0..5 {
        f();
    }
    let mut samples = Vec::with_capacity(iterations);
    while iterations > 0 {
        let start = Instant::now();
        f();
        samples.push(start.elapsed().as_nanos());
        iterations -= 1;
    }
    samples.sort_unstable();
    samples[samples.len() / 2]
}

fn waveform_row(recipe_name: &str, position: f32) -> Value {
    let frames = Frames::build(recipe(recipe_name));
    let samples = frames.samples(position);
    let len = samples.len();
    let (source_min, source_max) = finite_min_max(&samples).expect("finite canonical samples");
    let source_peak = source_min.abs().max(source_max.abs());
    let widths = WIDTHS
        .into_iter()
        .map(|columns| {
            let extrema = reduce_extrema_pairs(&samples, columns).expect("extrema reduction");
            let uniform = reduce_uniform_samples(&samples, columns).expect("uniform reduction");
            let indexes = uniform_sample_indexes(len, columns).expect("uniform indexes");
            let ranges: Vec<_> = (0..columns)
                .map(|column| [column * len / columns, (column + 1) * len / columns])
                .collect();
            let (extrema_min, extrema_max) = extrema.iter().fold(
                (f32::INFINITY, f32::NEG_INFINITY),
                |(minimum, maximum), &(lo, hi)| (minimum.min(lo), maximum.max(hi)),
            );
            let (uniform_min, uniform_max) = finite_min_max(&uniform).expect("finite uniform");
            let uniform_peak = uniform_min.abs().max(uniform_max.abs());
            let uniform_bits: std::collections::BTreeSet<u32> =
                uniform.iter().map(|sample| sample.to_bits()).collect();
            let bins_missing_positive_extrema = extrema
                .iter()
                .filter(|(_, hi)| !uniform_bits.contains(&hi.to_bits()))
                .count();
            let bins_missing_negative_extrema = extrema
                .iter()
                .filter(|(lo, _)| !uniform_bits.contains(&lo.to_bits()))
                .count();
            let bins_missing_both_extrema = extrema
                .iter()
                .filter(|(lo, hi)| {
                    !uniform_bits.contains(&lo.to_bits()) && !uniform_bits.contains(&hi.to_bits())
                })
                .count();
            let bins_missing_one_or_both_extrema = extrema
                .iter()
                .filter(|(lo, hi)| {
                    !(uniform_bits.contains(&lo.to_bits()) && uniform_bits.contains(&hi.to_bits()))
                })
                .count();
            let contiguous_coverage = ranges.first().is_some_and(|range| range[0] == 0)
                && ranges.last().is_some_and(|range| range[1] == len)
                && ranges.windows(2).all(|pair| pair[0][1] == pair[1][0])
                && ranges.iter().all(|range| range[0] < range[1]);
            json!({
                "columns":columns,
                "sourceRanges":ranges,
                "extrema":{
                    "pairs":extrema,
                    "globalMin":extrema_min,
                    "globalMax":extrema_max,
                    "exactSourceMin":extrema_min.to_bits()==source_min.to_bits(),
                    "exactSourceMax":extrema_max.to_bits()==source_max.to_bits(),
                    "positivePeakShortfall":source_max-extrema_max,
                    "negativePeakShortfall":extrema_min-source_min,
                    "peakAbsShortfall":source_peak-extrema_min.abs().max(extrema_max.abs()),
                    "contiguousNonOverlappingCoverage":contiguous_coverage,
                    "everyBinNonEmpty":ranges.iter().all(|range| range[0]<range[1]),
                },
                "uniform":{
                    "indexes":indexes,
                    "samples":uniform,
                    "globalMin":uniform_min,
                    "globalMax":uniform_max,
                    "exactSourceMin":uniform_min.to_bits()==source_min.to_bits(),
                    "exactSourceMax":uniform_max.to_bits()==source_max.to_bits(),
                    "positivePeakShortfall":source_max-uniform_max,
                    "negativePeakShortfall":uniform_min-source_min,
                    "peakAbsShortfall":source_peak-uniform_peak,
                    "binsMissingPositiveExtrema":bins_missing_positive_extrema,
                    "binsMissingNegativeExtrema":bins_missing_negative_extrema,
                    "binsMissingBothExtrema":bins_missing_both_extrema,
                    "binsMissingOneOrBothExtrema":bins_missing_one_or_both_extrema,
                    "uniqueIndexCount":indexes.iter().copied().collect::<std::collections::BTreeSet<_>>().len(),
                }
            })
        })
        .collect::<Vec<_>>();
    json!({
        "recipe":recipe_name,
        "position":position,
        "positionBits":f32_input_bits(position),
        "sourceSampleCount":len,
        "sourceMin":source_min,
        "sourceMax":source_max,
        "sourcePeakAbs":source_peak,
        "firstSample":samples[0],
        "centerSample":samples[len/2],
        "lastSample":samples[len-1],
        "widths":widths,
    })
}

type ReductionKey = (&'static str, u32, usize, &'static str);

fn build_reduction(
    frames: &Frames,
    recipe_name: &'static str,
    position: f32,
    columns: usize,
    algorithm: &'static str,
) -> usize {
    let samples = frames.samples(position);
    match algorithm {
        "extrema" => reduce_extrema_pairs(&samples, columns)
            .expect("extrema")
            .len(),
        "uniform" => reduce_uniform_samples(&samples, columns)
            .expect("uniform")
            .len(),
        _ => unreachable!(),
    }
    .saturating_add(recipe_name.len())
}

fn cache_scenarios(frames: &Frames) -> Value {
    let mut width_cache = InvalidatingGeometryCache::<ReductionKey, usize>::default();
    let width_sequence = [16usize, 16, 32, 16, 16];
    for columns in width_sequence {
        let key = ("Basic", f32_input_bits(0.5), columns, "extrema");
        black_box(width_cache.get_or_build(key, || {
            build_reduction(frames, "Basic", 0.5, columns, "extrema")
        }));
    }
    let width_counters = width_cache.counters();

    let mut invalidated = InvalidatingGeometryCache::<ReductionKey, usize>::default();
    let key = ("Basic", f32_input_bits(0.5), 64, "extrema");
    black_box(
        invalidated.get_or_build(key, || build_reduction(frames, "Basic", 0.5, 64, "extrema")),
    );
    black_box(
        invalidated.get_or_build(key, || build_reduction(frames, "Basic", 0.5, 64, "extrema")),
    );
    invalidated.invalidate();
    black_box(
        invalidated.get_or_build(key, || build_reduction(frames, "Basic", 0.5, 64, "extrema")),
    );
    let invalidated_counters = invalidated.counters();

    let mut morph_cache = InvalidatingGeometryCache::<ReductionKey, usize>::default();
    let positions = [
        0.5f32, 0.5001, 0.5002, 0.5003, 0.5004, 0.5005, 0.5006, 0.5007,
    ];
    for position in positions {
        let key = ("Basic", f32_input_bits(position), 64, "extrema");
        black_box(morph_cache.get_or_build(key, || {
            build_reduction(frames, "Basic", position, 64, "extrema")
        }));
    }
    let morph_counters = morph_cache.counters();

    let mut algorithm_cache = InvalidatingGeometryCache::<ReductionKey, usize>::default();
    for algorithm in ["extrema", "uniform"] {
        let key = ("Basic", f32_input_bits(0.5), 64, algorithm);
        black_box(
            algorithm_cache
                .get_or_build(key, || build_reduction(frames, "Basic", 0.5, 64, algorithm)),
        );
    }
    let algorithm_counters = algorithm_cache.counters();

    json!({
        "widthReuseThenNarrowTabSwitch":{
            "sequenceColumns":width_sequence,
            "requests":5,
            "builds":width_counters.builds,
            "hits":width_counters.hits,
            "truth":"single-current exact-key cache: 16 repeat hits, 32 rebuilds, returning to16 rebuilds because only one current entry is retained"
        },
        "explicitInvalidation":{
            "requests":3,
            "builds":invalidated_counters.builds,
            "hits":invalidated_counters.hits,
            "truth":"same exact key hits once before invalidation and rebuilds once after explicit invalidation"
        },
        "continuousMorphBitChanges":{
            "positions":positions,
            "requests":positions.len(),
            "builds":morph_counters.builds,
            "hits":morph_counters.hits,
            "truth":"each distinct f32 position bit pattern is a different exact geometry key"
        },
        "algorithmKeySeparation":{
            "requests":2,
            "builds":algorithm_counters.builds,
            "hits":algorithm_counters.hits,
            "truth":"extrema and uniform outputs never share a cache entry for the same waveform/position/width"
        }
    })
}

fn main() {
    let rows = [
        waveform_row("Basic", 0.5),
        waveform_row("Quiet Nave", 0.6875),
        waveform_row("Steam Tunnel", 0.6875),
    ];
    let basic_frames = Frames::build(recipe("Basic"));
    let cache = cache_scenarios(&basic_frames);

    let samples = basic_frames.samples(0.5);
    let extrema_build_ns = median_time_ns(101, || {
        black_box(reduce_extrema_pairs(black_box(&samples), 64).expect("extrema"));
    });
    let uniform_build_ns = median_time_ns(101, || {
        black_box(reduce_uniform_samples(black_box(&samples), 64).expect("uniform"));
    });
    let mut hit_cache = InvalidatingGeometryCache::<ReductionKey, usize>::default();
    let hit_key = ("Basic", f32_input_bits(0.5), 64, "extrema");
    hit_cache.get_or_build(hit_key, || {
        build_reduction(&basic_frames, "Basic", 0.5, 64, "extrema")
    });
    let cache_hit_ns = median_time_ns(101, || {
        black_box(hit_cache.get_or_build(hit_key, || {
            build_reduction(&basic_frames, "Basic", 0.5, 64, "extrema")
        }));
    });
    eprintln!("timing extrema_2048_to_64_build_median_ns={extrema_build_ns}");
    eprintln!("timing uniform_2048_to_64_build_median_ns={uniform_build_ns}");
    eprintln!("timing reduction_cache_hit_median_ns={cache_hit_ns}");

    let nonfinite = [0.0f32, f32::NAN, 1.0];
    let output = json!({
        "fixture":"fw12-geometry-reduction-experiments",
        "schema":1,
        "visualThreadSafety":"control/UI thread geometry only; no GPU claim, audio-thread use or DSP truth",
        "laws":{
            "extremaPartition":"column i covers contiguous source range i*len/columns..(i+1)*len/columns; every source sample is covered exactly once",
            "extremaPeakTruth":"because partition coverage is complete, union of bin min/max pairs preserves global source extrema bit-for-bit",
            "uniformIndexes":"endpoint-inclusive floor(i*(len-1)/(columns-1)); deliberately not peak preserving",
            "cacheLaw":"single-current-entry exact-key presentation cache; equal key hit, different key or explicit invalidation rebuilds once; float keys use input bits"
        },
        "canonicalWaveforms":rows,
        "cacheScenarios":cache,
        "boundaryWitnesses":{
            "zeroColumnsExtremaUnavailable":reduce_extrema_pairs(&samples,0).is_none(),
            "zeroColumnsUniformUnavailable":reduce_uniform_samples(&samples,0).is_none(),
            "columnsAboveSourceUnavailable":reduce_extrema_pairs(&samples,samples.len()+1).is_none() && reduce_uniform_samples(&samples,samples.len()+1).is_none(),
            "nonFiniteExtremaUnavailable":reduce_extrema_pairs(&nonfinite,2).is_none(),
            "nonFiniteUniformUnavailable":reduce_uniform_samples(&nonfinite,2).is_none(),
            "singleColumnUniformUsesFirstSample":reduce_uniform_samples(&samples,1)==Some(vec![samples[0]]),
        },
        "cpuMeasurementPolicy":"wall-clock medians for exactly pinned workloads are emitted on stderr only and intentionally excluded from this byte-stable fixture",
        "unavailable":[
            "neither reduction reconstructs interior phase, subpixel shape or audio truth",
            "uniform decimation is a comparison baseline and must not be presented as exact peak geometry",
            "extrema pairs preserve vertical peak geometry but are not a time-series audio downsample",
            "no GPU, rasterizer, painter or host rendering performance is claimed"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).expect("serialize")
    );
}
