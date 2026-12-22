//! UP19: Warmed callback thread-CPU (`CLOCK_THREAD_CPUTIME_ID`) vs wall-clock
//! outlier probe on the exact `16 tracks x 3 FX + PDC(64) + Master Limiter |
//! 128-frame` workload, preserving `bench.rs` unchanged and performing strictly
//! zero I/O and zero heap allocation inside the measured callback loop.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use manifold_core::graph::CompileLimits;
use rizz_core::document::Blake3Hex;
use rizz_core::processor::Processor;
use rizz_core::{
    BuiltinKind, Clip, ClipId, Db, DeviceId, DeviceKind, DeviceSlot, Document, MasterBus, MediaId,
    MediaRef, ParamValues, ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId,
};
use rizz_engine::alloc_guard::{CountingAllocator, assert_no_alloc};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins, OfflineRenderer,
    ProcessorFactory, VecMediaBuffer, compile,
};
use rizz_manifold_spike::compiler::{ManifoldDawBackend, SpikeOverrides};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator;

const RATE: u32 = 48_000;
const BEAT: i64 = 960;
const COLOR: Rgb = Rgb::new(100, 140, 200);
const TRACKS: usize = 16;
const BLOCK: usize = 128;
const WARMUP_SECONDS: usize = 5;
const MEASURE_SECONDS: usize = 20;

#[derive(Default)]
struct MemPool(HashMap<MediaId, Arc<VecMediaBuffer>>);

impl MediaProvider for MemPool {
    fn decoded(&self, media: &MediaRef, _rate: u32) -> Option<Arc<dyn MediaBuffer>> {
        self.0
            .get(&media.id())
            .map(|b| Arc::clone(b) as Arc<dyn MediaBuffer>)
    }
}

struct LatencyFactory(HashMap<DeviceId, usize>);

impl ProcessorFactory for LatencyFactory {
    fn create(&self, kind: BuiltinKind, slot: &DeviceSlot) -> Result<Box<dyn Processor>, String> {
        if let Some(&lat) = self.0.get(&slot.id()) {
            return Ok(Box::new(rizz_dsp::LatencyTestDevice::new(lat as u32)));
        }
        DspProcessorFactory.create(kind, slot)
    }
}

fn slot(kind: BuiltinKind) -> DeviceSlot {
    DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(kind))
}

fn build_16_track_session(seconds: usize) -> (Document, MemPool, HashMap<DeviceId, usize>) {
    let total_frames = seconds * RATE as usize;
    let total_beats = (seconds * 2) as i64;
    let mut doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "up19-cpu-wall-probe",
        "2026-12-22T00:00:00Z",
        "0.9.2",
    ));
    let mut pool = MemPool::default();
    let mut lat_map = HashMap::new();
    let mut tracks = Vec::with_capacity(TRACKS);

    for t in 0..TRACKS {
        let freq = 80.0 + (t as f32) * 37.5;
        let l: Vec<f32> = (0..total_frames)
            .map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / RATE as f32).sin() * 0.12)
            .collect();
        let r: Vec<f32> = (0..total_frames)
            .map(|i| {
                (2.0 * std::f32::consts::PI * (freq * 1.005) * i as f32 / RATE as f32).sin() * 0.12
            })
            .collect();
        let mid = MediaId::new();
        let mref = MediaRef::new(
            mid,
            format!("C:/fixtures/t{t}.wav"),
            Blake3Hex::new("ab".repeat(32)).unwrap(),
            2,
            RATE,
            total_frames as u64,
        )
        .unwrap();
        doc = doc.with_media(Arc::new(mref));
        pool.0
            .insert(mid, Arc::new(VecMediaBuffer::new(vec![l, r])));

        let eq = slot(BuiltinKind::Equalizer);
        let filter = slot(BuiltinKind::Filter).with_params(
            ParamValues::new()
                .with("cutoff_hz", 800.0 + (t as f32) * 200.0)
                .with("q", 0.9),
        );
        let third = match t % 3 {
            0 => slot(BuiltinKind::Compressor).with_params(
                ParamValues::new()
                    .with("threshold_db", -18.0)
                    .with("ratio", 3.0),
            ),
            1 => slot(BuiltinKind::Delay),
            _ => slot(BuiltinKind::Reverb),
        };
        let mut devices = vec![Arc::new(eq), Arc::new(filter), Arc::new(third)];
        if t == 0 {
            let lat_slot = slot(BuiltinKind::GainPan);
            lat_map.insert(lat_slot.id(), 64usize);
            devices.push(Arc::new(lat_slot));
        }

        let pan = -0.8 + (t as f32 / TRACKS as f32) * 1.6;
        let clip =
            Arc::new(Clip::new(ClipId::new(), mid, Ticks(0), Ticks(total_beats * BEAT)).unwrap());
        let track = Track::new(TrackId::new(), format!("Track {t}"), COLOR)
            .with_clips(vec![clip])
            .with_volume_db(Db::new(-6.0).unwrap())
            .unwrap()
            .with_pan(pan)
            .unwrap()
            .with_devices(devices);
        tracks.push(Arc::new(track));
    }

    doc = doc.with_tracks(tracks).with_master(Arc::new(
        MasterBus::new()
            .with_volume_db(Db::new(-1.0).unwrap())
            .unwrap()
            .with_devices(vec![Arc::new(slot(BuiltinKind::Limiter))]),
    ));
    (doc, pool, lat_map)
}

