//! Head-to-head release benchmark & 4-way numerical parity attribution suite
//! comparing `rizz-engine::OfflineRenderer` against the Level 3.5
//! `manifold-core::ExecutionPlan` spike.
//!
//! Covers:
//! 1. 4-way causal attribution matrix (`orig`, `engine-pan`, `ordered-sum`, `both`)
//!    across 1, 2, 4, 16, 32 tracks, master limiter OFF and ON, reporting FNV-1a-64
//!    hashes, first bit-divergent sample `(frame, ch, a_bits, b_bits)`, peak abs
//!    error, and RMS error (in `f64`).
//! 2. Alternating AB / BA / AB / BA release timings with real process CPU time,
//!    peak RSS (`VmHWM`), per-callback deadline overrun counts, finite PCM checks,
//!    and repeat-hash determinism verification.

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
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins, OfflineRenderer,
    ProcessorFactory, VecMediaBuffer, compile,
};
use rizz_manifold_spike::compiler::{ManifoldDawBackend, SpikeOverrides};

const RATE: u32 = 48_000;
const BEAT: i64 = 960;
const COLOR: Rgb = Rgb::new(100, 140, 200);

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

fn build_session(
    track_count: usize,
    seconds: usize,
    with_limiter: bool,
) -> (Document, MemPool, HashMap<DeviceId, usize>) {
    let total_frames = seconds * RATE as usize;
    let total_beats = (seconds * 2) as i64;
    let mut doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "bench",
        "2026-12-22T00:00:00Z",
        "0.9.2",
    ));
    let mut pool = MemPool::default();
    let mut lat_map = HashMap::new();
    let mut tracks = Vec::with_capacity(track_count);

    for t in 0..track_count {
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

        let pan = -0.8 + (t as f32 / track_count.max(1) as f32) * 1.6;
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

    doc = doc.with_tracks(tracks);
    let master_devices = if with_limiter {
        vec![Arc::new(slot(BuiltinKind::Limiter))]
    } else {
        vec![]
    };
    doc = doc.with_master(Arc::new(
        MasterBus::new()
            .with_volume_db(Db::new(-1.0).unwrap())
            .unwrap()
            .with_devices(master_devices),
    ));

    (doc, pool, lat_map)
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

fn verify_finite_non_silent(l: &[f32], r: &[f32], label: &str) {
    let mut energy = 0.0f64;
    for (&sl, &sr) in l.iter().zip(r.iter()) {
        assert!(sl.is_finite() && sr.is_finite(), "{label}: non-finite PCM");
        energy += f64::from(sl) * f64::from(sl) + f64::from(sr) * f64::from(sr);
    }
    assert!(energy > 0.0, "{label}: wholly silent PCM");
}

struct Residual {
    first: Option<(usize, &'static str, u32, u32)>,
    peak: f64,
    rms: f64,
    hash_a: u64,
    hash_b: u64,
}

fn compare_pcm(al: &[f32], ar: &[f32], bl: &[f32], br: &[f32]) -> Residual {
    let mut first = None;
    let mut peak = 0.0f64;
    let mut sq = 0.0f64;
    let n = al.len();
    for i in 0..n {
        if first.is_none() {
            if al[i].to_bits() != bl[i].to_bits() {
                first = Some((i, "L", al[i].to_bits(), bl[i].to_bits()));
            } else if ar[i].to_bits() != br[i].to_bits() {
                first = Some((i, "R", ar[i].to_bits(), br[i].to_bits()));
            }
        }
        let dl = (f64::from(al[i]) - f64::from(bl[i])).abs();
        let dr = (f64::from(ar[i]) - f64::from(br[i])).abs();
        peak = peak.max(dl).max(dr);
        sq += dl * dl + dr * dr;
    }
    let rms = (sq / (2 * n) as f64).sqrt();
    Residual {
        first,
        peak,
        rms,
        hash_a: fnv1a64_stereo(al, ar),
        hash_b: fnv1a64_stereo(bl, br),
    }
}

#[cfg(target_os = "linux")]
fn process_cpu_seconds() -> f64 {
    #[repr(C)]
    struct TimeSpec {
        tv_sec: i64,
        tv_nsec: i64,
    }
    const CLOCK_PROCESS_CPUTIME_ID: i32 = 2;
    unsafe extern "C" {
        fn clock_gettime(clk_id: i32, tp: *mut TimeSpec) -> i32;
    }
    let mut ts = TimeSpec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let rc = unsafe { clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &mut ts) };
    if rc == 0 {
        ts.tv_sec as f64 + ts.tv_nsec as f64 * 1e-9
    } else {
        0.0
    }
}

#[cfg(not(target_os = "linux"))]
fn process_cpu_seconds() -> f64 {
    0.0
}

fn peak_rss_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            return rest.split_whitespace().next()?.parse::<u64>().ok();
        }
    }
    None
}

