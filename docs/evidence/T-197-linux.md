# T-197 · Native stretch workers (M3)

Linux static handoff, `task/T-197-M3`, base `9ab2d76`, tests `f2d924b`,
implementation `08562c7`. The coordinator reported the earlier [eight reference
fixtures](T-197-fixtures-linux.md) passed integration. This revision changes
those tests and the worker; combined-tree execution is pending.

## Required desktop connections

In `apps/rizzdaw/src/session.rs` (desktop integration owner):

1. Supply `Session::paged_source(&self, id: rizz_core::MediaId) -> Option<rizz_media::stream::Source>`
   and `pub(crate) fn paged_generation(&self) -> u64`. Lookup clones an already
   verified handle without I/O. Change generation on invalidation/rebinding,
   including a same-ID relink. Do not return an obsolete resident cache entry
   while the replacement loads.
2. In `Session::stretch`, keep the existing lock checks and replace the final
   `self.media.stretch(...)` expression with `self.stretch_request(request)`.
3. In `Session::begin_frame`, keep `self.stretch_panel.begin_frame()` and call
   `self.refresh_stretch();` immediately **before** `self.media.poll(...)`,
   after processing binding updates. This fences prints even with the panel
   closed. Both methods are implemented in `session/stretch.rs`.

This lease excludes `session.rs` and import wiring. The branch requires these
connections before building. No new dependency, public contract or schema.

## Worker and publication

- Estimate, dry preview, arrangement stretch and advanced print share the
  original native rate and absolute tick endpoints. Resident input passes
  directly to the existing DSP at its original offset. Paged input verifies
  the saved BLAKE3, rate, channel count and length, copies only the valid
  intersection, then supplies offset zero and the original logical length.
  `process` still pads before reverse. Estimate reads up to 30 seconds; dry
  playback takes at most 12 seconds **after** transformation.
- Each active paged worker uses one M1 page (65,536 bytes) and 128 KiB reader
  scratch. Budget these alongside M2 pools, including concurrent print and
  preview. The additional valid trim is bounded by 16 million frames per
  channel (128 MB for stereo f32), separate from existing DSP/output buffers.
  No RSS measurement. No filesystem call from source lookup or plan execution.
- A final ready-page hit rechecks M1 binding metadata after DSP/write, without
  another PCM read. M1's metadata-preserving rewrite limitation applies. A
  later filesystem edit needs desktop invalidation or saved-hash verification
  on reopen. The worker cannot preempt blocked I/O or an in-progress DSP call.
- Preview Stop disconnects the worker and suppresses late results. Selection,
  track, clip, media, tempo and generation invalidate the panel target. Only
  the queued print owns its cancellation ticket. Stop, reset or a stale
  generation revokes it; commit rechecks ticket, editability, clip, media and
  tempo. Rejection uses existing cache eviction and `Unpublished` cleanup.
  Rollback: drain workers, resolve resident sources and rebuild the plan.

## Checks

Exit 0 each; the Windows comparison showed no differences on these production
paths before this change:

```sh
git diff --stat e4dadca 9ab2d76 -- apps/rizzdaw/src/media/stretch.rs apps/rizzdaw/src/session/stretch.rs apps/rizzdaw/src/session/stretch/listen.rs crates/rizz-media/src/stretch.rs
env PATH="$HOME/.cargo/bin:$PATH" rustfmt --edition 2024 --check --config skip_children=true apps/rizzdaw/src/media/stretch.rs apps/rizzdaw/src/media/stretch/native.rs apps/rizzdaw/src/media/stretch/tests.rs apps/rizzdaw/src/media/stretch/tests/native_range.rs apps/rizzdaw/src/session/stretch.rs apps/rizzdaw/src/session/stretch/listen.rs
git diff --check
git diff --cached --check
```

Run `cargo test --locked -p rizzdaw --lib stretch:: -- --test-threads=1` after
wiring. Added cases cover paged print without a native cache, undo/redo and
collect/reopen after removing original paths, late cancellation, tempo and
generation changes, replacement during processing, wrong same-shape content,
and preview length/channel mapping. Verify the actual desktop opt-in path and
generation updates separately; worker tests inject real M1 handles directly.
No Cargo, clippy, platform gates, physical audition or memory profiling run
in this assignment. Broader consumer audits and independent review pending.

## Review repairs on combined desktop · 2026-12-14

Base `f997ce1` contains the desktop connections above. Regression tests first
(`c5c0b39`), implementation and reset/shutdown cleanup test `35b1ed9`.

- `Media::poll` passes the live `audio.pages.generation` to `Edit::commit`.
  Refresh still saves work, but an earlier rebind in the same poll can no
  longer race the final check. The test queues both results before one tick
  and requires a changed generation, unchanged document/history and no WAV.
- `Media` owns one print slot and one analysis/preview slot across project
  resets. A slot refuses reuse until the old worker finishes and is joined.
  Reset cancels publication without waiting. A regression holds both slots
  with channels across open, requires refusal, releases them and retries.
  At most two M3 page buffers (128 KiB PCM total) and two reader scratch
  buffers (256 KiB total) can coexist per desktop, plus the previously
  described trim and DSP allocations. No RSS or throughput claim.
