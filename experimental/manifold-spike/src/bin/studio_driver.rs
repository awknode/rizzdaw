//! Real Studio `.rizz.json` project offline parity & performance driver
//! (`Afterglow-Mix.rizz.json` and `Night Market.rizz.json`, 768,000 frames @
//! 48 kHz, block=512).
//!
//! Renders each real RizzDAW project through BOTH `rizz-engine::OfflineRenderer`
//! and `ManifoldDawBackend` (running natively on `manifold-core::ExecutionPlan`
//! with lifted v1/v2 mix channels, groups, sends, returns, ducking, and
//! automation lanes), compares bit-for-bit against the RE-pinned Linux SHA-256
//! fingerprints in `studio_linux_reference.json`, and emits optional `compare.py
//! studio` capture directories.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use manifold_core::graph::CompileLimits;
use rizz_engine::alloc_guard::{CountingAllocator, assert_no_alloc};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, compile,
};
use rizz_manifold_spike::compiler::{ManifoldDawBackend, SpikeOverrides};
use rizz_media::{MediaCache, decode_file};
use rizz_persist::{NoCodec, open_project};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator;

const RATE: u32 = 48_000;
const BLOCK: usize = 512;
const FRAMES: usize = 768_000;

fn load_media_cache(project_path: &Path, doc: &rizz_core::Document) -> Arc<MediaCache> {
    let base_dir = project_path.parent().unwrap_or_else(|| Path::new("."));
    let cache = Arc::new(MediaCache::new());
    for (mid, mref) in doc.media() {
        let candidate = mref
            .path_relative()
            .map(|rel| base_dir.join(rel))
            .filter(|p| p.exists())
            .or_else(|| {
                let abs = Path::new(mref.path_absolute());
                abs.exists().then(|| abs.to_path_buf())
            })
            .or_else(|| {
                let raw = mref.path_relative().unwrap_or(mref.path_absolute());
                Path::new(raw).file_name().map(|name| base_dir.join(name))
            })
            .unwrap_or_else(|| PathBuf::from(mref.path_absolute()));
        let decoded = decode_file(&candidate)
            .unwrap_or_else(|e| panic!("failed to decode {}: {e}", candidate.display()));
        cache.insert_native(*mid, Arc::new(decoded.buffer));
        let _ = cache.get_or_resample(*mid, RATE).unwrap_or_else(|e| {
            panic!("failed to resample {} to {RATE}: {e}", candidate.display())
        });
    }
    cache
}

fn sha256_interleaved_f32le(l: &[f32], r: &[f32]) -> String {
    // Minimal SHA-256 over interleaved little-endian stereo f32 bytes matching
    // `tools/renderer_lab/compare.py`.
    struct Sha256 {
        h: [u32; 8],
        buf: [u8; 64],
        buf_len: usize,
        total_bits: u64,
    }
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    impl Sha256 {
        fn new() -> Self {
            Self {
                h: [
                    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                    0x1f83d9ab, 0x5be0cd19,
                ],
                buf: [0; 64],
                buf_len: 0,
                total_bits: 0,
            }
        }
        fn compress(&mut self, block: &[u8; 64]) {
            let mut w = [0u32; 64];
            for i in 0..16 {
                w[i] = u32::from_be_bytes(block[i * 4..i * 4 + 4].try_into().unwrap());
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16]
                    .wrapping_add(s0)
                    .wrapping_add(w[i - 7])
                    .wrapping_add(s1);
            }
            let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.h;
            for i in 0..64 {
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let ch = (e & f) ^ ((!e) & g);
                let t1 = h
                    .wrapping_add(s1)
                    .wrapping_add(ch)
                    .wrapping_add(K[i])
                    .wrapping_add(w[i]);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                let t2 = s0.wrapping_add(maj);
                h = g;
                g = f;
                f = e;
                e = d.wrapping_add(t1);
                d = c;
                c = b;
                b = a;
                a = t1.wrapping_add(t2);
            }
            for (slot, delta) in self.h.iter_mut().zip([a, b, c, d, e, f, g, h]) {
                *slot = slot.wrapping_add(delta);
            }
        }
        fn update(&mut self, data: &[u8]) {
            self.total_bits += (data.len() as u64) * 8;
            let mut i = 0;
            while i < data.len() {
                let take = (64 - self.buf_len).min(data.len() - i);
                self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[i..i + take]);
                self.buf_len += take;
                i += take;
                if self.buf_len == 64 {
                    let blk = self.buf;
                    self.compress(&blk);
                    self.buf_len = 0;
                }
            }
        }
        fn finalize(mut self) -> String {
            let bits = self.total_bits;
            self.update(&[0x80]);
            if self.buf_len > 56 {
                let pad = 64 - self.buf_len;
                self.buf[self.buf_len..64].fill(0);
                let blk = self.buf;
                self.compress(&blk);
                self.buf_len = 0;
                let _ = pad;
            }
            self.buf[self.buf_len..56].fill(0);
            self.buf[56..64].copy_from_slice(&bits.to_be_bytes());
            let blk = self.buf;
            self.compress(&blk);
            let mut hex = String::with_capacity(64);
            for word in self.h {
                hex.push_str(&format!("{word:08x}"));
            }
            hex
        }
    }
    let mut sha = Sha256::new();
    for (&sl, &sr) in l.iter().zip(r) {
        sha.update(&sl.to_le_bytes());
        sha.update(&sr.to_le_bytes());
    }
    sha.finalize()
}

