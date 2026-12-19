//! Offline whole-ForgeNode regression for release, state transfer and slot reuse.
//! Compare digests only within a consumer before/after the isolated tail patch.
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::{presets, voice::Mode};
use rizz_engine::{forge_node::ForgeNode, forge_patch::RecipeBanks, forge_score::CompiledNote};
use std::{io::Write, time::Instant};

const FRAMES: usize = 16384;
const CHORD: [u8; 8] = [36, 43, 48, 51, 55, 58, 62, 67];

// Offline Linux benchmark only. Keep platform clocks outside ForgeNode.
#[cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
))]
fn cpu_ns() -> u64 {
    #[repr(C)]
    struct Timespec {
        seconds: i64,
        nanos: i64,
    }
    unsafe extern "C" {
        fn clock_gettime(id: i32, time: *mut Timespec) -> i32;
    }
    let mut time = Timespec {
        seconds: 0,
        nanos: 0,
    };
    // SAFETY: Linux x86-64 LP64 timespec is two signed 64-bit longs. The
    // pointer is writable for the duration of the synchronous libc call.
    assert_eq!(unsafe { clock_gettime(3, &mut time) }, 0); // CLOCK_THREAD_CPUTIME_ID
    (time.seconds * 1_000_000_000 + time.nanos) as u64
}

#[cfg(not(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
)))]
fn cpu_ns() -> u64 {
    panic!("CPU trace requires Linux x86-64 LP64")
}

#[derive(Default)]
struct Trace(Vec<(u32, u8, usize, usize, u128, u64)>);

impl Trace {
    fn measure(
        &mut self,
        hz: u32,
        count: u8,
        block: usize,
        at: usize,
        render: impl FnOnce(),
    ) -> u128 {
        let cpu = cpu_ns();
        let clock = Instant::now();
        render();
        let wall = clock.elapsed().as_nanos();
        let cpu = cpu_ns() - cpu;
        self.0.push((hz, count, block, at, wall, cpu));
        wall
    }
}

// Alternating syncopated chord stabs over sustained bass at 120 BPM. The
// rack decays to one voice, then silence, between phrases. Factory release.
fn phrase(banks: &mut RecipeBanks, hz: u32, block: usize, trace: &mut Trace) -> blake3::Hash {
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), hz).unwrap();
    let raw = presets::find("Bird Wire").unwrap().patch_json();
    let patch = banks.bind(&raw).unwrap();
    let mut notes = Vec::new();
    for (step, root) in [(0, 38), (8, 34), (16, 41), (24, 36)] {
        for (lane, interval) in [0, 12, 19, 22, 26, 29, 33, 38].into_iter().enumerate() {
            let offset = if lane == 0 { 0 } else { 1 };
            let start = step + offset;
            let end = step + if lane == 0 { 7 } else { 3 };
            notes.push(CompiledNote {
                lane: lane as u8,
                key: root + interval,
                start: start * i64::from(hz) / 8,
                off: end * i64::from(hz) / 8,
                note_tick: start * 240,
                velocity: 104 - lane as u8 * 5,
            });
        }
    }
    let mut node = ForgeNode::prepare(map, patch, &notes).unwrap();
    let positions: Vec<i64> = (0..i64::from(hz) * 5).collect();
    let mut left = vec![0.; positions.len()];
    let mut right = left.clone();
    for (i, ((p, l), r)) in positions
        .chunks(block)
        .zip(left.chunks_mut(block))
        .zip(right.chunks_mut(block))
        .enumerate()
    {
        if p.len() == block {
            // Voices=0 denotes the variable-density phrase in the trace.
            trace.measure(hz, 0, block, i * block, || node.render(p, l, r));
        } else {
            node.render(p, l, r);
        }
    }
    assert_eq!(node.invalid_samples(), 0);
    let mut hash = blake3::Hasher::new();
    for channel in [left, right] {
        assert!(channel.iter().any(|&v| v != 0.));
        for v in channel {
            assert!(v.is_finite());
            hash.update(&v.to_le_bytes());
        }
    }
    hash.finalize()
}

fn score(count: u8) -> Vec<CompiledNote> {
    let mut notes = Vec::new();
    for lane in 0..count {
        let key = CHORD[usize::from(lane % 8)] + (lane / 8) * 12;
        // Rearticulate while the previous chord is releasing (steals at capacity),
        // then reverse the voicing after the suffix has gone completely silent.
        for (start, off, note_tick, pitch) in [
            (0, 4101, 0, key),
            (4111, 5123, 211, key + 2),
            (10243, 13819, 509, 127 - key),
        ] {
            notes.push(CompiledNote {
                lane,
                key: pitch,
                start,
                off,
                note_tick,
                velocity: 96 - lane,
            });
        }
    }
    notes
}

