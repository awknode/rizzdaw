# T-188 / Q2 — serial load and failure matrix

**Keep opt-in.** Same-binary scan versus `with_clip_index()` at
`f421e99d1cda60e664f8a977ef37a07cc0f5db2c` (red `f0f8495`, base
`44bc057b607774cc487d8707301458e4307a9b85`, independent review pending).
Release `rizz-perf` SHA-256 `ff9d569818855344efda005ad85e7a87c96b2050aa684881db58b6b3c078c8ea`.
AMD EPYC 7742, Linux 6.12.113+deb13-cloud-amd64 x86_64 glibc 2.41,
rustc 1.100.1, unknown power mode, **busy shared VM** with concurrent builds.
No quiet-host, device, worker or throughput qualification.

## Review follow-up — no promotion

**The original measurements below are unqualified.** They used five pairs
(three scan-first, two index-first) and 256 timed calls per run. The positive
deep median hid regressions: recomputing from the retained CSV, candidate
minus scan misses by pair were +10, +9, −2, −8, −1. That is **19 additional
misses** across losing pairs even though the net increase was eight. Pair 0
regressed 1064.35% in p99. Near-dense had nine additional misses despite a
lower total; wide64 had 31. These are retrospective arithmetic checks, not
new benchmarks. The old CSV cannot reconstruct raw service times.

For future quiet-host trials:

* Use the updated release probe: 32 warm-ups, **1,024 timed calls** per run
  (262,144 measured frames), at least six pairs, even count, strictly alternating
  AB/BA. A = scan, B = index. Keep the arms balanced. Dense and strip clips now
  span 12,000 ticks; the outlier starts at 12,001. Do not pool these changed
  fixtures with earlier results. The comparator accepts 256-call observations
  for diagnostics only and rejects inconsistent lengths within pairs.
* Report the worst pair (zero-based) and largest p99 regression, floored at zero,
  alongside the median. The summary includes signed per-pair B−A deltas and
  sums of positive deltas separately for deadline misses and engine xruns.
  Any additional miss or xrun blocks promotion. A pair below the predeclared
  p99 bound blocks promotion even with a good median. Never add overlapping
  counters or offset a loss with another pair's improvement.
* **Promotion is explicitly refused** without independent full-output oracles
  for nonlinear strips, edit/retirement continuity and the feedback tail after
  frame 36,000. Exact repeat/scan digest equality alone cannot detect a shared
  defect. A case without timing blockers is not a device or worker qualification.
* Choose a fresh **durable** archive directory outside disposable build targets.
  Retain raw JSON (including every timing array, fixture and PCM digests,
  executable hash and build SHA), its `.sha256` sidecar and report together.
  Publish the report's `raw_sha256` separately with trial evidence. Reanalysis
  checks the sidecar against exact bytes; this detects corruption, not forgery.

```sh
python3 -B benches/perf/matrix.py "$archive/raw.json" "$archive/report.json" --probe "$probe" --revision "$build_sha" --power "$power" --pairs 6
python3 -B benches/perf/matrix.py "$archive/raw.json" "$archive/recheck.json"
```

Review checks: `python3 -B benches/perf/test_matrix.py` red `485fb27` exit 1
(three errors), then exit 0 (nine passed). `git diff --check` and
`bash /tmp/opencode/rd-env env CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR=/dev/shm/c188 cargo fmt --manifest-path benches/perf/Cargo.toml -- --check`
exit 0. No quiet host; updated Rust duration/fixture constants were formatted
but not rebuilt or benchmarked. Original checks and command lines below refer
only to the historical probe.

## Historical measurement and results (unqualified)

[All 130 run records](../../benches/perf/T-188-linux.csv), in acquisition order,
include input BLAKE3 (serialized stable-ID document including source mono f32 LE
BLAKE3), output SHA-256 (interleaved stereo f32 LE), format, selection, elapsed
ns, mean %, p50/95/99/max ns, misses, engine xruns, plan pressure, retire queue
high-water and process RSS. Blank starvation and worker misses mean unsupported.
Transient raw per-block JSON and derived reports lived in `/dev/shm/c188`;
only the per-run CSV is retained after target cleanup.

Each child executes real `Engine::process_block` unpaced, 48 kHz / 256 frames,
zero workers, resident, seed 188, 32 warm-up then 256 measured calls (65,536
frames). Five pairs per case, alternating AB/BA. Python computes nearest-rank
quantiles from raw timings and 100 × total service time / audio duration. Wall
time includes intervening control work. Miss = external call >256/48000 s;
engine xruns use the internal clock. Never add these overlapping counts.
Paired improvement = 100 × (scan p99 − candidate p99) / scan p99. Pre-set Q2
worker trial bounds: +15% on wide32/64, −5% floor on controls, no new misses,
parity and device evidence required. Flag a spread crossing the bound; do not
drop outliers or promote based on median alone. The script reports timing
failures separately from fatal measurement/parity errors.

