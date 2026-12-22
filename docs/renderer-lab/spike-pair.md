# Paired spike diagnostic — RE runbook

Run on an idle RE host (Bash, Python 3, Git, Rust 1.100.1 and the locked
dependencies already cached). Start at the renderer-contracts repository root
with `68c49b0f0b27e2c546e30c23b6d909b02917623b` available locally. The script
creates a **new detached worktree** at that commit and adds only the auto-discovered
`experimental/manifold-spike/src/bin/spike_pair.rs`. It checks the SHA-256 of
`git show 68c49b0f:experimental/manifold-spike/src/bin/bench.rs` and reuses its
imports, synthetic media, latency factory and `build_session` verbatim. The spike
pins Manifold `c5202220b01241d0e750a3a5aa22f7bed602c9cd`.

```bash
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
run=$(mktemp -d)
echo "Keep receipts in $run"
wt="$run/spike"
python3 -B -m unittest discover -s tools/renderer_lab -p test_spike_pair.py -v
python3 -B tools/renderer_lab/spike_pair.py "$wt"
(
  cd "$wt/experimental/manifold-spike"
  git rev-parse HEAD
  git status --short
  rustc +1.100.1 -Vv
  rustfmt +1.100.1 --edition 2024 --check src/bin/spike_pair.rs
  CARGO_TARGET_DIR="$run/target" cargo +1.100.1 run --release --frozen --bin spike_pair > "$run/pairs.jsonl"
) > "$run/metadata.txt" 2> "$run/build.log"
python3 -B tools/renderer_lab/pair_report.py "$run/pairs.jsonl" > "$run/paired-summary.json"
```

Retain the logs, overlay, receipts and pin for review. The same admitted Cargo
target as the original spike benchmark may be reused with identical flags.
Include host CPU, OS, power mode, flags and overlay revision with the receipts.

## Read each pair

Run `python3 -B tools/renderer_lab/pair_report.py` without arguments for just
the f32 summation witness and pan rounding model. With a JSONL input the tool
additionally requires exactly four pairs per workload and stable PCM hashes.
It reports AB and BA wall ratios separately; never pool p99s as raw samples.

* A times `Engine::process_block` directly (`OfflineRenderer` owns the started
  engine); B times `ManifoldDawBackend::process_block`. Both compile fresh
  from one fixture per pair, using existing processors and 64-frame test device.
  Each case runs full passes AB, BA, AB, BA. Compare B/A wall ratios **within**
  rows, report both orders and check each side's hash across repeats.
* 48 kHz; tracks/block/seconds: 1, 2 and 4 each at 256/2, then the original
  16/256/30, 16/128/30, 32/256/20. Each crosses centered vs original spread
  pans with master limiter removed vs retained (master gain unchanged).
  Start with one track, limiter off: a spread-only difference precedes any
  multi-track sum. Centered differences appearing with more tracks warrant
  checking fan-in, PDC and the additional FX. Compare limiter-on rows for
  amplification or masking. These contrasts suggest causes; they don't prove them.
* Wall includes the callback loop and timing overhead, excluding setup, hashing
  and analysis. Includes first callback; nearest-rank p95/p99, maximum and count
  above the block period in ns. Unpaced in-process timings measure callback
  cost, not hardware xruns or a real-time safety certification.
* Nonfinite PCM, wholly silent output or engine fault aborts. FNV-1a-64 covers
  interleaved L,R little-endian f32 bytes. `first` compares bits directly
  (zero-based frame, channel, unsigned sample bits, null if equal); signed zeros
  can differ. Peak absolute error and RMS across both channels use f64 residuals.
