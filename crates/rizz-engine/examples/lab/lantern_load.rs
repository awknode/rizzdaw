//! LX-LOAD-71. Stage as examples/forge_lab.rs on 6196e56e; invoke with
//! `forge_lab <LanternScore> <511|127> [raw-wav-directory]`.
//! Offline serial Forge DSP only: no mix, engine graph, driver or pacing.
//! Each block belongs to its starting bar; never split or reset at bar lines.
use rizz_core::{ConstantTempoMap, TempoBpm, Ticks, TimeMap};
use rizz_engine::{
    alloc_guard,
    forge_node::{CompiledNote, ForgeNode},
    forge_patch::RecipeBanks,
};
use serde_json::{Value, json};
use std::{env, fs, path::Path, time::Instant};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;

const TRACKS: [&str; 7] = [
    "Keel", "Haze", "Arcwire", "Beacon", "Thump", "Brush", "Fleck",
];
const RATE: u32 = 48_000;
const BPM: u32 = 100;
const BARS: usize = 33; // 32 scored bars plus the supplied release bar
const BAR_TICKS: u32 = 4 * 960;
const MAX_BLOCK: usize = 511;
type Score = (u32, Vec<(u32, u32, u8, u8, u8)>);

struct Stem {
    node: ForgeNode,
    left: [f32; MAX_BLOCK],
    right: [f32; MAX_BLOCK],
    pcm: blake3::Hasher,
    peak: f32,
}

