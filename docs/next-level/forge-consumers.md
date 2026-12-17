# Forge integration gate · native and VST3

Native Forge and Forge VST3 share one instrument. Apply this gate to changes
in sound, runtime behavior, descriptors, presets, state or editor components,
including optimizations and changes to dependencies outside `forge/`.

## Before changing an interface

1. The change author posts the base SHA, old and proposed behavior, affected
   symbols, host implications, migration and test plan on
   [PR #2](https://github.com/mojomast/rizzdaw/pull/2). Cross-link the
   `task/forge-plugin` PR as soon as it exists. Include Windows and the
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

**Bootstrap:** until the plugin agent publishes a runnable target, record
`pending — plugin suite unavailable` alongside native results. Native release
work can proceed; pending is never a parity pass.

**Activation:** on the first runnable plugin handoff, the integrator adds the
agent's command and required features/platforms to the standard Forge checks
and links the first joint run here. From then on, require passing parity on
the actual combined source for Forge integration. Missing, skipped, stale or
failed checks block sign-off. A native-only build cannot stand in for the suite.

Record shared SHA, plugin SHA, combined tree, platform/toolchain, feature flags,
fixture versions, commands, pass/fail/skip counts, logs and reviewer links.
Report a mismatch to both owners before changing behavior or references.
