# Rune component gallery · R-02

This is a silent, editable drum pattern for comparing [studio tokens](design-system.md).
All examples share one in-memory `Gallery` per window. Each channel remembers
its own 16 steps, mute, gain and pan. Switching the design direction changes
their appearance without resetting these values. Nothing is saved or sent to
an audio engine.

## Host API

Declare sibling modules `mod design; mod components;` in the experimental
package root. Rune `be41145` takes a typed view function returning `rune::El`.
Use the gallery as its own app route, with a matching root state for the
event handlers:

```rust
rune::run(rune::AppSpec::new(
    "RizzDAW · Component gallery",
    (1280.0, 720.0),
    components::Gallery::default,
    components::gallery,
));
```

The signature is `fn gallery(&Gallery, &mut rune::Cx<Gallery>) -> rune::El`.
For scripted starting states set `s.direction` to a `design::Direction` and
`s.reduce_motion` to a `bool` on the default instance. Rebuilding a new
`Gallery` inside another view would lose edits. The only crate import is
`rune`; the controls are built out of `El`, `row`, `col`, `text` and vector
`canvas` primitives in [components.rs](../../experimental/rune/src/components.rs).

## Catalog and expected behavior

Tab and Shift+Tab traverse groups and independent controls. Space or Enter
activates a focused button. The table describes the intended behavior to
check on a running build.

| Example | Pointer / visual state | Keyboard and semantics |
|---|---|---|
| Direction selector | Choose one of three filled/outlined options. | Roving focus with selection following arrows. Buttons report pressed state. |
| Reduce motion | Toggle reduced motion. With system reduction active, a disabled “Reduced by system” replaces it. | Focusable only when the user can change it. |
| Channels | A selected row has a track-coloured border. Each row names its source and reports hits or “Muted”. | Listbox with selected options; Up/Down changes channel. |
| Pattern | Toggle any numbered pad. Rotate wraps step 16 to 1. Clear brings up an empty-state hint. | One Tab stop for the pads. Arrows move focus, Home/End jump to the edges. Space/Enter changes the focused step. Each button reports its step number and pressed state. |
| Envelope | Vector strokes show a synthetic decay at each active step; muting dims the ink. | Read-only visual counterpart of the numbered pads, not a second focus target. |
| Channel strip | Mute silences the preview. Reset restores just this channel, including its pattern. It is disabled at defaults. | Latched Mute; command Reset. Both have named button roles. |
| Gain / Pan | Drag a dial vertically, double-click for zero, cancel a drag to restore the starting value. | Sliders with range, step, formatted value and numeric SetValue. Arrows move one step, Page Up/Down ten, Home/End to limits. Gain: −24 to +6 dB in 0.5 dB steps. Pan: −100 to +100 in 1% steps. |
| Stereo preview | Peak bars span −48 to 0 dBFS. Numbers retain over-range values. Text says Headroom, Near limit (≥ −3), Clip (≥ 0), Muted or No hits. | Read-only L/R text with units or “Silent”; colour is supplementary. |

The preview models a single −3 dBFS hit with gain followed by constant-power
pan. Additional hits change the rhythm, not the maximum. This deliberately
omits timing, envelopes for actual media, metering ballistics and a clip
latch. It is a control-state demonstration, not a DSP or performance test.

## Review sequence

1. At startup check disabled Reset and about −6.0 dBFS on each side. Select
   Rim echo with the keyboard. Clear, toggle step 16, then Rotate: only step
   1 should light. Check that focusing another pad alone does not toggle it.
2. Set Gain to End and Pan to Home. Expect **Clip**, left +3.0 dBFS, right
   Silent. Mute, change direction, select another channel and return. Confirm
   the edited pattern and mute survive. Reset should restore the original.
3. Compare pointer hover, held press and keyboard focus. Cancel a drag with
   Escape. Check the OS reduction override, accessible labels and announcements
   with assistive technology. Inspect the full layout at 1280×720 and
   2560×1440 at 100% and 150%, then test the narrower stacked view.

**Unverified in R-02:** this sequence, compilation, Rust unit tests, rendered
contrast, accessibility tree and platform input dispatch. API inspection and
formatting do not establish those results.