#[cfg(target_os = "linux")]
#[inline]
fn thread_cpu_ns() -> u64 {
    #[repr(C)]
    struct TimeSpec {
        tv_sec: i64,
        tv_nsec: i64,
    }
    const CLOCK_THREAD_CPUTIME_ID: i32 = 3;
    unsafe extern "C" {
        fn clock_gettime(clk_id: i32, tp: *mut TimeSpec) -> i32;
    }
    let mut ts = TimeSpec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let rc = unsafe { clock_gettime(CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    if rc == 0 {
        (ts.tv_sec as u64)
            .saturating_mul(1_000_000_000)
            .saturating_add(ts.tv_nsec as u64)
    } else {
        0
    }
}

#[cfg(not(target_os = "linux"))]
#[inline]
fn thread_cpu_ns() -> u64 {
    0
}

fn fnv1a64_stereo(l: &[f32], r: &[f32]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (&sl, &sr) in l.iter().zip(r.iter()) {
        for b in sl.to_le_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        for b in sr.to_le_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

struct Quantiles {
    mean_us: f64,
    p50_us: f64,
    p95_us: f64,
    p99_us: f64,
    p999_us: f64,
    max_us: f64,
    overruns: usize,
}

fn summarize(samples_ns: &[u64], period_us: f64) -> Quantiles {
    let mut us: Vec<f64> = samples_ns.iter().map(|&ns| ns as f64 * 1e-3).collect();
    let overruns = us.iter().filter(|&&v| v > period_us).count();
    us.sort_by(|a, b| a.total_cmp(b));
    let n = us.len();
    Quantiles {
        mean_us: us.iter().sum::<f64>() / n as f64,
        p50_us: us[n / 2],
        p95_us: us[(n * 95) / 100],
        p99_us: us[(n * 99) / 100],
        p999_us: us[(n * 999) / 1000],
        max_us: us[n - 1],
        overruns,
    }
}

struct ProbeResult {
    wall: Quantiles,
    cpu: Quantiles,
    gap_p99_us: f64,
    gap_max_us: f64,
    hash: u64,
}

fn probe_rizz(
    doc: &Document,
    pool: &MemPool,
    lat_map: &HashMap<DeviceId, usize>,
    total_frames: usize,
    period_us: f64,
) -> (ProbeResult, Vec<f32>, Vec<f32>) {
    let blocks = total_frames / BLOCK;
    let cfg = EngineConfig::new(RATE, BLOCK);
    let factory = LatencyFactory(lat_map.clone());
    let plan = Arc::new(compile(doc, pool, &factory, &NoPlugins, cfg).unwrap());
    let mut rizz = OfflineRenderer::new(plan, BLOCK).unwrap();

    let mut l = vec![0.0f32; total_frames];
    let mut r = vec![0.0f32; total_frames];
    let mut wall_ns = vec![0u64; blocks];
    let mut cpu_ns = vec![0u64; blocks];

    assert_no_alloc(|| {
        for b in 0..blocks {
            let s = b * BLOCK;
            let c0 = thread_cpu_ns();
            let t0 = Instant::now();
            rizz.render_into(&mut l[s..s + BLOCK], &mut r[s..s + BLOCK]);
            wall_ns[b] = t0.elapsed().as_nanos() as u64;
            cpu_ns[b] = thread_cpu_ns().saturating_sub(c0);
        }
    });

    let gaps: Vec<u64> = wall_ns
        .iter()
        .zip(&cpu_ns)
        .map(|(&w, &c)| w.saturating_sub(c))
        .collect();
    let gap_q = summarize(&gaps, period_us);
    let res = ProbeResult {
        wall: summarize(&wall_ns, period_us),
        cpu: summarize(&cpu_ns, period_us),
        gap_p99_us: gap_q.p99_us,
        gap_max_us: gap_q.max_us,
        hash: fnv1a64_stereo(&l, &r),
    };
    (res, l, r)
}

fn probe_manifold(
    doc: &Document,
    pool: &MemPool,
    lat_map: &HashMap<DeviceId, usize>,
    total_frames: usize,
    period_us: f64,
) -> (ProbeResult, Vec<f32>, Vec<f32>) {
    let blocks = total_frames / BLOCK;
    let overrides = SpikeOverrides {
        latency_devices: lat_map.clone(),
        ..Default::default()
    };
    let mut manifold = ManifoldDawBackend::compile(
        doc,
        pool,
        RATE,
        BLOCK,
        1,
        CompileLimits::default(),
        &overrides,
        vec![],
    )
    .unwrap();

    let mut l = vec![0.0f32; total_frames];
    let mut r = vec![0.0f32; total_frames];
    let mut wall_ns = vec![0u64; blocks];
    let mut cpu_ns = vec![0u64; blocks];

    assert_no_alloc(|| {
        for b in 0..blocks {
            let s = b * BLOCK;
            let c0 = thread_cpu_ns();
            let t0 = Instant::now();
            manifold.process_block(&mut l[s..s + BLOCK], &mut r[s..s + BLOCK]);
            wall_ns[b] = t0.elapsed().as_nanos() as u64;
            cpu_ns[b] = thread_cpu_ns().saturating_sub(c0);
        }
    });

    let gaps: Vec<u64> = wall_ns
        .iter()
        .zip(&cpu_ns)
        .map(|(&w, &c)| w.saturating_sub(c))
        .collect();
    let gap_q = summarize(&gaps, period_us);
    let res = ProbeResult {
        wall: summarize(&wall_ns, period_us),
        cpu: summarize(&cpu_ns, period_us),
        gap_p99_us: gap_q.p99_us,
        gap_max_us: gap_q.max_us,
        hash: fnv1a64_stereo(&l, &r),
    };
    (res, l, r)
}

fn main() {
    let period_us = (BLOCK as f64 / RATE as f64) * 1e6;
    let warm_frames = WARMUP_SECONDS * RATE as usize;
    let meas_frames = MEASURE_SECONDS * RATE as usize;
    let (warm_doc, warm_pool, warm_lat) = build_16_track_session(WARMUP_SECONDS);
    let (doc, pool, lat_map) = build_16_track_session(MEASURE_SECONDS);

    // Untimed warmup pass on both engines before measurement (warms caches & frequency governor).
    let _ = probe_rizz(&warm_doc, &warm_pool, &warm_lat, warm_frames, period_us);
    let _ = probe_manifold(&warm_doc, &warm_pool, &warm_lat, warm_frames, period_us);

    println!(
        "=== UP19 Warmed Callback Thread-CPU vs Wall Outlier Probe (16t x 3FX + PDC64 + Limiter | block={BLOCK} | period={period_us:.1}us | warmup={WARMUP_SECONDS}s | measure={MEASURE_SECONDS}s = {} callbacks | zero-alloc + zero-I/O callback loop) ===",
        meas_frames / BLOCK
    );

    let mut rizz_hashes = Vec::new();
    let mut man_hashes = Vec::new();
    for (idx, order) in ["AB", "BA", "AB", "BA"].iter().enumerate() {
        let (ra, rl, rr, mb, ml, mr) = if *order == "AB" {
            let (a, al, ar) = probe_rizz(&doc, &pool, &lat_map, meas_frames, period_us);
            let (b, bl, br) = probe_manifold(&doc, &pool, &lat_map, meas_frames, period_us);
            (a, al, ar, b, bl, br)
        } else {
            let (b, bl, br) = probe_manifold(&doc, &pool, &lat_map, meas_frames, period_us);
            let (a, al, ar) = probe_rizz(&doc, &pool, &lat_map, meas_frames, period_us);
            (a, al, ar, b, bl, br)
        };
        rizz_hashes.push(ra.hash);
        man_hashes.push(mb.hash);
        let exact = rl.iter().zip(&ml).all(|(x, y)| x.to_bits() == y.to_bits())
            && rr.iter().zip(&mr).all(|(x, y)| x.to_bits() == y.to_bits());
        assert!(exact, "pair {} [{order}]: PCM diverged", idx + 1);
        println!(
            "pair {} [{order}] B/A cpu_mean={:.3}x wall_mean={:.3}x | RIZZ cpu(mean={:.1} p50={:.1} p95={:.1} p99={:.1} p999={:.1} max={:.1} ov={}) wall(p99={:.1} max={:.1} ov={}) gap(p99={:.1} max={:.1}) | MAN cpu(mean={:.1} p50={:.1} p95={:.1} p99={:.1} p999={:.1} max={:.1} ov={}) wall(p99={:.1} max={:.1} ov={}) gap(p99={:.1} max={:.1}) | EXACT_BIT_MATCH",
            idx + 1,
            mb.cpu.mean_us / ra.cpu.mean_us.max(1e-9),
            mb.wall.mean_us / ra.wall.mean_us.max(1e-9),
            ra.cpu.mean_us,
            ra.cpu.p50_us,
            ra.cpu.p95_us,
            ra.cpu.p99_us,
            ra.cpu.p999_us,
            ra.cpu.max_us,
            ra.cpu.overruns,
            ra.wall.p99_us,
            ra.wall.max_us,
            ra.wall.overruns,
            ra.gap_p99_us,
            ra.gap_max_us,
            mb.cpu.mean_us,
            mb.cpu.p50_us,
            mb.cpu.p95_us,
            mb.cpu.p99_us,
            mb.cpu.p999_us,
            mb.cpu.max_us,
            mb.cpu.overruns,
            mb.wall.p99_us,
            mb.wall.max_us,
            mb.wall.overruns,
            mb.gap_p99_us,
            mb.gap_max_us,
        );
    }
    assert!(rizz_hashes.windows(2).all(|w| w[0] == w[1]));
    assert!(man_hashes.windows(2).all(|w| w[0] == w[1]));
    println!(
        "deterministic hashes verified: rizz={:016x} manifold={:016x}",
        rizz_hashes[0], man_hashes[0]
    );
}
