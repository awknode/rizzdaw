# R-03 · Precision controls for the Rune experiment

[`controls.rs`](../../experimental/rune/src/controls.rs) is a UI-thread state machine plus an optional `bind_rune_control!` adapter. Keep a `Control` for each stable parameter identity, including the track/device ID. Recreating it every render loses the original value and drag accumulator.

## Plain values and interaction

| `Parameter` | Domain and default | Normal arrow / notch |
| --- | --- | --- |
| `Volume` | Track/master −∞…+6 dB, default 0. Fourth-root amplitude fader; −70 dB is the bottom of the graphical scale. | 0.5 dB |
| `Pan` | Mixer −1…+1, default 0. `25L`, `C`, `25R` mean −0.25, 0, +0.25. | 0.01 |
| `Gain` | Gain/Pan device `gain_db` −60…+24 dB, default 0. Linear travel in dB. | 0.5 dB |
| `Frequency` | Filter `freq_hz` 20…20,000 Hz, default 1,000 Hz. Log travel. | 2% of log travel |

These are specific Rizz controls, not generic plugin descriptors. Sources: `crates/rizz-core/src/document.rs` (`MAX_VOLUME_DB`, `Db::NEG_INF`), `crates/rizz-ui/src/widgets/fader.rs`, `crates/rizz-dsp/src/{gain_pan,filter}.rs`. In particular the filter's **gain** is a different range, not `Parameter::Gain`. Direct entry preserves finite track levels below the graphical floor; the accessible minimum denotes silence and its value text says `−∞ dB` at silence.

- Drag up to increase. No jump to the click location. One knob span is 200 window points; bind the fader rail itself so its height is the travel. Shift divides **new** motion, wheel and key steps by ten. A change in sensitivity never rescales the preceding travel. Reversing at a stop takes effect immediately.
- Ctrl+click (Command on Mac) or Home resets. Double-click resets mixer pan, otherwise opens entry. Enter opens entry for all four. Accept plain numbers, dB, Hz/kHz, pan suffixes and `-inf`/`−∞` for volume. Reject invalid or out-of-domain text without clamping or moving the parameter.
- Focused arrows step, Page Up/Down step ×10, End goes to maximum. A held key commits on release. A focused control accepts wheel ticks including fractional ticks; precise vertical motion uses 40 points per tick. The adapter ignores momentum and reserves primary-modifier wheel, Alt-wheel and touch pans for other routing. A wheel burst ends at native Ended or 250 ms idle, whichever comes first. Escape, cancellation or control focus loss rolls back the active preview. When a control is a roving item inside a composite, the adapter's optional seventh argument names the focused composite ancestor; wheel gestures over the item still reach its state machine while the composite owns arrow-key navigation.

## Wiring the single experimental package

Declare `mod controls;` at crate root. Bind the painted `rune::El` when enabled; provide a unique stable key, descriptive name including the owner, and visible focus ring. Keep decorative children out of the tab order and accessibility tree. Example for `App` with `gain: Control` and a UI-owned `changes: Vec<Change>`:

```rust
fn route(app: &mut App, event: controls::Input, _tx: &mut rune::Tx) {
    app.gain.input(event, |change| app.changes.push(change));
}

fn gain_view(app: &App, knob: rune::El) -> rune::El {
    crate::bind_rune_control!(knob, &app.gain, "vox-gain", "Vocal device gain", App, route)
}
```

The dispatcher can also be a `Copy` closure capturing a stable ID. Use `position()` for drawing `[0,1]` and `readout()` for units. The macro installs slider semantics, range, assistive increment/decrement and absolute set, focus, keyboard, pointer and wheel handling. It owns those handler slots. Keep the slider and exact-entry field separate so slider key preview does not steal text editing keys. The optional seventh macro argument is only for composite/roving-focus hosts such as the mixer grid; standalone controls use the six-argument form.

