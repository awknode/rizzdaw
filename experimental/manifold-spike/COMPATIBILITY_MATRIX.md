# RizzDAW × Manifold Level 3.5 — Compatibility Matrix & Spike Evidence

Joint tracking issue: https://github.com/mojomast/rizzdaw/issues/14  
Upstream PR (Manifold): https://github.com/ShamanicArts/manifold/pull/5 (`exp/level-3-5-daw-substrate`)  
Downstream spike branch (RizzDAW): `exp/manifold-level-3-5-spike` (isolated under `experimental/manifold-spike/`, zero edits to RizzDAW `main` or root `Cargo.toml`/`Cargo.lock`)

## 1. Gate-by-Gate Compatibility & Ownership Matrix (G1–G8)

| Gate | Requirement | Status in Manifold / Spike | Ownership | Notes / Remaining Work |
| --- | --- | --- | --- | --- |
| **G1** | `.rizz` v0/v1 reads, migration, opaque CLAP state, stable IDs, stereo-first semantics | Spike compiles `rizz_core::Document` with deterministic `NodeId` derived from `TrackId`/`DeviceId` | RizzDAW owns `.rizz` schema/migration/state; Manifold executes compiled `GraphDescription` | Preserve existing `rizz-engine` renderer as reference until G1–G8 verified |
| **G2** | Parameter transactions replacing `ParamBlock` (multi-slot SPSC, atomic batches, late refusal rollback, sample offsets, automation precedence, overflow, cancel, stale generation) | Upstream `ParameterTransactionRing` landed in `manifold-native`; spike executes sample-offset splits under `alloc_guard` | Manifold owns lock-free transaction ring & sample-offset split; RizzDAW owns saved base state, undo, touch/latch policy & read-lane curves | Align `ParameterTransactionRing` to all 12 `transactions.py` vectors (strict `offset < frames`, `cancel`, `duplicate-sequence`, two-phase `validate_parameter`/rollback for `late-node-refusal`, and base vs read-lane separation) |
| **G3** | `CustomNode: Send` (relaxing `Sync`), shareable `NodeRegistry`, exclusive processor ownership, CLAP/VST3 wrapper audit | Upstream PR #5 relaxes `CustomNode: Send + 'static` (`CustomNodeFactory: Send + Sync` preserved); `sync_probe.rs` verified before/after; **fixed real raw-pointer `current` reads in `manifold-clap` (`note_count`, `tail`) and `manifold-vst3` (`event_bus_count`, `getTailSamples`) via `GraphHost` atomics** | Manifold owns `CustomNode` & `ExecutionPlan` exclusive ownership; RizzDAW owns CLAP scanner, `PluginInstance`, UI window, activation & main-thread teardown | Manual review of PR #5 + downstream `clack-host` lifecycle integration in next spike iteration |
| **G4** | Transport, recording, live monitor exclusion, seeks/loops, `PositionHistory`, stereo/FOA PDC, delay memory admission, aligner & bypass history carry-over, nested sends/returns/sidechains/solo | Upstream PR #5 fixes Ambisonics/planar `DelayAligner` (`compile.rs`, `recompute_latency`, `execute.rs`), adds `DelayAligner::transfer_state_from`, adds `CompileLimits::max_pdc_bytes` (64 MiB default) + `GraphError::PdcBudgetExceeded` | Manifold owns planar PDC aligners, aligner carry-over, memory admission & multi-bus DAG; RizzDAW owns transport/recording/`PositionHistory`/live-monitor exclusion/solo policy | Wire nested sends/returns/sidechain keys & `PositionHistory`-driven clocked effects (`Pump`/`AutoFilter`) into spike for `nested-key`, `tempo-history`, `pdc-continuity`, `monitor-exclusion` |
| **G5** | 128 Forge presets, expression/sustain/voice ownership, lifted `rizz-dsp`, split-block determinism (`R-ENG-06`), resident/paged stems, 200s production | Spike proves lifted `rizz-dsp` (`Filter`, `Compressor`, `Equalizer`, `Delay`, `Reverb`, `Limiter`, `LatencyTestDevice`) differential parity (`<= 5.36e-7` across 32 tracks) and bit-identical split-block determinism (`512 == 128 == [73,199,240]`) | Lifted `rizz-dsp` + `Forge` run as `CustomNode`s inside `ExecutionPlan`; RizzDAW owns media decode/paging & 200s private production | Add upstream `EventKind::{NoteOnId, NoteOffId, Panic}` (32-bit occurrence ID + `f32` velocity + distinct `Panic` vs sustain-preserving `AllNotesOff`) for `forge-expression` & 128-preset Forge Lab |
| **G6** | Zero RT allocations/deallocations/locks/I/O/scripting/destruction; same-host paired CPU/p99/max perf | Spike passes all 8 tests under `rizz_engine::alloc_guard::CountingAllocator` (`assert_no_alloc`); release bench beats/matches `rizz-engine` (**0.97x–1.00x**, lower p99 & max) | Both sides enforced by `alloc_guard` + alternating A/B bench captures | Add `tools/renderer_lab/capture.py` JSON receipt output & alternating A/B/B/A harness runs |
| **G7** | Programmable devices: versioned identity, trust boundary, off-audio `/confined` PsychoScript sandbox, resource quotas | Native Rust `manifold-project-js` (`/confined`, bounded CPU/heap, zero I/O, zero WASM needed); hybrid `rizz-dsp` + `manifold-pack-fx` proven in same `ExecutionPlan` | Manifold provides versioned `.manifold.json` schema & `/confined` sandbox; RizzDAW owns user approval, quarantine & missing-device UI | Formalize bundle digest + approval manifest contract in G7 pass |
| **G8** | Reversible decision, upstream PR, spike branch, reference renderer retained | Upstream PR #5 (draft) + isolated `experimental/manifold-spike` branch; `rizz-engine` untouched | Joint review (`MAN-UPSTREAM` + `MAN-DOWNSTREAM`) & owner go/no-go | Gates remain open until independent `MAN-DOWNSTREAM` reproduction |

