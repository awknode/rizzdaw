# T-180 / I1 — sparse clip lookup (Linux, review candidate)

Base `87327959d0398a707e6cd34f948da75589afded9`; red `ab4ac0d`;
implementation and fixtures `ea955532cff53a21d1aa6c41a50b754382501517`.
Builder: I1, branch `task/T-180-I1`. Independent reviewer pending assignment.

## Selection and rollback

`compile` and `recompile` return scan plans. To opt in, call
`plan.with_clip_index()` on the control thread before wrapping in `Arc`, on
each build. `plan.clip_lookup(track_id)` distinguishes `Indexed` from `Scan`
(default), `Small` (≤64 scheduled clips), `Dense` (all share a sample),
`InvalidSchedule` (unordered starts, nonpositive length, overflow) or
`Capacity` (reservation failed). All non-indexed paths directly iterate the
authoritative schedule. Roll back by submitting a newly compiled plan without
that call. Scan → index → scan exercised live in the simulated engine. No
format, `rizz-core`, app default, environment switch or dependency changes.

Plan preparation sees the **final** scheduled intervals: document adjacency,
score extraction, unavailable media, synth fallback and source clamps have
already been resolved. Sorted starts give each node's minimum; the larger of
the child ends gives its maximum exclusive end. A missed bound skips a whole
contiguous range. Preorder with left first preserves equal starts and layer
order. Only the control-thread builder recurses (halve the count of 16-clip
leaves). In `render_clips`, both paths use the existing exact interval and
sample operations. The walk only borrows slices, advances a local index
strictly forward, and keeps no seek state. No callback allocation/free, lock,
environment read, I/O, unsafe code or plan ownership change introduced. Node
storage retires with the existing plan. Mixed dense/sparse schedules can
still require all checks plus traversal overhead.

