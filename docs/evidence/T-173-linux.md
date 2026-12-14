# T-173 · Flow arrangement tools · Linux

Implementation: `41215d8` on `task/T-173-arrange`. Desktop entry point:
`Session::arrange_ui(&mut self, ui: &mut egui::Ui)` in
`apps/rizzdaw/src/session/arrange/panel.rs`. The host supplies the window.
See [controls and limits](../flow-arrange.md).

## Design and scope

Reviewed SPEC §§0.2, 2–4, 6, 10, STATUS, CR-002, the existing arrangement
model and public editing guidance on [fixed-edge slip](https://manual.ardour.org/editing/editing-regions-and-selections/move-region-contents),
[ripple scope](https://manual.ardour.org/ardours-interface/the-toolbox) and
[overlap layers](https://manual.ardour.org/editing-and-arranging/create-region-fades-and-crossfades).
Flow keeps slip inside source bounds and makes ripple explicit per affected
track. Existing RizzDAW pair transitions, folders and cue actions handle the
persisted edits. No renderer, dependency or format changes.

Commands stage on immutable snapshots; the offset-only replacement retains
the full equal-start layer order. Track copying stages the chain and opaque
metadata on a cloned controller and checks the graph before publishing.
Unknown device fields cannot be written by `AddDevice`, so copying such a
track fails without dropping the fields. On load, the session removes the
redundant crossfade side-map entry so it cannot resurrect a removed blend.
The snapshot retains the value for undo and future saves.

## Checks actually run

- `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/n173 CARGO_BUILD_JOBS=1 cargo check --locked -p rizzdaw --lib`
  passed, including a final rerun after formatting. A concurrent invocation
  timed out waiting for the first build's target lock. Warnings: four unused
  workspace dependencies and dead code pending the integrator's window call.
  Used the supplied local workspace patch; only this task's target was removed.
- `bash /tmp/opencode/rd-env rustfmt --edition 2024 --check apps/rizzdaw/src/session/arrange.rs`
  passed. `git diff --cached --check` passed for implementation and tests.

No test builds by assignment (disk limit, sparse checkout). Added five
`session::arrange::tests` covering ripple union/rejection and undo, native-rate
slip and layering, partial snap and atomic gain/fades, independent device and
route copying, and crossfade removal after reopen. These tests have not been
compiled or run here. Integrated desktop tests, clippy, Windows gate, visual
inspection, live plugin restoration and listening remain with integration.

Suggested desktop check: shift-select on two tracks, compare the move readout
with and without Alt, undo a ripple, then slip a trimmed clip. Duplicate a
routed source, check its new Mix Map card, undo and redo. Save with a blend,
marker, section and folder. Reopen, remove the blend, save and reopen again.
Confirm the cues and folder persist while the blend stays removed.
