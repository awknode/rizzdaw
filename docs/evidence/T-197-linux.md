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
