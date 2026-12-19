//! Offline Forge PW cost probe (Linux x86-64). `forge_lab_osc [--full] [--blocks N]`.
//! Smoke distributes block sizes; full crosses rates, voices and blocks. Width
//! and stack are paired fixtures, not independent axes. Short traces are triage:
//! nearest-rank p99 equals worst below 100 measured blocks.
//!
//! Static stock uses render(); motion is a lab-only PW control via render_with().
//! The latter refreshes all targets, hence a separate static hook parity row.
//! Only the two original Osc instances per voice run faster; the real ForgeNode
//! still gates, modulates, filters, envelopes and sums at host rate. No live PDC:
//! fixed pitches/levels/table positions and known future PW permit exact offline
//! FIR centering. Not valid for arbitrary gates, glides, seeks or state transfers.
//! Differences vs stock include mip and unison history changes, not just aliasing.
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::osc::{Oscillator, Warp};
use rizz_engine::{
    alloc_guard,
    forge_node::{CompiledNote, ForgeNode, Hooks, Stereo, VoiceFrame},
    forge_patch::RecipeBanks,
};
use std::{
    f64::consts::{PI, TAU},
    time::Instant,
};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;

// As in forge_polyphony.rs. Neither clock is called by a hook.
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

const LOOKAHEAD: usize = 16; // host frames, 65/129 taps at 2x/4x
const WARMUP: usize = 512;
const RING: usize = 256; // minimum, also used for both cost candidates

// Center and one wing of a Blackman-windowed sinc at host Nyquist. Fold
// symmetric pairs in the timed path, computing only retained stereo frames.
fn fir(factor: usize) -> Vec<f32> {
    let radius = LOOKAHEAD * factor;
    let mut h = vec![1.];
    for i in 1..=radius {
        let x = PI * i as f64 / factor as f64;
        let w = PI * i as f64 / radius as f64;
        h.push(x.sin() / x * (0.42 + 0.5 * w.cos() + 0.08 * (2. * w).cos()));
    }
    let dc = 2. * h.iter().sum::<f64>() - h[0];
    h.into_iter().map(|v| (v / dc) as f32).collect()
}

#[derive(Clone)]
struct Lane {
    next: usize,
    ring: Vec<Stereo>,
}

impl Lane {
    fn empty(factor: usize) -> Self {
        let capacity = (2 * LOOKAHEAD * factor + 1).next_power_of_two().max(RING);
        Self {
            next: 0,
            ring: vec![[0.; 2]; capacity],
        }
    }

    fn centered(&self, center: usize, h: &[f32]) -> Stereo {
        let mask = self.ring.len() - 1;
        let mut y = self.ring[center & mask].map(|v| v * h[0]);
        for (i, &weight) in h.iter().enumerate().skip(1) {
            let a = self.ring[center.wrapping_sub(i) & mask];
            let b = self.ring[(center + i) & mask];
            y[0] += (a[0] + b[0]) * weight;
            y[1] += (a[1] + b[1]) * weight;
        }
        y
    }
}

// A host-grid impulse straddling the ring wrap must peak at its original
// frame, not 16 frames later. A constant input must keep unity gain.
fn check_fir(factor: usize) {
    let h = fir(factor);
    let mut lane = Lane::empty(factor);
    lane.ring.fill([0., 1.]);
    lane.ring[0][0] = 1.;
    for n in 0..=2 * LOOKAHEAD {
        let center = lane.ring.len() + (n * factor) - LOOKAHEAD * factor;
        let [impulse, dc] = lane.centered(center, &h);
        assert!((dc - 1.).abs() < 1e-5);
        if n == LOOKAHEAD {
            assert!((impulse * factor as f32 - 1.).abs() < 0.001);
        } else {
            assert!(impulse.abs() < 1e-6);
        }
    }
}

struct Pulse {
    factor: usize,
    at: usize,
    amounts: Vec<f32>,
    h: Vec<f32>,
    lanes: Vec<Lane>,
}

impl Hooks for Pulse {
    fn oscillators(&mut self, frame: VoiceFrame<'_>) -> Stereo {
        let lane = &mut self.lanes[usize::from(frame.id.slot)];
        let center = self.at * self.factor;
        let step = frame.cycles / self.factor as f64;
        let mut params = frame.patch.oscillators;
        params[0].pos = frame.values[2];
        params[1].pos = frame.values[3];
        // Render through the right edge, including real future samples at the
        // last output. Zero-initialized ring supplies silence before note-on.
        while lane.next < center + self.h.len() {
            let mut mix = [0.; 2];
            for (i, p) in params.iter_mut().enumerate() {
                p.amount = self.amounts[lane.next];
                let raw = frame.osc[i].next(&frame.patch.tables[i], step, *p);
                for (sum, x) in mix.iter_mut().zip(raw) {
                    *sum += frame.values[i + 4] * x;
                }
            }
            let index = lane.next;
            lane.next += 1;
            if self.factor == 1 {
                return mix;
            }
            let mask = lane.ring.len() - 1;
            lane.ring[index & mask] = mix;
        }
        lane.centered(center, &self.h)
    }

