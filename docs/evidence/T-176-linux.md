# T-176 · Rizz Rack · Linux worktree evidence

Branch `task/T-176-rack`, sparse worktree, local integrator Cargo patch.
The UI entry point is `Session::rack_ui(&mut self, &mut egui::Ui)`; embed in
a scrollable panel. The engine's private `music_rack` module expands the
document before the existing `compile`/`recompile` paths. No new audio callback
path or plugin loading mechanism. [Usage and limits](../rizz-rack.md).

## Checks

* `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/n176 CARGO_BUILD_JOBS=1 cargo check --locked -p rizzdaw --lib` — passed. Warnings for four unused workspace dependencies and uncalled rack UI pending integration. A duplicate attempt timed out waiting for the original build lock; the original finished successfully.
* `bash /tmp/opencode/rd-env rustfmt --edition 2024 --config skip_children=true crates/rizz-engine/src/{lib,music_rack,mix}.rs apps/rizzdaw/src/session.rs apps/rizzdaw/src/session/{rack,freeze}.rs apps/rizzdaw/src/session/rack/*.rs` — formatted the touched Rust files.
* Added `session::rack::tests` covering factory preset round trips, rejected
  unknown fields, invalid mappings, undo/redo, opaque sibling retention,
  save/reopen/removal, real offline audio at split boundaries, parallel sums,
  block-size invariance and an inverse multi-target macro. **Not run here**:
  test builds, integration UI, clippy, the Windows gate, hardware playback and
  allocation instrumentation. This worktree was limited to the library check.

## Design research

Reviewed public region semantics for [numeric key ranges](https://sfzformat.com/opcodes/lokey/)
and [inclusive velocity zones](https://sfzformat.com/opcodes/lovel/). Used
numeric MIDI keys to avoid octave naming ambiguity and excluded velocity zero.
Mappings use RizzDAW's `ParamDesc` normalization and parameter validation;
the mixer supplies parallel summing, delay compensation and automation.
No external file format or factory content imported. I did not access forbidden
sources (§0.2).