## 2. Response to `tools/renderer_lab/transactions.py` (12 Proposal Vectors)

All 12 vectors (`plan_sha256 = 31975258dc15a62a9f7ecea9675a1d70a48ab3a63aa517df3986695ff8365884`) reviewed:
- **`capacity-one`:** Agreed for capacity-1 mode (and configurable capacity `N` for DAW ring — returning `busy` / `QueueFull` without blocking).
- **`reject-last`:** Agreed — validate all edits in the batch before applying any; unknown descriptor rejects whole batch (`invalid`, `partial_commits = 0`).
- **`late-node-refusal`:** Agreed — if a node refuses an edit after descriptor validation, rollback all earlier edits in the batch (via preallocated previous-target snapshot + optional `CustomNode::validate_parameter` pre-flight hook) so audio state, history, and published readback stay untouched (`rejected`, `partial_commits = 0`).
- **`wrong-epoch` & `swap-before-apply`:** Agreed — reject any transaction whose `plan_generation != active_plan_generation` as `stale` without mutating state or freeing on RT.
- **`duplicate-sequence`:** Agreed — track `last_applied_sequence` per generation and reject `seq <= last_applied_sequence` as `stale`.
- **`cancel-pending`:** Agreed — add lock-free cancel-by-sequence resolved atomically once (either cancelled before pop or applied before cancel, never both).
- **`offset-63`:** Agreed — valid offset `< block_frames`, splits block cleanly before sample 63.
- **`offset-past-end`:** Agreed — reject `offset >= block_frames` as `invalid` (strict check, no silent clamping).
- **`automation-wins`:** Agreed — separate committed **base parameter value** (updated by transaction & readback/save) from **active read-lane override** (DAW automation read mode controls audible value during active lane without clobbering base value; once read-lane ends at sample 64, committed base value becomes audible). Equal-offset live ties order strictly by `(sequence ASC, edit_index ASC)`, applied before MIDI events at that offset.
- **`queue-limit`:** Agreed — reject batches exceeding `max_entries` cleanly as `capacity` before mutating state.
- **`retire-backpressure`:** Agreed — boundary (`offset == 0`) transactions defer to next block while retirement queue is full (no RT free/block/spin); explicit timed edits (`offset > 0`) whose deadline passes under backpressure expire explicitly rather than slipping silently.