1. From app **poll**, call `route(app, controls::Input::Poll(tx.clock()), tx)` for active controls. The macro schedules `tx.wake_at` for unphased wheels. Old wakeups are harmless. On root `on_window_focus(false)`, disabling, removal, document replacement or undo, route `Input::Cancel` before retiring the control. Refresh from authoritative values when idle. Avoid `tx.live_only()` if the view needs to rebuild readout, range or active state.
2. Drain changes in order on the UI thread. `Preview(v)` and `Restore(v)` update the fast parameter path only. `Commit { before, after }` publishes `after` (release can contain fresh motion) and issues **one** `SetTrackMix` or `SetParam` command. On rejection, resync control and preview from the document. No-op, cancelled or returned-to-origin drags create no edit. `crates/rizz-core/src/undo.rs` compares `Arc` identity on `end_gesture`; pushing a compensating edit on cancel would still risk creating history. No changes here are wired into a running engine.
3. `Edit(seed)` requests a separate `rune::text_input` with an app-owned `TextEdit`, initially selected (`tx.focus` / `tx.select_all_text`). Seed from this string, not the rounded label. On submit, pass the draft to `control.submit(text, emit)`. Keep focus and indicate `EntryError` on failure; close on success, discard on Escape/blur. Dropping a draft needs no undo. The host draws this field and handles draft focus/validation.
4. For `Meter::update([l,r], [rms_l,rms_r], dt_seconds)`, use fresh **linear** magnitudes, peak maxima across queued frames and the engine's latest 300 ms RMS. Advance with silence when stopped. Instant attack, −60 dBFS display floor, 1.5 s peak hold, 20 dB/s fall per SPEC R-DSP-06 (the egui bars currently fall at 24). Clip at unity or above latches across both channels. Wire `acknowledge()` to a named click/keyboard action; do not replay a stale clipped frame after clearing.

## Source evidence — Rune `be411453add75cc6c9fae62d627a54d7a4e9a8a3`

Paths below are relative to the inspected Rune checkout, not vendored code.

- `crates/rune/src/el/handlers/press_drag.rs` (`on_drag`, `on_press_with`, `on_double_press`, `touch_drag_axis`) and `el/handlers.rs` (`Drag`, `Phase`, `cancelled`, `escaped` under the same `src` directory): a drag receives Down/Move/Up; cancellation is **Up with a flag**, including Escape, focus loss and a lost press. `dy` is cumulative in window points; `h` is local layout height. `el/tx/keys.rs::mods` is current, while `Drag::press_mods()` is frozen. The macro assumes a 1:1 rail transform; compensate travel separately on a scaled canvas.
- `crates/rune/src/runtime/tests/pointer_drag.rs` covers lost release, late Up suppression, modal cancellation and keyed capture retention. `Tx::cancel_pointer()` requests runtime cancellation. This is logical drag capture. `El::pointer_lock` instead hides the cursor and suppresses ordinary pointer moves, delivering relative motion until unlocked. It is not used here. `el/tx/window.rs::set_pointer_mode` documents platform fallbacks and no-op headless modes. Native off-window and screen-edge behavior still needs hardware testing.
- `crates/rune/src/input/canvas_input.rs` (`WheelEvent`, `GesturePhase`, `on_key_up`): mouse wheels can be Moved-only; `ticks` survives Shift rerouting, `unrouted_dy` restores vertical points, `cancelled` accompanies Ended. `el/tx.rs::wake_at` schedules poll on `Tx::clock`.
- `crates/rune-headless/src/slider/mod.rs` (`wire_slider_semantics`, `wire_slider_actions`), `crates/rune/src/el/focus.rs`, `runtime/input/focus/keys.rs`: use `role("slider")`, `label`, `range_value`, `a11y_value`, `focusable`, `on_step`, `on_step_limit`, `on_set_value`. Rune's built-in keyboard stepping skips Shift; key preview enables fine input and Home reset. `el/input.rs` and `el/text/selection/field.rs` expose text input and submit.

## Verification boundary

From this worktree, with `/tmp/opencode/r03` created:

```sh
~/.cargo/bin/rustc --test --edition 2024 -D warnings experimental/rune/src/controls.rs -o /tmp/opencode/r03/controls
/tmp/opencode/r03/controls
```

Standalone tests exercise the state machine, parsing and meter, not expansion of the Rune macro. The integrating build must expand it against the pinned library, test the real text field, focus and wheel routing, inspect the accessible tree, and exercise drag outside bounds, focus loss and undo in the actual host. No Rune Cargo build or Windows gate in this isolated task.