struct PassMetrics {
    wall_s: f64,
    cpu_s: f64,
    mean_us: f64,
    p50_us: f64,
    p95_us: f64,
    p99_us: f64,
    max_us: f64,
    overruns: usize,
    hash: u64,
}

fn run_rizz_pass(
    doc: &Document,
    pool: &MemPool,
    lat_map: &HashMap<DeviceId, usize>,
    block_size: usize,
    total_frames: usize,
) -> (PassMetrics, Vec<f32>, Vec<f32>) {
    let blocks = total_frames / block_size;
    let period_us = (block_size as f64 / RATE as f64) * 1e6;
    let cfg = EngineConfig::new(RATE, block_size);
    let rizz_factory = LatencyFactory(lat_map.clone());
    let plan = Arc::new(compile(doc, pool, &rizz_factory, &NoPlugins, cfg).unwrap());
    let mut rizz = OfflineRenderer::new(plan, block_size).unwrap();

    let mut l = vec![0.0f32; total_frames];
    let mut r = vec![0.0f32; total_frames];
    let mut us = Vec::with_capacity(blocks);
    let c0 = process_cpu_seconds();
    let t0 = Instant::now();
    for b in 0..blocks {
        let s = b * block_size;
        let bt = Instant::now();
        rizz.render_into(&mut l[s..s + block_size], &mut r[s..s + block_size]);
        us.push(bt.elapsed().as_secs_f64() * 1e6);
    }
    let wall_s = t0.elapsed().as_secs_f64();
    let cpu_s = process_cpu_seconds() - c0;
    verify_finite_non_silent(&l, &r, "rizz-engine");
    let hash = fnv1a64_stereo(&l, &r);
    let overruns = us.iter().filter(|&&v| v > period_us).count();
    us.sort_by(|a, b| a.total_cmp(b));
    let n = us.len();
    let metrics = PassMetrics {
        wall_s,
        cpu_s,
        mean_us: us.iter().sum::<f64>() / n as f64,
        p50_us: us[n / 2],
        p95_us: us[(n * 95) / 100],
        p99_us: us[(n * 99) / 100],
        max_us: us[n - 1],
        overruns,
        hash,
    };
    (metrics, l, r)
}

fn run_manifold_pass(
    doc: &Document,
    pool: &MemPool,
    overrides: &SpikeOverrides,
    block_size: usize,
    total_frames: usize,
) -> (PassMetrics, Vec<f32>, Vec<f32>) {
    let blocks = total_frames / block_size;
    let period_us = (block_size as f64 / RATE as f64) * 1e6;
    let mut manifold = ManifoldDawBackend::compile(
        doc,
        pool,
        RATE,
        block_size,
        1,
        CompileLimits::default(),
        overrides,
        vec![],
    )
    .unwrap();

    let mut l = vec![0.0f32; total_frames];
    let mut r = vec![0.0f32; total_frames];
    let mut us = Vec::with_capacity(blocks);
    let c0 = process_cpu_seconds();
    let t0 = Instant::now();
    for b in 0..blocks {
        let s = b * block_size;
        let bt = Instant::now();
        manifold.process_block(&mut l[s..s + block_size], &mut r[s..s + block_size]);
        us.push(bt.elapsed().as_secs_f64() * 1e6);
    }
    let wall_s = t0.elapsed().as_secs_f64();
    let cpu_s = process_cpu_seconds() - c0;
    verify_finite_non_silent(&l, &r, "manifold-core");
    let hash = fnv1a64_stereo(&l, &r);
    let overruns = us.iter().filter(|&&v| v > period_us).count();
    us.sort_by(|a, b| a.total_cmp(b));
    let n = us.len();
    let metrics = PassMetrics {
        wall_s,
        cpu_s,
        mean_us: us.iter().sum::<f64>() / n as f64,
        p50_us: us[n / 2],
        p95_us: us[(n * 95) / 100],
        p99_us: us[(n * 99) / 100],
        max_us: us[n - 1],
        overruns,
        hash,
    };
    (metrics, l, r)
}

