# Studio tree regression check

Use a settled Night Market Studio frame with the arrangement and selected clip
visible. Capture the tree and image **together** so the selection, theme and
viewport match. From the repository root with an existing Studio binary in
`$APP` (Bash):

```sh
mkdir -p target/rune-review
RIZZ_AUDIO=0 RIZZ_PROJECT="$PWD/examples/night-market/Night Market.rizz.json" \
  "$APP" --scene precision --size 1280x720 --scale 1 --settle \
  --tree target/rune-review/studio.json --snap target/rune-review/studio.png
python3 -B experimental/rune/tools/tree_check.py target/rune-review/studio.json
python3 -B -m unittest discover -s experimental/rune/tools/tests -v
```

The checker uses Python 3.9+ with no external dependencies. Give it multiple
JSON paths to check several captures. Exit **0** means no failures, **1** means
a regression, **2** means invalid input or invocation. `REVIEW` items are
advisory unless `--strict` is set. Each category prints up to 12 findings per
file; the Python `check(tree)` result has complete `errors` and `review` lists.

## What the two review dumps show

Both supplied dumps are 1280 × 720 at scale 1 and time zero. Running
`python3 -B experimental/rune/tools/tree_check.py /tmp/opencode/work.json /tmp/opencode/night.json`
returned **1**. These external files illustrate the regressions that motivated
[the polish pass](polish.md); they are not baselines for the newer screenshots.

| Observation | `work.json` | `night.json` |
| --- | ---: | ---: |
| Focusable, non-inert elements | 121 | 86 |
| Stops inside arrangement (clips + tracks + bars) | 70 + 8 + 28 | 70 + 8 + 0 |
| Selected clips in accessibility tree | 0 | 0 |
| Repeated button names (groups) | 17 | 17 |
| Rune warnings / viewport overflows | 0 / 0 | 0 / 0 |
| Text below 4.5:1 / measured | 3 / 136 | 3 / 127 |

`work.json` includes transport, seek and edit buttons; `night.json` says
`READ ONLY`. Neither has keyboard focus at startup. Both expose the arrangement
as a group and its clips as buttons. Two distinct keys announce “Lanterns:
Lantern call”. The inspector title and visual selection alone cannot identify
which one is selected to an assistive client. The selected clip title in the
dumps measures **3.631:1** (`#fabd8b` on `#855a30`); the selected track's
`-1.0 dB` and `00 FX` are **4.429:1** (`#aab4c7` on `#5f4127`).

In the [Precision 1280 × 720 PNG](screenshots/precision-1280x720.png) at
`bf91d70`, the bar 5 clip has a light outline. Solid foreground and background
pixels from the title region `(348,123)–(495,137)` give `#e6e9ef` on `#855a30`
or **4.930:1**. The selected gain reads **9.839:1** (`#e6e9ef` on `#483222`),
the zero-insert label is gone and nine tracks are visible. This is a spot check;
re-dump the current build to verify semantics and the rest of the text.

## Interpreting failures and false positives

- **Keyboard:** `elements` is flat. Count `focusable && !inert`, require one
  stop on `arrangement` and none under its `path`. The default `--max-stops 24`
  leaves room for toolbar and inspector controls while catching a return to
  per-clip Tab traversal. Tighten this budget for a fixed scene. Each stop
  needs a keyed, named accessibility node with a `focus` action. A startup
  frame may have no focused element. For a [scripted Tab run](testing.md#replay-and-motion),
  add `--focused arrangement` to require `focused`, `focusVisible` and the
  semantic `focused` state together. Check actual Tab/Shift+Tab order, the
  ring and arrow navigation separately; focusability only approximates stops.
- **Selection:** match `clip-*` keys to descendants of the named arrangement
  in nested `accessibility.children`. Rune serializes the AccessKit roles as
  `list-box` and `list-box-option` even though the authored roles are `listbox`
  and `option`. Only `states: ["selected"]` (possibly alongside other states)
  counts. `checked`, a border, or a selected track button does not. Expect
  exactly one selected clip; use `--selected clip-4ea1aa12-3cbc-5e13-a87c-ecbfb715d3de`
  for the first Lantern call, or `--selected none` for an empty selected track
  with other clips still visible. Do not apply this fixture check to an empty
  project or a zoom range with no mounted clips.
- **Names:** compare accessible `name` per role on keyed buttons and clips,
  ignoring case and extra whitespace. Repeated decorative labels and shortened
  drawn titles are fine. If legitimate repeats belong to different panels,
  inspect the semantic context. For repeated clips include track and bar or
  another user-meaningful location; a unique UUID alone does not disambiguate.
- **Overflow:** Rune's `warnings` beginning `overflow:` fail. Other warnings
  need review. The checker also tests text, buttons, options and focus stops
  against the logical viewport using `[x,y,width,height]` and 1 pt tolerance.
  A child crossing a `clips` ancestor prompts review because intentional
  truncation is common. Decorative shapes are excluded. Inspect the image for
  overlap, ellipses and clipping; check settled frames rather than transitions.
- **Contrast:** use the text's `color` and first nontransparent `fill` from
  its own path outward. Rune writes `#rrggbbaa`; compare opaque sRGB colours
  using linearized relative luminance and `(lighter + .05)/(darker + .05)`.
  Fail below 4.5 before rounding. Translucency or missing backing prompts
  review; zero measurable samples fails. Sibling layers, custom drawing,
  shadows and gradients can change the true background. Confirm suspect pairs
  in a matching PNG using solid glyph interiors rather than antialiased edges.

Schema references at Rune `be41145`: `crates/rune/src/tooling/trace/tree.rs`,
`crates/rune/src/a11y/{dump,node,roles}.rs` and
`crates/rune/src/runtime/elements/overflow.rs`. Platform assistive technology
still requires native verification.
