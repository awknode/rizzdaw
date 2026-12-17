# Forge editor adapter contract

Status: draft coordination contract for the Shared Forge Interface Agent.
This document defines the plugin-owned boundary only; it does not assign the
shared visual implementation to the plugin agent.

## Ownership boundary

The Shared Forge Interface Agent owns reusable visuals and interaction
components. RizzDAW owns native draft/Apply/Undo integration. The Forge VST3
adapter owns host parameter identity, host edit gestures, automation handoff,
session state, embedding, parenting, resize/DPI negotiation and UI/audio
thread safety.

There is one canonical Forge implementation. The editor must consume canonical
`rizz-dsp` descriptors, canonical patch JSON and semantic `rizz-vm` edits. It
must not copy parameter catalogs, preset JSON, DSP or wavetable data into the
plugin or editor.

## First control slice

The first shared control is `osc1.pos`:

- canonical key: `osc1.pos`
- descriptor: linear ratio, plain range 0…1, default 0
- stable VST3 host ID: `0x46470003`
- required round-trip fixture: plain/normalized value 0.62

The reusable control displays and edits semantic plain values using
`Descriptor::normalize`/`denormalize`. It must not know or derive the VST3 host
ID. The plugin adapter maps the stable canonical key to the stable host ID;
host IDs are never dense display indices.

## Framework-free interaction model

The reusable control should depend only on a small host-provided binding surface:

```text
snapshot() -> revision, preset name, patch values, measured values
begin_edit(key)
perform_edit_plain(key, plain)
end_edit(key)
select_preset(name)
replace_patch(patch_json)
```

`begin_edit`/`perform_edit`/`end_edit` are semantic gestures. The VST3 adapter
translates live host-backed controls to `IComponentHandler::beginEdit`,
`performEdit` and `endEdit` and updates the controller parameter atomics. The
native adapter instead records draft/Apply/Undo semantics. A control must not
assume that every semantic patch field is host-automatable.

The first implementation may be synchronous and polling-based. Notifications
must be revisioned so UI does not depend on audio-thread locks or allocation.

## Host automation and gestures

For `osc1.pos` the VST3 adapter must preserve this sequence for a user drag:

```text
beginEdit(0x46470003)
performEdit(0x46470003, normalized)
...
endEdit(0x46470003)
```

Host automation remains sample-accurate through the existing parameter queue.
Editor gestures are control-thread operations; they never take the audio render
lock or allocate in the audio callback. The documented precedence is that the
controller value is the block initial value, while a queued host point overrides
it from that point onward. A control-thread gesture made while a block is
rendering is not retroactively sample-accurate in that block and is observed no
earlier than the next block. If the host has no component handler, the local
control value may still change, but the harness must report that host automation
notification was unavailable.

## Presets and structural edits

Preset selection and structural patch replacement use canonical patch JSON. The
plugin adapter prepares a complete replacement generation off the audio
callback: render state and its matching parameter bank are one owned unit.
Publication makes that parameter bank control-visible immediately, while the
audio callback adopts the render/bank pair together at the next block boundary.
Automation writeback uses only the bank captured with the render generation at
the start of the block, and unqueued parameters have no writeback store. An
outgoing block therefore cannot overwrite either the replacement patch values
or a control edit made after publication. Explicit queued host automation
remains authoritative for the block and generation that received it.

Structural controls are not exposed as continuous host automation until their
transition contract is reviewed. Factory preset selection is therefore not a
begin/perform/end gesture and the program parameter is not continuous
automation. An editor-initiated selection performs the internal patch swap and
then notifies the host once with `restartComponent(kParamValuesChanged)`; it
must not emit `performEdit` for every affected parameter. Session state remains
self-contained patch JSON plus the exact stable host parameter values.

## Embedding contract

The plugin owns `IPlugView` implementation and host window integration. The
shared editor supplies content size/preferences and drawing/input behavior;
the plugin adapter owns parenting, platform window handles, resize negotiation
and DPI scale. Initial target embedding surfaces:

- Windows: `HWND`
- Linux: X11 window parent where supported by the host
- macOS: `NSView` when macOS packaging begins

Harness results must be labeled separately from embedded-host results. If a
harness is headless, it verifies semantic binding and parameter synchronization
only; it is not evidence of visual embedding, focus, scaling or window parenting.

## Threading and real-time rules

- UI/control threads may prepare patch data, serialize JSON and allocate.
- The audio callback never allocates, locks, performs I/O or accesses editor
  objects.
- Parameter values cross to audio through the existing atomics/automation
  queues.
- Patch replacements cross through the prepared render+parameter-generation
  handoff; the callback moves ownership only and never clones or drops the
  shared parameter-bank allocation.
- Telemetry for visual modulation feedback must be bounded, revisioned and
  snapshot-based; no shared mutable audio object is read by the UI.

## Harness plan

Initial plugin-side harness coverage should be executable without a custom UI:

```sh
cd plugins/forge-vst3
cargo test --locked editor_ -- --nocapture
```

Required cases:

1. descriptor round trip for `osc1.pos` at 0.62;
2. semantic begin/perform/end produces the exact host ID gesture sequence;
3. controller parameter value and rendered automation reflect the edit;
4. host automation still wins sample-accurately when both gesture and queued
   automation exist according to the documented precedence;
5. preset replacement uses prepared handoff and preserves session restore;
6. missing component handler is reported distinctly rather than mistaken for
   recorded host automation.

Visual embedding acceptance remains separate: pointer/keyboard access, reverse
and forward traversal, Enter activation, resize, clipping, focus and DPI in a
named host on each supported OS.

## Current gaps

- `IPlugView` is not implemented; `createView` currently returns null.
- The plugin does not yet expose a concrete editor binding object because the
  shared control path is being agreed.
- Host component-handler gesture storage/forwarding is plugin-side work and
  must be covered before an embedded editor lands.
- Preset browser UI, structural patch editing UX, visual modulation telemetry,
  accessibility and DPI behavior belong to the shared editor milestone.
