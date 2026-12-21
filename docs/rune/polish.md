# Studio interaction review

Precision is the current working direction: subdued clip fills leave room for
recorded peaks, pitch and velocity. Instrument prioritizes immediate channel
recognition. Technical Minimal trades boundaries for more arrangement space.
Review at 720p as well as larger sizes; Night Market has nine rows including
two empty returns. Preserve the same source, selection and range in comparisons.

Primary references and decisions:

- [WAI keyboard practice](https://www.w3.org/WAI/ARIA/apg/practices/keyboard-interface/):
  treat the timeline as a composite. Tab reaches the arrangement, arrows move
  within it, Enter seeks. Keep focus and selection distinguishable.
- [Contrast](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html):
  aim for 4.5:1 for normal text, including selected labels. The first Precision
  label measured 3.63:1. Use a lighter foreground plus a border for selection.
- [Target size](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html):
  target 24 logical points or larger, allow spacing and keyboard alternatives
  for small musical items. Do not stretch a note to create a larger hit target.
- [Windows type ramp](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/typography):
  separate section headings from action labels and measurements. Reserve strong
  contrast for current values. Reduce repeated information such as zero inserts.

These are design targets, not a claim of WCAG or assistive technology compliance.
The current small dependency set omits Rune's native accessibility feature;
internal tree inspection does not substitute for Narrator or AT-SPI testing.

## Third comparison

- Reduced 86 initial keyboard stops to 15 in all nine Night Market trees.
  Single initial timeline focus, explicit return with Escape, keyboard-visible
  ring, and separate persistent selection. Up/down preserve a tick anchor even
  on empty tracks; Enter seeks to the selected clip. A runtime journey verifies
  bar 5 on Lanterns and Night bus, editing, pause, undo/redo and reopening.
- Both inspector scopes show current values at minimum height. Arrow steps are
  1 dB, Shift+arrows 0.1 dB. The mixer previews a drag locally and submits on
  release; cancellation keeps redo. Edited device presets survive browsing.
- The initial dense-session audit found 227 single-pixel events on Gravity.
  Tiny onsets now use square bright marks. Longer clips use signed source
  envelopes rather than mirrored absolute peaks; the source inspector splits
  stereo when space permits. This is pre-gain, pre-fade source amplitude.
  Pointer targets on short events still need nearest-hit resolution.
- Gravity and Paper Lanterns selected text previously measured 4.281:1 and
  4.249:1. After limiting fill luminance, minimum measured text contrast on
  their 720p trees was 4.522:1 and 4.518:1. Night Market across all nine
  captures: Precision 5.050:1, Instrument 5.043:1, Minimal 6.039:1.
  These checks cover inferred opaque text/background pairs, not all hover,
  transient or composited states.
