# I + M · Playback under load

Read [coordination](README.md), [verification](verification.md), SPEC R-RT-01..04, R-ENG-05..07 and R-MEDIA-01. Paths default to `crates/rizz-engine/src/`. Keep the serial, resident renderer as an executable oracle. Each capability has a separate opt-in selector and explicit reason when unavailable. Preserve existing file formats.

## I1 — Sparse timeline index

Own new `clip_index.rs` and `crates/rizz-engine/tests/clip_index.rs`. Read `plan.rs::schedule_clip` and `render.rs`. The current hot loop checks every scheduled clip for each segment. Ask the integrator to plug an immutable per-track index into the compiled plan **after** source fallback, clamping, score extraction and crossfade pairing. Never reorder the authoritative schedule.

- Use a flat balanced tree over contiguous schedule ranges. Record minimum start and maximum exclusive end at each node. For a segment [a,b) prune a subtree if minStart ≥ b or maxEnd ≤ a. Visit left before right. Bound traversal depth by construction, use a fixed stack or contiguous skip indices, and keep the exact overlap check at leaves. No per-block collection. A binary search for the most recent start misses long overlapping clips.
- Keep a direct scan for small/dense schedules when measurements favor it. Do not recompute adjacency from filtered clips. Test nested intervals, an hour-long clip spanning 10,000 short ones, equal starts, unavailable middle layers, gaps, explicit crossfades, source trims, boundary rounding, synth fallback, random seeks and multiple wraps per block.
- Compare candidate order and PCM with brute force over seeded schedules. For 10,000 disjoint clips and a one-hit query propose ≤64 leaf checks. Measure build cost, index bytes, nodes visited and p99 on sparse and all-overlap cases. Reject speed claims based only on algorithmic complexity. Bypass the index on validation failure.

## I2 — Ownership and deadline model, no live workers yet

Own new `scheduler/model.rs`, `scheduler/tests.rs` and scheduler design evidence. Read `plan.rs` single-claim interior mutability, `engine.rs` staged install/retirement, `rt.rs` transfers, `render.rs::read_input` and `alloc_guard.rs`. `PlanNode.deps` already covers direct, send and internal side edges. Verify their completeness against runtime reads. Derive ready sets off-thread. A worker must never receive an aliased runtime, stack reference, or mutable master scratch.

Model fixed slots with generation, plan, block and segment identity. Transitions: available → assigned → processing → returned → reclaimed. A miss marks ownership outstanding until the corresponding return. One writer per slot. Enumerate full queues, out-of-order and duplicate completions, cancellation, late returns, plan replacement, held retirement slot, rapid edits, device reset and shutdown. Prove no stale output, double render, double drop or lost state. Prefer bounded per-worker SPSC channels. Check every memory-ordering assumption and queue-full path. Model-test the protocol independently before unsafe code. New testing dependencies need a CR.

**Decision before live adoption:** R-RT-02 promises next-block installation except for retirement pressure. If a worker still owns a device, state cannot safely move. Propose a bounded, observable exception with recovery in a CR or keep workers offline. The fallback must include DSP discontinuity handling, a maximum outstanding period, and a control-side shutdown path for a permanently missing worker. Never let a callback join or wait for recovery.

## I3 — Parallel native strips in an offline harness

Own `scheduler/pool.rs`, `scheduler/slots.rs` and isolated tests. Integrator wires an experimental engine path. Begin with independent, dependency-free built-in tracks. Exclude hosted processors, external inputs, sidechain consumers, shared mutable devices and unknown nodes. Buses and master remain serial. Give each slot preallocated audio, delayed-input scratch, immutable timing/automation views and exclusive processor state. Keep the serial input sum order and reduce outputs in the original compiled order. Preserve delayed-history and solo-hidden delay advancement. Never dispatch a stateful strip twice. Allocate and reclaim on control threads.

Prove equality with Q1 for 1, 2 and N workers, a disabled pool, uneven cost, tiny sessions, fan-in, sends, delay lines, deep chains and repeated edits. Run the thread-local allocation guard **on each worker**. Exercise cancellation and teardown with a deterministic fake executor before stress tests. A missed result during offline export must fail explicitly or finish off the callback before writing. Never publish partial output.

## I4 — Live opt-in with a measured deadline

Own `scheduler/live.rs` and fault/soak cases. Integrator wires into the callback after review of I2. Account for the entire device callback, including multiple engine chunks, loop/automation splits, serial tail, reduction and conversion. Budget from the actual period once. Do useful independent work while workers run. No unbounded polling, locks, I/O, last-reference drops or retries. Skip dispatch when overhead or capacity predicts a loss.

