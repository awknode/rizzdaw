# T-191 / I2 — strip ownership and deadline model

Base `d87451eab8bc2c5a9a1428314bdf3b0a0023fe84`, red `20f9569`, code
`01c16b6`, branch `task/T-191-I2`. Review follow-up below. Linux
6.12.113+deb13-cloud-amd64 x86_64, debug tests, shared host. The entire
module is `cfg(test)`. Both builds ship the same serial path; zero worker
threads, no production scheduler storage or callback operations, no format,
dependency or public contract changes. Revert by removing the test module
and its registration. [Live decision](../changes/CR-draft-T-191.md) pending.

## Readiness and ownership audit

- `plan.rs::connect` emits dependencies in topological index space, including
  sidechain source, direct destination (master by default) and send. It sorts
  and deduplicates **dependencies**, not the actual mix. Solo can prune actual
  inputs, so the set may be conservative. A sidechain creates a channel. In
  `render.rs::process_graph` both `inputs` and `side` read predecessor audio
  through `read_input`; nonempty delays copy via mutable master scratch.
  `pdc.process` runs even before the `to_master` check. Scheduling master on
  audible sources alone would be unsafe. Keep it after **all** strips.
- `ready_sets` builds waves off-thread, O(nodes + edges), depth one above the
  deepest predecessor, preserving compiled ties. Reject missing/misplaced
  master and forward/self/out-of-range references; stay serial. The real plan
  fixture compiles direct, send, duck and solo-hidden paths at max blocks
  64/256/480/512/4096. Waves `[0,3] [1] [2,4] [5]`. The test claims its own
  plan once and inspects runtime reads with one scoped `rt_mut` call. No
  scheduler unsafe code. The test checks graph coverage, not PCM parity.
- `claim` uses an AcqRel swap to select one engine, **not** to synchronize
  additional runtime borrowers. Never send the plan's `RtCell`, a stack
  reference, mutable master scratch, meter producer or aliased device to a
  worker. I3: start with eligible built-in roots only; dependency freedom
  alone is insufficient. Move exclusive owned state and audio, preallocate
  local scratch and immutable timing/automation snapshots off-thread. Return
  state before serial processing of buses, PDC and master in compiled order;
  preserve meter order and advance hidden delay/history. Keep the I1 scan
  selector independent. Guard each real worker's allocator separately.
- `engine.rs::swap_plans` drains the held retirement first, stages winners,
  carries prelinks from skipped plans, checks `can_install`, then `hand_over`
  transfers compatible devices, smoothers, histories, meters and delay lines
  (`rt.rs` swaps equal lengths). The model gates this transaction before
  dequeue, never mutates the real queues. An outstanding lease also prevents
  fault/reset teardown. Model replacement assumes increasing plan IDs and
  unchanged strip identity; actual queue order remains authoritative.

## Transfer and failure protocol

The driver serializes actions of both actors; phases are **observations**,
not shared atomic flags. Each fixed lane has one request and one reply SPSC,
capacity one each. Only `Ticket` metadata is copied. Non-cloned state moves
home → request → worker → reply → home. Slot, checked generation, plan,
block and segment identify one job. IDs must never wrap into use. Begin
requires increasing block/segment even after a seek. A full request restores
home state; a full reply preserves processed state for transfer retry only.
Empty or mismatched reads cannot consume a packet. Artificial pressure uses
an empty sentinel; in normal use one credit per lane excludes a second job.
Real malformed packets require fail-closed quarantine, never blind discard.