- The stretch worker retains the exclusive `Unpublished` guard. A one-shot
  result relay satisfies the existing batch join interface via a zero-capacity
  channel. Only a successful final edit sends a nonblocking acknowledgement
  (capacity one). Rejection, reset and shutdown disconnect it, so the worker
  removes the WAV. `pending()` counts retiring print work through cleanup;
  the reset/shutdown test verifies a ready print disappears while original
  bytes remain intact. Destination preparation still precedes cancellable DSP
  in the print worker. Final desktop teardown joins both slots and may wait
  for outstanding I/O. Filesystem removal remains best effort on OS errors.

Static checks (Linux, all exit 0):

```sh
env PATH="$HOME/.cargo/bin:$PATH" rustfmt --edition 2024 --check --config skip_children=true apps/rizzdaw/src/{media.rs,media/stretch.rs,media/stretch/workers.rs,media/stretch/tests.rs,media/stretch/tests/native_range.rs,session/stretch.rs,session/stretch/listen.rs}
git diff --check f997ce1
git diff --cached --check
```

No Cargo builds by assignment; neither red nor green execution claimed.
Coordinator: rerun `cargo test --locked -p rizzdaw --lib stretch:: -- --test-threads=1`
alongside desktop rebind tests on the merged candidate.

## Shared invalidation and queued cancellation · 2026-12-14

Base `3ab1795`, regressions `0014ac7`, repair `c0fb09e`.

- A paged print ticket retains a clone of its exact scan. `Source::is_invalidated`
  reads the existing shared latch with acquire ordering, without I/O. Refresh
  and commit check it alongside the generation, including just before the
  publication acknowledgement. Only changes already observed by a reader are
  visible this way. The regression invalidates a completed print from a second
  M1 pool, calls `Media::poll` directly without refresh and requires unchanged
  document, zero undo entries, no additional loaded path and no orphan WAV.
- Both Stop and stale refresh drop the publication sender as well as the
  ticket. The test withholds polling after each cancellation and requires the
  file owner to exit and remove the WAV while its batch is still queued.
- The blocked-worker test now checks that ordinary open refuses a dirty
  import, then simulates confirmation with `open_confirmed`. Both test gates
  have ten-second receive timeouts to bound teardown on failure.

Static checks on Linux (exit 0 each):

```sh
env PATH="$HOME/.cargo/bin:$PATH" rustfmt --edition 2024 --check --config skip_children=true apps/rizzdaw/src/media/stretch.rs apps/rizzdaw/src/media/stretch/tests.rs crates/rizz-media/src/stream/wav.rs
git diff --check 3ab1795
```

No Cargo invocation. Coordinator to verify the stretch and M1 stream suites
in the combined tree using the existing target.

## Listen worker invalidation · 2026-12-14

Base `b649d98`, regressions `6b9395d`, repair `03b56d9`. Preview and analysis
retain the exact M1 scan through publication. A shared invalidation stops the
preview on its next worker check, including during the natural device tail.
The monitor polls at 15 ms; this is not a device-stop latency guarantee.
`Job::finish` checks the latch after joining, and the panel clears cached
estimates for an invalidated binding. These checks require no filesystem I/O.

The two new cases generate 96,000 mono PCM16 frames at 48 kHz with four
240-frame pulses spaced 24,000 frames apart. One checks 120 BPM before
invalidating a second completed estimate. The other drives the preview
monitor with a simulated continuing output. Both use a separate M1 pool to
detect a truncated file without advancing the session generation.

Linux static checks, exit 0 each:

```sh
env PATH="$HOME/.cargo/bin:$PATH" rustfmt --edition 2024 --check --config skip_children=true apps/rizzdaw/src/session/stretch.rs apps/rizzdaw/src/session/stretch/listen.rs
git diff --check b649d98
```

No Cargo or physical playback run here. Combined-tree command for the
coordinator: `cargo test --locked -p rizzdaw --lib session::stretch::listen`.

## Device-start validity check · 2026-12-14

Base `6d2c37c`, regression `2b0130c`, repair `aeb9cb4`. Stretch now passes its
worker cancellation and shared-scan predicate to `Audition::play_if`. After
conversion and speaker construction, the worker checks that predicate directly
before `device::Stream::play`. Cancellation drops the paused stream on the
worker. The predicate never enters the callback. Existing `Audition::play`
callers retain unconditional startup. The running monitor handles invalidation
after the final check; the check and device start are not atomic.

`invalidation_during_speaker_setup_prevents_device_start` uses real 44.1 → 48 kHz
conversion (441 → 480 stereo frames). A stub speaker optionally invalidates
the request during construction. Assertions require zero starts and release of
the converted frames on cancellation, and exactly one start for valid input.

Linux static checks, exit 0 each:

```sh
env PATH="$HOME/.cargo/bin:$PATH" rustfmt --edition 2024 --check --config skip_children=true apps/rizzdaw/src/capture/preview.rs apps/rizzdaw/src/session/stretch/listen.rs
git diff --check 6d2c37c
```

No Cargo or physical playback run here. Coordinator: `cargo test --locked -p rizzdaw --lib -- capture::preview session::stretch::listen`.
