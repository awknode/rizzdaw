# T-196 / I3 — offline native root experiment

Base `86a383c0a11d5512e3baffc92ed67141f87fb02c`, isolated red `0984ea4`,
original candidate `a152f46`, branch `task/T-196-I3`. See review fixes below.
Linux 6.12.113+deb13-cloud-amd64 x86_64, AMD EPYC 7742 shared VM, power
mode unknown, concurrent builds, rustc 1.100.1. **Keep serial in production.**

## Independent review follow-up — `1158b7b`

On `91d046d`, red commit `5f78a9d` reproduced all three parity failures.
Only the test model changed. **All release performance evidence below is
historical for `a152f46` and invalidated for `1158b7b`.** No release or
timing rerun in this targeted debug follow-up. Revised `native.rs` SHA-256:
`68920c6b8bd2e5861925f02701ca1c366244cdcc7682e971e3579f47a44a4df8`.

- A muted limiter feeding a bus imposes 128 frames of delay. Removing
  the bus clip let its frozen history survive handover, producing a stale
  first sample on restoration. Match `Compiler::connect`: an empty schedule
  has a zero-length clip delay. Restoration starts with 128 silent frames.
- Tempo replacements now follow the linear `Transport::install_plan`
  projection. From 180 to 120 bpm, frame 17 is the rounded first tick and
  becomes 25, while frame 18 becomes 27. Compared both to serial swaps and
  fresh reference renders starting at those explicit frames. Loops remain
  unsupported. This and the final-write cases exercise the serial tail of
  the harness with no eligible device chains.
- The final write maps NaN and either infinity to zero before clipping finite
  peaks. Both output channels match the resident reference bit for bit.
- A real worker exits after DSP without sending a reply. Its batch returns
  through join for control-side disposal. The missing lane is collected last;
  despite successful earlier replies the segment publishes nothing, retains
  both sentinel channels and rejects a retry. Request disconnect and fake
  cancellation still run in the same test.

Commands with the Cargo prefix below:

```sh
cargo test --locked -p rizz-engine --lib scheduler::native -- --test-threads=1
cargo clippy --locked -p rizz-engine --lib --tests -- -D warnings
```

Red exit 101: 3 failed, 3 passed, 1 ignored. After fixes exit 0: 6 passed,
0 failed, 1 timing test ignored, 62 filtered. Clippy exit 0, same four
workspace warnings. `git diff --check` exit 0. Target measured 327 MiB
before cleanup. The remaining sections describe the original experiment.

## Boundary and ownership

The I2 model (`T-191-linux.md`) tests handoff with symbolic state. I3 runs
real `rizz-dsp` processors on persistent OS threads in the unit test binary.
Only the `cfg(test)` scheduler changes. No live selector, callback change,
new unsafe code, dependency, public API, project format or media change.

- `RenderPlan::claim` and `rt_mut` do not give this module a safe owned
  runtime. `scheduler/fixture.rs` builds a second, test-only native state
  from the linear documents, compiled metadata and `mix::Graph`. The
  compiler's interior runtime stays untouched. This doubles preparation
  storage and is **not** a general compiler replacement. A separate
  `OfflineRenderer` uses a fresh ordinary compile, its own state and
  `Engine::process_block` as the serial resident oracle.
- `render_clips` runs before dispatch. In this fixture there is no external
  input. Only native, nonempty track roots without dependencies, bus role,
  incoming edges, key, mix channel or input delay can go to a lane. No
  hosted device or custom factory. Slots move the actual planar boxes,
  chain state, bypass and metadata; no borrowed plan, runtime alias, master
  scratch, meters or stack pointers cross threads. Each automated device
  gets a preallocated position slice filled from the actual delayed history.
  Delayed **audio** edges are exclusively serial, so no worker input scratch
  for those edges. The fixture has no concurrent parameter writers.