Public references consulted: [PortAudio callback guidance](https://www.portaudio.com/docs/v19-doxydocs/writing_a_callback.html)
on avoiding unbounded work and [Pharr, Jakob & Humphreys, §7.3](https://www.pbr-book.org/4ed/Primitives_and_Intersection_Acceleration/Bounding_Volume_Hierarchies)
on hierarchical bounds and contiguous storage. The schedule-specific
construction and forward skips are original. No foreign assets or code used.

## Correctness and fixtures

- The initial test-only baseline modeled the existing scan: 10,000 checks for
  one hit, over the proposed ≤64 budget. The passing test uses the actual
  production visitor. Candidate IDs/order were checked against direct overlap
  filtering on 2,000 seeded queries, equal starts, nesting, gaps, half-open
  edges, and a one-hour interval over 10,000 short ones. Unsorted input
  exercises scan fallback; invalid lengths and overflow reject the index.
- `tests/clip_index.rs`: Float32 stereo at 48 kHz; 64/256/480/512/4096 frames;
  768 seeded clips with trims, 84,000 frames, then 8,500 with a 50-frame loop.
  The 64-frame direct scan is the reference. Each size also ran direct scan
  and two indexed passes: finite and bit-exact both channels (zero differing
  samples; max and RMS delta 0). No alignment or normalization. Also checked
  explicit crossfade across leaves, unavailable intervening clip, native synth
  and polyphony fallback, source shortening, 124 BPM one-frame rounding,
  and small/dense fallback. `CountingAllocator` installed and detected;
  guarded render calls include install, 300 live seeks and two plan changes.
  Long-hour case tests lookup without allocating hour-long media.
- Canonical input SHA-256 (independent Python `struct.pack` regeneration,
  excluding random IDs): seed 180, wrapping u32 LCG `1664525*x+1013904223`,
  upper 24 bits modulo each bound. Planar `<f` L then R:
  `174ca86009c3ccebc442aec0ce491a5b0a11cb9528864b3889f2a90334fbed8c`;
  generated `<qqq` start ticks, duration ticks, source frames before stable sort:
  `2ec5f81c6e86972e2c1a2dcc93e262b0a27625278f8b1d65f7a3fc996174aa9f`.
  Benchmark `<qq` start/end sample pairs in order:

  | Case | SHA-256 |
  |---|---|
  | small | `cdb1dc1b5a634bce1cf0e970a6f22c47716c50b1a2cfe9fabe96bb39aa48ce1c` |
  | sparse | `f311d0bf4fc48898779c25fa8c2d750e45c86beadb9b4b7820df42701a311af7` |
  | dense | `a8315bac1a256595db37b50a92556aeabde504a1e94f3e58ca169f471b355162` |
  | nested | `30aec6286f42b747fa935d8d9aa2c5a67fd9b445008a1179cd89b860ee4b55df` |

## Release lookup probe

AMD EPYC 7742, shared Linux 6.12.113+deb13-cloud-amd64 x86_64, rustc
1.100.1 GNU, release, serial, no affinity, power mode unknown. Other builds
possible. `lookup_benchmark` measures production candidate traversal including
the exact overlap check and counters, excluding PCM processing. `Instant`
per query, 256 warm-ups then 2,048 timed 256-sample queries per path/run,
start `512*((7919*i+180)%count)`. Five paired runs alternating path order.
Small and sparse use 256-sample intervals every 512 samples; nested replaces
the first with an hour; dense intervals all cover the entire query range.
Forced tree for small/dense is test-only. Build measures the selected decision
including validation and allocation if applicable, excluding destruction.

Raw per-run probe results are retained here. Times in ns, runs 0–4 in
order. The per-track header is 32 bytes; node bytes exclude allocator
overhead. Totals per run were identical across repeats.

| Case | Build ns | Selected node bytes | Selected nodes / exact checks / hits per 2,048 queries |
|---|---|---:|---|
| small (32) | 71,40,210,40,30 | 0 | 0 / 65536 / 2048 |
| sparse (10k) | 57347,75250,44602,41498,41187 | 39968 | 40394 / 32768 / 2048 |
| dense (10k) | 22843,339112,69139,48430,48291 | 0 | 0 / 20480000 / 20480000 |
| nested (10k) | 63780,38563,40957,41378,40907 | 39968 | 69096 / 65488 / 4096 |

Scans visited zero nodes, tested every clip and returned the same hit counts.
Forced small: 96 node bytes, 6144 visits, 32768 checks. Forced dense: 39968
node bytes, 2557952 visits, 20480000 checks. Both had scan hit counts.

| Case / path | p50/p99 ns per query, each run |
|---|---|
| small scan | 70/71, 70/71, 70/71, 70/71, 70/91 |
| small selected (scan) | 70/91, 70/71, 70/71, 70/71, 70/71 |
| small forced | 59/61, 59/61, 51/61, 51/61, 51/61 |
| sparse scan | 14858/40997, 16240/334314, 15009/43652, 14276/52098, 14267/33161 |
| sparse selected (tree) | 140/501, 130/231, 151/220, 141/191, 130/180 |
| dense scan | 14488/40486, 16461/51686, 14747/41728, 15439/39994, 14176/37599 |
| dense selected (scan) | 14267/76864, 17122/149107, 15710/249286, 14487/63409, 14227/36829 |
| dense forced | 18694/278789, 18934/339453, 18765/113643, 17602/112791, 17253/51697 |
| nested scan | 14147/38962, 14067/27992, 14126/26330, 14277/127687, 15018/41999 |
| nested selected (tree) | 180/240, 180/300, 190/310, 180/230, 181/370 |

Sparse median p99: 43652 → 220 ns and 10000 → 16 checks per hit. Dense
forced traversal added work with no pruning and worse p50 throughout.
Dense p99 varied widely even for two identical scans; no tail guarantee.
The forced 32-clip tree improved query p99 by about 10 ns; keep the small
scan cutoff conservative to avoid extra plan allocation pending a broader
crossover study. These are lookup-only measurements on a shared host;
retain opt-in pending integrated, isolated measurements.

## Verification

From this worktree, prefix every `cargo` below with
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/c180 CARGO_BUILD_JOBS=1`.
Existing Cargo manifest unused dependency warnings observed.

| Command | Outcome |
|---|---|
| `cargo test --locked -p rizz-engine --lib sparse_one_hit_budget` | red twice exit 101 (1 failed), then green exit 0 (1 passed) |
| `cargo test --quiet --locked -p rizz-engine --test clip_index` | exit 0, 6 passed |
| `cargo test --locked -p rizz-engine -p rizz-media --quiet` | exit 0, 199 passed, 0 failed, 1 ignored (release probe) |
| `cargo test --locked -p rizz-engine --test rt_safety --test routing_time --test transport` | exit 0, 19 + 4 + 10 passed |
| `cargo test --locked --release -p rizz-engine --lib --no-run --quiet` | exit 0, build only |
| `cargo test --locked --release -p rizz-engine --lib clip_index::tests` | exit 0, 3 passed, 1 ignored |
| `cargo test --locked --release -p rizz-engine --test clip_index` | exit 0, 6 passed |
| `cargo test --locked --release -p rizz-engine --lib lookup_benchmark -- --ignored --nocapture` | exit 0, 1 passed, 2.79 s |
| `cargo fmt -p rizz-engine -- --check` | exit 0 |
| `cargo clippy --locked -p rizz-engine --lib --tests --quiet -- -D warnings` | exit 0 |
| `git diff --check` and `git diff --check 8732795..HEAD` | exit 0 |

Targeted Linux engine/media only by dispatch. Not run: app/CLI, examples,
persistence fault injection, whole-workspace Linux or Windows gates, Q1
cross-artifact WAV checks, native third-party plugin matrix, device/soak,
listening and quiet-host Q2. No actual device, callback deadline, throughput
or R-PERF acceptance inferred. Reservation failure not fault-injected.