    fn inserts(&mut self, at: i64, mix: Stereo) -> Stereo {
        self.at = at as usize + 1;
        mix
    }
}

#[derive(Clone, Copy)]
struct Case {
    hz: u32,
    voices: u8,
    block: usize,
    blocks: usize,
    peak_amount: f32,
    motion_hz: u32,
    unison: [u8; 2],
}

impl Case {
    // Experimental load policy only, not a quality threshold. Choose once
    // from the declared PW maximum (including motion), never inside render.
    fn adaptive(self) -> usize {
        if self.peak_amount <= 0.5 {
            1
        } else if self.peak_amount > 0.9 && self.hz <= 48000 {
            4
        } else {
            2
        }
    }

    fn hooks(self, frames: usize, factor: usize) -> Pulse {
        let h = if factor == 1 { vec![1.] } else { fir(factor) };
        // Analytic fixture generation is setup work, like compiled positions.
        let amounts = (0..(frames + LOOKAHEAD) * factor)
            .map(|i| {
                if self.motion_hz == 0 {
                    self.peak_amount
                } else {
                    let t = i as f64 / (factor as f64 * f64::from(self.hz));
                    self.peak_amount
                        * (0.5 - 0.5 * (TAU * f64::from(self.motion_hz) * t).cos()) as f32
                }
            })
            .collect();
        Pulse {
            factor,
            at: 0,
            amounts,
            h,
            lanes: vec![Lane::empty(factor); 32],
        }
    }

    fn prepare(self, banks: &mut RecipeBanks, frames: usize) -> ForgeNode {
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, self.hz).unwrap();
        let recipe =
            r#"{"version":1,"set":{"osc1.table":"Needle Flag","osc2.table":"Underpass Choir"}}"#;
        let mut patch = banks.bind(recipe).unwrap();
        patch.levels = [0.55, 0.35];
        patch.filters[0].cutoff_hz = 14000.;
        patch.filters[0].resonance = 0.25;
        for (i, p) in patch.oscillators.iter_mut().enumerate() {
            p.pos = [5. / 8., 3. / 8.][i];
            p.warp = Warp::PulseWidth;
            p.amount = self.peak_amount;
            p.unison = self.unison[i];
            p.random = 0.7;
            p.detune_cents = 19.;
            p.spread = 0.85;
        }
        let notes: Vec<_> = (0..self.voices)
            .map(|lane| CompiledNote {
                lane,
                key: 36 + (lane * 7 + 33) % 64,
                velocity: 100 - lane,
                start: 0,
                off: (frames + LOOKAHEAD + 1) as i64,
                note_tick: 0,
            })
            .collect();
        ForgeNode::prepare(map, patch, &notes).unwrap()
    }
}

fn stats(trace: &mut [u64]) -> String {
    trace.sort_unstable();
    let p = |rank: usize| trace[(trace.len() * rank).div_ceil(100) - 1];
    format!("{},{},{},{}", p(50), p(95), p(99), p(100))
}

fn run(
    banks: &mut RecipeBanks,
    case: Case,
    mode: &str,
    factor: usize,
    stock: Option<&[f32]>,
) -> Vec<f32> {
    let Case {
        hz,
        voices,
        block,
        blocks,
        peak_amount,
        motion_hz,
        unison: [u1, u2],
    } = case;
    let frames = WARMUP + blocks * block;
    let mut node = case.prepare(banks, frames);
    let mut hooks = case.hooks(frames, factor);
    let plain = factor == 1 && motion_hz == 0 && mode != "hook1";
    let positions: Vec<_> = (0..frames as i64).collect();
    let mut pcm = vec![0.; frames * 2];
    let (left, right) = pcm.split_at_mut(frames);
    let mut wall = Vec::with_capacity(blocks);
    let mut cpu = Vec::with_capacity(blocks);
    let mut late = 0;
    let mut late_cpu = 0;
    let mut prime_ns = 0;
    for i in 0..=blocks {
        let end = WARMUP + i * block;
        let start = if i == 0 { 0 } else { end - block };
        let pos = &positions[start..end];
        let l = &mut left[start..end];
        let r = &mut right[start..end];
        let before = cpu_ns();
        let clock = Instant::now();
        alloc_guard::assert_no_alloc(|| {
            if plain {
                node.render(pos, l, r);
            } else {
                node.render_with(pos, l, r, &mut hooks);
            }
        });
        let ns = clock.elapsed().as_nanos() as u64;
        let thread_ns = cpu_ns() - before;
        if i == 0 {
            prime_ns = ns;
        } else {
            wall.push(ns);
            cpu.push(thread_ns);
            late += usize::from(ns * u64::from(hz) >= block as u64 * 1_000_000_000);
            late_cpu += usize::from(thread_ns * u64::from(hz) >= block as u64 * 1_000_000_000);
        }
    }
    assert_eq!(node.invalid_samples(), 0);
    if !plain {
        let rendered = (frames - 1) * factor + hooks.h.len();
        assert_eq!(
            hooks
                .lanes
                .iter()
                .filter(|lane| lane.next == rendered)
                .count(),
            usize::from(voices)
        );
    }
    assert!(pcm.iter().all(|x| x.is_finite()));
    assert!(
        pcm.chunks_exact(frames)
            .all(|ch| ch[WARMUP..].iter().any(|&x| x != 0.))
    );
    let mut hash = blake3::Hasher::new();
    let mut power = 0.;
    let mut peak = 0f32;
    let mut delta = 0.;
    for (i, &v) in pcm.iter().enumerate() {
        hash.update(&v.to_le_bytes());
        if i % frames >= WARMUP {
            power += f64::from(v).powi(2);
            peak = peak.max(v.abs());
            if let Some(reference) = stock {
                delta += (f64::from(v) - f64::from(reference[i])).powi(2);
            }
        }
    }
    let n = (2 * block * blocks) as f64;
    let rms = (power / n).sqrt();
    let diff = (delta / n).sqrt();
    let path = if plain { "render" } else { "hooks" };
    let delay = hooks.h.len() - 1;
    println!(
        "{hz},{voices},{block},{blocks},{peak_amount},{motion_hz},{u1},{u2},{mode},{path},{factor},{},{},{prime_ns},{},{},{late},{late_cpu},{peak},{rms:.9},{diff:.9},{}",
        delay / factor,
        2 * delay + 1,
        stats(&mut wall),
        stats(&mut cpu),
        hash.finalize()
    );
    pcm
}

