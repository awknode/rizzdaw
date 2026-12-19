//! LX-GRID-13: direct side of the Plugin 44b09733 clock contract. The
//! archived Lab consumer supplies the patch binder, transport and live DSP.
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_engine::{
    alloc_guard,
    forge_live::factory_patch,
    forge_node::{ForgeNode, LiveEvent, LiveGate},
    forge_patch::RecipeBanks,
};
use serde_json::{Value, json};
use std::time::Instant;

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;

const HZ: u32 = 48_000;
const BLOCK: usize = 64;
const WARMUP: usize = 4;
const REPEATS: usize = 32;

// Same thread clock as Lab's oscillator timing probe, outside the guard.
#[cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
))]
fn cpu_ns() -> u64 {
    unsafe extern "C" {
        fn clock_gettime(id: i32, time: *mut [i64; 2]) -> i32;
    }
    let mut time = [0; 2];
    // SAFETY: Linux LP64 timespec is two contiguous signed longs. The
    // storage remains writable for the synchronous CLOCK_THREAD_CPUTIME_ID call.
    assert_eq!(unsafe { clock_gettime(3, &mut time) }, 0);
    (time[0] * 1_000_000_000 + time[1]) as u64
}

#[cfg(not(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
)))]
fn cpu_ns() -> u64 {
    panic!("CPU trace requires Linux x86-64 LP64")
}

type Step = (i64, Option<f64>, bool); // project sample, optional PPQ, playing

fn probe(banks: &mut RecipeBanks, raw: &str, steps: &[Step]) -> (Vec<u32>, Value) {
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, HZ).unwrap();
    let note = [LiveEvent {
        sample: 17,
        gate: LiveGate::NoteOn {
            lane: 0,
            key: 60,
            velocity: 0.8,
        },
    }];
    let frames = BLOCK * steps.len();
    let mut pcm = vec![0.; 2 * frames];
    let mut reference = Vec::new();
    let mut timings = Vec::with_capacity(REPEATS * steps.len());
    for repeat in 0..WARMUP + REPEATS {
        // Fresh state for each replay, one uninterrupted held voice within it.
        let mut node = ForgeNode::prepare(map, banks.bind(raw).unwrap(), &[]).unwrap();
        let mut render_frame = 0;
        let (left, right) = pcm.split_at_mut(frames);
        for (i, &(sample, music, playing)) in steps.iter().enumerate() {
            let range = i * BLOCK..(i + 1) * BLOCK;
            let l = &mut left[range.clone()];
            let r = &mut right[range];
            let events: &[LiveEvent] = if i == 0 { &note } else { &[] };
            let before = cpu_ns();
            let clock = Instant::now();
            let ((), calls) = alloc_guard::count_allocations(|| {
                let base = if playing { sample } else { render_frame };
                if let (true, Some(ppq)) = (playing, music) {
                    node.set_live_transport(120., base, ppq);
                } else {
                    node.set_live_tempo(120.);
                }
                let positions: [i64; BLOCK] = std::array::from_fn(|j| base + j as i64);
                node.render_live(&positions, events, l, r, &mut ());
                render_frame = base + BLOCK as i64;
            });
            let wall = clock.elapsed().as_nanos() as u64;
            let thread = cpu_ns() - before;
            assert_eq!(calls, 0, "clock callback allocated");
            if repeat >= WARMUP {
                timings.push((thread, wall));
            }
        }
        assert_eq!(node.invalid_samples(), 0);
        assert!(pcm.iter().all(|x| x.is_finite()));
        if repeat == 0 {
            reference.extend(pcm.iter().map(|x| x.to_bits()));
        } else {
            assert!(
                pcm.iter()
                    .map(|x| x.to_bits())
                    .eq(reference.iter().copied())
            );
        }
    }
    let first = (0..frames).find(|&i| pcm[i] != 0. || pcm[frames + i] != 0.);
    // Plugin stereo_fingerprint: left then right (not interleaved), LE F32.
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in reference.iter().flat_map(|bits| bits.to_le_bytes()) {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    let row = json!({"steps":steps, "first":first, "fnv64":format!("{hash:016x}"),
        "stereo_bits":reference,
        "allocations":0, "invalid":0, "thread_wall_ns":timings});
    (reference, row)
}

fn main() {
    assert!(alloc_guard::is_installed());
    let mut patch: Value = serde_json::from_str(&factory_patch()).unwrap();
    patch["set"]["lfo1.global"] = json!(false);
    patch["set"]["lfo1.origin"] = json!("note");
    patch["set"]["lfo1.shape"] = json!("square");
    patch["set"]["lfo1.sync"] = json!("1/4");
    let raw = serde_json::to_string(&patch).unwrap();
    let valid = |sample: i64| (sample, Some(sample as f64 * 120. / (60. * 48000.)), true);
    let gap = [
        valid(0),
        (64, None, true),
        (128, None, true),
        (192, None, true),
        valid(256),
    ];
    let all = gap.map(|(sample, _, _)| valid(sample));
    let restart = [
        valid(0),
        valid(64),
        (128, None, false),
        (192, None, false),
        (256, valid(128).1, true),
        (320, valid(192).1, true),
    ];
    let seek = [
        valid(0),
        valid(64),
        (1024, Some(2.), true),
        (1088, Some(2. + 64. * 120. / (60. * 48000.)), true),
    ];
    let mut banks = RecipeBanks::default();
    // Diagnostic only: generated frame bits can be build/backend dependent
    // even for the same canonical JSON. Keep the recipe identity separate.
    let tables = banks
        .bind(&raw)
        .unwrap()
        .tables
        .map(|bank| bank.fingerprint().to_string());
    let (missing, gap) = probe(&mut banks, &raw, &gap);
    let (continuous, all) = probe(&mut banks, &raw, &all);
    assert_eq!(missing, continuous, "playing PPQ gap changed stereo bits");
    let (_, restart) = probe(&mut banks, &raw, &restart);
    let (_, seek) = probe(&mut banks, &raw, &seek);
    println!(
        "{}",
        json!({"hz":HZ, "block":BLOCK, "warmup":WARMUP, "repeats":REPEATS,
            "recipe_blake3":blake3::hash(raw.as_bytes()).to_hex().as_str(), "table_blake3":tables,
            "cases":{"gap":gap, "all_valid":all, "restart":restart, "seek":seek}})
    );
}