fn run_project(name: &str, path: &Path, expected_re_sha: &str, dump_dir: Option<&Path>) -> bool {
    let loaded = open_project(path, &NoCodec).unwrap_or_else(|e| panic!("open {name}: {e}"));
    let doc = &loaded.document;
    let cache = load_media_cache(path, doc);
    let provider = MediaCacheProvider::new(cache);
    let cfg = EngineConfig::new(RATE, BLOCK);

    let run_rizz = || -> (f64, f64, Vec<f32>, Vec<f32>) {
        let t_prep = Instant::now();
        let plan =
            Arc::new(compile(doc, &provider, &DspProcessorFactory, &NoPlugins, cfg).unwrap());
        let mut rizz = OfflineRenderer::new(plan, BLOCK).unwrap();
        let mut l = vec![0.0f32; FRAMES];
        let mut r = vec![0.0f32; FRAMES];
        let prep_ms = t_prep.elapsed().as_secs_f64() * 1000.0;

        let t_ren = Instant::now();
        assert_no_alloc(|| {
            rizz.render_into(&mut l, &mut r);
        });
        let ren_ms = t_ren.elapsed().as_secs_f64() * 1000.0;
        (prep_ms, ren_ms, l, r)
    };

    let run_manifold = || -> (f64, f64, Vec<f32>, Vec<f32>) {
        let t_prep = Instant::now();
        let mut backend = ManifoldDawBackend::compile(
            doc,
            &provider,
            RATE,
            BLOCK,
            1,
            CompileLimits::default(),
            &SpikeOverrides::default(),
            vec![],
        )
        .unwrap();
        let mut man_l = vec![0.0f32; FRAMES];
        let mut man_r = vec![0.0f32; FRAMES];
        let prep_ms = t_prep.elapsed().as_secs_f64() * 1000.0;

        let t_ren = Instant::now();
        assert_no_alloc(|| {
            let mut done = 0;
            while done < FRAMES {
                let n = (FRAMES - done).min(BLOCK);
                backend.process_block(&mut man_l[done..done + n], &mut man_r[done..done + n]);
                done += n;
            }
        });
        let ren_ms = t_ren.elapsed().as_secs_f64() * 1000.0;
        (prep_ms, ren_ms, man_l, man_r)
    };

    // Balanced AB/BA/AB/BA timing rounds with separate prepare vs render timings.
    let mut rizz_prep = Vec::with_capacity(4);
    let mut rizz_ren = Vec::with_capacity(4);
    let mut man_prep = Vec::with_capacity(4);
    let mut man_ren = Vec::with_capacity(4);
    let mut last_rizz = (Vec::new(), Vec::new());
    let mut last_man = (Vec::new(), Vec::new());
    let mut all_rizz_shas = Vec::with_capacity(4);
    let mut all_man_shas = Vec::with_capacity(4);

    for round in 0..4usize {
        if round % 2 == 0 {
            let (rp, rr, rl, rrr) = run_rizz();
            let (mp, mr, ml, mrr) = run_manifold();
            rizz_prep.push(rp);
            rizz_ren.push(rr);
            man_prep.push(mp);
            man_ren.push(mr);
            all_rizz_shas.push(sha256_interleaved_f32le(&rl, &rrr));
            all_man_shas.push(sha256_interleaved_f32le(&ml, &mrr));
            last_rizz = (rl, rrr);
            last_man = (ml, mrr);
        } else {
            let (mp, mr, ml, mrr) = run_manifold();
            let (rp, rr, rl, rrr) = run_rizz();
            rizz_prep.push(rp);
            rizz_ren.push(rr);
            man_prep.push(mp);
            man_ren.push(mr);
            all_rizz_shas.push(sha256_interleaved_f32le(&rl, &rrr));
            all_man_shas.push(sha256_interleaved_f32le(&ml, &mrr));
            last_rizz = (rl, rrr);
            last_man = (ml, mrr);
        }
    }

    let (rizz_l, rizz_r) = &last_rizz;
    let (man_l, man_r) = &last_man;
    let rizz_sha = &all_rizz_shas[0];
    let man_sha = &all_man_shas[0];
    let stable_rizz = all_rizz_shas.iter().all(|s| s == rizz_sha);
    let stable_man = all_man_shas.iter().all(|s| s == man_sha);

    let mut first_diff = None;
    let mut peak = 0.0f64;
    let mut sq = 0.0f64;
    for i in 0..FRAMES {
        if first_diff.is_none() {
            if rizz_l[i].to_bits() != man_l[i].to_bits() {
                first_diff = Some((i, "L", rizz_l[i], man_l[i]));
            } else if rizz_r[i].to_bits() != man_r[i].to_bits() {
                first_diff = Some((i, "R", rizz_r[i], man_r[i]));
            }
        }
        let dl = (f64::from(rizz_l[i]) - f64::from(man_l[i])).abs();
        let dr = (f64::from(rizz_r[i]) - f64::from(man_r[i])).abs();
        peak = peak.max(dl).max(dr);
        sq += dl * dl + dr * dr;
    }
    let rms = (sq / (2 * FRAMES) as f64).sqrt();

    if let Some(dir) = dump_dir {
        let write_pcm = |fname: &str, l: &[f32], r: &[f32]| {
            let mut bytes = Vec::with_capacity(FRAMES * 8);
            for (&sl, &sr) in l.iter().zip(r) {
                bytes.extend_from_slice(&sl.to_le_bytes());
                bytes.extend_from_slice(&sr.to_le_bytes());
            }
            std::fs::write(dir.join(fname), bytes).unwrap();
        };
        write_pcm(&format!("{name}.rizz.f32le"), rizz_l, rizz_r);
        write_pcm(&format!("{name}.manifold.f32le"), man_l, man_r);
    }

    let mean = |xs: &[f64]| xs.iter().sum::<f64>() / xs.len() as f64;
    let r_prep_avg = mean(&rizz_prep);
    let r_ren_avg = mean(&rizz_ren);
    let m_prep_avg = mean(&man_prep);
    let m_ren_avg = mean(&man_ren);
    let rizz_matches_re = stable_rizz && rizz_sha == expected_re_sha;
    let man_matches_re = stable_man && man_sha == expected_re_sha;
    let exact_pair = first_diff.is_none() && rizz_sha == man_sha;

    println!(
        "=== Studio Project: {name} ({FRAMES} frames @ {RATE} Hz, block={BLOCK}, AB/BA/AB/BA) ==="
    );
    println!("  RE pinned SHA : {expected_re_sha}");
    println!(
        "  rizz-engine   : {rizz_sha}  prep={r_prep_avg:.2}ms render={r_ren_avg:.2}ms (rounds={rizz_ren:.1?})"
    );
    println!(
        "  manifold L3.5 : {man_sha}  prep={m_prep_avg:.2}ms render={m_ren_avg:.2}ms (rounds={man_ren:.1?}, render_ratio={:.3}x)",
        m_ren_avg / r_ren_avg
    );
    println!(
        "  parity        : peak={peak:.3e} rms={rms:.3e} first_diff={first_diff:?} rizz_re_match={rizz_matches_re} man_re_match={man_matches_re}"
    );
    rizz_matches_re && man_matches_re && exact_pair
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let dump_dir = args.get(1).map(PathBuf::from);
    if let Some(dir) = &dump_dir {
        std::fs::create_dir_all(dir).unwrap();
    }
    let ok_a = run_project(
        "afterglow",
        &repo_root.join("examples/afterglow/Afterglow-Mix.rizz.json"),
        "57df6fe728ad972cbd8d3324063dd9740f442688503d0d4f3641dbb4b5b600a7",
        dump_dir.as_deref(),
    );
    let ok_n = run_project(
        "night-market",
        &repo_root.join("examples/night-market/Night Market.rizz.json"),
        "9d4dec63c6b37afcbd57744520d82319b9dfcbd8b9a4b769e7834d0486fe9c23",
        dump_dir.as_deref(),
    );
    if !(ok_a && ok_n) {
        eprintln!("FAIL: studio_driver parity or RE SHA-256 mismatch");
        std::process::exit(1);
    }
}
