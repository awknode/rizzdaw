//! Offline recipe/score replay. Each invocation starts with fresh banks and voices.
use hound::{SampleFormat, WavSpec, WavWriter};
use rizz_core::{ConstantTempoMap, TempoBpm, Ticks, TimeMap};
use rizz_engine::{
    alloc_guard,
    forge_node::{CompiledNote, ForgeNode},
    forge_patch::RecipeBanks,
};
use std::{env, fs, io::BufWriter, time::Instant};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;

fn main() {
    let a: Vec<_> = env::args().collect();
    assert!((6..=7).contains(&a.len()));
    let hz: u32 = a[3].parse().unwrap();
    let block: usize = a[4].parse().unwrap();
    assert!([44100, 48000, 88200, 96000].contains(&hz) && (1..=2048).contains(&block));
    let patch = fs::read_to_string(&a[1]).unwrap();
    let (end, score): (u32, Vec<(u32, u32, u8, u8, u8)>) =
        serde_json::from_slice(&fs::read(&a[2]).unwrap()).unwrap();
    assert!((1..=30000).contains(&end));
    let bpm = a.get(6).map_or(120., |s| s.parse().unwrap());
    assert!((60.0..=240.0).contains(&bpm));
    let map = ConstantTempoMap::new(TempoBpm::new(bpm).unwrap(), hz).unwrap();
    let frame = |t: u32| map.ticks_to_samples(Ticks(i64::from(t))).get();
    let notes: Vec<_> = score
        .into_iter()
        .map(|(t, u, key, velocity, lane)| {
            assert!(t < u && u <= end);
            CompiledNote {
                start: frame(t),
                off: frame(u),
                note_tick: i64::from(t),
                lane,
                key,
                velocity,
            }
        })
        .collect();
    let mut node =
        ForgeNode::prepare(map, RecipeBanks::default().bind(&patch).unwrap(), &notes).unwrap();
    let pos: Vec<_> = (0..frame(end)).collect();
    let mut l = vec![0.; pos.len()];
    let mut r = l.clone();
    let mut time = Vec::new();
    let mut late = 0;
    assert!(alloc_guard::is_installed());
    for ((p, x), y) in pos
        .chunks(block)
        .zip(l.chunks_mut(block))
        .zip(r.chunks_mut(block))
    {
        let start = Instant::now();
        alloc_guard::assert_no_alloc(|| node.render(p, x, y));
        let ns = start.elapsed().as_nanos() as u64;
        late += usize::from(ns * u64::from(hz) >= p.len() as u64 * 1_000_000_000);
        time.push(ns);
    }
    assert_eq!(node.invalid_samples(), 0);
    let file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&a[5])
        .unwrap();
    let mut wav = WavWriter::new(
        BufWriter::new(file),
        WavSpec {
            channels: 2,
            sample_rate: hz,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        },
    )
    .unwrap();
    for (&x, &y) in l.iter().zip(&r) {
        assert!(x.is_finite() && y.is_finite());
        wav.write_sample(x).unwrap();
        wav.write_sample(y).unwrap();
    }
    wav.finalize().unwrap();
    time.sort_unstable();
    let percentile = |pct: usize| time[(pct * time.len()).div_ceil(100) - 1];
    println!(
        "{}",
        serde_json::json!({"callbacks":time.len(),"allocations":0,"late":late,"p50":percentile(50),"p95":percentile(95),"p99":percentile(99),"max":percentile(100),"pending":node.has_pending_tail()})
    );
}