- Batches are non-cloneable, assigned round-robin once at preparation.
  Each lane has a single request and reply credit. The control thread sends
  all batches and collects in reverse lane order before returning any audio.
  No overlapping blocks or stale-result retry. Worker DSP uses the engine
  allocator counter **inside every batch**. A nonzero count fails the block.
  Source, slot transfer, graph, output and handover are guarded separately.
  Setup, teardown, channel operations and thread runtime are outside guards.
- Root device lists are empty during `render::process_graph` so processed
  audio cannot go through that chain twice. Serial faders, sends, buses,
  sidechains, PDC (including hidden paths), meters and master retain compiled
  order. Lists are restored before edits. No graph queries using device
  indices during that interval. `render::hand_over` transfers compatible
  state at quiescent boundaries. Zero workers runs the complete serial graph.
- [Rust bounded channels](https://doc.rust-lang.org/std/sync/mpsc/fn.sync_channel.html)
  can block. One outstanding batch means a final reply fits even if another
  lane disconnects. Drop disconnects each request, keeps reply storage alive
  through [join](https://doc.rust-lang.org/std/thread/struct.JoinHandle.html#method.join)
  and reclaims queued state on control. A failed render leaves the destination
  segment untouched and permanently invalidates this harness. Discard the
  whole export on error. Offline waits are unbounded; no stuck-worker
  recovery, panic containment or callback deadline protocol is claimed.

## Correctness and checks

`scheduler/native.rs` SHA-256
`aac51a00d19c7a613eba747f96198dfeae52dd7727dd68512330f3a75293d676`.
Original 48 kHz stereo noise, LCG seed 196, 48,000 source frames, one
1,900-tick clip per strip with seven-frame stagger in source offsets,
varied pans; IDs vary but do not seed PCM. Independently calculated source
SHA-256 (96,000 signed LCG words × 2^-33 as planar f32 LE):
`d02ba1da534209b439d2fe0735f69b745e589a0f186d462c59611d4caca7e0b5`.
Seven Filter → Compressor →
Gain/Pan strips, master compressor, 4,201 frames including a partial block:
every finite f32 bit matches the 64-frame reference at 64/256/480/512/4096
with 0/1/2/4 workers. The routed case checks a 128-frame limiter onset,
automation at that arrival, a twelve-compressor chain, uneven cost, delayed
fan-in, muted send, key, solo-hidden dry PDC and 20 replacements (including
return to serial) against ordinary plan submissions. Fault cases cancel one
fake lane after others execute or disconnect the last real request; retries
fail closed, sentinel output survives, source references return to baseline.

Cargo command prefix throughout:
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1`.
Four pre-existing unused workspace dependency warnings. Exit 0 unless stated.

```sh
cargo test --locked -p rizz-engine --lib scheduler
cargo test --locked -p rizz-engine --lib scheduler::native
cargo test --locked -p rizz-engine --lib scheduler::native -- --test-threads=1
cargo test --locked -p rizz-engine --test rt_safety --test routing_time --test transport
cargo clippy --locked -p rizz-engine --lib --tests -- -D warnings
cargo fmt -p rizz-engine -- --check
git diff --check
git diff --cached --check
git diff --check 86a383c..HEAD
```

First background baseline overlapped the red edit (101, missing module and
float inference); reran with only the original scheduler registrations:
8 passed in 0.05 s. Focused red 101 E0432 missing `super::pool`, then 1
passed. Initial routed case failed its clean-compile assertion (101, trims
past EOF); shortened fixture clips. Focused final 3 passed, 1 timing test
ignored in debug. Final scheduler 11 passed, 1 ignored (1.05 s). Integration
suites 19 + 4 + 10 passed, zero ignored. Release build attempts below.

## Release timings — do not promote

```sh
cargo test --release --locked -p rizz-engine --lib scheduler::native
cargo test --release --locked -p rizz-engine --lib scheduler::native -- --include-ignored --nocapture --test-threads=1
```

First build exited 101 (`zstd-sys`, no space in `/tmp`). Second command
timed out during compilation at 480 s, then reran redirecting both streams
to `target/paired.txt` and exited 0: 4 passed, 0 ignored in 14.27 s.
The following per-run p99 and miss summaries are retained after target
cleanup. Raw service time arrays were not archived.

Six AB/BA alternating pairs, A = harness serial, B = min(4, width) workers.
256 frames/call, 16 warmups then 160 measured calls (40,960 frames/run).
Instant wall time around render including worker coordination, serial tail,
guards and final write; excludes setup, teardown and oracle. Every run checks
all PCM including warmup against the separate resident engine. Depth is the
number of three-device chains per root. Nearest-rank quantiles. Miss = call
over 256/48000 seconds, a diagnostic threshold, **not** an observed xrun.

| Width × depth | Median run p50 µs A/B | Median paired p99 improvement % | Misses A/B |
|---|---:|---:|---:|
| 1 × 1 | 24.7/31.7 | 50.28 | 2/1 |
| 8 × 1 | 141.0/167.7 | 20.60 | 13/8 |
| 32 × 1 | 555.2/626.2 | 43.64 | 94/56 |
| 64 × 1 | 1094.9/1253.7 | −52.50 | 79/124 |
| 1 × 16 | 182.0/197.7 | 45.54 | 33/30 |

```text
width depth   p99 ns A/B for pairs 0..5; next line misses in the same order
1 1   2558677/201536 78556/3601611 3703883/112489 415535/184474 139770/433227 4016174/2210379
      0/1 0/0 1/0 0/0 0/0 1/0
8 1   12179957/4623987 5478770/3035095 5062955/1373149 4249839/5873686 4272271/4417944 5819995/7049457
      6/1 2/1 1/1 0/2 1/1 3/2
32 1  17863068/5642385 62643375/14479762 16169731/8752449 16651630/9755801 24129596/15432608 17478109/13332545
      10/3 24/19 10/9 11/6 11/8 28/11
64 1  11827540/11954467 27479568/12162996 6903946/13983829 6887144/13588863 12268523/23761990 28979754/32257351
      13/4 18/12 5/14 2/10 17/32 24/52
1 16  7955845/4421079 23898635/7989529 21924235/9519610 15942749/21460351 11984024/6392862 14359409/11336797
      4/1 7/5 7/3 4/15 4/3 7/3
```

Improvements are `100 × (1 − B/A)` per pair before taking the median.
No demonstrated crossover: typical call times increased in every case,
and 64 strips missed the proposed +15% wide bound with additional misses.
The large swings even with one strip make these shared-host short runs
unsuitable for qualification. No device load, queue pressure, RSS or
starvation claims. Repeat with Q2's longer quiet-host protocol.

## Integration proposal

Integrator after M2: first expose a private, consuming test adapter returning
`(PlanDescription, RtState)` from the existing compiler **before** wrapping
state in `RtCell`. Replace the shadow fixture with that adapter. Factor the
native branch of `run_chain` and a serial-tail helper accepting a checked,
precomputed root mask. Keep plan metadata immutable, copy only necessary
views at setup and move exclusive state, with no empty-list interval. Use
the existing transport splitting and media priming, after source preparation
and before the first dependent read. Never insert blocking barriers into
`process_block`; keep this executor test-only. Reverting the I3 commits
retains I2. A future opt-in must choose serial on unsupported plans before
dispatch, report why, and restart on a fresh plan after failed work drains.

No CLI/WAV Q1 test, hosted or streamed media, rack expansion, seek/loop,
device, Windows gate, full workspace, persistence fault injection or other
crates in this targeted Linux assignment. No bit portability claim. The
harness uses unity transport gain, linear playback and finite fixtures.
Require full Q1, quiet Q2, RT review, the outstanding I2 live decision and
device evidence before any production consideration.