The pinned `rtrb` 0.4.1 single-element operations publish tail with Release
and refresh tail with Acquire before consuming newly visible items. Head
Release/Acquire similarly protects reuse. Cached indices only authorize
already observed capacity/data. The return queue supplies the reverse
happens-before edge. An empty poll or elapsed deadline supplies none. Keep
endpoints alive off RT until ownership and worker termination are confirmed.
Relaxed test counters count drops only. No custom cross-thread atomics or
weak-memory proof here. Independent references checked:
[rtrb contract](https://docs.rs/rtrb/0.4.1/rtrb/) and pinned crate `lib.rs`
(push/pop, head/tail refresh), [Rust Ordering](https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html),
[PortAudio callback restrictions](https://www.portaudio.com/docs/v19-doxydocs/writing_a_callback.html).

Only a fully reclaimed open segment can publish once. Abort closes admission
and publication but permits exact returns, including jobs canceled before DSP.
Tests cover duplicate/stale events, queue pressure, rapid replacements with
held retirement, 32 compatible swaps, late return, simulated reset and serial
recovery via a reset hook. Two subsequent simulated callback boundaries with
state outstanding latch quarantine; additional edits/reset cannot extend it.
Shutdown goes directly there. Late returns then allow control collection only.
No timed-out state is stolen. Offline export must fail or complete off RT.

The deterministic matrix starts with both lanes assigned. It covers all 20
merges of their three ordered operations, seven interruption positions plus
one uninterrupted run per reason (cancel, deadline, reset, shutdown): 640
runs including repeated controls. Installed `CountingAllocator` reports zero
guarded allocations/frees, no premature drops, one final drop per owner,
and the expected zero/one render counts. This bounds the tested state space,
not arbitrary interleavings, device timing or actual thread failure.

## Verification and performance scope

Prefix each cargo command with
`bash /tmp/opencode/rd-env env CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR=/dev/shm/c191`.
Unused workspace dependency warnings observed. Fixture and raw event generator:
`crates/rizz-engine/src/scheduler/tests.rs`, SHA-256
`e7dcde4f822db6db5c40e47f377c99160076f35ac92540670bcf3200c12b8c4e`.
No external assets or generated WAVs. Disposable target removed after checks.

| Command | Outcome |
|---|---|
| `cargo test --locked -p rizz-engine --test rt_safety --test routing_time --test transport` | baseline and candidate exit 0, each 19+4+10 passed, 0 ignored |
| `cargo test --locked -p rizz-engine --lib scheduler --quiet` | first attempt harness timeout 120 s during build; red retry exit 101 E0583 absent model; interim exit 0 four passed, final exit 0 eight passed, 0 ignored, 52 filtered |
| `cargo test --locked -p rizz-engine -p rizz-media --quiet` | exit 0, 214 passed, 0 failed, 1 ignored (I1 probe) |
| `cargo fmt -p rizz-engine` then `cargo fmt -p rizz-engine -- --check` | both exit 0 |
| `cargo clippy --locked -p rizz-engine --lib --tests --quiet -- -D warnings` | exit 0 |
| `git diff --check` | exit 0 |

Debug harness times (s), baseline → candidate: routing 0.07 → 0.09,
RT safety 0.42 → 0.15, transport 4.12 → 2.23. Scheduler suite 0.10 s.
Shared-host suite times include test overhead and are **not** speedup,
callback deadline or R-PERF evidence. No release worker path to benchmark.
Targeted dispatch only: app/CLI, persistence fault injection, full Linux and
Windows gates, Q1/Q2, device/soak, listening, actual worker shutdown,
cross-thread stress, DSP re-prime/fade and live telemetry not run.

## Independent review follow-up

From `debf175`, tests `f1984fa`, implementation `9262a8a`. Revised tests.rs
SHA-256 `deaa2ad79ca40712692449bf8bbb9942e36b2425f121ccf1ebb64baa831674f0`.
Generation must advance 1 → 2 → 3 across segment and block reuse, continue
through 32 swaps and stay unspent on failed enqueue. Replay with only the
previous generation substituted must fail at start, finish and reclaim.

Replaced the external retirement flag with non-clone plan owners, pending
SPSC capacity 3, retired SPSC capacity 1 and fixed active/staged/held slots.
The seven-plan test checks a rejected submission during a miss, then two
bursts with the collector stalled. The first stall leaves 1 active, 2 retired,
3 held and 4 staged. Each drain advances the staged winner until 7 installs
and 1 occupies the hold. Guarded swaps have no allocator calls. Per-owner
counters check no early drops and exactly one collector drop each in order
2,3,4,5,6,1,7 (last at clean shutdown). This is a deterministic compatible
plan model; no live threads or production queue changes.

Same prefix as above. On the revised code `cargo test --locked -p rizz-engine
--lib scheduler --quiet` exited 0 (8 passed, 0 ignored, 52 filtered),
`cargo clippy --locked -p rizz-engine --lib --tests --quiet -- -D warnings`,
`cargo fmt -p rizz-engine -- --check` and `git diff --check` exited 0.
Broader results above apply to the original candidate. Target removed.
