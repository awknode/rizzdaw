# U0 · One edit path for every surface

Build new UI logic under `crates/rizz-ui/src/vm/`. A view-model is plain
Rust: project the current values into display data, translate semantic
intents into ordered edits. Keep widget types, pixels, focus handles, paint
calls and event polling in the view. Don't import a view into a VM. Pass IDs,
values, descriptors and measured dimensions; don't clone the document or
depend on an audio device. All of this runs on the UI thread.

## Worked example: Filter (T-221)

[`FilterCard`](../../crates/rizz-ui/src/vm/filter.rs) reads live targets by
stable key (including the fast parameter path). Missing values use the DSP
descriptor default. `controls()` supplies ordered descriptors and plain
values. `settings()` supplies the handle and curve; `filter_curve_samples`
evaluates the actual DSP response at the chain rate. The VM owns the log
axis, inverted dB scale, drag thresholds, mode policy and command identity.
The view only translates positions to fractions, paints and relays events.

Integration for the lead: expose `pub mod vm;` in `lib.rs`. In
`views/devices/visuals.rs` re-export the matching axis helpers, bounds,
`filter_uses_gain` and `filter_curve_samples` from `crate::vm::filter`
instead of retaining duplicate implementations. Preserve the view's public
exports and the vector-to-screen conversion. Replace the Filter arm's body
in `views/devices/mod.rs` with this thin adapter; remove `filter_handle_input`.

```rust
use crate::vm::filter::{FilterCard, Intent};
let card = FilterCard::new(device.id, device.enabled, |key| {
    visuals::param_value(&device.params, key)
});
let settings = card.settings();
let sense = if device.enabled { Sense::click_and_drag() } else { Sense::hover() };
let (rect, response) = ui.allocate_exact_size(Vec2::new(width - 26.0, 76.0), sense);
response.widget_info(|| WidgetInfo::slider(
    device.enabled, f64::from(settings.freq_hz), "Filter frequency and gain handle",
));
paint_filter_curve(ui, rect, &settings, chain.sample_rate, device.enabled);
let mut edits = Vec::new();
let commands = if response.dragged() && let Some(p) = response.interact_pointer_pos() {
    ui.ctx().request_repaint();
    card.commands(Intent::Drag([
        (p.x - rect.left()) / rect.width(), (p.y - rect.top()) / rect.height(),
    ]))
} else { Vec::new() };
self.gestures.commands(&mut edits, &response, "Filter Curve", commands);
ui.add_space(4.0);
ui.horizontal(|ui| {
    ui.spacing_mut().item_spacing.x = 2.0;
    for &(desc, old) in card.controls() {
        let mut value = old;
        let response = ui.add(ParamKnob::new(&mut value, desc)
            .diameter(34.0).enabled(device.enabled));
        let commands = if response.changed() {
            card.commands(Intent::Set { key: desc.key, value })
        } else { Vec::new() };
        self.gestures.commands(&mut edits, &response,
            &format!("{} {}", device.title, desc.name), commands);
    }
});
body_actions.extend(edits.into_iter().map(DeviceChainAction::from));
```

Forward **even empty release frames**. `GestureTracker` wraps the entire
two-axis drag once, including updates that only change gain. Keep the existing
device action routing to `DocumentController` (`ModelAction::BeginGesture`,
`Edit`, `EndGesture`). Never also call `edit` from a widget. Reproject on
accept, undo, redo or rejection; surface failures with the next action.
On capture loss finish an open gesture once before retiring its owner.

Test VM boundaries without a window (all seven modes, bypass, stale key,
bad coordinates, defaults, drag outside bounds). After wiring, drag a Peak
handle across frames, undo once and verify both parameters restore; redo,
then bypass and verify no gesture. Check keyboard entry via the corresponding
knobs and compare the curve against DSP at the project sample rate.

## One mixer, two placements (W1 → B6 → W2)

W1's immediate child viewport borrows the same mixer as the dock. Draw it
once; the detached dock shows only the bring-back placeholder. One controller,
selection, gesture tracker, undo stack and telemetry feed. Deliver shortcuts
once from the focused surface, respecting text entry. Geometry belongs to
the shell. Moving, closing or re-docking must never replay a command.

* B6 owns the first `vm/mixer.rs` projection. Key by track/device and send
  identity, never visible column. Show two of up to eight sends and `+N`;
  expose target, level and **Pre** with a before/after-fader explanation.
  One level drag = one undo. Project duck source, amount, attack, release,
  and **Use muted trigger** (`PreFader` key tap), separately from send Pre.
  Keyable devices get **Key** and measured key level. Share routing semantics
  with canvas (dashed key, marked send, one-sentence explanation).
