# Rune focus-budget + clip-keys tree-check analysis (static, no rebuild)

## Clip-keys failure (177 drawn, 59 accessible): NOT a wave regression — pre-existing key-namespace collision
- `studio/art.rs` emits `clip-{id}` for clip bodies AND `clip-{id}-trim-{start,end}` for edge-trim grips (commit c17ca7c0, predates wave-1 baseline 313d8294)
- Grips are correctly `.a11y_hidden()` — they don't belong in the list-box
- tree_check.py counts flat keys starting with `clip-`: 59 clips + 118 grips = 177 — exactly matches the observed 177/59
- Fix direction: rename grip keys to a non-colliding prefix (e.g. `trim-clip-{id}-{edge}`) OR scope the check; grips renamed is cleaner. Windows-owned both sides.

## Focus budget (101 > 24): systemic per-item focus stops in composite widgets — NOT wave-introduced
Static decomposition of settled tree dumps from wave-era captures:
| surface | focusable stops | dominant source |
|---|---|---|
| baseline arrangement scenes | 23-24 (AT the budget already) | transport/track/save controls |
| browser open | 50-70 | browser-* rows: 37-57 individually focusable |
| mixer open | 71 | mix-* strip controls: 57 |
| drums open | 123 | drum-* pads/steps: 109 |
| midi editor open | 35-49 | notes-* : 22-35 |

Mechanism: every row/pad/note/strip is its own tab stop instead of the arrangement's correct pattern (ONE list-box stop + arrow navigation inside). capture.py tree-checks session projects whose saved layout state can open these panels — pushing counts over 24 arbitrarily. The 101 was a session tree with composite panels open.

This is real design debt in Rune's keyboard model (tab-through-109-pads is not a usable keyboard interface), but it is pre-existing architecture, not wave regression. Options:
a) roving-focus composite refactor (correct pattern, significant work, Windows-owned)
b) per-surface budget exemptions (weakens R-06's intent)
c) hybrid: exempt now + schedule refactor as its own card
Owner decision recommended — flagged, not self-approved.
