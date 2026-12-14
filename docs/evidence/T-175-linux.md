# T-175 · 0.8.2 Groove · Linux development evidence

Scope: piano roll creative editing for R-P2-02. See the [workflow](../groove.md).
All transforms and painting run in the application editor. Preview uses a
temporary MIDI studio with the proposed pattern and the existing offline synth
or sampler. Only an explicit commit enters normal pattern history (256 entries)
and draft synchronization. A velocity stroke uses the existing drag transaction.
No engine, document schema, audio callback, dependency or workspace changes.

## Design checks

- [MIDI Association message summary](https://midi.org/summary-of-midi-1-0-messages):
  note numbers and velocity use seven-bit fields. Preserve nonzero attack
  velocity, positive gates and exact tick endpoints. Continuous controls,
  pressure and bend are different messages and do not fit the current pattern.
- Editing practice: keep an explicit scope, preserve simultaneous attacks by
  default, show the original alongside the proposal, audition before replacing,
  and group a gesture into one undo. Chance and humanization use fixed integer
  draws so audition, commit and replay agree. No per-loop randomness.
- Eight tests in `apps/rizzdaw/src/midi/roll/groove/tests.rs` cover reverse
  painting and page boundaries, swing math and linked jitter, seeded probability,
  scoped timing, ramp and repeat endpoints, pickup conflicts, harmony/strum/arp,
  range and capacity rejection, stale proposals, and the panel's cancel,
  preview/render, commit, restore and undo/redo path.

## Checks actually run

From `rizzdaw-wt/next-groove` on Linux with the pre-existing local Cargo patch:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/n175 CARGO_BUILD_JOBS=1 cargo check --locked -p rizzdaw --lib
bash /tmp/opencode/rd-env rustfmt --edition 2024 --check apps/rizzdaw/src/midi.rs apps/rizzdaw/src/studio.rs
```

Both exited 0. Cargo reported existing unused workspace dependencies `anyhow`,
`clap-sys`, `raw-window-handle` and `realfft`. The local manifest and lock
patch are excluded from the commit. Library check only per integration budget:
tests were authored but **not compiled or executed** here. No desktop run,
listening test, clippy, Windows gate or hardware verification in this worktree.

Integration follow-up: run the MIDI and Studio tests, check a short dock's
Edit menu and a full-height toolbar, audition with both synth and sampler,
then commit, update a timeline clip, save and reopen. Confirm Cancel, Undo and
Redo against the pre-edit notes and review the borrowed-draft warning.