* W2 extends that VM. Derive layout from available logical size, dock state,
  remembered S/M/L choice and folded group IDs. L reveals all eight sends,
  duck and inserts; compact dock at 1280×720 keeps compact strips. Reserve
  right-pinned returns and far-right master before computing horizontal
  overflow and minimap. Keep rename drafts and click-cleared clip holds by
  stable ID. Use measured peak/RMS; leave absent gain reduction blank.
  `views/mixer/layout.rs` paints the result. Test folding, widths, overflow,
  focus transfer, text-entry Space and one-step undo across placements.

## Signal control guide

* Inter for labels, JetBrains Mono for aligned values with units. Use theme
  tokens; cyan for source/navigation/preview, lavender for output/apply.
  Pair colour with a verb or symbol. Text contrast ≥4.5:1; visible focus.
* Logical points: 8 panel radius, 6 control radius, 1 snapped stroke; 8
  section inset, 4 between related rows, 2 between compact knob cells.
  Keep the existing 34-point dial in a ≥56-point cell. Name above, unit
  readout below. Use the shared painter, a fixed index and a visible zero
  tick on bipolar sliders. Slider thumb and dial use the descriptor taper.
* Keep the base pointer visible. Draw modulation as a separate outer arc
  with end ticks (parallel band on sliders), clamped to the visible range.
  Speak base and range separately. Omit the band without real M2 data.
* Today's ParamKnob uses Ctrl-click reset and double-click entry. U5 plans
  the reverse: migrate all controls and hints together. Keep Enter for
  typed values, Shift-drag ×0.1 and keyboard steps. Follow visual tab order.
* U3 help after 600 ms hover, also reachable by focus: **Name · value unit**,
  range, one audible consequence, **Try:** one reversible action, doc link.
  Read registry help. Resolve F1 against Ideas shortcuts before shipping.
  Check compact 1024 width, 1280×720, OS scaling and reduced motion.

## T-221 heuristic audit · top 25

Source walkthrough at `bc0699a`, not a live session. Evidence keys:
[W: Workspace](../workspace.md), [S: Signal](../signal.md),
[D: device view](../../crates/rizz-ui/src/views/devices/mod.rs),
[K: parameter knob](../../crates/rizz-ui/src/views/devices/param_knob.rs),
[U: gap inventory](u-ux.md). H = unintended edit, loss of work or blocked
task; M = likely detour; L = clarity cost. These are hypotheses to verify
with Night Market plus an empty project, keyboard and pointer, full and
compact widths. Lead: record runtime results in `docs/evidence/T-221-ux-audit.md`.

| # | Severity/source | Risk → acceptance probe | Owner |
|---|---|---|---|
|1|H W|Editing another clip replaces the prior draft and local history → explain before first edit.|U6|
|2|H W|A saved draft can be absent from export → identify unapplied drafts before render.|U6|
|3|H W|Space can edit a drum step instead of playing → show current Space action by transport.|U7|
|4|H W|Plain arrows move rather than browse clips → surface Alt navigation at selection.|U7|
|5|H W|Trimmed clip opens full pattern → mark the audible span before changing notes.|U3|
|6|H D|Bypassed curve still accepts drag while knobs dim → assert zero edits on both.|U0|
|7|H W|Sliced beat requires original sample again → offer locate/reload on failed preview.|U6|
|8|H S/U|Ideas uses F1 for variation → test contextual help never changes the variation.|U7|
|9|M W|Ctrl-click splits instead of extending selection → hint Shift toggle at clip hover.|U3|
|10|M W|Print adds a new track at playhead → preview destination and position.|U3|
|11|M S|Short empty timeline hides quick starts → keep all three choices reachable without resizing.|U1|
|12|M U|Blank start gives little genre guidance → test preview-to-first-play from a style.|U1|
|13|M S|Set up a take opens input setup, not recording → name Record as next step.|U1|
|14|M S/U|Files and presets have separate search paths → find both by one query.|U2|
|15|M S|Drag-to-track path assumes pointer → test Enter with explicit selected destination.|U2|
|16|M K|Reset and exact entry conflict with planned shortcuts → test one mapping across widgets.|U5|
|17|M K|Plain numeric entry gives little unit guidance → accept 1.2k for Hz and report invalid units.|U5|
|18|M D|Pass modes still advertise gain on the handle → announce horizontal-only operation.|U3|
|19|M U|No named history jump path → locate last audible change and return in one selection.|U4|
|20|M U|Aggregate CPU cannot identify culprit → expose measured costs and freeze target.|U8|
|21|M S|Narrow mixer may omit selection context → confirm target before applying an effect.|U7|
|22|M W|Audio drums open Sampler rather than grid → explain editor choice by clip type.|U3|
|23|L S|Clipping count can read as timeline clips → label over-limit audio explicitly.|U6|
|24|L S|Take location relies on hover → make Copy path discoverable on focus.|U7|
|25|L W|Float competes with the detached mixer concept → distinguish in-window Float from Pop out.|U3|
