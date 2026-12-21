# Rack macro lanes in Rune — research notes

Wave: `task/rune-w3-lanes`. These notes were written before implementation.

## NL1 data and engine semantics

- `crates/rizz-engine/src/rack/macro_lanes.rs` stores lanes in the track
  passthrough key `org.rizzdaw.rack-macro-lanes`, version 1. A lane target is
  exactly `rack.macro.1` through `rack.macro.8`; there is at most one lane per
  macro and at most eight lanes. Each lane has 1–4096 strictly increasing
  points. Macro values are normalized to `0.0..=1.0`; negative ticks and NaN or
  out-of-range values are rejected. Unknown passthrough fields are preserved by
  `Lanes::apply`, but malformed existing lane data makes the extension read-only.
- Points use the shared Flow automation model in
  `crates/rizz-engine/src/automation.rs`: `{ tick, value, shape }`, where the
  shape belongs to the segment leaving the point. Shapes are Step, Linear and
  Curved (smoothstep). Evaluation holds the last value after the final point;
  before the first point there is no lane value.
- `macro_lanes::compile` converts tick anchors to sample anchors with the plan's
  tempo map and captures the manual macro as fallback. During plan transition,
  tick anchors can be evaluated through the previous tempo map. Playback is
  sample-accurate and allocation-free.
- `crates/rizz-engine/tests/macro_lanes.rs` proves the audio semantic: a lane on
  a mapped macro drives mapped processor parameters exactly as the corresponding
  manual macro positions do, across block sizes and through plug-in-delay
  compensation. If every mapping disappears the lane is dormant but preserved;
  restoring the mapping restores evaluation.
- `RenderPlan::preview_macro` in
  `crates/rizz-engine/src/modulators/inserts.rs` is the live-performance hook
  available to a UI. It is a quarter-second renewable monitor lease over the
  lane base. It never writes document data. Important limitation: it only reaches
  bindings that already have macro-lane playback, so recording must start from an
  existing lane point rather than from a completely empty lane.
- M2/M7 modulation composition is visible in `Controls::apply`
  (`crates/rizz-engine/src/modulators/inserts.rs`): the macro lane supplies the
  base; modulator outputs are then written as offsets and the rack mapping is
  resolved from the summed normalized value. Thus a write pass must record the
  manual/base macro value, never the modulated result. M7 rate patterns only
  affect the modulator source timing; they do not change lane storage or point
  editing semantics.

## NL1 write-pass semantics

`apps/rizzdaw/src/session/rack/lanes.rs` is the reference implementation:

- Modes are Read, Touch, Latch and Write.
- Write arms while playing even without a touch. Touch requires contact. Latch
  starts on contact and then continues after release. Stop, rewinding inside the
  pass, or returning to Read finishes the pass.
- Flat holds are collapsed to endpoints while recording.
- Commit punches only the recorded tick range into the original lane. Existing
  points inside the range are replaced. Guard points just outside the range
  restore the original curve, then the recorded points are inserted.
- A completed pass is one history entry; discarding a pass writes nothing.
  Reopening the project resets transient pass state to Read.

## Existing Rune automation infrastructure

`experimental/rune/src/studio/automation.rs` already implements the interaction
pattern this wave should extend rather than reinvent:

- lane selection in a left column, graph editing on the right;
- click/drag graph points locally during a drag, then one controller edit on
  release;
- range/zoom/playhead controls;
- shape, delete, and ±1-tick keyboard-reachable buttons for a selected point;
- Touch/Latch/Write pass state, retry/discard failure recovery, a draggable
  write-value strip, and monitor lease renewal in `poll`.

`experimental/rune/src/controller/automation.rs` resolves ownership, lock and
unknown-metadata guards on every commit, applies the passthrough update as one
document replacement, rebuilds audio first, and only then pushes one undo entry.
Rack macro lanes need an analogous controller path because the generic effect
lane model is keyed by device/parameter rather than `rack.macro.N`.

## Rune framework support

The pinned framework checkout (`rune` rev `be411453`) has no ready-made DAW
automation-lane widget. The useful primitives are the ones already used by the
automation editor:

- `canvas`/`Shape` for grid lines, curves, point handles and a playback marker;
- `El::on_drag` with `Phase::{Down, Move, Up}` and cancellation for local
  gesture state;
- `El::absolute` and clipping for overlays/markers;
- `Live`/`live_offset` for low-cost playback-synced arrangement motion. The
  arrangement uses this for its playhead; a 24 ms-polled canvas marker is enough
  in the automation page because the page already repaints during playback;
- `role`, `label`, `focusable`, `focus_ring` and button controls for keyboard
  and assistive-technology access.

## Scope decision

Implement offline lane CRUD/editing and live Write/Touch/Latch capture. Live
capture is feasible because Rune can reach `RenderPlan::preview_macro` through a
new controller method. The honest limitation is product-surface scope, not an
engine gap: Rune does not yet expose the rack's eight performance macro knobs in
its Devices/Mixer surfaces, so this wave's write strip is the capture control.
It records the base value through the lane monitor path. A later rack-control
surface can reuse the same pass/controller APIs without changing storage.
