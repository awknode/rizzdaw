# HANDOFF — resuming RizzDAW development

This is the brief for the next development session. Read `AGENTS.md` first,
then this file, then `docs/STATUS.md`.

## Compose · pending native integration

Use the complete `preview/compose` branch above `v0.1.0`. Run the [Compose
acceptance session](compose.md#windows-acceptance-session), the check script,
persistence fault tests, GUI journeys and integration probes in a fresh
Windows MSVC checkout. Review native GPU changes before accepting any new
reference. Verify the inspector and overview with a closed folder, linked
drum updates, freeze, physical MIDI and count-in with a real audio device.
Keep the released tag intact. The development candidate includes the 0.1.0
website work; its public download should still point to the released ZIP.

## Signal — Windows-verified on main · 2026-12-12

**`main` now contains the complete Signal candidate** (Signal UI redesign +
Studio Flow + Timeline Takes on the Clip View integration) and is verified on
native Windows. Read the [Windows integration evidence](evidence/windows-signal-integration.md)
first — it records what was verified, the one fix made (website preview-branch
links), and the explicit deferrals.

**Resume here — the deferred items, in priority order:**

1. **Interactive recording verification** (deferred at the user's request
   mid-session): overdub-onto-existing-track workflow end-to-end, click-position
   alignment measurement through the app (the in-process duplex harness measured
   +116.16 ms round-trip, zero drift, in the previous cycle — repeat through the
   app's own pipeline), count-in variants (silent/audible), punch passes,
   session-take review interactions, device-disconnect during recording.
   The partial results already verified: recording onto the timeline lands
   "Take 1" on a new track at the correct position; xruns=0 on real hardware.
2. Spoken-word mic take at adequate level (mechanism proven; level was low).
3. R-PERF-04 formal 10-minute measurement.
4. Physical MIDI hardware, if any is ever connected.
5. Narrator/screen-reader walkthrough, scaled-display walkthrough.

The vendored cpal corrections (COM ownership + capture start-transient
suppression) and the `realtime` feature must be preserved in any future
rebase. All verification tooling lives in the repo: `scripts/check.ps1`,
`scripts/check-*.py` probes, `tests/journeys/`, the three
`crates/rizz-audio-io/examples/` diagnostic probes.

## Previous preview notes (superseded, kept for history)

## Signal preview · 2026-12-12

Use **`preview/signal`** for the complete candidate, including Timeline Takes `3dac88d`, Studio Flow `e43c036`, Clip View `da45e90`, Sessions `0b31b4b`, Workspace
`60f3aea` and [Night Market](../examples/night-market/README.md). It includes the
website `95c3420`, Link `ad3d509` and their predecessors. Do not merge
individual tasks. Test [Signal](signal.md) at 1024, 1280 and 1440 points wide,
including keyboard navigation, clearing search, generator copy, slice halving,
export rate matching and Agent Link consent. See [Linux results](evidence/signal-linux.md) for
tested workflows and limits. Walk through [Workspace](workspace.md) at
1280×720 and on a scaled high-DPI monitor. Check clip switching, editing,
dock/float transitions, file dialogs, focus and close during recording.
Check the [Clip View tasks](clip-view-design.md) with Night Market. Compare
notes, steps and waveforms at overview zoom and after a split, undo and
tempo change. Check text-field undo, retracting a Shift selection and
dropping a WAV behind a dialog with Explorer.
Capture a short take to a new lane, then right-click both a clip and a gap
on a track and overdub at each point. Check monitoring, cursor placement,
count-in cancellation, the live trace, undo, project reload, offset and
disconnection on real devices. Verify the drum layout in compact, floating
and expanded Studio, including step and row menu actions.
Test [Studio Flow](flow.md) with the US and a localized Windows keyboard,
including shortcut focus while editing text and dismissing context menus.
This candidate replays Studio Flow and Timeline Takes on the Windows-verified
Clip View baseline `231d716`. Fetch current `main` before integration; keep
the [capture fixes and diagnostics](evidence/windows-clip-view-integration.md).
Review the changed shortcut sheet on the Windows reference machine.

The Link wave portion was already Windows-verified on `main` (see [Windows evidence](evidence/link-windows.md)); the Workspace, Sessions and Clip View additions are now Windows-verified as well — see the [Windows integration evidence](evidence/windows-clip-view-integration.md) for gate results, the capture start-transient correction, recording alignment measurements and remaining hardware acceptance items (spoken-word mic take at adequate level, wired loopback at two buffer sizes, physical MIDI hardware, R-PERF-04 formal run).

1. On native Windows 10/11 x64 MSVC, build `cargo build --locked -p rizzdaw
   -p rizzdaw-cli -p rizz-test-plugin`. Run
   `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
   successfully **before any merge**, and again afterward. Review GPU diffs
   on the reference machine. Run the separate persistence fault suite and
   [16 journeys](../tests/journeys/README.md).
2. Run `py -3 scripts/check-link.py` plus `check-mcp.py`, `check-create.py`,
   `check-pulse.py`, `check-mix-map.py`, `check-live-midi.py` and
   `check-afterglow.py`. Check [Radio Walk](link.md) in the release folder.
3. Verify the native pairing picker, revocation, playback, pause and stop
   with [an installed MCP client](mcp.md). Follow the [acceptance session](studio-acceptance.md).
   Verify offset sign using a wired loopback at two buffer sizes. Listen to
   a trusted instrument print using four different levels over four bars.
4. Check the vendored CPAL correction against [Link Windows evidence](evidence/link-windows.md).
   Include performance, device disconnect and physical MIDI checks. Earlier
   preview notes follow.

## Pulse preview · 2026-12-12

The prior candidate **`preview/pulse`** includes Create
`1b81eae` and the subsequent integrated tasks. Do not layer individual
task branches onto it. See [Pulse evidence](evidence/pulse-linux.md).

1. On local Windows MSVC, build `cargo build --locked -p rizzdaw -p
   rizzdaw-cli -p rizz-test-plugin`. Before any merge run
   `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
   successfully. Repeat after integration. Keep GPU reference thresholds.
2. Run `py -3 scripts/check-pulse.py`, `py -3 scripts/check-mcp.py` and
   the Create checks below. Test the [Side Street recipe](pulse.md) from
   a clean release folder, including directories with spaces.
3. Review Studio Drums, Ideas and take picker at both reference sizes.
   Pick Lead in Afterglow Mix, choose **Ideas → Open filter → Save recipe…**
   and run `rizzdaw-cli plan examples/afterglow/Afterglow-Mix.rizz.json recipe.json`
   on the saved file. Check cancellation and protection of existing files.
   Print and recall a patch using a trusted instrument with state support.
   Test multi-pass recording on hardware, WASAPI ownership, device removal
   and the ten-minute playback benchmark. Backing synchronization and
   automatic latency calibration remain open.

## Create preview · 2026-12-12

The previous candidate was **`preview/create`**, based on Mix `f0c33b6`.
For its regression checks, see the [agent guide](agent-guide.md),
[MCP setup](mcp.md) and [integration evidence](evidence/create-linux.md).

1. Build the GUI, CLI and ordinary test plugin together with `cargo build
   --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin`. On Windows, run
   `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
   successfully before merging and again after integration.
2. On the local Windows machine, run `py -3 scripts/check-create.py` and
   `py -3 scripts/check-mcp.py`, the three older audio probes below, the
   fault-injection suite and all 15 standalone journeys. Check the CLI
   and packaged examples from paths containing spaces.
3. Use **MIDI Studio → Generate**, try each voice and progression, then
   apply, undo and restore an idea. Open the Moonrise project from the
   walkthrough. Select Lead in Mix Map, follow Filter during playback,
   then load the selected clip in MIDI Studio and change a note. Save a
   copy and inspect it with the CLI. Listen on physical hardware.

The following sections describe earlier candidates.

## Mix preview · 2026-12-12

**`preview/mix`** includes
Studio, Live `8f7350b` and the integrated Mix Map. Do not stack individual
task branches on this candidate. `main` remains at the verified Wave 3 baseline.

1. Build `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin`.
   Launch `cargo run --locked -p rizzdaw -- --mix-map examples/afterglow/Afterglow-Mix.rizz.json`.
   Follow the [listening and usability checks](mix-map-design.md#acceptance-session).
2. On local Windows MSVC, run `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
   successfully **before any merge**, and repeat after integration. Review the
   Studio-strip and palette changes on the reference GPU. Keep snapshot
   thresholds intact. See [Linux integration evidence](evidence/mix-linux.md).
3. Run `py -3 scripts/check-mix-map.py`, `py -3 scripts/check-live-midi.py`
   and `py -3 scripts/check-afterglow.py`, the standalone journeys, persistence
   fault injection, [Studio hardware checks](studio-acceptance.md) and the
   ten-minute device performance run. T-52 remains open for WASAPI review.

The sections below describe previous candidates.

## Live preview · 2026-12-12

`preview/live` includes
Studio and T-53 through T-63. Start with [Afterglow Live](../examples/afterglow/README.md)
and [Linux evidence](evidence/live-linux.md). Run the native Windows gate on
the candidate before integration. Test the [Studio acceptance session](studio-acceptance.md)
and the new CLI probe `py -3 scripts/check-live-midi.py`. Recheck physical
input timing, the Windows audio issues in T-52 and trusted third-party CLAP
instruments. The following section is historical.

## Studio preview · 2026-12-12

`preview/studio` builds on `main` at `6ea0dac`. Use **one** candidate
containing the complete stack. The `task/T-44` through `task/T-52` branches
are individual work packets, including some that require the corresponding
host changes. Do not merge them on top of the combined preview. The Studio
code has not passed the Windows merge gate yet.

1. Build and open [Afterglow](../examples/afterglow/README.md), then follow
   the [Studio guide](studio.md). Confirm the project still works on a copy.
2. Review the [engineering notes](studio-design.md) and the numbered evidence
   files. Check the outstanding issues in [STATUS](STATUS.md).
3. Follow [Studio acceptance](studio-acceptance.md) on Windows. Reconcile
   the lock with Cargo, run the native gate on the complete candidate before
   any merge and again after integration, then repeat the standalone journeys.
   Do not replace Windows snapshot references with Linux captures.

## Windows baseline · Waves 2 and 3

**Windows integration is complete.** All Wave 2 and Wave 3 branches are
merged into `main` and verified on the native Windows reference machine:
the six-stage gate passes, all 14 end-to-end journeys pass, the release
builds and packages cleanly, the application launches on null-audio and
real WASAPI output, and reference-machine performance budgets R-PERF-01,
02, 03 and 05 pass (R-PERF-04's strict device run remains). Full evidence:
[evidence/windows-integration.md](evidence/windows-integration.md).

What remains before the owner can accept the prototype (G-3/G-4/G-5):

1. **Manual acceptance on a quiet machine** — the human-in-the-loop items
   in `tests/journeys/MANUAL.md`: listening tests, physical device
   unplug/replug, native third-party CLAP editor interaction, and the
   strict R-PERF-04 ten-minute device playback at 48 kHz / 256 frames.
2. **Visual review** of the shipped UI for G-4, including clip handle and
   title clearance in the compact layout.
3. New-feature waves per `docs/SPEC.md` once acceptance lands.

## Historical integration record

The Linux team's integration procedure (rebase-per-branch excluding the
four synthetic setup snapshots, candidate gates before merge, post-merge
gates) was executed exactly as documented in the previous revision of this
file and in [WAVE3.md](WAVE3.md); none of the setup commits entered main.
The combined Wave 3 preview is no longer needed: main now contains
everything the preview had, modulo the Windows correction documented in
the evidence.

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
