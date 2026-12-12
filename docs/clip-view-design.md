# Making the arrangement readable

The question for each clip is **what plays here, and what happens if I click?**
Start with [Night Market](../examples/night-market/README.md). Find the melody,
the beat and a piece of recorded audio before opening any editor. The three
should be distinguishable even in a monochrome screenshot.

## Design decisions

* **Show structure, not a guess.** A note shows onset, duration and relative
  pitch. A beat shows the four pad rows in the same order as Drums, with a
  repeating four-step grouping. A recording shows its amplitude envelope.
  Two clips can share one WAV but have different editors. Never infer a beat
  from the track name. See [Use of Color](https://www.w3.org/WAI/WCAG22/Understanding/use-of-color.html)
  and [Non-text Contrast](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html).
* **Keep time literal.** The left edge of a split is not a new downbeat.
  A printed bar keeps its frame duration when tempo changes. Synth notes
  follow the tick grid. A blank stretch can be a rest; don't stretch marks
  to fill it. Clip contents come from the arrangement, not an unapplied
  editor draft. An audio view remains useful for finding transients.
* **Use the whole clip as one target.** The tiny notes and hits are a map,
  not a second set of tiny buttons. Open the full editor to change them.
  Preserve move, fade, gain, trim, split and selection gestures. Compare
  [target sizing and spacing](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html)
  and [alternatives to dragging](https://www.w3.org/WAI/WCAG22/Understanding/dragging-movements.html).
* **Make the active context obvious.** A person typing in a search box,
  editing a beat or moving clips should know what Undo will affect. With
  a dialog open, the canvas behind it must be inert. See [Windows keyboard
  interactions](https://learn.microsoft.com/en-us/windows/apps/design/input/keyboard-interactions),
  [modal behavior](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/) and
  the [input review](evidence/T-127.md).

The web guidance above is a useful design reference for a native app, not a
claim of conformance. Test the rendered result with real input and displays.

## Next improvements, in priority order

1. **Keyboard navigation and spoken feedback.** Let players traverse clips
   by track and time without selecting by mouse first. Announce track, clip
   type, bar range, selected count and draft state once per action. Don't
   announce every playhead frame. Test with Narrator and Orca, including a
   floating editor and focus return. See [visible focus](https://www.w3.org/WAI/WCAG22/Understanding/focus-not-obscured-minimum.html)
   and [status messages](https://www.w3.org/WAI/WCAG22/Understanding/status-messages.html).
2. **Precise editing without dragging.** Offer a compact inspector for
   start, end, gain and fades, with number entry and step buttons. Test a
   one-beat trim at overview zoom, then undo it in one operation. Keep the
   same edit commands for keyboard, pointer and agents.
3. **Revise a beat in place.** Preserve a distinct “print a copy” action.
   Before offering replacement, verify which bar will change, keep the
   original media recoverable and test split, shared and trimmed prints.
4. **Measure discoverability.** Give new players and experienced musicians
   the same unprompted tasks: find a melody, inspect the beat under it,
   change one note, compare the result, undo and export. Record wrong-editor
   openings, accidental edits, assistance needed and time to first success.
   Repeat at 1280×720 and 150% scale with keyboard, mouse and touchpad.
   Treat any lost work as a blocker. No participant study has run yet.
