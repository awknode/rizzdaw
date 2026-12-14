# T-194 · engine M2 (Linux)

Base `20a7ff4`, including M1 `125de35`, under [CR-008](../changes/CR-008.md).

## Research and failure

The existing provider can supply only a complete, plan-lifetime planar slice.
Skipping a temporarily unavailable clip would unmask the previous layer, and
the current infallible offline driver could export the resulting hole. The
new tests require the real `scan` reader, a distinct paged provider result,
an intentionally stalled live worker and a fallible export path.

- M1 `stream/pool.rs`: `request` can touch filesystem metadata even for a
  ready page. A `Lease` pins pool storage until dropped. Only `stereo()`
  and borrowed slices belong in the source loop. Use one manual reader
  (`step`, then `poll`) off RT so there is no channel wait in processing.
- [rtrb 0.4.1](https://docs.rs/rtrb/0.4.1/rtrb/) crate docs and pinned
  source: fixed-capacity wait-free SPSC; `push` returns ownership on full.
  Keep a return slot, never discard a failed push containing leases. Bound
  drains by the initial `slots()` snapshot. See also the public [callback
  guidance](https://www.portaudio.com/docs/v19-doxydocs/writing_a_callback.html).
- Engine `Transport::run` wraps only from before loop end. Worker windows
  must include source offsets and the wrapped head. Keep `render_clips`'s
  document pairing and authoritative overwrite order even on starvation.

## Engine handoff · 2026-12-14

Red `a5e7ee3`, implementation `b903a33`, `task/T-194-M2`. Independent review
pending. No file-format, core, dependency or application changes.

1. Resolve on an import worker via M1 `scan(path, rate, expected, progress)`.
   Supply the saved BLAKE3 on reopen. For `Selection::Resident(reason)` report
   the reason and use the regular verified resident path with its budget check.
   Propagate scan errors. For `Paged { source, peaks }`, keep the native peaks
   and return `Some(source.clone())` from the new defaulted method
   `MediaProvider::paged(&self, &MediaRef, u32) -> Option<rizz_media::stream::Source>`
   for that ID and rate only. Supply one stable binding per ID. The compiler
   checks hash, channels, frames and rates; a mismatch is an error. The choice
   takes precedence over `decoded` for fixed audio. Use ordinary `compile` or
   `recompile`, optionally `with_clip_index`, then `plan.has_paged_media()`.
2. Desktop: for each paged plan before sharing, on a non-RT thread call
   `let mut worker = rizz_engine::StreamWorker::prepare(&mut plan, pages, start_sample)?;`
   then submit the `Arc<RenderPlan>` normally. Pump `worker.step()?` regularly
   on that worker (e.g. sleep 1 ms between calls). `Ok(false)` means the plan
   was dropped. Keep serving predecessors until retired; release obsolete UI
   plan references too. On error surface the M1 reason, retire and rebuild.
   A worker failure disables paged contributions for this plan. Unprepared
   plans signal failure at first read. Inspect `plan.stream_stats()` for
   `missing_frames` (per source contribution), `queue_pressure`, `recoveries`
   (first complete touched block after starvation) and `failed`. The
   `worker.pool_stats()` snapshot includes PCM bytes and outstanding reads.
3. CLI/export: use `let mut renderer = rizz_engine::PagedRenderer::new(plan, block, pages)?;`
   with a fresh **owned** paged plan, no live worker. Optional
   `renderer.start_at(sample)`; then `renderer.render_into(left, right)?`
   with equal-length chunks. Disable document looping upstream for linear
   delivery. Never publish temporary output on error. Discard the renderer
   after failure. Missing media warnings, insufficient pages, failed reads,
   failed install or incomplete blocks fail explicitly. `OfflineRenderer::new`
   rejects paged plans; its resident-only replacement handle must not be
   used for streaming (misuse asserts outside processing).
4. Roll back by recompiling with resident-only providers. Keep native-buffer
   editing, stretch, analysis, review, print, freeze, bounce and collect on
   the resident path pending M3/app audit. No portable document changes.

### Bounds and fallback

One M1 pool per prepared plan, **shared across its clips**, depth one,
65,536 bytes per page. Live uses at most floor(pages/2) descriptors per
window, reserving the other half for a disjoint seek. Use e.g. 32 pages
for a small mix; 2 is legal but often too small. Account separately for
concurrent old/new plans and exports; the caller must limit total pages
across plans, e.g. 8 × 32 under 16 MiB. Heap overhead: one worker span per
paged clip, M1 descriptors and 128 KiB reader scratch per worker, source
indexes, and caller-owned peaks. Worker scans spans linearly. A 16,384-frame
lookahead includes the loop head. Large callbacks, unprimed jumps or a slow
worker can exhaust that window. Excess polyphony returns `Busy`; increase
budget within the cap or revert. Offline pins only the exact next block,
including wraps, up to the full configured budget, or fails before processing.

One ready window, one live return (two offline, including the consumed
window), one defensive holding slot, eight copy-only demands. Worker must
reclaim before issuing another window. A seek bumps the live epoch, stale
windows go back unused and the next corresponding worker read invalidates
the pool. A cold seek can miss until refill. Relink requires a fresh plan.
No claim of filesystem snapshots: M1's metadata-preserving rewrite caveat
still applies. Processing borrows page slices, searches sorted descriptors
once per span and applies the same gain/crossfade math to an absent source
as to zero PCM. No reader calls, waits, new unsafe code, allocation or lease
destruction in `process_block`. Window storage travels back via `rtrb` or
retires with the graph. Scope and DSP xrun counters are unchanged.

## Linux diagnostics

One release test process per duration on shared AMD EPYC 7742 VM, Linux
6.12.113+deb13-cloud-amd64, uncontrolled power and scheduler. Generated
stereo Float32 48 kHz WAV, one active track, 512 frames, no resident oracle
retained in these runs. BLAKE3 (1×, 10×):

```
5cba2fbec2f0c3331ca160983d5145bb1f53566d6ed11e821b9cfaf7cf57d0bb
1e7504cb4b1d317743fe2b1187ad1d353100dc6a8eddaece81f1a4f1ff3bd13b
```

|Frames|Scan / replay / 32 seeks / export (ms)|Cumulative process VmHWM at those boundaries (KiB)|Callback p50 / p95 / p99 / max (µs)|
|---:|---|---|---|
|256,000|6.88 / 40.67 / 5.33 / 42.86|4300 / 5904 / 5904 / 5916|10.49 / 44.28 / 642.53 / 16182.88|
|2,560,000|74.57 / 239.53 / 12.27 / 146.08|5352 / 6080 / 6084 / 6156|9.98 / 29.92 / 80.14 / 18398.93|

PCM budget held at **524,288 bytes** (8 pages), read high-water 1, 24 / 305
evictions, zero starvation, pressure or read failures. Index 1,024 / 10,016
bytes. RSS includes allocator, scan scratch, temporary peaks, schedule, test
binary and timings vector. Worker manually pumped between callbacks, including
a zero-frame transport boundary before each seek. Export includes compilation
and renders to reusable buffers without encoding. 500 / 5000 timed guarded
calls summed to 37.02 / 192.16 ms; both maxima exceed the 10.67 ms nominal
period. No physical stream or backend xrun measurement. These diagnostics do
not establish device safety or speedup. Raw output via `--nocapture` below;
temporary WAVs removed by the fixture.

## Commands and results

Prefix: `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/c194 CARGO_BUILD_JOBS=1 cargo`.
Existing unused workspace dependency warnings. Exit 0 unless specified.

- `test --locked -p rizz-engine --test stream_source -q`: red twice, exit 101
  for absent APIs; then 2/2 and 4/4 during development.
- `test --locked -p rizz-engine -p rizz-media -q`: 226 passed, 3 ignored,
  before the final additional threaded test. Includes native fixture builds.
- `test --locked -p rizz-engine --test rt_safety --test routing_time --test transport --test stream_source -q`:
  38 passed, two ignored RSS diagnostics. Includes final threaded handoff,
  deletion, missing preparation, stall (24,551 missing frames), recovery,
  replacement, seek invalidation, rejected truncation and over-budget block,
  generated stereo resident parity with offsets, mixed crossfade, short loops,
  random offline positions (seed 194), scan + index and 64/256/480/512/4096.
- `test --release --locked -p rizz-engine --test stream_source -q` and
  the `memory_1x` variant below initially exited 101 during compilation
  (shared /tmp full). Removed own partial `c194/release`; after space freed
  the suite passed 5, ignored 2, and the two diagnostics passed separately.
- `test --release --locked -p rizz-engine --test stream_source -q memory_1x -- --ignored --exact --nocapture`
  and same with `memory_10x`: 1 passed each, 6 filtered each. Also ran
  both without `--release` earlier: 1 passed each, 5 filtered each.
- `fmt -p rizz-engine`, `fmt -p rizz-engine -- --check`,
  `clippy --locked -p rizz-engine --all-targets -q -- -D warnings`,
  `git diff --check` and `git diff --check 20a7ff4..HEAD`: clean.

Engine-only assignment. App/CLI integration, native-buffer workflow audit,
Windows and workspace gates, persistence fault injection, licensed plugins,
physical hardware/listening, Q1/Q2 and combined capability acceptance pending.
