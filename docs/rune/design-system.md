# Rune studio tokens · R-02

The [gallery](component-catalog.md) compares three directions on the **same edits**.
Set gain, mute a channel, then switch the direction. Judge whether the step
pattern, active channel and output warning are still easy to find. These are
experiments against [the UI rubric](../SPEC.md#65-visual-quality-acceptance-rubric-evidence-via-egui_kittest-snapshots-and-manual-review),
not a replacement for the production theme.

## Directions

| Direction | Background / panel / raised | Accent | Panel / control radius | Inset | Question to test |
|---|---|---|---:|---:|---|
| Precision Studio (`Precision`, default) | `#0B0D12` / `#12151C` / `#1A1E27` | `#76E1DA` | 8 / 6 | 16 | Does the familiar slate hierarchy keep the rhythm legible during long edits? |
| Modern Instrument (`Instrument`) | `#140F19` / `#201927` / `#302539` | `#FFBD8A` | 16 / 12 | 20 | Do larger gaps and warmer pads help distinguish playable controls from readouts? |
| Technical Minimal (`Technical`) | `#0C1012` / `#12171A` / `#1E2528` | `#9ED4FF` | 2 / 2 | 12 | Can compact, straight edges help alignment without crowding the labels? |

Start with **Precision** for the comparison: it retains the spec's neutral
surfaces and radii. Switch off colour mentally: channel names, pad numbers,
meter values and warning words should still convey the current state. The
gallery's three track inks are indexed by channel, independent of mute or
selection. Use the selected channel's ink for its envelope and dial arcs;
reserve green, amber and red for level status. The technical and instrument
variants change geometry as well as colour, while the target sizes stay fixed.

## Applying the tokens

[`design.rs`](../../experimental/rune/src/design.rs) is the source of truth.
Call `direction.tokens()` once per view build. The value is `Copy`; a child
can take it by value. `Direction::ALL` and `Direction::name()` drive the
selector. `Color::srgb` converts packed sRGB literals to Rune's linear colours.

- **Spacing:** Rune `tok::space` 4 / 8 / 12 / 24 logical points, respectively
  for adjacent labels, related controls, sections and page margins. Use a
  1-point inside border. A 32-point button row and 44-point pad height do
  not shrink when the theme gets denser. The gallery stacks the paired
  panels below 1000 points and splits 16 pads into two rows below 660.
- **Type:** `TITLE` 22/28 and `SECTION` 16/20 for hierarchy, `LABEL` 13/16
  and `CAPTION` 12/16 for actions and explanations. `NUMBER` 13/16 uses
  Rune's mono slot to keep changing digits aligned. The host chooses the
  actual font families. No fonts or icon packs are included here.
- **Contrast:** `text` `#E6E9EF` and `secondary` `#AAB4C7` on dark surfaces;
  invert to `background` ink on filled choices. Do not set text on `stroke`.
  A separate Python calculation on the packed colours gave minimum ratios
  of 5.86:1, 5.09:1 and 5.46:1 respectively across text, secondary, accent,
  track and status inks on all three opaque surfaces. It used linear sRGB
  luminance and `(lighter + 0.05) / (darker + 0.05)`. The Rust contrast test
  checks the 4.5:1 floor via Rune. Neither is a screenshot measurement.
- **Interaction:** `Tokens::interactive` adds a two-point outside focus ring
  with one point of separation. Hover changes the inside edge over 120 ms
  (160 ms exit); press scales to 97% over 60 ms and releases over 120 ms,
  all ease-out. The dial commits pointer values immediately. Disabled controls
  omit handlers and interactive styling. The system motion preference wins
  over the gallery toggle; reduced mode requests Rune's reduced motion and
  instant subtree changes. No animation clock or polling loop is installed.

## Evidence boundary

The API review used Rune `be411453add75cc6c9fae62d627a54d7a4e9a8a3`:
`rune-core/src/tok.rs` and `color.rs` for tokens, `rune/src/el` for focus
and motion, and the `todo`, `kit-gallery`, `video-player` and `shapes`
examples for view, control and canvas conventions. The experiment uses only
the `rune` facade. R-02 did not build Rune, run the Rust tests, render a
window, measure frame or idle costs, or verify DPI, focus, host font fallback
or reduced-motion behavior. Use the [review sequence](component-catalog.md#review-sequence)
after integration.
