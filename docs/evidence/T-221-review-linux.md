# T-221 · U0 independent Linux source review, bc0699a..3cd8c42

**Accept the VM design; request changes before U0 sign-off.** The four-file
delta is a design and isolated implementation, not a working Filter migration.

## Blocking findings

1. **No executable example or red regression test.** `crates/rizz-ui/src/lib.rs`
   does not declare `vm`. Neither the VM nor its five unit tests enter the
   crate. `tests/t21_views.rs:79` exercises the existing enabled two-axis
   drag and counts gesture events, not controller undo or bypass. First add
   a harness case dragging a bypassed Peak card: require zero commands and
   zero gesture markers. Expect red by inspection, not an observed failure.
   Record red before wiring the adapter and green afterwards. Exercise a
   gain-only update, empty release, then one controller undo and redo of
   both axes. Confirm the VM tests actually run in the Linux UI gate.
2. **Bypass still edits.** `views/devices/mod.rs:211–233,376–416` always
   requests click-and-drag; the enabled flag on slider metadata and paint
   does not gate input. The handler emits `SetParam` on movement even when
   bypassed. Normal knob input is gated separately. Adopt BOTH hover-only
   bypass sensing and the VM guard: `views/mod.rs:203` begins a gesture on
   drag even with no commands. Forward release frames and test capture loss
   or card removal: the tracker closes only on a matching `drag_stopped`.
3. **Runtime audit missing.** The pattern's 25 ranked hypotheses cover all
   six heuristics, with owners and probes, but `docs/evidence/T-221-ux-audit.md`
   is absent. Record Night Market observations, steps, severity and recovery
   at 1280×720 and compact 1024, including keyboard paths. Separate observed
   issues (#6 supported by source) from future conflicts (#8, #16, #25).

## Integration assessment

`FilterCard` keeps framework types out, reads stable keys with DSP defaults,
and emits ordered device-specific edits without owning undo or audio state.
The projection matches logarithmic 20–20,000 Hz, inverted ±24 dB, independent
drag thresholds and DSP magnitude at chain rate. Only Peak and shelves add
gain. Preserve public helper exports and the equalizer's shared gain policy;
delegate legacy settings conversion rather than maintaining two projections.
Keep `DeviceChainAction` routing through the existing controller.

The Signal guide covers knobs, sliders, rings, spacing and help. The proposed
adapter still announces gain for frequency-only modes (#18). Use mode-aware
labels, expose the keyboard knob alternative and verify accessible help and
focus. The snippet alone provides no layout or accessibility evidence.

Checks: `git diff --stat bc0699a..3cd8c42` → four files, 419 insertions;
`git diff --check bc0699a..3cd8c42` → exit 0. Static inspection only.
No builds, tests or GUI runs per review assignment; no red/green results
claimed. The pre-dispatch ledger predates this code.
