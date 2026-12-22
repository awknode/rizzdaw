use rizz_dsp::forge::recipes;
use rizz_forge_visual_model::{
    AdsrControlValues, InvalidatingGeometryCache, LogicalPoint, envelope_geometry, f32_input_bits,
    rotary_modulation_overlay,
};
use rizz_vm::forge::analysis::Frames;
use std::hint::black_box;
use std::time::Instant;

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

fn oscillator_frame_counts() -> (usize, usize, usize) {
    let mut cache = InvalidatingGeometryCache::<&'static str, Frames>::default();
    for index in 0..600 {
        let table = if index < 200 {
            "Basic"
        } else if index < 400 {
            "Quiet Nave"
        } else {
            "Basic"
        };
        black_box(cache.get_or_build(table, || Frames::build(recipe(table))));
    }
    let counters = cache.counters();
    assert_eq!(counters.builds, 3);
    assert_eq!(counters.hits, 597);
    (600, counters.builds, counters.hits)
}

fn oscillator_sample_counts() -> (usize, usize, usize) {
    let frames = Frames::build(recipe("Basic"));
    let mut cache = InvalidatingGeometryCache::<(&'static str, u32), Vec<f32>>::default();
    for index in 0..1000 {
        let position = if index < 500 { 0.5 } else { 0.6875 };
        let key = ("Basic", f32_input_bits(position));
        black_box(cache.get_or_build(key, || frames.samples(position)));
    }
    let counters = cache.counters();
    assert_eq!(counters.builds, 2);
    assert_eq!(counters.hits, 998);
    (1000, counters.builds, counters.hits)
}

type RotaryKey = (u32, u32, u32, u64, u64, u64);

fn rotary_key(cx: f32, cy: f32, radius: f32, low: f64, base: f64, high: f64) -> RotaryKey {
    (
        f32_input_bits(cx),
        f32_input_bits(cy),
        f32_input_bits(radius),
        low.to_bits(),
        base.to_bits(),
        high.to_bits(),
    )
}

fn build_rotary(
    cx: f32,
    cy: f32,
    radius: f32,
    low: f64,
    base: f64,
    high: f64,
) -> rizz_forge_visual_model::RotaryModulationOverlay {
    rotary_modulation_overlay(LogicalPoint { x: cx, y: cy }, radius, low, base, high)
        .expect("overlay")
}

fn rotary_counts() -> (usize, usize, usize) {
    let mut cache = InvalidatingGeometryCache::<RotaryKey, _>::default();
    for index in 0..1000 {
        let high = if index < 500 { 0.6 } else { 0.8 };
        let key = rotary_key(64.0, 72.0, 24.0, 0.2, 0.5, high);
        black_box(cache.get_or_build(key, || build_rotary(64.0, 72.0, 24.0, 0.2, 0.5, high)));
    }
    let counters = cache.counters();
    assert_eq!(counters.builds, 2);
    assert_eq!(counters.hits, 998);
    (1000, counters.builds, counters.hits)
}

type EnvelopeKey = ([u32; 7], u32, u32);

fn envelope_key(values: AdsrControlValues, rate: u32, release_start: f32) -> EnvelopeKey {
    (
        [
            f32_input_bits(values.attack_s),
            f32_input_bits(values.decay_s),
            f32_input_bits(values.sustain),
            f32_input_bits(values.release_s),
            f32_input_bits(values.attack_curve_percent),
            f32_input_bits(values.decay_curve_percent),
            f32_input_bits(values.release_curve_percent),
        ],
        rate,
        f32_input_bits(release_start),
    )
}

fn envelope_counts() -> (usize, usize, usize) {
    let mut cache = InvalidatingGeometryCache::<EnvelopeKey, _>::default();
    for index in 0..2000 {
        let mut values = AdsrControlValues::default();
        if index >= 1000 {
            values.attack_s = 0.006;
        }
        let key = envelope_key(values, 48_000, 0.8);
        black_box(cache.get_or_build(key, || {
            envelope_geometry(values, 48_000, 0.8).expect("envelope")
        }));
    }
    let counters = cache.counters();
    assert_eq!(counters.builds, 2);
    assert_eq!(counters.hits, 1998);
    (2000, counters.builds, counters.hits)
}

fn invalidation_matrix() -> String {
    let mut frame_cache = InvalidatingGeometryCache::<&'static str, Frames>::default();
    let mut sample_cache = InvalidatingGeometryCache::<(&'static str, u32), Vec<f32>>::default();
    let mut frame_count = 0;
    let mut sample_count = 0;
    for (table, position) in [("Basic", 0.5), ("Basic", 0.6875), ("Quiet Nave", 0.6875)] {
        let frames = frame_cache.get_or_build(table, || {
            frame_count += 1;
            Frames::build(recipe(table))
        });
        let key = (table, f32_input_bits(position));
        sample_cache.get_or_build(key, || {
            sample_count += 1;
            frames.samples(position)
        });
    }
    assert_eq!(frame_count, 2);
    assert_eq!(sample_count, 3);

    let mut rotary = InvalidatingGeometryCache::<RotaryKey, _>::default();
    for (cx, cy, radius, low, base, high) in [
        (64.0, 72.0, 24.0, 0.2, 0.5, 0.8),
        (65.0, 72.0, 24.0, 0.2, 0.5, 0.8),
        (64.0, 73.0, 24.0, 0.2, 0.5, 0.8),
        (64.0, 72.0, 25.0, 0.2, 0.5, 0.8),
        (64.0, 72.0, 24.0, 0.1, 0.5, 0.8),
        (64.0, 72.0, 24.0, 0.2, 0.6, 0.8),
        (64.0, 72.0, 24.0, 0.2, 0.5, 0.9),
    ] {
        let key = rotary_key(cx, cy, radius, low, base, high);
        black_box(rotary.get_or_build(key, || build_rotary(cx, cy, radius, low, base, high)));
    }
    assert_eq!(rotary.counters().builds, 7);
    assert_eq!(rotary.counters().hits, 0);

    let mut envelope = InvalidatingGeometryCache::<EnvelopeKey, _>::default();
    let default = AdsrControlValues::default();
    let mut cases = vec![(default, 48_000, 0.8)];
    for (field, value) in [
        ("attack", 0.006),
        ("decay", 0.3),
        ("sustain", 0.7),
        ("release", 0.3),
        ("attackCurve", 10.0),
        ("decayCurve", -10.0),
        ("releaseCurve", 10.0),
    ] {
        let mut values = default;
        match field {
            "attack" => values.attack_s = value,
            "decay" => values.decay_s = value,
            "sustain" => values.sustain = value,
            "release" => values.release_s = value,
            "attackCurve" => values.attack_curve_percent = value,
            "decayCurve" => values.decay_curve_percent = value,
            "releaseCurve" => values.release_curve_percent = value,
            _ => unreachable!(),
        }
        cases.push((values, 48_000, 0.8));
    }
    cases.push((default, 44_100, 0.8));
    cases.push((default, 48_000, 0.7));
    for (values, rate, release_start) in cases {
        let key = envelope_key(values, rate, release_start);
        black_box(envelope.get_or_build(key, || {
            envelope_geometry(values, rate, release_start).expect("envelope")
        }));
    }
    assert_eq!(envelope.counters().builds, 10);
    assert_eq!(envelope.counters().hits, 0);

    "[{\"case\":\"oscillator position change preserves frame bank but rebuilds samples\",\"frameBuilds\":2,\"sampleBuilds\":3,\"requests\":3},{\"case\":\"every rotary center/radius/low/base/high input bit key change rebuilds\",\"requests\":7,\"builds\":7,\"hits\":0},{\"case\":\"every envelope control/rate/release-start input bit key change rebuilds\",\"requests\":10,\"builds\":10,\"hits\":0}]"
        .to_string()
}

fn main() {
    let frames_counts = oscillator_frame_counts();
    let sample_counts = oscillator_sample_counts();
    let rotary_counts = rotary_counts();
    let envelope_counts = envelope_counts();
    let matrix = invalidation_matrix();

    let basic = recipe("Basic");
    let frame_build_ns = median_time_ns(31, || {
        black_box(Frames::build(basic));
    });
    let mut frame_hit = InvalidatingGeometryCache::<&'static str, Frames>::default();
    frame_hit.get_or_build("Basic", || Frames::build(basic));
    let frame_hit_ns = median_time_ns(101, || {
        black_box(frame_hit.get_or_build("Basic", || Frames::build(basic)));
    });
    let frames = Frames::build(basic);
    let sample_build_ns = median_time_ns(101, || {
        black_box(frames.samples(0.5));
    });
    let mut sample_hit = InvalidatingGeometryCache::<(&'static str, u32), Vec<f32>>::default();
    let sample_key = ("Basic", f32_input_bits(0.5));
    sample_hit.get_or_build(sample_key, || frames.samples(0.5));
    let sample_hit_ns = median_time_ns(101, || {
        black_box(sample_hit.get_or_build(sample_key, || frames.samples(0.5)));
    });
    let rotary_build_ns = median_time_ns(101, || {
        black_box(build_rotary(64.0, 72.0, 24.0, 0.2, 0.5, 0.8));
    });
    let mut rotary_hit = InvalidatingGeometryCache::<RotaryKey, _>::default();
    let rkey = rotary_key(64.0, 72.0, 24.0, 0.2, 0.5, 0.8);
    rotary_hit.get_or_build(rkey, || build_rotary(64.0, 72.0, 24.0, 0.2, 0.5, 0.8));
    let rotary_hit_ns = median_time_ns(101, || {
        black_box(rotary_hit.get_or_build(rkey, || build_rotary(64.0, 72.0, 24.0, 0.2, 0.5, 0.8)));
    });
    let values = AdsrControlValues::default();
    let envelope_build_ns = median_time_ns(101, || {
        black_box(envelope_geometry(values, 48_000, 0.8).expect("envelope"));
    });
    let mut envelope_hit = InvalidatingGeometryCache::<EnvelopeKey, _>::default();
    let ekey = envelope_key(values, 48_000, 0.8);
    envelope_hit.get_or_build(ekey, || {
        envelope_geometry(values, 48_000, 0.8).expect("envelope")
    });
    let envelope_hit_ns = median_time_ns(101, || {
        black_box(envelope_hit.get_or_build(ekey, || {
            envelope_geometry(values, 48_000, 0.8).expect("envelope")
        }));
    });

    eprintln!("timing oscillator_frame_build_median_ns={frame_build_ns}");
    eprintln!("timing oscillator_frame_cache_hit_median_ns={frame_hit_ns}");
    eprintln!("timing oscillator_samples_build_median_ns={sample_build_ns}");
    eprintln!("timing oscillator_samples_cache_hit_median_ns={sample_hit_ns}");
    eprintln!("timing rotary_overlay_build_median_ns={rotary_build_ns}");
    eprintln!("timing rotary_overlay_cache_hit_median_ns={rotary_hit_ns}");
    eprintln!("timing envelope_geometry_build_median_ns={envelope_build_ns}");
    eprintln!("timing envelope_geometry_cache_hit_median_ns={envelope_hit_ns}");

    println!(
        "{{\"fixture\":\"fw6-invalidation-benchmarks\",\"schema\":1,\"cacheLaw\":\"single-current-entry exact-key presentation cache; equal key hit, different key or explicit invalidation rebuilds once; float keys use input bits\",\"floatKeyLaw\":\"bit identity; +0.0/-0.0 and distinct NaN payloads never share entries\",\"deterministicBenchmarks\":[{{\"name\":\"oscillator-frame-bank-table-reuse\",\"requests\":{},\"builds\":{},\"cacheHits\":{},\"baselineBuildsWithoutReuse\":{},\"avoidedBuilds\":{}}},{{\"name\":\"oscillator-samples-position-reuse\",\"requests\":{},\"builds\":{},\"cacheHits\":{},\"baselineBuildsWithoutReuse\":{},\"avoidedBuilds\":{}}},{{\"name\":\"rotary-modulation-overlay-reuse\",\"requests\":{},\"builds\":{},\"cacheHits\":{},\"baselineBuildsWithoutReuse\":{},\"avoidedBuilds\":{}}},{{\"name\":\"envelope-geometry-reuse\",\"requests\":{},\"builds\":{},\"cacheHits\":{},\"baselineBuildsWithoutReuse\":{},\"avoidedBuilds\":{}}}],\"invalidationMatrix\":{},\"timingPolicy\":\"wall-clock medians are emitted on stderr only and intentionally excluded from this byte-stable fixture\"}}",
        frames_counts.0,
        frames_counts.1,
        frames_counts.2,
        frames_counts.0,
        frames_counts.0 - frames_counts.1,
        sample_counts.0,
        sample_counts.1,
        sample_counts.2,
        sample_counts.0,
        sample_counts.0 - sample_counts.1,
        rotary_counts.0,
        rotary_counts.1,
        rotary_counts.2,
        rotary_counts.0,
        rotary_counts.0 - rotary_counts.1,
        envelope_counts.0,
        envelope_counts.1,
        envelope_counts.2,
        envelope_counts.0,
        envelope_counts.0 - envelope_counts.1,
        matrix,
    );
}