fn run(
    banks: &mut RecipeBanks,
    hz: u32,
    count: u8,
    block: usize,
    transfer: bool,
    mut trace: Option<&mut Trace>,
) -> blake3::Hash {
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, hz).unwrap();
    let notes = score(count);
    let raw = presets::find("Bird Wire").unwrap().patch_json();
    let mut prepare = || {
        let mut patch = banks.bind(&raw).unwrap();
        patch.voices.mode = Mode::Poly;
        patch.voices.polyphony = 32;
        patch.envelopes[0].release_s = 0.008;
        ForgeNode::prepare(map, patch, &notes).unwrap()
    };
    let mut node = prepare();
    let mut next = prepare();
    let positions: Vec<i64> = (0..FRAMES as i64).collect();
    let mut left = vec![0.; FRAMES];
    let mut right = left.clone();
    let mut active = Vec::with_capacity(FRAMES.div_ceil(block));
    let mut idle = Vec::with_capacity(FRAMES.div_ceil(block));
    let mut late = 0;
    let mut swapped = false;
    for start in (0..FRAMES).step_by(block) {
        if transfer && !swapped && start >= 2048 {
            assert!(next.transfer_from(&mut node));
            std::mem::swap(&mut next, &mut node);
            swapped = true;
        }
        let stop = (start + block).min(FRAMES);
        let range = start..stop;
        let render = || {
            node.render(
                &positions[range.clone()],
                &mut left[range.clone()],
                &mut right[range],
            )
        };
        let ns = if let Some(log) = trace.as_deref_mut().filter(|_| stop - start == block) {
            log.measure(hz, count, block, start, render)
        } else {
            let t = Instant::now();
            render();
            t.elapsed().as_nanos()
        };
        if stop - start == block {
            late += usize::from(ns * u128::from(hz) >= block as u128 * 1_000_000_000);
            if stop <= 4096 || (start >= 10243 && stop <= 13819) {
                active.push(ns);
            } else if start >= 6144 && stop <= 10240 {
                idle.push(ns);
            }
        }
    }
    assert_eq!(swapped, transfer);
    assert_eq!(node.invalid_samples(), 0);
    assert!(!node.has_pending_tail());
    let mut hash = blake3::Hasher::new();
    for ch in [&left, &right] {
        assert!(ch[..4096].iter().any(|&v| v != 0.));
        assert!(ch[6144..10240].iter().all(|&v| v == 0.));
        assert!(ch[10243..13819].iter().any(|&v| v != 0.));
        assert!(ch[15872..].iter().all(|&v| v == 0.));
        for v in ch {
            assert!(v.is_finite());
            hash.update(&v.to_le_bytes());
        }
    }
    let pcm = hash.finalize();
    let median = |samples: &mut [u128]| {
        samples.sort_unstable();
        samples[samples.len() / 2] as f64 / block as f64
    };
    let playing = median(&mut active);
    let silent = median(&mut idle);
    println!("{hz},{count},{block},{transfer},{playing:.3},{silent:.3},{late},{pcm}");
    pcm
}

fn main() {
    println!("hz,voices,block,transfer,active_ns_per_frame,idle_ns_per_frame,late_full_blocks,pcm");
    let mut banks = RecipeBanks::default();
    let path = std::env::args_os().nth(1);
    let mut trace = path.as_ref().map(|_| Trace(Vec::with_capacity(32_000)));
    for hz in [44100, 48000, 88200, 96000] {
        for voices in [1, 4, 8, 16, 32] {
            let reference = run(&mut banks, hz, voices, 2048, false, None);
            for block in [32, 64, 127, 256, 511, 1024, 2048] {
                assert_eq!(
                    run(&mut banks, hz, voices, block, true, trace.as_mut()),
                    reference
                );
            }
        }
    }
    if let (Some(path), Some(mut trace)) = (path, trace) {
        let mut out = std::io::BufWriter::new(std::fs::File::create_new(path).unwrap());
        for hz in [48000, 96000] {
            let reference = phrase(&mut banks, hz, 127, &mut trace);
            assert_eq!(phrase(&mut banks, hz, 512, &mut trace), reference);
            writeln!(out, "#phrase,{hz},{reference}").unwrap();
        }
        for (hz, voices, block, start, wall, cpu) in trace.0 {
            writeln!(out, "{hz},{voices},{block},{start},{wall},{cpu}").unwrap();
        }
        out.flush().unwrap();
    }
}
