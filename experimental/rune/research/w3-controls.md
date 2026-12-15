# Rune W3 controls research — modulation rings and device keys

Research recorded before implementation, as required by the Wave 3A packet.
Line numbers refer to worktree base `127a1e9c`.

## Rune framework capabilities

Rune checkout inspected at `~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/be41145`.

Use rather than rebuild:

- **Vector painting:** `rune_core::shape::Shape` already provides ordered stroke/fill
  operations, round/square/butt caps, and straight zero-allocation `segment`s;
  `El::shape`, `El::shape_with`, `canvas(shape)`, and size-aware shape builders paint
  them in element coordinates (`crates/rune-core/src/shape.rs`, framework API index
  entries `El::shape*` around lines 975-980). Rune has no semantic “knob modulation
  ring” or circular-arc control primitive. The existing pedal control already samples
  a 270-degree arc into polylines; the ring should reuse that design language and let
  Rune paint the polyline rather than inventing a renderer or canvas layer.
- **Popups/overlays:** `El::anchored_fit`, `anchored_margin`, `anchored_round`,
  `anchored_backdrop`, outside-press layers, `on_escape`, and focus movement are
  framework capabilities (API index lines 42-48 and the mixer implementation in
  `experimental/rune/src/studio/mix.rs:1948-1965,2514-2548`). The key picker should
  follow that existing mixer popup idiom instead of a new window or modal system.
- **Accessibility:** Rune supports `role`, `label`, `a11y_value`, `range_value`,
  `description`, `append_control_description`, `a11y_hidden`, keyboard-focus rings,
  and `live_region` (`docs/api-index.md` lines 13-25, 174-176, 364-366, 405, 761).
  A modulation ring is decoration: the control itself remains the slider and its
  value text can carry separate base/range phrases. `live_region` exists but is for
  status text changing while the user is elsewhere; it is not the right semantics
  for every focused control repaint.
- **Animation:** Rune has springs/tweens (`rune-motion`), presence transitions,
  opacity/transform motion, live shape repaint channels, and `shape_between_morph`
  for keyed connector poses. There is no direct animatable property for a custom
  multi-point modulation envelope. `shape_between_morph` is connector-oriented and
  animating endpoints independently would require extra UI state whose semantic
  benefit is dubious. Static correctness is therefore the right first implementation;
  the default presence transition can subtly fade a mounted/removed ring without
  custom motion machinery.

## NL1 modulation truth

The authoritative composition rule is normalized summed modulation clamped once after
addition (`docs/modulation-design.md`, “Per-sample order”). Runtime compilation lives in
`crates/rizz-engine/src/modulators.rs`; target resolution rejects discrete/unavailable
destinations (`modulators.rs:426-486`) and `Plan::write` converts source polarity and
sums signed depth in normalized travel (`modulators.rs:1050-1075`).

Important finding: the merged tree already contains real M2 display metadata, not merely
raw patch JSON. `crates/rizz-engine/src/modulators/inserts.rs:493-520` defines an immutable
`DisplayRange` as the possible normalized offset envelope; `inserts.rs:573-598` exposes
`RenderPlan::modulation_range(device, key) -> Option<[f32; 3]>` as normalized
`[low, applied base, high]`. The base can track automation through the published lane
value, but the low/high envelope is possible travel, not a measured instantaneous
modulated output. `crates/rizz-ui/src/views/devices/param_knob.rs:197-225,332-355`
already uses exactly this contract in the egui UI: validate the normalized triple,
speak “modulation base …, range … to …”, keep the manual control editable, and paint an
outer range arc/base dot. `crates/rizz-ui/src/widgets/knob.rs:153-167` paints the outer
travel arc and exact base dot.

Verdict: use the engine's real M2 envelope. Do **not** fabricate a live moving value and
do **not** independently recompute depth mathematics in the UI. The missing piece in this
Rune prototype is only a controller/UI-thread bridge to the pinned `RenderPlan` plus Rune
painting. There is still no measured current-modulated-value telemetry; that is a
coordination item only if a future design asks for a moving modulation pointer. The U5
requirement quoted in `docs/next-level/viewmodel-pattern.md:74-77` asks for base plus
range, so the existing envelope satisfies it.

## Key/sidechain truth

`crates/rizz-dsp/src/key.rs:34-42` is decisive: `supports_key` covers only
`Compressor`, `Gate`, and `Pump`. Although `crates/rizz-dsp/src/squash.rs` implements
`KeyedProcessor` and `docs/changes/CR-draft-X6-X8-effect-registration.md` flags the
registration mismatch, this wave must not work around the frozen registry contract;
therefore no Squash key UI.

Routing v2 stores assignments in `Patch::device_keys`; validation requires one key per
device, the device on the same track, and `supports_key` (`crates/rizz-engine/src/mix.rs`
around lines 339-360). The mixer wave already projects keyable devices in
`experimental/rune/src/controller/routing.rs:70-101` and validates/commits
`Action::Key` through `Strip::intent` + `apply_mixer_intent` at
`controller/routing.rs:153-205`; the UI must reuse that intent path rather than editing
passthrough JSON itself.

NL1's coupling rule is in `apps/rizzdaw/src/session/mix.rs:14-52`: when a keyed device is
removed or moved to another chain, first stage removal of its `device_keys` entry against
the original chain, then apply the device edit, validate the graph, and make the whole
thing one undo step. Failure must leave both binding and undo history untouched. The Rune
controller currently lacks this coupling in `experimental/rune/src/controller/fx.rs`;
implementing it is part of this wave, with tests modeled on
`apps/rizzdaw/src/session/mix/tests.rs:7-69`.