impl Stem {
    fn prepare(dir: &Path, name: &str, map: ConstantTempoMap) -> Self {
        let patch = fs::read_to_string(dir.join(format!("{name}.patch.json"))).unwrap();
        let score = fs::read(dir.join(format!("{name}.score.json"))).unwrap();
        let (end, events): Score = serde_json::from_slice(&score).unwrap();
        assert_eq!(end, BARS as u32 * BAR_TICKS, "{name}: unexpected length");
        let frame = |tick: u32| map.ticks_to_samples(Ticks(i64::from(tick))).get();
        let notes: Vec<_> = events
            .into_iter()
            .map(|(t, u, key, velocity, lane)| {
                assert!(t < u && u <= end, "{name}: invalid note interval");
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
        let patch = RecipeBanks::default().bind(&patch).unwrap();
        Self {
            node: ForgeNode::prepare(map, patch, &notes).unwrap(),
            left: [0.; MAX_BLOCK],
            right: [0.; MAX_BLOCK],
            pcm: blake3::Hasher::new(),
            peak: 0.,
        }
    }

    // After all seven timers have stopped, consume exactly the rendered prefix.
    fn observe(&mut self, frames: usize) {
        let mut bytes = [0; MAX_BLOCK * 8];
        let pcm = &mut bytes[..frames * 8];
        for (i, pair) in pcm.chunks_exact_mut(8).enumerate() {
            let (l, r) = (self.left[i], self.right[i]);
            assert!(l.is_finite() && r.is_finite());
            self.peak = self.peak.max(l.abs()).max(r.abs());
            pair[..4].copy_from_slice(&l.to_le_bytes());
            pair[4..].copy_from_slice(&r.to_le_bytes());
        }
        self.pcm.update(pcm);
    }
}

fn reference_hash(dir: &Path, name: &str, frames: usize) -> blake3::Hash {
    let mut wav = hound::WavReader::open(dir.join(format!("{name}.wav"))).unwrap();
    let spec = wav.spec();
    assert_eq!(
        (spec.channels, spec.sample_rate, spec.bits_per_sample),
        (2, RATE, 32)
    );
    assert_eq!(spec.sample_format, hound::SampleFormat::Float);
    assert_eq!(wav.len() as usize, 2 * frames);
    let mut pcm = blake3::Hasher::new();
    for sample in wav.samples::<f32>() {
        pcm.update(&sample.unwrap().to_le_bytes());
    }
    pcm.finalize()
}

struct Block {
    frames: usize,
    ns: [u64; TRACKS.len()],
}

fn summary(blocks: &[Block]) -> Value {
    let mut row = json!({"callbacks": blocks.len()});
    let mut times = Vec::with_capacity(blocks.len());
    for (i, name) in TRACKS.into_iter().chain(["sum"]).enumerate() {
        times.clear();
        let mut late = 0;
        for block in blocks {
            // Sum aligned calls before ranking, never sum track percentiles.
            let ns = if i == TRACKS.len() {
                block.ns.iter().sum()
            } else {
                block.ns[i]
            };
            times.push(ns);
            late += usize::from(
                u128::from(ns) * u128::from(RATE) >= block.frames as u128 * 1_000_000_000,
            );
        }
        times.sort_unstable();
        let rank = |p: usize| times[(p * times.len()).div_ceil(100) - 1];
        row[name] = json!([rank(50), rank(95), rank(99), rank(100), late]);
    }
    row
}

fn main() {
    let args: Vec<_> = env::args_os().collect();
    assert!(
        (3..=4).contains(&args.len()),
        "forge_lab <LanternScore> <511|127> [raw-wav-directory]"
    );
    let dir = Path::new(&args[1]);
    let block: usize = args[2].to_str().unwrap().parse().unwrap();
    assert!(matches!(block, 511 | 127));
    let map = ConstantTempoMap::new(TempoBpm::new(BPM.into()).unwrap(), RATE).unwrap();
    let bar_frames = map.ticks_to_samples(Ticks(BAR_TICKS.into())).get() as usize;
    assert_eq!(bar_frames, 115_200);
    let frames = BARS * bar_frames;
    let mut stems: Vec<_> = TRACKS
        .iter()
        .map(|name| Stem::prepare(dir, name, map))
        .collect();
    let mut blocks = Vec::with_capacity(frames.div_ceil(block));
    let mut positions = [0i64; MAX_BLOCK];
    assert!(alloc_guard::is_installed());
    for start in (0..frames).step_by(block) {
        let n = block.min(frames - start);
        let pos = &mut positions[..n];
        for (i, frame) in pos.iter_mut().enumerate() {
            *frame = (start + i) as i64;
        }
        let mut ns = [0; TRACKS.len()];
        for (stem, elapsed) in stems.iter_mut().zip(&mut ns) {
            let clock = Instant::now();
            alloc_guard::assert_no_alloc(|| {
                stem.node
                    .render(pos, &mut stem.left[..n], &mut stem.right[..n])
            });
            *elapsed = clock.elapsed().as_nanos() as u64;
        }
        blocks.push(Block { frames: n, ns });
        for stem in &mut stems {
            stem.observe(n);
        }
    }

    let mut hashes = json!({});
    for (name, stem) in TRACKS.into_iter().zip(&stems) {
        assert_eq!(stem.node.invalid_samples(), 0, "{name}: sanitized samples");
        assert!(stem.peak > 0., "{name}: silent stem");
        let hash = stem.pcm.finalize();
        if let Some(raw) = args.get(3) {
            assert_eq!(
                hash,
                reference_hash(Path::new(raw), name, frames),
                "{name}: raw PCM mismatch"
            );
        }
        hashes[name] = json!(hash.to_hex().to_string());
    }
    let first_block = |bar: usize| (bar * bar_frames).div_ceil(block);
    let bars: Vec<_> = (0..BARS)
        .map(|bar| {
            let mut row = summary(&blocks[first_block(bar)..first_block(bar + 1)]);
            row["bar"] = json!(bar + 1);
            row
        })
        .collect();
    println!(
        "{}",
        json!({
            "rate": RATE, "bpm": BPM, "frames": frames, "block": block,
            "tracks": TRACKS, "allocations": 0, "bar_by": "block_start",
            "columns": ["p50_ns", "p95_ns", "p99_ns", "max_ns", "late"],
            "pcm_f32le_lr_blake3": hashes, "raw_verified": args.len() == 4,
            "total": summary(&blocks), "bars": bars,
        })
    );
}