// 24000 frames for ADSR settling followed by two 12000-frame windows at 48 kHz.
// 440 Hz and 8 Hz are both coherent. Compare a single undetuned voice to avoid
// interpreting unison beating or a decay envelope as residual oscillator energy.
fn quality(out: &std::path::Path) {
    let mut banks = RecipeBanks::default();
    for (label, peak_amount, motion_hz) in [
        ("neutral", 0., 0),
        ("moderate", 0.5, 0),
        ("narrow", 0.875, 0),
        ("extreme", 1., 0),
        ("moving", 1., 8),
    ] {
        let case = Case {
            hz: 48000,
            voices: 1,
            block: 128,
            blocks: (48000 - WARMUP) / 128,
            peak_amount,
            motion_hz,
            unison: [1, 1],
        };
        for factor in [1, 2, 4, 16, 32] {
            if factor != 1 {
                check_fir(factor);
            }
            let pcm = run(&mut banks, case, "quality", factor, None);
            assert_eq!(pcm.len(), 96000);
            let bytes: Vec<u8> = pcm.iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(out.join(format!("{label}-{factor}.f32")), bytes).unwrap();
        }
    }
}

fn main() {
    let mut full = false;
    let mut blocks = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--quality" => {
                assert!(alloc_guard::is_installed());
                return quality(std::path::Path::new(&args.next().unwrap()));
            }
            "--full" => full = true,
            "--blocks" => blocks = Some(args.next().unwrap().parse::<usize>().unwrap()),
            _ => panic!("usage: forge_lab_osc [--full] [--blocks 1..1024]"),
        }
    }
    assert!(blocks.is_none_or(|n| (1..=1024).contains(&n)));
    assert!(alloc_guard::is_installed());
    check_fir(2);
    check_fir(4);
    let mut banks = RecipeBanks::default();
    let fixtures = [
        (0.5, 0, [1, 1]),
        (0.875, 0, [4, 2]),
        (1., 0, [8, 2]),
        (1., 29, [4, 2]),
    ];
    let sizes = [32, 64, 127, 256, 511, 1024, 2048];
    println!(
        "hz,voices,block,blocks,peak_amount,motion_hz,u1,u2,mode,path,factor,lookahead_frames,taps,prime512_wall_ns,wall_p50_ns,wall_p95_ns,wall_p99_ns,wall_worst_ns,cpu_p50_ns,cpu_p95_ns,cpu_p99_ns,cpu_worst_ns,late,late_cpu,peak,rms,diff_stock_rms,pcm_blake3"
    );
    for (r, hz) in [44100, 48000, 88200, 96000].into_iter().enumerate() {
        for (v, voices) in [1, 4, 8, 16, 32].into_iter().enumerate() {
            let (peak_amount, motion_hz, unison) = fixtures[(r + v) % fixtures.len()];
            for (b, block) in sizes.into_iter().enumerate() {
                if !full && b != (r * 5 + v) % sizes.len() {
                    continue;
                }
                let case = Case {
                    hz,
                    voices,
                    block,
                    blocks: blocks.unwrap_or_else(|| (4096usize.div_ceil(block)).max(4)),
                    peak_amount,
                    motion_hz,
                    unison,
                };
                let stock = run(&mut banks, case, "stock", 1, None);
                let mut compare = |mode, factor| run(&mut banks, case, mode, factor, Some(&stock));
                if motion_hz == 0 {
                    assert!(compare("hook1", 1) == stock, "stock hook parity");
                }
                let x2 = compare("fixed", 2);
                let x4 = compare("fixed", 4);
                let factor = case.adaptive();
                let expected = match factor {
                    1 => &stock,
                    2 => &x2,
                    _ => &x4,
                };
                assert!(&compare("adaptive", factor) == expected, "adaptive parity");
            }
        }
    }
}
