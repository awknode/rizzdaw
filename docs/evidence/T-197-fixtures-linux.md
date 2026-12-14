# T-197 · M3 native range fixtures (Linux prep)

Base `04f3411`, tests `19741ec`, branch `task/T-197-M3`. **Execution pending**
on the combined tree. M2 review is open. The only registration is under the
existing `#[cfg(test)]` stretch tests. No runtime switch or dependency change.

## Eight reference cases

`apps/rizzdaw/src/media/stretch/tests/native_range.rs` generates disposable
Float32 WAVs in `Staging`. The test thread manually pumps the [M1 reader](T-185-linux.md)
with one slot and depth one. Each cold request must advance to a new page;
the test copies native planes, releasing each lease before the next request.
The independent reference uses the full resident decoder and existing `Edit`.

- Stereo, 44,100 Hz, 24,613 frames: left `(i+1)/32768`, right negative reversed
  left. At 120 BPM ticks 16, 416 and 616 round to 368, 9,555 and 14,149.
  Thus a 150% print reads `[8189,17376)` once across pages 0–2, rebases to
  frame zero and produces 13,781 frames. Compare both input planes exactly
  and the full printed WAV BLAKE3 against resident `Edit::render`.
- At offset 24,573 only 40 frames remain. Require 9,147 zeros after them
  (before them when reversed); reject a start at EOF. Separately check the
  16-million-frame input and output limits before any padded allocation.
- At 48 kHz engine rate require `Fallback::Resample`, verify the resident
  import hash and keep the 44.1 kHz trim even with a device-rate buffer.
- Mono, 48 kHz: four 240-frame pulses at half scale spaced 24,000 frames
  apart after 8,189 silent frames. Require 120 BPM and resident estimate parity.
- Three faults between `Reader::step` and `PagePool::poll`: remove the file
  or replace it with a different valid WAV on page 1, or invalidate on the
  final page. Require `NotFound`, `Changed` (also on saved-hash reopen) or
  `Cancelled`, respectively. No sleeps, partial success or silence on error.

## Minimal wiring proposal after M2 acceptance

1. Have the app resolver supply a cloneable private native handle (resident
   `Arc<DecodedBuffer>` or verified M1 `Source`) and binding generation for
   the document media ID. Snapshot metadata only on UI. Keep resident default
   and [CR-008](../changes/CR-008.md) fallback and budget checks.
2. Factor `Edit::range` over original rate and frame count. On the existing
   print/listen worker fetch just the valid intersection once, reserving one
   page from the shared budget for paged reads. Pass offset zero and the
   **requested** input/output lengths to `process`; let it pad before reverse.
   Give `estimate` at most 30 seconds of real input. Cap audition at 12 seconds
   of transformed output; truncating the source first would change reverse.
3. Check cancellation between pages and before playback, publishing estimates
   or accepting a print. Recheck clip, tempo, media identity and binding
   generation on completion. Reject stale work through existing `Unpublished`
   cleanup before any edit. Preserve the single undo gesture. Keep unsupported
   consumers resident until audited. Roll back by selecting resident after drain.

## Checks

Linux, exit 0 each:

```sh
env PATH="$HOME/.cargo/bin:$PATH" rustfmt --edition 2024 --check --config skip_children=true apps/rizzdaw/src/media/stretch/tests.rs apps/rizzdaw/src/media/stretch/tests/native_range.rs
git diff --check
git diff --cached --check
```

Coordinator to run `cargo test --locked -p rizzdaw --lib media::stretch::tests::native_range -- --nocapture --test-threads=1`
and record counts and printed fixture hashes. No Cargo builds or scripts in this
resource-limited assignment. Production worker integration, UI cancellation and
stale edit handling, audition, undo/redo, collect/reopen journeys, Windows,
hardware, memory measurements and independent review remain pending.
