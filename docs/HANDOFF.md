# HANDOFF — resuming RizzDAW development

This is the brief for the next development session. Read `AGENTS.md` first,
then this file, then `docs/STATUS.md`.

## Where we are (2026-12-12)

`main` at `4d6f776` is Wave 2a. The native app, contract work, journeys,
benchmarks and Linux preflight are on separate task branches. **Resume the
existing worktrees.** Use `git worktree list` first. In a fresh clone, fetch
the branches and use `git worktree add ../rizzdaw-wt/T-34 -b task/T-34
origin/task/T-34` for each missing task, substituting its ID. Check the
current branch against [STATUS.md](STATUS.md) and the branch-specific
evidence before resuming. The instructions below describe the development
branches; a checkout of this documentation alone does not include their code.

[Wave 3](WAVE3.md) uses development snapshots of these inputs. Resume T-32,
T-33 and T-35 through T-43 in their own worktrees. Exclude the setup commits
listed under [Integration checks](WAVE3.md#integration-checks) when rebasing.
See the [combined Linux runs](evidence/wave3-linux.md) for tested revisions,
and the [second review](evidence/T-32-rt-followup.md) for follow-up cases.

## Windows integration queue

Use Windows 10/11 x64, MSVC, Rust 1.100.1, Windows PowerShell and cargo-deny
0.22.3. Keep `UPDATE_SNAPSHOTS` unset. Run the gate on the base, on each
reviewed candidate **before merge**, and on `main` after each merge:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
if ($LASTEXITCODE -ne 0) { throw 'Stop integration and review the failing check' }
```

Record the commit, output and any unverified hardware steps. Rebase each
dependent task on green `main` before its candidate gate. Regenerate the lock
with Cargo after each merge; do not hand-resolve it. A green candidate must
be reviewed again if its contents change.

1. `task/T-34`: review CR-002, run `cargo test -p rizz-core` and
   `cargo test -p rizz-persist --features fault-injection`. Merge first.
2. `task/T-22`: rebase after T-34. Build the CLI and test plugin first, then
   `cargo test -p rizzdaw -- --include-ignored`. Verify null and physical
   output, device reconnect, and shutdown with a CLAP instance checked out.
3. `task/T-30`: rebase on the integrated app. Follow `tests/journeys/README.md`
   and `MANUAL.md`. Record results for J-1..7 in `docs/evidence/T-30.md`.
4. `task/T-31`: run `docs/evidence/T-31.md` on the reference laptop with
   background builds stopped. The standalone journey and performance packages
   are outside `cargo test --workspace`.
5. `task/L-PRE`: check the Linux preflight and verify native Win32 plugin
   teardown. Reconcile these docs with the actual merged revisions last.

## Build a Wave 3 preview without merging

Start from `docs/linux-handoff` in a full clone with the task history fetched,
or use the `docs` worktree from the offline transfer. Run this from that
checkout with Git and Python 3. The destination must be new:

```sh
python3 scripts/wave3-preview.py ../preview-test
cd ../preview-test
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
cargo run --locked -p rizzdaw -- --null-audio
```

On Windows use `py -3` in place of `python3`. The helper applies pinned task
patches in a temporary index and verifies the expected Git tree before it
creates the detached worktree. The differences from its base are intentional.
Use the original worktrees to make changes. Use the full Windows gate on
each actual branch candidate, after rebasing on the green prerequisites.

## Earlier Linux integration checks without merging

The pinned toolchain supports a native Linux host. See `docs/linux-development.md`
on `task/L-PRE` for prerequisites. Use a fresh scratch worktree after fetching
the task branches; these commands overlay files without rewriting task history.
Run from the repository root. These pins include the corrected dock demo and
the real-app journey suite.

```bash
git worktree add --detach ../rizzdaw-wt/check-copy 913019f
cd ../rizzdaw-wt/check-copy
git restore --worktree --source=046dbaa -- Cargo.lock apps/rizzdaw crates/rizz-ui/src/app_shell/{docks,transport}.rs crates/rizz-ui/src/model/mock.rs crates/rizz-ui/tests/shell.rs
git restore --worktree --source=b76df34 -- crates/rizz-plugin-clap/src/instance.rs crates/rizz-plugin/src/paths.rs scripts/check-linux.sh docs/linux-development.md
git restore --worktree --source=a7d7d3b -- tests/journeys docs/evidence/T-30.md
git restore --worktree --source=4292d40 -- benches/perf docs/evidence/T-31.md
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
cargo test --locked -p rizzdaw -- --include-ignored
cp Cargo.lock tests/journeys/Cargo.lock
cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture
xvfb-run -a bash scripts/check-linux.sh
```

For interactive use, run `cargo run --locked -p rizzdaw -- --null-audio`
on a desktop with Vulkan support. `--dev-gallery` enables development UI.
Null audio cannot confirm physical playback. Treat the Linux preflight as
diagnostic evidence; it cannot authorize a merge.

## Review checklist for the existing implementation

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
2. **T-30** — verify the real `RizzApp` harness as well as the CLI checks.
   Killing a persistence writer alone does not exercise the recovery prompt.
3. **T-34** — ensure split, duplicate, paste and undo preserve unknown fields;
   verify the newer-schema write guard even with the side data discarded.
4. **T-31** — distinguish null-timer resynchronizations from engine overruns
   and software-renderer timings from physical GPU measurements.

T-32's first review covers the frozen preview. Recheck findings on the
integrated T-22 revision and review subsequent changes before closing G-3.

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