On deadline miss never reuse old samples. Suppress the unavailable contribution, report its slot and miss counter through preallocated telemetry, and disable new assignments. Recover only after exclusive state returns and approved reset/re-prime semantics. Keep other tracks coherent. Defer affected swaps per the approved contract. Test missed deadlines during seek, replacement and shutdown. Reject enabling by default unless [Q2](verification.md) demonstrates benefit under real deadlines. If media streaming is disabled, test I4 independently. If enabled, run the combined starvation matrix before supporting both.

References: [callback restrictions](https://www.portaudio.com/docs/v19-doxydocs/writing_a_callback.html), [fixed-capacity SPSC queues](https://docs.rs/rtrb/latest/rtrb/), [concurrency model testing](https://docs.rs/loom/latest/loom/). Check deployed crate versions before use.

## M1 — Bounded PCM reader

Own new `crates/rizz-media/src/stream/` and reader tests. Keep short media resident. Start with seekable, same-rate, uncompressed mono/stereo WAV, including ordinary Float32 prints. Leave other formats and resampling on the existing path, reported explicitly. Read `rizz-media/src/{cache,decode,peaks}.rs`. Propose an opt-in extension to R-MEDIA-01 before changing residency.

Prototype a shared fixed budget, for example 256 pages × 8,192 stereo f32 frames = 16 MiB of PCM. Account separately for descriptors, read buffers, peaks and active leases. Requests identify verified content, rate, source frame page and generation. Share immutable ready pages, pin them through consumption, never overwrite a leased page. Bound request/completion queues and in-flight reads. Predict successive windows and prefetch loop heads. Handle two simultaneous offsets of one file. Seek, relink, cancellation and file replacement invalidate stale work.

Test against the resident decoder for partial final pages, channel mapping, negative/overflow requests, truncation, slow disk, queue pressure, eviction, reader failure and stale return. First prove a bounded reader independent of playback. Keep native hash and peak generation incremental so import does not allocate the full source.

## M2 — Live and offline integration

Own new `stream_source.rs` and `apps/rizzdaw/src/media/stream.rs`. Integrator connects import, CLI project resolution, clip source, processing and offline render. Existing `MediaBuffer::channel` assumes a stable complete slice. Introduce a sibling paged source with explicit lifetimes. Do not disguise an evictable page as a resident slice. Ensure streamed media participates in the same overlap and crossfade cases as `ClipSource::Media`. Keep the original project and verified media identity portable.

- Prime before play where possible. On a live miss supply zeros for the missing source span only and preserve its place in clip layering. Count affected frames, queue pressure and recovery separately from DSP xruns. Continue timeline advance. No blocking, file work, logging, allocation or final release in callback.
- For offline output fetch all required pages outside processing before each segment, split for bounded working sets or fail visibly. Never silently export gaps. Reject a changed asset on reopen. Exercise every workflow that expects native buffers and mark unavailable ones before opt-in.
- Record peak memory during import, replay, seeking and export at fixed polyphony for 1× and 10× duration. PCM allocation stays within the declared page budget. Report other memory independently. Compare resident and streamed results under normal load, random seeks, loop wraps, short reads and overlapping offsets. Require zero normal-load starvation. Test deliberate faults separately.

## M3 — Preserve editing, stretch and delivery

Own `apps/rizzdaw/src/media/stretch.rs`, `session/stretch.rs` and `session/stretch/listen.rs` under the same app source root by lease. On the cumulative preview these use whole native buffers. Provide a worker-side native range reader for both backings. Resolve trim from original rate and duration, fetch once, rebase processing offset to zero and retain end padding and preview size limits. Avoid UI I/O. Reject stale tempo, clip and source edits before publishing. Test estimate, audition, print, reverse, undo, redo, collect, reopen, missing file and cancellation. Compare printed samples to the resident case. Before rollout audit waveform peaks, freeze, bounce and CLI review. If unsupported, keep that workflow on the resident path with explicit budget checks.

## Verification

```sh
cargo test --locked -p rizz-engine -p rizz-media
cargo test --locked -p rizz-engine --test rt_safety --test routing_time --test transport
cargo test --locked -p rizzdaw -p rizzdaw-cli
```

Add isolated index, scheduler and stream suites to these runs. Exercise 64, 256, 480, 512 and 4096 frames, real and simulated clock evidence separately. Revert each capability by selecting the existing path on a newly prepared plan after outstanding work returns. Preserve the source media and old project readers.