fn run_attribution_matrix() {
    println!("=== 4-WAY NUMERICAL PARITY ATTRIBUTION MATRIX ===");
    println!(
        "{:<14} {:<8} {:<16} {:<18} {:<18} {:<11} {:<11} first_diff",
        "case", "limiter", "variant", "hash_rizz", "hash_manifold", "peak_err", "rms_err"
    );
    let cases = [
        (1, 256, 2),
        (2, 256, 2),
        (4, 256, 2),
        (16, 256, 2),
        (32, 256, 2),
    ];
    let variants = [
        ("orig(dsp+tree)", false, false),
        ("engine-pan", true, false),
        ("ordered-sum", false, true),
        ("both(fixed)", true, true),
    ];
    for (tracks, block, secs) in cases {
        let total_frames = secs * RATE as usize;
        for with_limiter in [false, true] {
            let (doc, pool, lat_map) = build_session(tracks, secs, with_limiter);
            let (_, rl, rr) = run_rizz_pass(&doc, &pool, &lat_map, block, total_frames);
            for (vlabel, use_engine_pan, ordered_sum) in variants {
                let overrides = SpikeOverrides {
                    latency_devices: lat_map.clone(),
                    custom_nodes: HashMap::new(),
                    use_engine_pan,
                    ordered_sum,
                };
                let (_, ml, mr) = run_manifold_pass(&doc, &pool, &overrides, block, total_frames);
                let res = compare_pcm(&rl, &rr, &ml, &mr);
                let first_str = match res.first {
                    None => "EXACT_BIT_MATCH".to_string(),
                    Some((f, ch, ab, bb)) => format!("f={f} ch={ch} a=0x{ab:08x} b=0x{bb:08x}"),
                };
                println!(
                    "{:<14} {:<8} {:<16} {:016x}   {:016x}   {:<11.3e} {:<11.3e} {}",
                    format!("{tracks}t/{block}/{secs}s"),
                    if with_limiter { "on" } else { "off" },
                    vlabel,
                    res.hash_a,
                    res.hash_b,
                    res.peak,
                    res.rms,
                    first_str
                );
            }
        }
    }
}

fn run_paired_bench(track_count: usize, block_size: usize, seconds: usize) {
    let total_frames = seconds * RATE as usize;
    let blocks = total_frames / block_size;
    let period_us = (block_size as f64 / RATE as f64) * 1e6;
    println!(
        "\n=== Paired AB/BA/AB/BA Bench: {track_count} tracks x 3 FX + PDC(64) + Master Limiter | {seconds}s @ 48kHz | block={block_size} ({blocks} callbacks, period={period_us:.1}us) ==="
    );
    let (doc, pool, lat_map) = build_session(track_count, seconds, true);
    let overrides = SpikeOverrides {
        latency_devices: lat_map.clone(),
        ..Default::default()
    };

    let mut rizz_hashes = Vec::new();
    let mut man_hashes = Vec::new();

    for (pair_idx, order) in ["AB", "BA", "AB", "BA"].iter().enumerate() {
        let (a_m, a_l, a_r, b_m, b_l, b_r) = if *order == "AB" {
            let (am, al, ar) = run_rizz_pass(&doc, &pool, &lat_map, block_size, total_frames);
            let (bm, bl, br) = run_manifold_pass(&doc, &pool, &overrides, block_size, total_frames);
            (am, al, ar, bm, bl, br)
        } else {
            let (bm, bl, br) = run_manifold_pass(&doc, &pool, &overrides, block_size, total_frames);
            let (am, al, ar) = run_rizz_pass(&doc, &pool, &lat_map, block_size, total_frames);
            (am, al, ar, bm, bl, br)
        };
        rizz_hashes.push(a_m.hash);
        man_hashes.push(b_m.hash);
        let res = compare_pcm(&a_l, &a_r, &b_l, &b_r);
        let first_str = match res.first {
            None => "EXACT_BIT_MATCH".to_string(),
            Some((f, ch, ab, bb)) => format!("f={f} ch={ch} a=0x{ab:08x} b=0x{bb:08x}"),
        };
        println!(
            "pair {} [{}] B/A wall={:.3}x cpu={:.3}x | A: wall={:.3}s cpu={:.3}s mean={:.1}us p99={:.1}us max={:.1}us overruns={} | B: wall={:.3}s cpu={:.3}s mean={:.1}us p99={:.1}us max={:.1}us overruns={} | peak={:.2e} {}",
            pair_idx + 1,
            order,
            b_m.wall_s / a_m.wall_s,
            b_m.cpu_s / a_m.cpu_s.max(1e-9),
            a_m.wall_s,
            a_m.cpu_s,
            a_m.mean_us,
            a_m.p99_us,
            a_m.max_us,
            a_m.overruns,
            b_m.wall_s,
            b_m.cpu_s,
            b_m.mean_us,
            b_m.p99_us,
            b_m.max_us,
            b_m.overruns,
            res.peak,
            first_str,
        );
        let _ = (a_m.p50_us, a_m.p95_us, b_m.p50_us, b_m.p95_us);
    }
    assert!(
        rizz_hashes.windows(2).all(|w| w[0] == w[1]),
        "rizz-engine non-deterministic hash across repeats"
    );
    assert!(
        man_hashes.windows(2).all(|w| w[0] == w[1]),
        "manifold-core non-deterministic hash across repeats"
    );
    println!(
        "repeat hashes verified deterministic: rizz={:016x} manifold={:016x} peak_rss_kib={:?}",
        rizz_hashes[0],
        man_hashes[0],
        peak_rss_kib()
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let attr_only = args.iter().any(|a| a == "--attribution-only");
    run_attribution_matrix();
    if !attr_only {
        run_paired_bench(16, 256, 30);
        run_paired_bench(16, 128, 30);
        run_paired_bench(32, 256, 20);
    }
}
