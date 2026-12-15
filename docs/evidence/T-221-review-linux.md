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

## Independent technical re-review · c8382c6..b2c81b3

**Request changes: a hidden Devices panel can strand a Filter gesture.**
`views/devices/mod.rs:97–137` retires the previous owner only inside
`DeviceChainView::show`. `app_shell/docks.rs:491–492,637` skips that call
on Mixer, and `app_shell/mod.rs:347–357,565–576` can hide the dock entirely.
Start a Filter drag, switch away before release, release there, then make a
discrete edit before returning. No Filter end marker reaches the controller
while the panel is absent. The edit can join the Filter undo entry
(`rizz-core/src/undo.rs:190–207`). The removal/bypass test keeps drawing the
chain every frame, so it cannot catch this path. Have the shell retire the
tracked Filter owner once when skipping Devices. Test graph and knob drags
across a skipped panel, independent undo of the next edit and no second end
on return.

The other technical findings are addressed in source. `lib.rs` exposes the
framework-free VM and its five tests. Graph and knobs use descriptor-backed
intents, hover-only bypass and independent VM rejection. Curve sampling and
gain policy remain shared. `t21_views.rs` covers silent bypass, removal,
gain-only movement, an empty release and controller replay with one undo and
redo restoring both axes. AccessKit descriptions follow mode and ArrowUp
edits Frequency after explicit focus. That does not establish Tab reachability:
the shell also binds Tab to ToggleBottomDock (`keymap/mod.rs:874`). Verify the
advertised route in the shipping shell.

`git diff --check c8382c6..b2c81b3` exited 0. Static inspection only; no
build, tests or GUI run. **U0 acceptance also requires the lead's live Night
Market evidence** in `docs/evidence/T-221-ux-audit.md`, including 25 ranked
findings with severity and keyboard observations. Source hypotheses do not
satisfy that gate.

## Final independent review · f6c20a6

**Accept U0. No remaining blocker for B6 to use the VM boundary.** The
Filter example and Signal guide meet the U0 requirements. B6 can project
stable track/device/send identities in plain Rust, leaving input and paint
in the adapter and one shared controller responsible for edits and undo.

`4adba94` resolves the skipped-panel finding. Shell preflight closes the
Filter owner before dispatch on locked, replaced, closed or non-Devices
frames. A switch to Mixer inside the dock puts the end before mixer actions.
Taking the owner and removing its tracker entry prevents a second end on
return. The shell test replaces the dock during a graph drag and switches
to Mixer during a knob drag. After release elsewhere, one undo restores the
edited document from bypass; another after returning restores the original.
The test checks history and snapshots; the once-only marker follows from
source inspection. Help no longer promises Tab navigation.

`audit-snap-b2c81b3.log` and `audit-contact.png` agree on seven Night Market
captures per width. The 25 ranked findings include severity, recovery and
keyboard observations. The compact inspector clips Answer beside Master;
Tab hides the mixer, F1 shows no contextual card in the captured frame, and
Ctrl+K opens the palette. Rows 1–3 also rely on separate component evidence.
Minor correction to #18: `1280-palette.png` shows **eight**, not seven,
choices before MIDI Studio (Play / Stop through Loop 8 bars).

`git diff --check b2c81b3..f6c20a6` exited 0; `git diff --stat
4adba94..f6c20a6` shows only the audit added. `u0-4adba94.log` records
24 selected library and 11 view tests passing, including hidden-panel undo,
and a completed dev check. Reviewed existing evidence only; no builds,
tests, GUI or Windows gate rerun. Full keyboard traversal remains open.
