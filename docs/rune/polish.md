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
