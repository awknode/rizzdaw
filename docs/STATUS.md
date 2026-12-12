# RizzDAW — implementation status

Last updated: 2026-12-12. Wave 2a is merged at `4d6f776`; the work below
is on separate branches. No Windows verification or merge is recorded for
these new branches. See [HANDOFF.md](HANDOFF.md) for reproduction steps.
For requirements and task definitions see `docs/SPEC.md`; for how to work here
see `AGENTS.md`.

## What works today

- **Headless DAW.** `rizzdaw-cli` can validate a `.rizz` project, print its
  structure as JSON, and render it offline to WAV — with real decoding,
  resampling, gain/pan, filter, compressor, plugin-delay compensation, and
  bit-identical determinism across block sizes.
- **CLAP plugins end to end** (in-process): crash-isolated scanning with a
  persistent cache, instantiation, parameter metadata + generic control
  model, state capture/restore into `.rizz` state blobs, editors (Win32),
  latency reporting with the restart workflow, missing-plugin placeholders
  that preserve state.
- **Persistence**: atomic verified `.rizz` saves (temp file → verify by
  re-reading → replace), autosave/recovery, schema migrations, presets,
  content-defined unknown-field preservation (via `Extensions`, see CR-002).
- **UI kit**: full design system (theme, Inter/JetBrains Mono fonts, icons),
  widget kit, command palette, keymap, toasts, dockable app shell, GPU
  waveform rendering — frame p95 ≈ 2.3 ms at 2560×1440 in the 32-track
  stress harness, idle CPU ≈ 0%.
- **Editing**: `EditCommand` set, structural-sharing undo/redo with gestures
  and coalescing, clipboard copy/paste/duplicate.

## Wave / task state

| Task | Scope | State |
|---|---|---|
| T-01/T-02 | workspace + frozen contracts (`contracts-v1`) | merged |
| T-10 | `rizz-dsp` built-in processors | merged, 49 tests |
| T-11 | `rizz-media` decode/resample/peaks | merged, 36 tests |
| T-12 | `rizz-persist` `.rizz` format | merged, 61 tests |
| T-13 | `rizz-engine` render core | merged, 54 tests |
| T-14 | `rizz-audio-io` device layer | merged, 43 tests |
| T-15 | `rizz-ui` design system + shell | merged, 63 tests |
| T-16 | `rizz-plugin-clap` CLAP spike | merged, 31 tests |
| T-17 | edit commands + undo | merged, 83 tests |
| T-20 | arrange view interactions + stable-ID UI model | merged, 91 rizz-ui tests, frame p95 1.43 ms |
| T-21 | mixer/device/visualizer views | merged, device curves verified against real DSP |
| T-23 | CLAP host service + engine glue | merged, engine integration 7/7 |
| T-24 | engine adapters + `rizzdaw-cli` | merged, CLI integration 7/7 |
| **T-22** | **native GUI application** | `task/T-22`: wired, null-audio tests; needs T-34 rebase and Windows verification |
| T-30 | end-to-end journeys | `task/T-30`: 7 headless + 7 real-app checks passed on the combined Linux checkout; manual checks pending |
| T-31 | performance baseline/profiling | `task/T-31`: Linux diagnostics and reference runbook; reference measurements pending |
| T-32 | independent review | [preview review](evidence/T-32.md) complete; G-3 held for six critical findings |
| T-33 | visual/UI quality review | `2838e14`: compact mixer, device contrast and CPU/scope clearance fixed; clip handles and G-4 pending |
| T-34 | implement CR-002 passthrough fields | `task/T-34`: implemented, first in integration order |
| T-35 | offline audio export | `e748a3e`: GUI and CLI WAV export with CLAP, cancellation and no-overwrite output |
| T-36 | Linux portability | `b14d507`: native discovery, X11, ALSA and host-side state safeguards; app follow-up T-39 |
| T-37 | engine remediation | `6c63773`: callback bounds, bypass, plan continuity, queued tempo and busy-processor handling; app retry follow-up |
| T-38 | persistence remediation | `b9275ae`: recovery ownership, media identity and unknown-field precision; app integration T-41 |
| T-39 | application plugin state | `62acff6`: pending edit capture, preserving failed restores and removal checkpoints; J-5 follow-up T-43 |
| T-40 | J-6 capture | `4d5efff`: full-bar capture fixed; [14 of 14 journeys passed](evidence/wave3-linux.md) with T-37 |
| T-41 | recovery in the application | `e2fd482`: editor-owned autosaves, scoped cleanup and media checks; 30 app tests and all 14 journeys passed in the combined preview |
| T-42 | audio fault recovery | `9b73ad7`: fresh graph after faults, bounded busy-processor retry and explicit Play retry |
| T-43 | J-5 state comparison | `2d9c31f`: exact saved/reopened equality plus counter validation; all 14 journeys passed with T-39 |
| L-PRE | Linux checks and plugin portability | `task/L-PRE`: native path fixture, editor teardown and developer preflight |

