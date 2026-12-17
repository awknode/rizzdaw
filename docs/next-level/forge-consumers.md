# Forge integration gate · native and VST3

Native Forge and Forge VST3 share one instrument. Apply this gate to changes
in sound, runtime behavior, descriptors, presets, state or editor components,
including optimizations and changes to dependencies outside `forge/`.

## Before changing an interface

1. The change author posts the base SHA, old and proposed behavior, affected
   symbols, host implications, migration and test plan on
   [PR #2](https://github.com/mojomast/rizzdaw/pull/2). Cross-link
   [the plugin PR](https://github.com/mojomast/rizzdaw/pull/6). Include Windows and the
   plugin agent in review. Use the same process for plugin-originated needs.
2. Agree on shared runtime changes and ownership with the plugin agent before
   landing them. Record the response in the handoff. Until then, keep existing
   entry points usable and isolate experiments. Follow the [CR process](../changes/README.md)
   for frozen contracts and integrator-owned changes.
3. Linux maintains shared code and native fixtures. The plugin agent owns
   `task/forge-plugin`, the external adapter and parity verification. Windows
   verifies the combined native build. Exchange pinned revisions and evidence;
   each owner updates their own branch.

## What to share

| Source of truth today | Keep at the host boundary |
|---|---|
| `rizz_dsp::forge` DSP, `params`, `recipes` and `presets` | Map stable parameter keys to durable host IDs. Never persist a descriptor index or reorder automation IDs. |
| `rizz_engine::forge_node::ForgeNode` voice runtime and `forge_patch::RecipeBanks` binding | Translate score or host events, time, buffers and lifecycle. Keep track graphs, project media and VST3 types outside reusable processing. |
| Shared patch validation and [patch schema](../schema/forge-patch.schema.json) | Wrap the same payload in project metadata or plugin state. Keep backing prints, trust policy and container migrations in their hosts. |
| `rizz_vm::forge` drafts, controls, analysis and modulation; reusable editor components | Bind identity, graphics, windowing, history, publication and host automation gestures in adapters. |

These are current locations, not mandatory crate dependencies. If a reusable
operation needs a project, CLI, window or SDK solely because of its location,
factor out the operation together. Keep one implementation and the existing
native adapter. Preserve headless builds and [callback safety](verification.md).

## Evidence for each integration

Run the [usual checks](verification.md) and exercise the shared editor with
`cargo test --locked -p rizz-vm --no-default-features --lib forge`.
The plugin agent supplies the parity suite and its exact invocation. Cover:

- **Sound and runtime:** compare the same instrument output before host mixing
  using identical patch, seed, sample rate, tempo, timestamped notes and
  automation. Include block boundaries, releases, transport resets and latency.
  Record the comparison rule and any first differing frame. Check callback
  allocation and partitioning at 64/256/480/512/4096 frames.
- **Descriptors, presets and editor:** check complete key coverage, stable host
  mappings, units, defaults, ranges, steps, normalized values, preset contents
  and equivalent edits through shared controls. Check old automation on reload.
- **State:** round-trip native → plugin → native and the reverse, including
  custom edits and prior versions. Check unsupported state fails safely.
  Compare the shared payload and resulting audio, not host container bytes.

## Active joint check · PR #6

The [first plugin handoff](https://github.com/mojomast/rizzdaw/pull/6)
(`b26ac152` over `6196a06e`) activates the consumer check. For each Forge
integration, check out the **actual combined commit** in a clean, disposable
Git checkout. Include both reviewed histories. Keep `plugins/forge-vst3`
identical to the reviewed plugin pin. On Linux x86_64 with Python 3.11+:

```sh
export FORGE_PLUGINVAL=/absolute/path/to/pluginval
python3 -B docs/handoff/check_forge_consumers.py "$native_sha" "$plugin_sha" "$new_evidence_dir"
```

Use full commit IDs and a new output directory outside the checkout.
The [checker](../handoff/check_forge_consumers.py) runs the headless editor
test above, `cargo test --locked -p rizz-engine --lib forge_node::tests::`
and `cargo test --locked` from `plugins/forge-vst3` with default features.
The plugin tests build and load the actual shared object, then
stage it for the native host. The checker sets a fresh plugin-local target
so nested Cargo builds and both loaders use the same binary. Preserve the
three Cargo logs, `forge-pluginval.log`, `forge-parity-report.json` and
`receipt.json`. Use a trusted external [pluginval](https://github.com/Tracktion/pluginval/releases)
executable (Linux reference v1.0.4). The receipt records its SHA-256. The
adapter test returns early without this setting; a Cargo pass alone cannot
establish external validation. Check the receipt
against the reviewed combined tree. A failure, skipped test, absent or stale
report, unexplained host ID change or missing suite blocks Forge sign-off.

Run the same plugin command on Windows MSVC. The two Linux-only dynamic
module tests require separate native Windows scan, playback, automation and
reload evidence. [Windows coordination](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7815135453).

The initial report covered one factory comparison. The `9a6a5032` suite
adds five preset/key/velocity comparisons over 44.1–192 kHz. Require all
six rows, the distinct release and panic IDs, the prepared-state handoff,
musical transport and bufferless parameter tests. As of `a4ba26fb` require
all 29 named Linux plugin tests including zero-valued panic, plus native
clock, preroll and note seed regressions. `55e9e687` raises the minimum to
32 named tests with pluginval strictness 5 (GUI skipped), continuous
reanchoring and an actual tempo change. From `79485069`, require 34 named
tests including editor gestures and preset selection. Check the structured
validator receipt against the executable, staged module bytes and log path.
The report's compiled-coverage fields identify available harnesses; use
the actual Cargo results to establish execution. Independently check half-tick
notes across blocks ([reproduction](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7816241525)):
at 48 kHz and 140 BPM, frame 75 must yield tick 4 with or without a new
host position at frame 64. Debug timing remains
informational. Passing these checks does not close the full M3 matrix,
external-host validation, shared editor coverage or callback safety review.
Track [RT concerns](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7815125140)
and [runtime and mapping findings](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7815160812)
with the plugin owner.

Record shared SHA, plugin SHA, combined tree, platform/toolchain, feature flags,
fixture versions, commands, pass/fail/skip counts, logs and reviewer links.
Report a mismatch to both owners before changing behavior or references.