| Case | Candidate selection | Exact hits/run | Paired median % | misses scan/index (5 runs) |
|---|---|---:|---:|---:|
| sparse | Indexed | 230 | 98.01 | 12/0 |
| dense | Dense | 65536 | 26.74 | 24/32 |
| near-dense | Indexed | 65536 | 45.56 | 35/30 |
| nested | Indexed | 486 | 98.52 | 7/2 |
| wide1 | Small | 256 | 34.68 | 8/6 |
| wide8 | Small | 2048 | 60.79 | 47/21 |
| wide32 | Small | 8192 | 22.71 | 130/125 |
| wide64 | Small | 16384 | 34.28 | 392/301 |
| deep | Small | 256 | 36.86 | 19/27 |
| routing | Small | 25 | −18.63 | 2/9 |
| edits | Small | 256 | 62.45 | 4/3 |
| retire-full | Small | 256 | 23.52 | 3/7 |
| offsets | Small | 1260 | −14.51 | 1/1 |

Only sparse did not straddle the applicable timing bound. Even identical scan
controls varied widely. Aggregate fewer misses can conceal worse individual
pairs. All rows in a case matched exactly in fixture digest, measured mono
source reads and PCM digest. Source reads count actual surviving clip
candidates **after** the overlap check, with one relaxed atomic increment per
hit, included in both timings. Private pre-filter leaf checks and node visits
are not observable here; see [I1 lookup-only probe](T-180-linux.md) separately.

* 10k cuts, 200 frames every 500; nested adds a continuous 5M-frame bed.
  Dense has 256 equal starts with distinct offsets; one disjoint clip at tick
  3001 forces near-dense through the tree while preserving the same hot audio.
  Python checks every expected sample, including gaps, resumed bed and last
  layer. The first 73,728 frames including warm-up are exercised, not all cuts.
* Four alternating native Filter/Compressor stages per independent lane;
  deep has 32 on one lane. Fan-in uses four audible impulses to a group,
  a key edge at zero duck depth, echo send and muted fifth sender. Independent
  dry/first return checks: 0.5 at 24000, 0.125 at 36000, no intervening output.
  Feedback tail and nonlinear strips rely on exact same-host scan identity.
* Every eighth block, submit muted, empty and restored plans. Check winner
  generation each callback and match uninterrupted wide1 PCM. One separate
  three-plan burst with retire capacity two must hold exactly one block,
  count exactly one missed plan and clear after control drain. Other runs
  require zero missed plans. Fresh-engine reset tests silence and reinstallation.
* Offsets 11 and 4,999,825 in a 5M-frame source loop every 175 frames; check
  both offsets through each wrap. RSS is an approximate end-of-run process
  sample, not a streaming budget. Synthetic delayed-completion vectors expect
  one late slot **or** 256 starved frames, unaffected bed, no stale audio,
  exact recovery and explicit offline failure without partial export. These
  test the comparator only. No integrated worker/stream selector at this base.

Public references: [NIST paired observations](https://www.itl.nist.gov/div898/handbook/prc/section3/prc311.htm)
for within-pair contrasts (Q2 uses median relative change, no significance test),
[Linux proc status](https://man7.org/linux/man-pages/man5/proc_pid_status.5.html)
for `VmRSS` and accuracy limits. No external sessions, audio or plugin assets.

## Commands and scope

From worktree root. Prefix **each** cargo command with
`bash /tmp/opencode/rd-env env CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR=/dev/shm/c188`.
Use fresh paths. `cp -n Cargo.lock benches/perf/Cargo.lock` seeded only the
absent ignored standalone lock. First `cargo build --release --manifest-path
benches/perf/Cargo.toml --quiet` launched before manifest changes exited 101
(unresolved direct imports); rerun after registration exited 0. A concurrent
`cargo build --locked --release --manifest-path benches/perf/Cargo.toml --quiet`
timed out at 180 s waiting on the shared build; subsequent locked build succeeded.

```sh
cargo build --locked --release --manifest-path benches/perf/Cargo.toml
cargo test --locked --release --manifest-path benches/perf/Cargo.toml
cargo clippy --quiet --locked --release --manifest-path benches/perf/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path benches/perf/Cargo.toml -- --check
python3 -B benches/perf/test_matrix.py
python3 -B benches/perf/matrix.py /dev/shm/c188/raw.json /dev/shm/c188/report.json --probe /dev/shm/c188/release/rizz-perf --revision "$(git rev-parse HEAD)"
python3 -B benches/perf/matrix.py /dev/shm/c188/raw.json /dev/shm/c188/final.json
cmp /dev/shm/c188/report.json /dev/shm/c188/final.json
git diff --check 44bc057..HEAD
bash /tmp/opencode/rd-env pwsh -NoProfile -File scripts/cleanroom-check.ps1
```

Above exit 0; Rust 5 passed, Python red exit 1 missing module then 6 passed,
0 ignored. Matrix 13 cases × 10 runs; reanalysis identical after adding
synthetic fault vectors. `bash /tmp/opencode/rd-env powershell -NoProfile
-ExecutionPolicy Bypass -File scripts/check.ps1` exit 127 (no Windows PowerShell).
Limited-resource standalone release dispatch: coordinator owns T-31 32×8 / 97
devices separately. Not run here: workspace Linux gate, persistence fault
injection, audio-io/app/UI builds and soak, Windows/MSVC, Q1 WAV/CLI and
licensed plugins, real device, listening, worker/stream combinations. R-PERF-01
and R-PERF-04 remain separate gates.

No product code or formats changed. Standalone direct dependencies already in
workspace resolution. Callback probe uses only immutable media plus an atomic;
all generation, queue submission/drain, serialization and reporting are outside
processing. Rust tests use the installed allocation/free guard. No wait or
real-time scheduling guarantee inferred from this run. Rollback: omit `matrix`
or select `scan`; product defaults untouched.