See [Wave 3](WAVE3.md) for the exact input revisions, task ownership and
the checks required after these changes come together.

## Contract changes

- **CR-001** (accepted, implemented): `PluginInstance` is not `Send`;
  `PluginDescriptor` gained `audio_ports`; plugin parameter-change events
  exist. See `docs/changes/CR-001.md`.
- **CR-002** (accepted; implemented on T-34): the six persisted entity types
  carry opaque data. The save API still accepts `rizz_persist::Extensions`;
  the snapshot wins over stale side data and either read-only marker blocks
  saving. Keep `Extensions` on **every** app save path. See the record and
  tests on `task/T-34`.

## Known caveats and open work (carried from handoffs)

- **Data safety on preview `a728ee8`:** work on disposable project copies.
  Render only to a new path distinct from the project and its source media.
  Avoid concurrent sessions using the same project, verify collected files
  and keep a backup before saving plugin state. See the [T-32 review](evidence/T-32.md)
  for specific failure cases and verification requirements.
- Physical audio device unplug/replug and audible-output confirmation were
  never verified on real hardware (T-14 could not physically test).
- No manual end-to-end test with a third-party commercial CLAP plugin yet —
  only the in-tree test plugin. Editor embedding (DPI/resize) is incomplete.
- `rizz-engine` uses unsafe `RtCell`; needs independent review (T-32).
- T-22 uses stable IDs. `046dbaa` restored the T-21 demo device chain; its
  Linux dock image matches the baseline byte-for-byte. Live compressor
  detector/gain-reduction values need an engine
  accessor. T-41 retains the controller across Collect and Save and tests
  undo continuity; check the integrated Windows build before acceptance.
- T-37 makes the engine the sole bypass owner. Check wet re-entry and latency
  compensation on the integrated graph before accepting the transition.
- Extreme filter settings can exceed the simple stability bound (documented
  in `rizz-dsp`); filter mode/slope changes are not crossfaded.
- MP3/OGG decode paths have no real-file fixture tests (encoder licensing);
  compile/decoder-presence tested only.
- `ProcessRequested` CLAP events are surfaced but idle processing is not
  wired; T-22 may log/ignore.
- The T-21 production adapter shims were replaced on T-22. T-30 compares
  host output with a plugin-free CLI reference. T-35 separately verifies wet
  CLAP export through the shipped CLI and GUI.
- egui menus don't open inside egui_kittest (harness limitation, documented);
  Edit-menu undo-label coverage verifies the data path instead.
- Pre-existing warning noise: several workspace dependencies are intentionally
  declared but not yet consumed (they are for T-22).
- MPL-2.0 (symphonia) is currently in the dependency tree — accepted during
  build; re-confirm before any distribution decision.

## Verification gate

See [Linux integration evidence](evidence/linux-integration.md) for exact
branch inputs, results and the outstanding snapshot differences.

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` runs
fmt, clippy `-D warnings`, workspace tests, `rizz-persist` fault-injection
tests, cargo-deny (licenses/bans/advisories), and the repository hygiene
guard. `main` is green whenever this file says a task is merged.
