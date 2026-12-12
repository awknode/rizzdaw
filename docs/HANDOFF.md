# HANDOFF — resuming RizzDAW development

This is the brief for the next development session. Read `AGENTS.md` first,
then this file, then `docs/STATUS.md`.

## Where we are

Waves 1 and 2a are complete and merged: every crate exists, all subsystem
tests pass, the CLI renders real projects offline, and the full verification
gate is green. **The one thing that does not exist yet is the actual
application** — there is no `rizzdaw.exe` you can open, drop audio into, and
press play on. That is task **T-22**, and it is strictly an integration task:
all the pieces are built and tested.

## The next wave (recommended parallel plan)

These four tasks are designed to run **in parallel** in separate worktrees:

1. **T-22 — application wiring** (the critical path; do this FIRST and alone
   if you only run one agent). Owns `apps/rizzdaw/`. Wire, per SPEC §11:
   - adopt T-20's stable-ID `UiModel` as the single app-state projection;
   - document load/save through `rizz-persist` **threading `Extensions`
     through every save path** (CR-002 — dropping it loses user data);
   - `PluginHostService` on the UI thread: scan startup, `poll()` once per
     frame, `restore_instances_from_document` after load,
     `capture_states_into_document` before save, the restart workflow for
     latency changes (exact sequence in the T-23 handoff, reproduced in
     §"Key integration recipes" below);
   - engine install: `compile` once, then always `recompile` for edits so
     plugin processors carry over;
   - audio device lifecycle through `rizz-audio-io` including device-loss
     recovery UX;
   - undo wiring: `EditCommand`s from views, gesture coalescing, plugin-state
     500 ms quiet-period debounce from `StateDirty` events;
   - autosave timer, crash-recovery prompt, collect-and-save dialog.
2. **T-30 — end-to-end journeys** (owns `tests/journeys/`). Depends on T-22's
   app existing; can start against the CLI immediately and extend.
3. **T-34 — CR-002 passthrough fields** (owns `rizz-core` passthrough +
   `rizz-persist` mapping). Mechanical but touches contracts — must merge
   BEFORE T-22 finalizes save wiring, or T-22 must use the `Extensions` API.
   Decide ordering explicitly.
4. **T-33 — visual review prep** or **T-31 perf baseline harness** can also
   start in parallel since both only need the CLI + UI harnesses.

T-32 (independent review) should run after T-22 merges.

## Key integration recipes (do not rediscover these)

### Plugin latency/restart workflow (from T-23, required for correct PDC)

A normal recompile does NOT update latency for a carried processor. On
`RestartRequested`/`LatencyChanged`:

1. call `restart_instance(instance)`;
2. if `PendingRetirement`: recompile a transitional document built with
   `without_plugin_instances(&document, [instance])`, install it, keep
   polling;
3. on `RestartReady` event: recompile/install the full document.

### Engine/plugin ownership rules

- Always `recompile` (not fresh `compile`) for ordinary edits — carry-over
  keeps plugin processors alive; a fresh compile while a processor is checked
  out yields pass-through + a warning.
- `PluginInstance`s live and die on the UI thread only (CR-001). Processors
  are `Send` and move into render plans.
- Shutdown order: uninstall plans → drain retirement collector → `poll()`
  until `checked_out_instances()` is empty → drop the host service.

### CLI as a reference implementation

`apps/rizzdaw-cli/src/project.rs` is a working minimal integration: document
load → media import → compile → render. Read it before writing the app's
equivalent path. T-23's host-service integration tests
(`crates/rizz-plugin-clap/tests/host_service.rs`) are the equivalent
reference for plugin lifecycle.

## Process reminders

- Parallel agents: one git worktree each (`git worktree add
  ../rizzdaw-wt/<TASK> -b task/<TASK>`), strict path ownership, incremental
  commits, structured handoff per SPEC §10.5.
- Merge order matters: anything touching `rizz-core` contracts (T-34) merges
  before dependents re-base. Regenerate `Cargo.lock` after each merge rather
  than hand-resolving it.
- 4 concurrent agents has worked well; more risks model rate limits.
- The full gate must pass on `main` after every merge:
  `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`

## Definition of done for the prototype

SPEC §11 gates: all seven end-to-end journeys pass (including kill-mid-save
recovery), performance baseline within budget, independent review findings
addressed, visual review approved. Then the prototype is done and Phases 2–5
(sandboxed plugins, MIDI/recording, render-ahead, NAM/convolution, VST3/LV2,
project history, WASM extensions, macOS/Linux) begin.