## 3. `sync_probe.rs` Before/After Results (G3)

Executed with `rustup run 1.99.1 cargo rustc --locked -p manifold-native --test sync_probe -- --emit=metadata` on isolated worktrees and separate `CARGO_TARGET_DIR`s:

| Probe cfg | Baseline (`49350440`) | PR #5 (`c5202220`) | Diagnostic |
| --- | --- | --- | --- |
| *(baseline)* | **PASS (exit 0)** | **PASS (exit 0)** | `ExecutionPlan: Send`, `NativeProcessor: Send`, `Box<dyn CustomNode>: Send`, `dyn CustomNodeFactory: Sync`, `NodeRegistry: Sync` |
| `--cfg probe_plan` | **PASS (exit 0)** | **FAIL E0277 (exit 101)** | `(dyn CustomNode + 'static)` not `Sync` (`ExecutionPlan`, `Arc<ExecutionPlan>`, `&'static ExecutionPlan`) |
| `--cfg probe_processor` | **PASS (exit 0)** | **FAIL E0277 (exit 101)** | `(dyn CustomNode + 'static)` not `Sync` (`NativeProcessor`) |
| `--cfg probe_exclusive` | **FAIL E0277 (exit 101)** | **PASS (exit 0)** | `Exclusive(Cell<f32>)` compiles cleanly as `CustomNode` with zero locks / `unsafe` |

## 4. Measured Same-Host Release Benchmark (G6 Preliminary)

Command: `cargo run --release --bin bench` (Linux x86_64, Rust 1.100.1, 48 kHz, lifted `rizz-dsp` Equalizer + Filter + Compressor/Delay/Reverb + 64-sample PDC track + Master Limiter):

| Case | Backend | Wall (s) | Load % | Mean (µs) | p50 (µs) | p95 (µs) | p99 (µs) | Max (µs) | Compile (ms) | Max Abs Diff (L / R) | Ratio |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | ---: |
| 16 trk × 3 FX, 30s, b=256 | `rizz-engine` | 4.364 | 14.55% | 775.8 | 759.5 | 836.9 | 1147.5 | 1847.2 | 2.65 | — | 1.00x |
| 16 trk × 3 FX, 30s, b=256 | `manifold-core` L3.5 | **4.335** | **14.45%** | **770.6** | 761.3 | **816.0** | **1004.1** | **1510.0** | **2.38** | `1.79e-7 / 1.19e-7` | **0.99x** |
| 16 trk × 3 FX, 30s, b=128 | `rizz-engine` | 4.593 | 15.31% | 408.2 | 391.9 | 510.8 | 744.1 | 1435.6 | 1.54 | — | 1.00x |
| 16 trk × 3 FX, 30s, b=128 | `manifold-core` L3.5 | **4.466** | **14.89%** | **396.9** | 393.8 | **409.1** | **488.6** | **637.3** | 1.82 | `1.79e-7 / 1.19e-7` | **0.97x** |
| 32 trk × 3 FX, 20s, b=256 | `rizz-engine` | 5.741 | 28.70% | 1530.8 | 1496.7 | 1677.7 | 2258.9 | 2652.6 | 3.05 | — | 1.00x |
| 32 trk × 3 FX, 20s, b=256 | `manifold-core` L3.5 | 5.763 | 28.81% | 1536.7 | 1501.2 | 1728.2 | **2103.8** | **2647.4** | 4.14 | `5.36e-7 / 4.17e-7` | **1.00x** |
