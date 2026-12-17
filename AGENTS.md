# AGENTS.md — how to work on RizzDAW

This file is the entry point for any agent (or human) picking up development.
Read it first. Then read `docs/SPEC.md` — the authoritative specification —
and `docs/STATUS.md` for what is done and what is next.

## Ground rules (binding)

1. **Originality policy** (`docs/SPEC.md` §0.2): RizzDAW is original work.
   Never copy from or reference any other DAW's binaries, decompiled material,
   extracted assets, strings, or proprietary file formats. Every file format,
   schema, and identifier here is our own design.
2. **Never claim a check passed that you did not run.** Report exact commands
   and outcomes.
3. **No panics, allocation, locks, or I/O on the audio thread.** This is the
   project's core invariant (`docs/SPEC.md` §4.1). If you touch anything
   reachable from `Engine::process_block`, you must understand and preserve it.
4. **The workspace root files are integrator-owned**: `Cargo.toml` (workspace),
   `Cargo.lock`, `rust-toolchain.toml`, `deny.toml`, `scripts/`, and the
   `rizz-core` public contracts. If you need a change there, write
   `docs/changes/CR-draft-<name>.md` (see `docs/changes/README.md`) and flag it
   in your handoff instead of editing directly.

## Forge consumers

Native Forge and Forge VST3 must stay in parity. Before changing shared
runtime interfaces, coordinate with the plugin agent (`task/forge-plugin`)
using the [Forge integration gate](docs/next-level/forge-consumers.md).
The plugin agent owns the external plugin and its parity tests. Keep DAW
and plugin host dependencies out of reusable Forge code.

## Environment

- Windows 10/11, MSVC build tools, Rust pinned by `rust-toolchain.toml`.
- In bash shells: `export PATH="$HOME/.cargo/bin:$PATH"` first.
- Full verification gate (run before every handoff):

  ```powershell
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
  ```

  This runs `cargo fmt --check`, `clippy -D warnings`, all tests,
  `cargo deny` (licenses + advisories + bans), and the repository hygiene
  guard. Everything must pass. Note: persistence fault-injection tests need a
  separate run: `cargo test -p rizz-persist --features fault-injection`.
- GPU snapshot tests (`rizz-ui`) are serialized; re-baseline with
  `UPDATE_SNAPSHOTS=1` only when a visual change is intentional.

## Architecture in five minutes

- `rizz-core` — the immutable document model (`Arc` structural sharing),
  edit commands, undo stack, time math, parameter contracts, engine/plugin
  traits. **Contracts are frozen**; changes go through the CR procedure.
- `rizz-dsp` — built-in processors (gain/pan, biquad filter, compressor),
  pure and allocation-free. Descriptor tables drive both UI and persistence.
- `rizz-media` — decode (symphonia), sinc resample, media cache, waveform
  peak pyramids + `.rizzpeaks` disk cache.
- `rizz-engine` — compiles documents into immutable `RenderPlan`s, executes
  them on the audio thread, plan-swap with DSP-state continuity, transport,
  plugin-delay compensation, meters, offline renderer.
- `rizz-audio-io` — cpal/WASAPI streams, device-loss state machine, null
  driver for `--null-audio`.
- `rizz-persist` — `.rizz` container (binary header + zstd JSON), atomic
  verified saves, autosave/recovery, migrations, presets.
- `rizz-plugin` + `rizz-plugin-clap` — scan cache, crash-isolated scanning,
  CLAP hosting via clack. `PluginInstance` is **not** `Send` and lives on the
  UI/main thread; `PluginProcessor` is `Send` and moves into render plans.
- `rizz-ui` — egui/wgpu design system, widgets, GPU waveform rendering,
  views. Views are pure-ish components: data in, `EditCommand`s out.
- `apps/rizzdaw` — the GUI app (composition root). `apps/rizzdaw-cli` —
  headless render/validate/info/scan.

Key cross-cutting mechanisms: see `docs/SPEC.md` §2.1 (thread model), §3
(contracts), §4.1 (RT safety), §5 (file formats).

## Working style

- Commit early and often on your branch. Work in a git worktree when tasks
  run in parallel: `git worktree add ../rizzdaw-wt/<NAME> -b task/<NAME>`.
- Keep `clippy -D warnings` and `rustfmt` clean as you go.
- Every numeric behaviour in the spec has (or must gain) a test asserting the
  spec's numbers — never derive expectations from the implementation.
- Handoff format: see `docs/SPEC.md` §10.5. Always include the list of checks
  actually run, and what you did *not* verify.

## Where things are

- `docs/SPEC.md` — the spec (requirements `R-*`, task packets `T-*`, gates).
- `docs/STATUS.md` — current implementation status and next tasks.
- `docs/changes/` — contract change records.
- `docs/schema/` — JSON schemas for `.rizz` / `.rizzpreset`.
- `docs/evidence/` — test/performance evidence and screenshots.
